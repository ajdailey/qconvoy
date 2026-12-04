//! Console events through `SetConsoleCtrlHandler`. Windows runs the handler
//! on a thread of its own; the handler queues the event and, for the events
//! after which Windows ends the process, blocks until the shutdown is done.

#![allow(unsafe_code, reason = "Win32 console calls")]

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    GenerateConsoleCtrlEvent, SetConsoleCtrlHandler,
};
use windows_sys::core::BOOL;

use super::{HANDLER_WAIT, StopEvent, Wake};

#[derive(Default)]
struct State {
    installed: bool,
    events: VecDeque<StopEvent>,
    woken: bool,
    finished: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    installed: false,
    events: VecDeque::new(),
    woken: false,
    finished: false,
});
static CHANGED: Condvar = Condvar::new();
static SERVICE: AtomicBool = AtomicBool::new(false);

/// Marks the process as a Windows service: console close, logoff and
/// shutdown events are then ignored.
pub(super) fn service_mode() {
    SERVICE.store(true, Ordering::SeqCst);
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

extern "system" fn handler(ctrl: u32) -> BOOL {
    let event = match ctrl {
        CTRL_C_EVENT => StopEvent::Interrupt,
        CTRL_BREAK_EVENT => StopEvent::Break,
        CTRL_CLOSE_EVENT => StopEvent::Close,
        CTRL_LOGOFF_EVENT => StopEvent::Logoff,
        CTRL_SHUTDOWN_EVENT => StopEvent::Shutdown,
        _ => return 0,
    };
    // A service gets CTRL_LOGOFF when any user signs out, and stops through
    // its Stop and Preshutdown controls; returning 1 keeps the default
    // handler from ending the process.
    if SERVICE.load(Ordering::SeqCst)
        && matches!(
            event,
            StopEvent::Close | StopEvent::Logoff | StopEvent::Shutdown
        )
    {
        return 1;
    }
    deliver(event);
    let mut s = state();
    if matches!(
        event,
        StopEvent::Close | StopEvent::Logoff | StopEvent::Shutdown
    ) {
        let start = Instant::now();
        while !s.finished {
            let left = HANDLER_WAIT.saturating_sub(start.elapsed());
            if left.is_zero() {
                break;
            }
            s = CHANGED
                .wait_timeout(s, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
    1
}

pub(super) fn deliver(event: StopEvent) {
    state().events.push_back(event);
    CHANGED.notify_all();
}

fn set_handler(add: bool) -> io::Result<()> {
    // SAFETY: `handler` is a plain `extern "system"` function with the
    // PHANDLER_ROUTINE signature that lives for the whole process.
    let ok = unsafe { SetConsoleCtrlHandler(Some(handler), BOOL::from(add)) };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(super) struct Listener;

#[derive(Clone)]
pub(super) struct Waker;

impl Listener {
    pub(super) fn install() -> io::Result<Listener> {
        let mut s = state();
        if s.installed {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        set_handler(true)?;
        *s = State {
            installed: true,
            ..State::default()
        };
        Ok(Listener)
    }

    pub(super) fn waker(&self) -> Waker {
        Waker
    }

    pub(super) fn wait(&self, timeout: Duration) -> io::Result<Wake> {
        let start = Instant::now();
        let mut s = state();
        loop {
            if let Some(event) = s.events.pop_front() {
                return Ok(Wake::Stop(event));
            }
            if std::mem::take(&mut s.woken) {
                return Ok(Wake::Woken);
            }
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(Wake::Timeout);
            }
            s = CHANGED
                .wait_timeout(s, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    pub(super) fn finished(&self) {
        state().finished = true;
        CHANGED.notify_all();
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.finished();
        let _ = set_handler(false);
        state().installed = false;
    }
}

impl Waker {
    pub(super) fn wake(&self) {
        state().woken = true;
        CHANGED.notify_all();
    }
}

pub(super) fn request_stop(pid: u32, event: StopEvent) -> io::Result<()> {
    if event != StopEvent::Break {
        return Err(io::ErrorKind::Unsupported.into());
    }
    // SAFETY: plain value arguments; Windows checks the process group id.
    let ok = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
