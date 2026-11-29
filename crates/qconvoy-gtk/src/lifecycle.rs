//! The ordered quit's shared parts: the close bound, the stop signals, the
//! exit code and the runtime facts About shows.
//!
//! SIGINT, SIGTERM and SIGHUP arrive through GLib Unix signal sources on the
//! main loop and close the main window, which runs the same ordered quit as
//! the window's close button and File > Quit. The quit hides the window,
//! closes the controller (cancel, join every worker inside [`BOUND`], write
//! the settings) and lets the application end.

use gtk4::glib;
use gtk4::prelude::*;
use log::warn;
use qconvoy_app::CloseReport;
use qconvoy_app::about::Runtime;

pub use crate::shell::Stop;

/// The bound of the controller's close.
pub const BOUND: std::time::Duration = std::time::Duration::from_secs(10);

// Linux signal numbers.
const SIGHUP: i32 = 1;
const SIGINT: i32 = 2;
const SIGTERM: i32 = 15;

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

/// Closes `window` on SIGINT, SIGTERM or SIGHUP.
pub fn watch_signals(window: &impl IsA<gtk4::Window>) {
    for signal in [SIGINT, SIGTERM, SIGHUP] {
        let weak = window.downgrade();
        glib_unix::unix_signal_add_local(signal, move || {
            if let Some(w) = weak.upgrade() {
                warn!("stop requested: signal {signal}");
                w.close();
            }
            glib::ControlFlow::Continue
        });
    }
}

/// The process exit code: 0 after a clean quit, 1 when forced or when GTK
/// failed to run.
pub fn exit_code(status: glib::ExitCode, before: Stop, app: Option<Stop>) -> u8 {
    let forced = before == Stop::Forced || app == Some(Stop::Forced);
    if forced || status != glib::ExitCode::SUCCESS {
        1
    } else {
        0
    }
}

/// The OS version and the GTK version for About.
pub fn runtime() -> Runtime {
    Runtime {
        os_version: glib::os_info("VERSION_ID")
            .map(|v| v.to_string())
            .unwrap_or_default(),
        toolkit: format!(
            "GTK {}.{}.{}",
            gtk4::major_version(),
            gtk4::minor_version(),
            gtk4::micro_version()
        ),
    }
}
