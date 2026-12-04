//! Service control manager calls: registration, configuration, state.

#![allow(unsafe_code, reason = "Win32 service control manager calls")]

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SERVICE_DOES_NOT_EXIST, HANDLE};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, CloseServiceHandle, CreateServiceW, OpenSCManagerW, OpenServiceW,
    QueryServiceStatusEx, SC_ACTION, SC_ACTION_NONE, SC_ACTION_RESTART, SC_HANDLE,
    SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SC_STATUS_PROCESS_INFO, SERVICE_ALL_ACCESS,
    SERVICE_AUTO_START, SERVICE_CONFIG_DESCRIPTION, SERVICE_CONFIG_FAILURE_ACTIONS,
    SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, SERVICE_CONFIG_PRESHUTDOWN_INFO,
    SERVICE_CONFIG_SERVICE_SID_INFO, SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL,
    SERVICE_FAILURE_ACTIONS_FLAG, SERVICE_FAILURE_ACTIONSW, SERVICE_PRESHUTDOWN_INFO,
    SERVICE_RUNNING, SERVICE_SID_INFO, SERVICE_SID_TYPE_UNRESTRICTED, SERVICE_STATUS_PROCESS,
    SERVICE_STOPPED, SERVICE_WIN32_OWN_PROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

use super::SERVICE_NAME;
use super::windows::{ACCOUNT, plain, wide_str};

const DISPLAY: &str = "QConvoy Receive";
const DESCRIPTION: &str = "Receives files from QConvoy senders into its landing folder.";
/// How long `start` and `remove` wait for the service to change state.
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

/// Registers the service, not started, running `exe` with `settings`.
pub(super) fn create(exe: &Path, settings: &Path) -> io::Result<Sc> {
    let scm = manager(SC_MANAGER_CREATE_SERVICE)?;
    let command = format!(
        "\"{}\" service run --settings \"{}\"",
        plain(exe),
        settings.display()
    );
    let (name, display, command, account) = (
        wide_str(SERVICE_NAME),
        wide_str(DISPLAY),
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
    let mut actions = [
        SC_ACTION {
            Type: SC_ACTION_RESTART,
            Delay: 5_000,
        },
        SC_ACTION {
            Type: SC_ACTION_RESTART,
            Delay: 5_000,
        },
        SC_ACTION {
            Type: SC_ACTION_NONE,
            Delay: 0,
        },
    ];
    config2(
        svc,
        SERVICE_CONFIG_FAILURE_ACTIONS,
        &SERVICE_FAILURE_ACTIONSW {
            dwResetPeriod: 86_400,
            lpRebootMsg: ptr::null_mut(),
            lpCommand: ptr::null_mut(),
            cActions: 3,
            lpsaActions: actions.as_mut_ptr(),
        },
    )?;
    config2(
        svc,
        SERVICE_CONFIG_FAILURE_ACTIONS_FLAG,
        &SERVICE_FAILURE_ACTIONS_FLAG {
            fFailureActionsOnNonCrashFailures: 1,
        },
    )
}
