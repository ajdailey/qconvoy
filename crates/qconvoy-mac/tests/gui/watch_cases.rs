//! Display cases of the watchdog probe while the main run loop waits.

use std::time::Duration;

use qconvoy_app::watchdog::record::{self, Kind, Mark};
use qconvoy_mac::sys;

use super::harness::*;

/// A run loop waiting in a mode that runs no posted task leaves the probe
/// outstanding while the main thread is idle: no stall is logged. A task
/// blocking the thread afterwards is the marker that the watchdog still
/// reports one.
pub fn a_loop_waiting_in_its_own_mode_logs_no_stall() {
    let f = fixture("own-mode");
    pump(Duration::from_secs(1));
    let from = Mark::now();
    // Six probe periods: a probe is outstanding for most of them.
    sys::wait_in_own_mode(Duration::from_millis(1500));
    // The outstanding probe runs, so the marker gets a probe of its own.
    pump(Duration::from_millis(300));
    f.app.frame.shell.run("test-block", || {
        std::thread::sleep(Duration::from_millis(600));
    });
    assert!(
        pump_until(Duration::from_secs(30), || !record::since(
            &from,
            Kind::Probe
        )
        .is_empty()),
        "the blocking task logs a stall"
    );
    let late = record::since(&from, Kind::Probe);
    assert!(
        late.iter().all(|l| l.contains("test-block")),
        "only the blocking task is a stall: {late:?}"
    );
    drop(f);
}
