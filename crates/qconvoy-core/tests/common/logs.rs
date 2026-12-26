//! Test loggers: every record to stderr, or records kept for assertions.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Writes log records at DEBUG and above to stderr, each prefixed with the
/// seconds since the first [`log_to_stderr`] call and the thread name.
struct StderrLog(OnceLock<Instant>);

static LOG: StderrLog = StderrLog(OnceLock::new());

/// Installs the stderr logger at DEBUG. Later calls keep the first logger.
pub fn log_to_stderr() {
    LOG.0.get_or_init(Instant::now);
    if log::set_logger(&LOG).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }
}

impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Debug
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            let t = self.0.get_or_init(Instant::now).elapsed().as_secs_f64();
            let thread = std::thread::current();
            eprintln!(
                "{t:9.3} {:<5} [{}] {}: {}",
                r.level(),
                thread.name().unwrap_or("-"),
                r.target(),
                r.args()
            );
        }
    }

    fn flush(&self) {}
}

/// Keeps every log record at INFO and above as `<LEVEL> <message>`.
struct CaptureLog(Mutex<Vec<String>>);

static CAPTURE: CaptureLog = CaptureLog(Mutex::new(Vec::new()));

/// Installs the capturing logger and returns the records kept. Records of
/// every test in the binary land here; filter by a peer address. Fails when
/// another logger is installed first.
pub fn capture_logs() -> &'static Mutex<Vec<String>> {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    // Tests run in parallel: the level is set inside the `Once`, so no
    // caller reads it between another's `set_logger` and `set_max_level`.
    INSTALL.call_once(|| {
        if log::set_logger(&CAPTURE).is_ok() {
            log::set_max_level(log::LevelFilter::Info);
        }
    });
    assert_eq!(log::max_level(), log::LevelFilter::Info, "another logger");
    &CAPTURE.0
}

impl log::Log for CaptureLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            let line = format!("{} {}", r.level(), r.args());
            self.0.lock().unwrap_or_else(|e| e.into_inner()).push(line);
        }
    }

    fn flush(&self) {}
}
