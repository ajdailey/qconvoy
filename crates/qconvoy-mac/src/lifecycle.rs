//! The ordered quit's shared parts: the close bound, the stop signals, the
//! exit code and the runtime facts About shows.
//!
//! SIGINT, SIGTERM and SIGHUP set flags through `qconvoy_sys::stop`, which
//! the main thread reads every 100 ms; a request closes the main window,
//! which runs the same ordered quit as its close button and Quit.

use std::cell::RefCell;
use std::rc::Weak;
use std::time::Duration;

use log::warn;
use qconvoy_app::CloseReport;
use qconvoy_app::about::Runtime;
use qconvoy_sys::stop::{StopListener, Wake};

pub use crate::shell::Stop;
use crate::sys;
use crate::wake;

/// The bound of the controller's close.
pub const BOUND: Duration = Duration::from_secs(10);

/// How often the main thread reads the stop flags.
const POLL: Duration = Duration::from_millis(100);

/// How a controller's close ended.
pub fn close(report: CloseReport) -> Stop {
    if report.is_clean() {
        Stop::Clean
    } else {
        warn!(
            "quit forced: still running {:?}, panicked {:?}",
            report.still_running, report.panicked
        );
        Stop::Forced
    }
}

thread_local! {
    static LISTENER: RefCell<Option<StopListener>> = const { RefCell::new(None) };
}

/// Runs `quit` on SIGINT, SIGTERM or SIGHUP while `owner` lives. A second
/// listener in the process (the display tests start several windows) keeps
/// the first.
pub fn watch_signals<T: 'static>(owner: Weak<T>, quit: fn(&T)) {
    let installed = LISTENER.with(|l| {
        let mut l = l.borrow_mut();
        if l.is_none() {
            match StopListener::install() {
                Ok(s) => *l = Some(s),
                Err(e) => warn!("stop signals not watched: {e}"),
            }
        }
        l.is_some()
    });
    if installed {
        poll(owner, quit);
    }
}

fn poll<T: 'static>(owner: Weak<T>, quit: fn(&T)) {
    let Some(strong) = owner.upgrade() else {
        return;
    };
    let event = LISTENER.with(|l| {
        l.borrow()
            .as_ref()
            .and_then(|s| match s.wait(Duration::ZERO) {
                Ok(Wake::Stop(e)) => Some(e),
                _ => None,
            })
    });
    if let Some(e) = event {
        warn!("stop requested: {e}");
        quit(&strong);
        return;
    }
    drop(strong);
    wake::after(POLL, move || poll(owner, quit));
}

/// The process exit code: 0 after a clean quit, 1 when forced.
pub fn exit_code(app: Option<Stop>) -> u8 {
    u8::from(app == Some(Stop::Forced))
}

/// The macOS version and the toolkit for About.
pub fn runtime() -> Runtime {
    let os_version = sys::os_version();
    Runtime {
        toolkit: format!("AppKit (macOS {os_version})"),
        os_version,
    }
}
