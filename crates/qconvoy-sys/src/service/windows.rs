//! The Windows service: registration through the service control manager,
//! the `%ProgramData%\QConvoy` folder and key DACLs, and the inbound firewall
//! rule through `netsh`.

#![allow(unsafe_code, reason = "Win32 service, token and registry calls")]

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::time::SystemTime;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SUCCESS, HANDLE,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::Storage::FileSystem::DELETE;
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::System::Services::{
    DeleteService, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_START_PENDING,
    SERVICE_STOP_PENDING, SERVICE_STOPPED, StartServiceW,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::windows_exit::describe;
use super::windows_scm::{configure, create, service, status, stop_and_wait, wait_state};
use super::{CONFIG, Host, Paths, SAVED, SERVICE_NAME, ServiceMain, Spec, State, beside, is_under};
use crate::windows_acl;

/// The service account, a virtual account.
pub(super) const ACCOUNT: &str = r"NT SERVICE\QConvoyReceive";
/// The inbound firewall rule's name.
const RULE: &str = "QConvoyReceive";
/// Read, write, execute and delete: the `M` of `icacls`.
const MODIFY: u32 = 0x0013_01BF;

pub(super) struct Windows;

pub(super) fn wide_str(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// A `REG_SZ` or `REG_EXPAND_SZ` value under `HKLM\key`, expanded.
fn registry(key: &str, value: &str) -> io::Result<String> {
    let (k, v) = (wide_str(key), wide_str(value));
    let mut buffer = vec![0u16; 1024];
    let mut bytes = 2048u32;
    // SAFETY: `buffer` holds `bytes` bytes; the names are NUL-terminated.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            k.as_ptr(),
            v.as_ptr(),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Ok(String::from_utf16_lossy(
        buffer.get(..len).unwrap_or_default(),
    ))
}

fn program_data() -> io::Result<PathBuf> {
    registry(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList",
        "ProgramData",
    )
    .map(PathBuf::from)
}

fn system_dir() -> io::Result<PathBuf> {
    let mut buffer = [0u16; 260];
    // SAFETY: `buffer` holds 260 characters, the length passed.
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), 260) } as usize;
    match buffer.get(..len) {
        Some(chars) if len > 0 => Ok(PathBuf::from(String::from_utf16_lossy(chars))),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Runs `netsh advfirewall firewall` with `args` from the system folder.
fn netsh(args: &[&str]) -> io::Result<()> {
    let out = Command::new(system_dir()?.join("netsh.exe"))
        .args(["advfirewall", "firewall"])
        .args(args)
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "netsh {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stdout).trim()
        )))
    }
}

pub(super) fn rule_delete() -> io::Result<()> {
    netsh(&["delete", "rule", &format!("name={RULE}")])
}

pub(super) fn rule_exists() -> bool {
    netsh(&["show", "rule", &format!("name={RULE}")]).is_ok()
}

fn rule_note(port: u16) -> String {
    format!("firewall rule {RULE} allows TCP port {port} to the service")
}

/// Sets the existing rule's port.
pub(super) fn rule_port(port: u16) -> io::Result<String> {
    netsh(&[
        "set",
        "rule",
        &format!("name={RULE}"),
        "new",
        &format!("localport={port}"),
    ])?;
    Ok(rule_note(port))
}

pub(super) fn rule_add(exe: &Path, port: u16) -> io::Result<String> {
    netsh(&[
        "add",
        "rule",
        &format!("name={RULE}"),
        "dir=in",
        "action=allow",
        "protocol=TCP",
        &format!("localport={port}"),
        &format!("program={}", plain(exe)),
        &format!("service={SERVICE_NAME}"),
        "profile=any",
    ])?;
    Ok(rule_note(port))
}

/// The program the service is registered with, when it is not `exe`.
pub(super) fn registered_exe(exe: &Path) -> io::Result<Option<String>> {
    let image = registry(
        &format!(r"SYSTEM\CurrentControlSet\Services\{SERVICE_NAME}"),
        "ImagePath",
    )?;
    let mine = plain(&fs::canonicalize(exe)?);
    let registered = image
        .strip_prefix('"')
        .and_then(|r| r.split('"').next())
        .unwrap_or_default();
    Ok((!registered.eq_ignore_ascii_case(&mine)).then(|| registered.to_string()))
}

/// `exe` without the `\\?\` prefix `canonicalize` adds.
pub(super) fn plain(exe: &Path) -> String {
    let text = exe.display().to_string();
    text.strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or(text)
}

/// Replaces `path` with `bytes`; `sddl`, when given, is the new file's DACL,
/// set before anything is written.
fn write_file(path: &Path, bytes: &[u8], sddl: Option<&str>) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    let tmp = path.with_file_name(name);
    let _ = fs::remove_file(&tmp);
    let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let done = sddl
        .map_or(Ok(()), |s| windows_acl::apply(&tmp, s))
        .and_then(|()| f.write_all(bytes))
        .and_then(|()| f.sync_all());
    drop(f);
    let done = done.and_then(|()| fs::rename(&tmp, path));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// The name of a `dwCurrentState` value.
fn state_name(state: u32) -> String {
    match state {
        SERVICE_STOPPED => "stopped".into(),
        SERVICE_START_PENDING => "start pending".into(),
        SERVICE_STOP_PENDING => "stop pending".into(),
        SERVICE_RUNNING => "running".into(),
        other => format!("state {other}"),
    }
}

/// Creates `dir` and its parents; refuses a link or junction in its place.
fn create_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    if fs::symlink_metadata(dir)?.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is a link or junction", dir.display()),
        ));
    }
    Ok(())
}

/// The DACL of the configuration and key: the service `sid` reads them and
/// changes neither.
fn read_only(sid: &str) -> String {
    format!("D:P(A;;FA;;;BA)(A;;FR;;;{sid})")
}

impl Windows {
    /// Everything after the registration: the folder, files, landing
    /// directories and the firewall rule.
    fn files(&self, spec: &Spec<'_>, exe: &Path, paths: &Paths) -> io::Result<Vec<String>> {
        let sid = windows_acl::account_sid(ACCOUNT)?;
        let root = &paths.settings_dir;
        if root.exists() && !windows_acl::owned_by_admins(root)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "{} exists and is not owned by Administrators or SYSTEM; delete it and run service install again",
                    root.display()
                ),
            ));
        }
        create_dir(root)?;
        windows_acl::apply(
            root,
            &format!("O:BAD:P(A;OICI;FA;;;BA)(A;OICI;{MODIFY:#x};;;{sid})"),
        )?;
        self.write_config(paths, &sid, spec.config)?;
        self.write_keys(paths, &sid, spec.key)?;
        let mut notes = Vec::new();
        for dir in [spec.landing, spec.staging] {
            notes.extend(self.folder(dir, root, &sid)?);
        }
        let _ = rule_delete();
        notes.push(rule_add(exe, spec.port)?);
        Ok(notes)
    }

    pub(super) fn write_config(&self, paths: &Paths, sid: &str, config: &[u8]) -> io::Result<()> {
        write_file(
            &paths.settings_dir.join(CONFIG),
            config,
            Some(&read_only(sid)),
        )
    }

    pub(super) fn write_keys(&self, paths: &Paths, sid: &str, key: &[u8]) -> io::Result<()> {
        write_file(&paths.key_file, key, Some(&read_only(sid)))?;
        write_file(&paths.export_file, key, Some("D:P(A;;FA;;;BA)"))
    }

    /// Creates `dir`; outside the settings folder `root`, lets the service
    /// account `sid` change it and returns a line that says so.
    pub(super) fn folder(&self, dir: &Path, root: &Path, sid: &str) -> io::Result<Option<String>> {
        create_dir(dir)?;
        if dir.starts_with(root) {
            return Ok(None);
        }
        windows_acl::grant(dir, sid, MODIFY)?;
        Ok(Some(format!("{ACCOUNT} can change {}", dir.display())))
    }
}

impl Host for Windows {
    fn paths(&self) -> io::Result<Paths> {
        let root = program_data()?.join("QConvoy");
        Ok(Paths {
            key_file: root.join("receive.key"),
            export_file: root.join("sender.key"),
            default_landing: root.join("landing"),
            log_file: root.join("qconvoy.log"),
            saved_dir: root.join(SAVED),
            settings_dir: root,
        })
    }

    fn local(&self, path: &Path) -> PathBuf {
        path.to_path_buf()
    }

    fn elevated(&self) -> io::Result<bool> {
        let mut token: HANDLE = ptr::null_mut();
        // SAFETY: the pseudo handle needs no closing; `token` is closed below.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut info = TOKEN_ELEVATION::default();
        let mut needed = 0u32;
        // SAFETY: `info` is a TOKEN_ELEVATION of the size passed.
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenElevation,
                ptr::from_mut(&mut info).cast(),
                4,
                &mut needed,
            )
        };
        let error = io::Error::last_os_error();
        // SAFETY: `token` is closed once.
        unsafe { CloseHandle(token) };
        if ok == 0 {
            return Err(error);
        }
        Ok(info.TokenIsElevated != 0)
    }

    fn installed(&self) -> io::Result<bool> {
        Ok(service(SERVICE_QUERY_STATUS)?.is_some())
    }

    /// Beside the landing folder: Windows has no per-folder mounts, so the
    /// two share the parent's volume.
    fn staging(&self, landing: &Path) -> io::Result<PathBuf> {
        Ok(beside(landing))
    }

    fn install(&self, spec: &Spec<'_>) -> io::Result<Vec<String>> {
        let exe = fs::canonicalize(spec.exe)?;
        let program_files = registry(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion",
            "ProgramFilesDir",
        )?;
        if !is_under(&program_files, &exe.display().to_string()) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "{} is not under {program_files}: install QConvoy for all users and run its qconvoy.exe",
                    plain(&exe)
                ),
            ));
        }
        let paths = self.paths()?;
        let svc = create(&exe, &paths.settings_dir)?;
        let result = configure(&svc).and_then(|()| self.files(spec, &exe, &paths));
        if result.is_err() {
            // SAFETY: `svc` is open with DELETE access (SERVICE_ALL_ACCESS).
            unsafe { DeleteService(svc.0) };
            let _ = rule_delete();
        }
        result
    }

    fn start(&self, _enable: bool) -> io::Result<()> {
        let svc = service(SERVICE_START | SERVICE_QUERY_STATUS)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no service installed"))?;
        // SAFETY: `svc` is open with SERVICE_START; no arguments.
        if unsafe { StartServiceW(svc.0, 0, ptr::null()) } == 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != i32::try_from(ERROR_SERVICE_ALREADY_RUNNING).ok() {
                return Err(e);
            }
        }
        let st = wait_state(&svc, SERVICE_RUNNING)?;
        if st.dwCurrentState != SERVICE_RUNNING {
            return Err(io::Error::other(format!(
                "the service did not reach running ({}, {}); see its log",
                state_name(st.dwCurrentState),
                describe(st.dwWin32ExitCode, st.dwServiceSpecificExitCode)
            )));
        }
        Ok(())
    }

    fn state(&self) -> io::Result<State> {
        let svc = service(SERVICE_QUERY_STATUS)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no service installed"))?;
        let st = status(&svc)?;
        let running = st.dwCurrentState == SERVICE_RUNNING;
        Ok(State {
            running,
            active: running || st.dwCurrentState == SERVICE_START_PENDING,
            pid: if running { st.dwProcessId } else { 0 },
            text: format!(
                "{}, {}",
                state_name(st.dwCurrentState),
                describe(st.dwWin32ExitCode, st.dwServiceSpecificExitCode)
            ),
        })
    }

    /// Empty: the service control manager writes to the event log, and the
    /// state's exit code carries its result.
    fn manager_log(&self, _since: SystemTime) -> io::Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn remove(&self, exe: &Path) -> io::Result<Vec<String>> {
        if let Some(registered) = registered_exe(exe)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("the service runs {registered}; remove it with that qconvoy.exe"),
            ));
        }
        // A service that does not stop goes when its process ends.
        let _ = stop_and_wait();
        let svc = service(DELETE)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no service installed"))?;
        // SAFETY: `svc` is open with DELETE access.
        if unsafe { DeleteService(svc.0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut notes = vec![format!("removed the {SERVICE_NAME} service")];
        match rule_delete() {
            Ok(()) => notes.push(format!("removed the firewall rule {RULE}")),
            Err(e) => notes.push(format!("firewall rule {RULE}: {e}")),
        }
        notes.push(format!("kept {}", self.paths()?.settings_dir.display()));
        Ok(notes)
    }

    fn dispatch(&self, main: ServiceMain) -> io::Result<u8> {
        super::windows_run::dispatch(main)
    }
}
