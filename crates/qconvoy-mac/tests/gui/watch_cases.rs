//! Display cases of the watchdog probe while the main run loop waits.

use std::time::Duration;

use qconvoy_mac::sys;

use super::harness::*;

fn ring_len() -> usize {
    qconvoy_app::logs::get().map_or(0, |l| l.lines().len())
}

/// The late-probe WARN lines since `from` lines of the log ring.
fn late_lines(from: usize) -> Vec<String> {
    qconvoy_app::logs::get()
        .map(|l| l.lines())
        .unwrap_or_default()
        .into_iter()
        .skip(from)
        .filter(|l| l.contains("WARN") && l.contains("UI loop has not run a probe"))
        .collect()
}

/// A run loop waiting in a mode that runs no posted task leaves the probe
/// outstanding while the main thread is idle: no stall is logged. A task
/// blocking the thread afterwards is the marker that the watchdog still
/// reports one.
pub fn a_loop_waiting_in_its_own_mode_logs_no_stall() {
    let f = fixture("own-mode");
    pump(Duration::from_secs(1));
    let from = ring_len();
    // Six probe periods: a probe is outstanding for most of them.
    sys::wait_in_own_mode(Duration::from_millis(1500));
    // The outstanding probe runs, so the marker gets a probe of its own.
    pump(Duration::from_millis(300));
    f.app.frame.shell.run("test-block", || {
        std::thread::sleep(Duration::from_millis(600));
    });
    assert!(
        pump_until(Duration::from_secs(30), || !late_lines(from).is_empty()),
        "the blocking task logs a stall"
    );
    let late = late_lines(from);
    assert!(
        late.iter().all(|l| l.contains("test-block")),
        "only the blocking task is a stall: {late:?}"
    );
    drop(f);
}
