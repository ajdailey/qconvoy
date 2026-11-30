//! Process setup (per-monitor DPI awareness v2, COM, the common controls),
//! the console stop handler, and the process's thread names for tests.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HLOCAL, LocalFree};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    SetConsoleCtrlHandler,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetThreadDescription, OpenThread, THREAD_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Controls::{
    ICC_BAR_CLASSES, ICC_LINK_CLASS, ICC_LISTVIEW_CLASSES, ICC_STANDARD_CLASSES, ICC_TAB_CLASSES,
    INITCOMMONCONTROLSEX, InitCommonControlsEx,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::core::BOOL;

use super::window::Hwnd;

/// Sets per-monitor DPI awareness v2, initializes COM for this thread and
/// registers the common control classes. Call on the UI thread before the
/// first window; a second call changes nothing.
pub fn init() {
    // SAFETY: plain calls; a repeated DPI call fails harmlessly.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: u32::try_from(std::mem::size_of::<INITCOMMONCONTROLSEX>()).unwrap_or(0),
            dwICC: ICC_STANDARD_CLASSES
                | ICC_LISTVIEW_CLASSES
                | ICC_BAR_CLASSES
                | ICC_LINK_CLASS
                | ICC_TAB_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
    }
}

/// The longest the console handler waits for [`stop_finished`] on a close,
/// logoff or shutdown; Windows ends the process at its own limit first.
pub const HANDLER_WAIT: Duration = Duration::from_secs(20);

static MAIN: AtomicIsize = AtomicIsize::new(0);
static DONE: Mutex<bool> = Mutex::new(false);
static DONE_CHANGED: Condvar = Condvar::new();

unsafe extern "system" fn console_handler(event: u32) -> BOOL {
    let main = MAIN.load(Ordering::Acquire);
    if main == 0 {
        return BOOL(0);
    }
    let name = match event {
        CTRL_C_EVENT => "CTRL_C",
        CTRL_BREAK_EVENT => "CTRL_BREAK",
        CTRL_CLOSE_EVENT => "CTRL_CLOSE",
        CTRL_LOGOFF_EVENT => "CTRL_LOGOFF",
        CTRL_SHUTDOWN_EVENT => "CTRL_SHUTDOWN",
        _ => return BOOL(0),
    };
    log::warn!("stop requested: {name}");
    Hwnd::from_value(main).post_close();
    // Windows ends the process when the handler returns from these three.
    if matches!(
        event,
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT
    ) {
        wait_finished(HANDLER_WAIT);
    }
    BOOL(1)
}

fn wait_finished(bound: Duration) -> bool {
    let start = Instant::now();
    let mut done = DONE.lock().unwrap_or_else(PoisonError::into_inner);
    while !*done {
        let left = bound.saturating_sub(start.elapsed());
        if left.is_zero() {
            return false;
        }
        done = DONE_CHANGED
            .wait_timeout(done, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    true
}

/// Routes the console's stop events to `main`'s close; a close, logoff or
/// shutdown event then holds its handler until [`stop_finished`]. A
/// process without a console gets none of them: it gets
/// `WM_QUERYENDSESSION` and `WM_ENDSESSION` instead.
pub fn watch_console(main: Hwnd) {
    MAIN.store(main.value(), Ordering::Release);
    *DONE.lock().unwrap_or_else(PoisonError::into_inner) = false;
    // SAFETY: the handler reads only the statics above.
    let _ = unsafe { SetConsoleCtrlHandler(Some(console_handler), true) };
}

/// Releases a console handler held by [`watch_console`]; call after the
/// ordered quit wrote its last log line.
pub fn stop_finished() {
    MAIN.store(0, Ordering::Release);
    *DONE.lock().unwrap_or_else(PoisonError::into_inner) = true;
    DONE_CHANGED.notify_all();
    // SAFETY: plain call.
    let _ = unsafe { SetConsoleCtrlHandler(Some(console_handler), false) };
}

/// Runs the console handler as Windows would for a close event, from the
/// calling thread; true when [`stop_finished`] released it within `bound`.
pub fn simulate_console_close(bound: Duration) -> bool {
    let main = MAIN.load(Ordering::Acquire);
    if main == 0 {
        return false;
    }
    Hwnd::from_value(main).post_close();
    wait_finished(bound)
}

/// The names of this process's threads; an unnamed thread is empty.
pub fn thread_names() -> Vec<String> {
    let mut out = Vec::new();
    // SAFETY: the snapshot and each thread handle are closed after use; the
    // description string is freed with LocalFree.
    unsafe {
        let pid = GetCurrentProcessId();
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else {
            return out;
        };
        let mut entry = THREADENTRY32 {
            dwSize: u32::try_from(std::mem::size_of::<THREADENTRY32>()).unwrap_or(0),
            ..Default::default()
        };
        let mut more = Thread32First(snap, &mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == pid
                && let Ok(thread) =
                    OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, entry.th32ThreadID)
            {
                if let Ok(name) = GetThreadDescription(thread) {
                    out.push(String::from_utf16_lossy(name.as_wide()));
                    LocalFree(Some(HLOCAL(name.0.cast())));
                }
                let _ = CloseHandle(thread);
            }
            more = Thread32Next(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// `unix_ms` in the local time zone as `YYYY-MM-DD HH:MM:SS`; empty when
/// it does not convert.
pub fn local_time(unix_ms: u64) -> String {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // 100 ns intervals between 1601-01-01 and 1970-01-01.
    const EPOCH: u64 = 116_444_736_000_000_000;
    let Some(ticks) = unix_ms
        .checked_mul(10_000)
        .and_then(|t| t.checked_add(EPOCH))
    else {
        return String::new();
    };
    let ft = FILETIME {
        dwLowDateTime: u32::try_from(ticks & 0xffff_ffff).unwrap_or(0),
        dwHighDateTime: u32::try_from(ticks >> 32).unwrap_or(0),
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: valid in and out pointers for the calls.
    let ok = unsafe {
        FileTimeToSystemTime(&ft, &mut utc).is_ok()
            && SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_ok()
    };
    if !ok {
        return String::new();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute, local.wSecond
    )
}
