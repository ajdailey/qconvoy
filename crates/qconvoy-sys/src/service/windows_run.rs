//! Service mode: `StartServiceCtrlDispatcherW` runs the service main on a
//! thread Windows starts, and the control handler turns Stop and Preshutdown
//! into a stop request for [`crate::stop::StopListener`], so both enter the
//! one ordered shutdown.

#![allow(unsafe_code, reason = "Win32 service dispatcher and status calls")]

use std::ffi::{OsStr, c_void};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};

use windows_sys::Win32::Foundation::{
    ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_SPECIFIC_ERROR, NO_ERROR,
};
use windows_sys::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SERVICE_ACCEPT_PRESHUTDOWN, SERVICE_ACCEPT_STOP,
    SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_PRESHUTDOWN, SERVICE_CONTROL_STOP,
    SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STOP_PENDING, SERVICE_STOPPED,
    SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS, SetServiceStatus, StartServiceCtrlDispatcherW,
};
use windows_sys::core::PWSTR;

use super::{SERVICE_NAME, ServiceMain, Status};
use crate::stop::{StopEvent, deliver, service_mode};

static MAIN: Mutex<Option<ServiceMain>> = Mutex::new(None);
static CODE: Mutex<u8> = Mutex::new(0);
static HANDLE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static CHECKPOINT: AtomicU32 = AtomicU32::new(0);

fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Reports `state` to the service control manager.
fn report(state: u32, accepts: u32, exit: u8, wait_ms: u32) {
    let handle = HANDLE.load(Ordering::SeqCst);
    if handle.is_null() {
        return;
    }
    let pending = matches!(state, SERVICE_START_PENDING | SERVICE_STOP_PENDING);
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: accepts,
        dwWin32ExitCode: if exit == 0 {
            NO_ERROR
        } else {
            ERROR_SERVICE_SPECIFIC_ERROR
        },
        dwServiceSpecificExitCode: u32::from(exit),
        dwCheckPoint: if pending {
            CHECKPOINT.fetch_add(1, Ordering::SeqCst).wrapping_add(1)
        } else {
            0
        },
        dwWaitHint: wait_ms,
    };
    // SAFETY: `handle` came from RegisterServiceCtrlHandlerExW; `status` is valid.
    unsafe { SetServiceStatus(handle, &status) };
}

struct Reporter;

impl Status for Reporter {
    fn running(&self) {
        report(
            SERVICE_RUNNING,
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PRESHUTDOWN,
            0,
            0,
        );
    }
}

unsafe extern "system" fn control(
    ctrl: u32,
    _kind: u32,
    _data: *mut c_void,
    _ctx: *mut c_void,
) -> u32 {
    let event = match ctrl {
        SERVICE_CONTROL_STOP => StopEvent::ServiceStop,
        SERVICE_CONTROL_PRESHUTDOWN => StopEvent::ServiceShutdown,
        SERVICE_CONTROL_INTERROGATE => return NO_ERROR,
        _ => return ERROR_CALL_NOT_IMPLEMENTED,
    };
    // The ordered shutdown is bounded at 10 s.
    report(SERVICE_STOP_PENDING, 0, 0, 20_000);
    deliver(event);
    NO_ERROR
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut PWSTR) {
    let name = wide(SERVICE_NAME);
    // SAFETY: `name` is NUL-terminated; `control` lives for the process.
    let handle =
        unsafe { RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(control), ptr::null()) };
    if handle.is_null() {
        return;
    }
    HANDLE.store(handle, Ordering::SeqCst);
    report(SERVICE_START_PENDING, 0, 0, 30_000);
    let main = MAIN.lock().unwrap_or_else(PoisonError::into_inner).take();
    // A panic must not unwind out of this extern "system" function, which
    // would abort without reporting stopped.
    let code = main.map_or(1, |m| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m(&Reporter))).unwrap_or(1)
    });
    *CODE.lock().unwrap_or_else(PoisonError::into_inner) = code;
    report(SERVICE_STOPPED, 0, code, 0);
}

pub(super) fn dispatch(main: ServiceMain) -> io::Result<u8> {
    service_mode();
    *MAIN.lock().unwrap_or_else(PoisonError::into_inner) = Some(main);
    let mut name = wide(SERVICE_NAME);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: name.as_mut_ptr(),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: the table ends with a null entry; `name` outlives the call,
    // which returns once the service has stopped.
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(*CODE.lock().unwrap_or_else(PoisonError::into_inner))
}
