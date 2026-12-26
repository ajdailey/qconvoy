//! Aborts a hung integration test with its name.

use std::time::Duration;

/// How long an integration test may run before [`Watchdog`] aborts the process.
pub const HANG_LIMIT: Duration = Duration::from_secs(300);

/// Aborts the test process with the test's name after [`HANG_LIMIT`] unless
/// dropped first, so CI reports the hung test rather than a job timeout.
pub struct Watchdog(Option<std::sync::mpsc::Sender<()>>);

pub fn watchdog(test: &'static str) -> Watchdog {
    watchdog_for(test, HANG_LIMIT)
}

pub fn watchdog_for(test: &'static str, limit: Duration) -> Watchdog {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(limit) {
            eprintln!("watchdog: {test} still running after {limit:?}; aborting");
            std::process::abort();
        }
    });
    Watchdog(Some(tx))
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}
