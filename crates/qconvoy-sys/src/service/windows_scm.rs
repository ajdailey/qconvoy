//! Service control manager calls: registration, configuration, state.

#![allow(unsafe_code, reason = "Win32 service control manager calls")]

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE, HANDLE,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService,
    CreateServiceW, GetServiceDisplayNameW, OpenSCManagerW, OpenServiceW, QueryServiceConfig2W,
    QueryServiceStatusEx, SC_ACTION, SC_ACTION_NONE, SC_ACTION_REBOOT, SC_ACTION_RESTART,
    SC_HANDLE, SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SC_STATUS_PROCESS_INFO,
    SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_CONFIG_DESCRIPTION,
    SERVICE_CONFIG_FAILURE_ACTIONS, SERVICE_CONFIG_FAILURE_ACTIONS_FLAG,
    SERVICE_CONFIG_PRESHUTDOWN_INFO, SERVICE_CONFIG_SERVICE_SID_INFO, SERVICE_CONTROL_STOP,
    SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL, SERVICE_FAILURE_ACTIONS_FLAG,
    SERVICE_FAILURE_ACTIONSW, SERVICE_NO_CHANGE, SERVICE_PRESHUTDOWN_INFO, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_SID_INFO, SERVICE_SID_TYPE_UNRESTRICTED, SERVICE_START_PENDING,
    SERVICE_STATUS, SERVICE_STATUS_PROCESS, SERVICE_STOP, SERVICE_STOPPED,
    SERVICE_WIN32_OWN_PROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

use super::SERVICE_NAME;
use super::windows::{ACCOUNT, plain, wide_str};

const DISPLAY: &str = "QConvoy Receive";
/// The name of a service whose installation has not ended.
const UNFINISHED: &str = "QConvoy Receive (installation not finished)";
const DESCRIPTION: &str = "Receives files from QConvoy senders into its landing folder.";
/// How long a start or a stop waits for the service to change state.
const STATE_WAIT: Duration = Duration::from_secs(30);
/// How long a service process may take to exit after it reports stopped.
const EXIT_WAIT_MS: u32 = 15_000;
const POLL: Duration = Duration::from_millis(250);

/// A service control manager handle, closed when dropped.
pub(super) struct Sc(pub(super) SC_HANDLE);

impl Drop for Sc {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenSCManagerW, OpenServiceW or
        // CreateServiceW and is closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

pub(super) fn manager(access: u32) -> io::Result<Sc> {
    // SAFETY: null names select the local machine's active database.
    let h = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), access) };
    if h.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(Sc(h))
}

/// The service opened with `access`; `None` when it is not installed.
pub(super) fn service(access: u32) -> io::Result<Option<Sc>> {
    let scm = manager(SC_MANAGER_CONNECT)?;
    let name = wide_str(SERVICE_NAME);
    // SAFETY: `scm` is open; `name` is NUL-terminated.
    let h = unsafe { OpenServiceW(scm.0, name.as_ptr(), access) };
    if h.is_null() {
        let e = io::Error::last_os_error();
        return match e.raw_os_error() {
            Some(c) if c as u32 == ERROR_SERVICE_DOES_NOT_EXIST => Ok(None),
            _ => Err(e),
        };
    }
    Ok(Some(Sc(h)))
}
fn config2<T>(svc: &Sc, level: u32, info: &T) -> io::Result<()> {
    // SAFETY: `info` is the structure `level` names, alive for the call.
    if unsafe { ChangeServiceConfig2W(svc.0, level, ptr::from_ref(info).cast::<c_void>()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn status(svc: &Sc) -> io::Result<SERVICE_STATUS_PROCESS> {
    let mut st = SERVICE_STATUS_PROCESS::default();
    let mut needed = 0u32;
    let size = u32::try_from(std::mem::size_of::<SERVICE_STATUS_PROCESS>()).unwrap_or(0);
    // SAFETY: `st` is a SERVICE_STATUS_PROCESS of `size` bytes.
    if unsafe {
        QueryServiceStatusEx(
            svc.0,
            SC_STATUS_PROCESS_INFO,
            ptr::from_mut(&mut st).cast(),
            size,
            &mut needed,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(st)
}

/// Polls until the service is in `state` or [`STATE_WAIT`] passes.
pub(super) fn wait_state(svc: &Sc, state: u32) -> io::Result<SERVICE_STATUS_PROCESS> {
    let start = Instant::now();
    loop {
        let st = status(svc)?;
        if st.dwCurrentState == state
            || (state == SERVICE_RUNNING && st.dwCurrentState == SERVICE_STOPPED)
            || start.elapsed() >= STATE_WAIT
        {
            return Ok(st);
        }
        std::thread::sleep(POLL);
    }
}

/// Waits up to [`EXIT_WAIT_MS`] for process `pid` to exit.
pub(super) fn wait_exit(pid: u32) {
    // SAFETY: plain values; a null handle is checked.
    let h: HANDLE = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if h.is_null() {
        return;
    }
    // SAFETY: `h` is an open process handle, closed once after the wait.
    unsafe {
        WaitForSingleObject(h, EXIT_WAIT_MS);
        CloseHandle(h);
    }
}

/// Stops the service and waits for its process to exit. A service that is
/// stopped or not installed is not an error.
pub(super) fn stop_and_wait() -> io::Result<()> {
    let Some(svc) = service(SERVICE_STOP | SERVICE_QUERY_STATUS)? else {
        return Ok(());
    };
    let mut before = status(&svc)?;
    if before.dwCurrentState == SERVICE_START_PENDING {
        // A service takes no stop request before it runs.
        before = wait_state(&svc, SERVICE_RUNNING)?;
    }
    if before.dwCurrentState == SERVICE_STOPPED {
        return Ok(());
    }
    let mut st = SERVICE_STATUS::default();
    // SAFETY: `svc` is open with SERVICE_STOP; `st` is valid.
    let sent = if unsafe { ControlService(svc.0, SERVICE_CONTROL_STOP, &mut st) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    };
    if wait_state(&svc, SERVICE_STOPPED)?.dwCurrentState != SERVICE_STOPPED {
        return Err(sent
            .err()
            .filter(|e| e.raw_os_error() != i32::try_from(ERROR_SERVICE_NOT_ACTIVE).ok())
            .unwrap_or_else(|| io::Error::other("the service did not stop in 30 seconds")));
    }
    wait_exit(before.dwProcessId);
    Ok(())
}

/// [`restarts`] text for a service Windows does not restart.
pub(super) const NO_RESTARTS: &str = "0";

/// What Windows does when the service fails, as the reset period and a
/// `type:delay` for each action; `None` when one is a reboot, which takes a
/// privilege to set.
pub(super) fn restarts(svc: &Sc) -> io::Result<Option<String>> {
    // 8 KiB, the most QueryServiceConfig2W returns; u64 elements align it.
    let mut buffer = vec![0u64; 1024];
    let mut needed = 0u32;
    // SAFETY: `buffer` holds 8192 bytes, the length passed.
    if unsafe {
        QueryServiceConfig2W(
            svc.0,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            buffer.as_mut_ptr().cast(),
            8192,
            &mut needed,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Windows wrote a SERVICE_FAILURE_ACTIONSW at the start of the
    // aligned buffer.
    let info = unsafe { &*buffer.as_ptr().cast::<SERVICE_FAILURE_ACTIONSW>() };
    let actions = if info.lpsaActions.is_null() {
        &[]
    } else {
        // SAFETY: `lpsaActions` points at `cActions` entries in the buffer.
        unsafe { std::slice::from_raw_parts(info.lpsaActions, info.cActions as usize) }
    };
    if actions.iter().any(|a| a.Type == SC_ACTION_REBOOT) {
        return Ok(None);
    }
    let mut text = info.dwResetPeriod.to_string();
    for action in actions {
        text.push_str(&format!(" {}:{}", action.Type, action.Delay));
    }
    Ok(Some(text))
}

/// Sets what [`restarts`] read.
pub(super) fn set_restarts(svc: &Sc, text: &str) -> io::Result<()> {
    let bad = |_| io::Error::new(io::ErrorKind::InvalidData, "unreadable restart actions");
    let mut words = text.split_whitespace();
    let reset = words.next().unwrap_or_default().parse().map_err(bad)?;
    let mut actions = Vec::new();
    for word in words {
        let (kind, delay) = word.split_once(':').unwrap_or_default();
        actions.push(SC_ACTION {
            Type: kind.parse().map_err(bad)?,
            Delay: delay.parse().map_err(bad)?,
        });
    }
    let count = u32::try_from(actions.len()).unwrap_or_default();
    // With no action, a pointer that is not null deletes the ones set.
    actions.push(SC_ACTION {
        Type: SC_ACTION_NONE,
        Delay: 0,
    });
    config2(
        svc,
        SERVICE_CONFIG_FAILURE_ACTIONS,
        &SERVICE_FAILURE_ACTIONSW {
            dwResetPeriod: reset,
            lpRebootMsg: ptr::null_mut(),
            lpCommand: ptr::null_mut(),
            cActions: count,
            lpsaActions: actions.as_mut_ptr(),
        },
    )
}

/// Registers the service, not started, running `exe` with `settings`. Its name
/// is [`UNFINISHED`] until [`finish`].
pub(super) fn create(exe: &Path, settings: &Path) -> io::Result<Sc> {
    let scm = manager(SC_MANAGER_CREATE_SERVICE)?;
    let command = format!(
        "\"{}\" service run --settings \"{}\"",
        plain(exe),
        settings.display()
    );
    let (name, display, command, account) = (
        wide_str(SERVICE_NAME),
        wide_str(UNFINISHED),
        wide_str(&command),
        wide_str(ACCOUNT),
    );
    // SAFETY: `scm` is open; every string is NUL-terminated; a virtual
    // account takes no password.
    let h = unsafe {
        CreateServiceW(
            scm.0,
            name.as_ptr(),
            display.as_ptr(),
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            command.as_ptr(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            account.as_ptr(),
            ptr::null(),
        )
    };
    if h.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(Sc(h))
}

/// The description, service SID, preshutdown time and restart actions.
pub(super) fn configure(svc: &Sc) -> io::Result<()> {
    let mut text = wide_str(DESCRIPTION);
    config2(
        svc,
        SERVICE_CONFIG_DESCRIPTION,
        &SERVICE_DESCRIPTIONW {
            lpDescription: text.as_mut_ptr(),
        },
    )?;
    // The service SID scopes the firewall rule and the folder ACEs.
    config2(
        svc,
        SERVICE_CONFIG_SERVICE_SID_INFO,
        &SERVICE_SID_INFO {
            dwServiceSidType: SERVICE_SID_TYPE_UNRESTRICTED,
        },
    )?;
    // Time for the ordered shutdown (10 s) before Windows shuts down.
    config2(
        svc,
        SERVICE_CONFIG_PRESHUTDOWN_INFO,
        &SERVICE_PRESHUTDOWN_INFO {
            dwPreshutdownTimeout: 20_000,
        },
    )?;
    // Restart after 5 s twice, as the systemd unit's Restart=on-failure,
    // a nonzero exit included; the count resets after a day.
    set_restarts(
        svc,
        &format!("86400 {SC_ACTION_RESTART}:5000 {SC_ACTION_RESTART}:5000 {SC_ACTION_NONE}:0"),
    )?;
    config2(
        svc,
        SERVICE_CONFIG_FAILURE_ACTIONS_FLAG,
        &SERVICE_FAILURE_ACTIONS_FLAG {
            fFailureActionsOnNonCrashFailures: 1,
        },
    )
}

/// Ends an installation: gives the service its name.
pub(super) fn finish() -> io::Result<()> {
    set(None, Some(DISPLAY))
}

/// Sets the command that starts the service.
pub(super) fn set_command(command: &str) -> io::Result<()> {
    set(Some(command), None)
}

/// Changes the command and the display name that are given, and nothing else.
fn set(command: Option<&str>, display: Option<&str>) -> io::Result<()> {
    let svc = service(SERVICE_CHANGE_CONFIG)?.ok_or(io::ErrorKind::NotFound)?;
    let (command, display) = (command.map(wide_str), display.map(wide_str));
    let text = |value: &Option<Vec<u16>>| value.as_ref().map_or(ptr::null(), |v| v.as_ptr());
    let keep = SERVICE_NO_CHANGE;
    // SAFETY: `svc` is open with SERVICE_CHANGE_CONFIG; a null pointer keeps a
    // value; the texts are NUL-terminated and outlive the call.
    if unsafe {
        ChangeServiceConfigW(
            svc.0,
            keep,
            keep,
            keep,
            text(&command),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            text(&display),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// False for a service that [`finish`] did not reach; `None` without a service.
pub(super) fn finished() -> io::Result<Option<bool>> {
    if service(SERVICE_QUERY_STATUS)?.is_none() {
        return Ok(None);
    }
    let scm = manager(SC_MANAGER_CONNECT)?;
    let name = wide_str(SERVICE_NAME);
    // The most characters of a display name, and a NUL.
    let mut text = [0u16; 257];
    let mut len = 257u32;
    // SAFETY: `scm` is open; `name` is NUL-terminated; `text` holds `len`
    // characters.
    if unsafe { GetServiceDisplayNameW(scm.0, name.as_ptr(), text.as_mut_ptr(), &mut len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let text = text.get(..len as usize).unwrap_or_default();
    Ok(Some(String::from_utf16_lossy(text) != UNFINISHED))
}
