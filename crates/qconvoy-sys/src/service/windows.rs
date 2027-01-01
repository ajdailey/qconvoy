//! The Windows service: registration through the service control manager,
//! the `%ProgramData%\QConvoy` folder and key DACLs, and the inbound firewall
//! rule through `netsh`.

#![allow(unsafe_code, reason = "Win32 service, token and registry calls")]

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::time::SystemTime;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SERVICE_ALREADY_RUNNING, HANDLE};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_GENERIC_READ, WRITE_DAC};
use windows_sys::Win32::System::Services::{
    DeleteService, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_START_PENDING,
    SERVICE_STOP_PENDING, SERVICE_STOPPED, StartServiceW,
};
use windows_sys::Win32::System::SystemInformation::{
    GetSystemDirectoryW, GetSystemWindowsDirectoryW,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::names::{self, CONFIG, SAVED};
use super::saved::new_name;
use super::windows_change::clear;
use super::windows_exit::describe;
use super::windows_folder;
use super::windows_image;
use super::windows_path;
use super::windows_place;
use super::windows_registry;
use super::windows_rule;
use super::windows_scm::{configure, create, finish, service, status, stop_and_wait, wait_state};
use super::{Change, Host, Paths, SERVICE_NAME, ServiceMain, Spec, State, beside, is_under};
use crate::windows_acl::{self, RECEIVE_SERVICE_SID};

/// The service account, a virtual account.
pub(super) const ACCOUNT: &str = r"NT SERVICE\QConvoyReceive";
/// The inbound firewall rule's name.
const RULE: &str = "QConvoyReceive";
/// The rules of the local firewall policy under `HKLM`.
pub(super) const RULES: &str =
    r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
/// The most characters of a rule that are read.
const MAX_RULE: usize = 4096;
/// Read, write, execute and delete: the `M` of `icacls`.
const MODIFY: u32 = 0x0013_01BF;
/// Access to a landing or staging folder that is read, and to one whose DACL
/// changes. Both keep it in place.
pub(super) const READ: u32 = FILE_GENERIC_READ;
pub(super) const EDIT: u32 = FILE_GENERIC_READ | WRITE_DAC;

pub(super) struct Windows;

pub(super) fn wide_str(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn program_data() -> io::Result<PathBuf> {
    windows_registry::folder(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList",
        "ProgramData",
    )
    .map(PathBuf::from)
}

fn system_dir() -> io::Result<PathBuf> {
    let mut buffer = [0u16; 260];
    // SAFETY: `buffer` holds 260 characters, the length passed.
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), 260) };
    folder(&buffer, len)
}

/// The Windows folder; not from the environment.
pub(super) fn windows_dir() -> io::Result<PathBuf> {
    let mut buffer = [0u16; 260];
    // SAFETY: `buffer` holds 260 characters, the length passed.
    let len = unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), 260) };
    folder(&buffer, len)
}

fn folder(buffer: &[u16], len: u32) -> io::Result<PathBuf> {
    let len = len as usize;
    match buffer.get(..len) {
        Some(chars) if len > 0 => Ok(PathBuf::from(String::from_utf16_lossy(chars))),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Runs `netsh advfirewall firewall` with `args` from the system folder. Its
/// environment holds only the Windows folder, which the registry names in the
/// paths of DLLs; the caller's variables do not reach it.
fn netsh(args: &[&str]) -> io::Result<()> {
    let windows = windows_dir()?;
    let out = Command::new(system_dir()?.join("netsh.exe"))
        .env_clear()
        .env("SystemRoot", &windows)
        .env("windir", &windows)
        .args(["advfirewall", "firewall"])
        .args(args)
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        // One line: a message shows a line break as its code.
        let text = String::from_utf8_lossy(&out.stdout);
        let words: Vec<&str> = text.split_whitespace().collect();
        Err(io::Error::other(format!(
            "netsh {}: {}",
            args.first().unwrap_or(&""),
            words.join(" ")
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

/// [`windows_rule::note`] for the rules in the registry; `None` when they
/// cannot be read. The output of `netsh show` is localized.
pub(super) fn rule_mismatch(port: u16) -> Option<String> {
    let mut rules = Vec::new();
    windows_registry::values(RULES, MAX_RULE, |text| {
        rules.extend(windows_rule::ports(text, RULE));
    })
    .ok()?;
    windows_rule::note(&rules, RULE, port)
}

/// True when a rule of the service is for `program`.
pub(super) fn rule_of_program(program: &str) -> io::Result<bool> {
    let mut found = false;
    windows_registry::values(RULES, MAX_RULE, |text| {
        found |= windows_rule::is_for(text, RULE, program);
    })?;
    Ok(found)
}

/// Sets the program of the rules for `old`.
pub(super) fn rule_program(old: &str, new: &str) -> io::Result<()> {
    netsh(&[
        "set",
        "rule",
        &format!("name={RULE}"),
        &format!("program={old}"),
        "new",
        &format!("program={new}"),
    ])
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

/// The command that starts the registered service.
pub(super) fn registered_image() -> io::Result<String> {
    windows_registry::value(
        &format!(r"SYSTEM\CurrentControlSet\Services\{SERVICE_NAME}"),
        "ImagePath",
    )
}

/// The program the service is registered with, when it is not `exe`.
pub(super) fn registered_exe(exe: &Path) -> io::Result<Option<String>> {
    let image = registered_image()?;
    let mine = plain(&fs::canonicalize(exe)?);
    let registered = windows_image::program(&image).unwrap_or_default();
    Ok((!registered.eq_ignore_ascii_case(&mine)).then(|| registered.to_string()))
}

/// `exe` without links; an error when it is not under Program Files, where only
/// administrators can change it.
pub(super) fn installed_exe(exe: &Path) -> io::Result<PathBuf> {
    let exe = fs::canonicalize(exe)?;
    let program_files = windows_registry::folder(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion",
        "ProgramFilesDir",
    )?;
    if is_under(&program_files, &exe.display().to_string()) {
        return Ok(exe);
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "{} is not under {program_files}: install QConvoy for all users and run its qconvoy.exe",
            plain(&exe)
        ),
    ))
}

/// `exe` without the `\\?\` prefix `canonicalize` adds.
pub(super) fn plain(exe: &Path) -> String {
    let text = exe.display().to_string();
    text.strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or(text)
}

/// Replaces `path` with `bytes`; the new file has the DACL of `sddl` from the
/// start. Whatever has its temporary name is deleted first: the service account
/// can have created a folder there.
pub(super) fn write_file(path: &Path, bytes: &[u8], sddl: &str) -> io::Result<()> {
    let tmp = new_name(path);
    let named = |e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", tmp.display()));
    clear(&tmp).map_err(named)?;
    let mut f = windows_acl::create_file(&tmp, sddl, false).map_err(named)?;
    let done = f.write_all(bytes).and_then(|()| f.sync_all());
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

/// The owner and DACL of the configuration and key, which
/// [`Change::open_file`] accepts: the service `sid` reads them and changes
/// neither.
fn read_only(sid: &str) -> String {
    format!("O:BAD:P(A;;FA;;;BA)(A;;FR;;;{sid})")
}

/// The owner and DACL of the settings folder: the service `sid` can change
/// what is in it, and can neither delete nor rename the folder.
pub(super) fn settings_sddl(sid: &str) -> String {
    format!("O:BAD:P(D;;SD;;;{sid})(A;OICI;FA;;;BA)(A;OICI;{MODIFY:#x};;;{sid})")
}

impl Windows {
    /// Registers the service and creates everything it uses, the firewall rule
    /// last. A step that fails deletes the registration and the rule.
    fn steps(&self, spec: &Spec<'_>, exe: &Path, paths: &Paths) -> io::Result<Vec<String>> {
        // `complete` takes a rule for one that this installation added.
        let _ = rule_delete();
        let svc = create(exe, &paths.settings_dir)?;
        let result = configure(&svc).and_then(|()| {
            let sid = windows_acl::account_sid(ACCOUNT)?;
            self.write_config(paths, &sid, spec.config)?;
            self.write_keys(paths, &sid, spec.key)?;
            let mut notes = self.folders(spec.landing, spec.staging)?;
            notes.push(rule_add(exe, spec.port)?);
            finish()?;
            Ok(notes)
        });
        if result.is_err() {
            // SAFETY: `svc` is open with DELETE access (SERVICE_ALL_ACCESS).
            unsafe { DeleteService(svc.0) };
            let _ = rule_delete();
        }
        result
    }

    pub(super) fn write_config(&self, paths: &Paths, sid: &str, config: &[u8]) -> io::Result<()> {
        write_file(&paths.settings_dir.join(CONFIG), config, &read_only(sid))
    }

    pub(super) fn write_keys(&self, paths: &Paths, sid: &str, key: &[u8]) -> io::Result<()> {
        write_file(&paths.key_file, key, &read_only(sid))?;
        write_file(&paths.export_file, key, "D:P(A;;FA;;;BA)")
    }

    /// Creates `dir`, which [`windows_place::own`] accepts. One in the settings
    /// folder `root` keeps the permissions it inherits. Outside `root`, lets the
    /// service account `sid` change it and returns a line that says so.
    pub(super) fn folder(&self, dir: &Path, root: &Path, sid: &str) -> io::Result<Option<String>> {
        let inside = windows_place::own(dir, root)?;
        let access = if inside { READ } else { EDIT };
        let folder = windows_path::open(dir, root, access, true)?.ok_or(io::ErrorKind::NotFound)?;
        if inside {
            return Ok(None);
        }
        windows_acl::grant(&folder, sid, MODIFY)?;
        Ok(Some(format!("{ACCOUNT} can change {}", dir.display())))
    }
}

/// Stops the service and deletes its registration; nothing to do without one.
pub(super) fn unregister() -> io::Result<()> {
    // A service that does not stop goes when its process ends.
    let _ = stop_and_wait();
    let Some(svc) = service(DELETE)? else {
        return Ok(());
    };
    // SAFETY: `svc` is open with DELETE access.
    if unsafe { DeleteService(svc.0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl Host for Windows {
    fn paths(&self) -> io::Result<Paths> {
        let root = program_data()?.join("QConvoy");
        Ok(Paths {
            key_file: root.join(names::RECEIVE_KEY),
            export_file: root.join(names::SENDER_KEY),
            default_landing: root.join(names::LANDING),
            log_file: root.join(names::LOG),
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
        let exe = installed_exe(spec.exe)?;
        self.check_landing(spec.landing, spec.staging)?;
        let paths = self.paths()?;
        let root = &paths.settings_dir;
        // First, so that a crash leaves no service without a record.
        let pinned = windows_folder::settings(root, &settings_sddl(RECEIVE_SERVICE_SID))?;
        let result = self.recorded(|| self.steps(spec, &exe, &paths));
        drop(pinned);
        if result.is_err() {
            // Only an empty folder, so one with settings stays.
            let _ = fs::remove_dir(root);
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
        if !self.installed()? {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no service installed",
            ));
        }
        unregister()?;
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
