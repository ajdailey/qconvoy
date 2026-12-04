//! The GUI programs' logger behind the `log` facade.
//!
//! WARN and above go to stderr. INFO and above go to a ring of the last
//! [`RING_LINES`] lines, which Help > Show Log reads. With Help > Debug Log
//! File on, QConvoy's crates log at DEBUG and other crates at INFO to
//! `<settings>/logs/<program>-<pid>.log`, created owner-only; lines and the
//! file's roll come from `qconvoy_core::logfile`. A line is formatted once and
//! no lock is held across a write: the ring lock covers a push, the file lock
//! a clone of the handle.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::SystemTime;

use log::{Level, LevelFilter, Log, Metadata, Record};
use qconvoy_core::escape;
use qconvoy_core::logfile::{self, Target};

use crate::keymap::Program;

/// Lines Help > Show Log keeps.
pub const RING_LINES: usize = 500;

/// Called after each line reaches the ring, on the thread that logged.
pub type Listener = Arc<dyn Fn() + Send + Sync>;

/// The logger of one GUI program.
pub struct Logs {
    ring: Mutex<VecDeque<String>>,
    warnings: AtomicU64,
    file: Mutex<Option<Arc<Target>>>,
    debug: AtomicBool,
    listener: Mutex<Option<Listener>>,
    dir: PathBuf,
    path: PathBuf,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

static LOGS: OnceLock<Logs> = OnceLock::new();

/// The program name in file names and the window title.
pub fn program_name(program: Program) -> &'static str {
    match program {
        Program::Send => "qconvoy-send",
        Program::Receive => "qconvoy-receive",
    }
}

/// Installs the logger of `program` writing its debug file under `log_dir`,
/// and a panic hook logging each panic with its thread and place. Call once,
/// before the settings files load.
pub fn install(program: Program, log_dir: &Path) -> Result<&'static Logs, String> {
    let path = log_dir.join(format!(
        "{}-{}.log",
        program_name(program),
        std::process::id()
    ));
    let logs = LOGS.get_or_init(|| Logs::new(log_dir, path));
    log::set_logger(logs).map_err(|e| e.to_string())?;
    log::set_max_level(LevelFilter::Info);
    std::panic::set_hook(Box::new(|info| {
        let place = info
            .location()
            .map_or_else(String::new, |l| format!(" at {}:{}", l.file(), l.line()));
        let thread = std::thread::current();
        log::error!(
            "thread {} panicked{place}: {}",
            thread.name().unwrap_or("-"),
            payload(info.payload())
        );
    }));
    Ok(logs)
}

fn payload(p: &(dyn std::any::Any + Send)) -> String {
    let text = p
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    escape::escape(text.as_bytes())
}

/// The last `limit` of `lines`, in order, that name `word`: hold it with no
/// letter, digit, `.`, `-` or `_` joined to it on either side.
pub fn naming<'a>(lines: &'a [String], word: &str, limit: usize) -> Vec<&'a str> {
    let mut found: Vec<&str> = lines
        .iter()
        .rev()
        .filter(|l| names(l, word))
        .take(limit)
        .map(String::as_str)
        .collect();
    found.reverse();
    found
}

fn names(line: &str, word: &str) -> bool {
    let joined = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_');
    !word.is_empty()
        && line.match_indices(word).any(|(at, _)| {
            let before = line.get(..at).and_then(|s| s.chars().next_back());
            let after = line
                .get(at.saturating_add(word.len())..)
                .and_then(|s| s.chars().next());
            !before.is_some_and(joined) && !after.is_some_and(joined)
        })
}

/// The installed logger, if any.
pub fn get() -> Option<&'static Logs> {
    LOGS.get()
}

impl Logs {
    fn new(dir: &Path, path: PathBuf) -> Logs {
        Logs {
            ring: Mutex::new(VecDeque::with_capacity(RING_LINES)),
            warnings: AtomicU64::new(0),
            file: Mutex::new(None),
            debug: AtomicBool::new(false),
            listener: Mutex::new(None),
            dir: dir.to_path_buf(),
            path,
        }
    }

    /// The ring's lines, oldest first, without line breaks.
    pub fn lines(&self) -> Vec<String> {
        lock(&self.ring).iter().cloned().collect()
    }

    /// WARN and ERROR lines logged so far.
    pub fn warnings(&self) -> u64 {
        self.warnings.load(Ordering::Acquire)
    }

    /// The debug file of this run.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Calls `listener` after each line reaches the ring; `None` stops it.
    /// The listener must not log.
    pub fn set_listener(&self, listener: Option<Listener>) {
        *lock(&self.listener) = listener;
    }

    /// Turns the debug file on or off. Turning it on the first time creates
    /// the log directory and opens the file; a later toggle reuses the file. Runs file I/O: call it before the window or
    /// on a worker.
    pub fn set_debug_file(&self, on: bool) -> Result<(), String> {
        if on && lock(&self.file).is_none() {
            let fail = |e: std::io::Error| format!("{}: {e}", escape::path(&self.path));
            logfile::create_dir(&self.dir).map_err(fail)?;
            let target = Target::open(&self.path, logfile::ROLL_SIZE).map_err(fail)?;
            *lock(&self.file) = Some(Arc::new(target));
        }
        self.debug.store(on, Ordering::Release);
        log::set_max_level(if on {
            LevelFilter::Debug
        } else {
            LevelFilter::Info
        });
        Ok(())
    }

    fn to_file(&self, meta: &Metadata<'_>) -> bool {
        self.debug.load(Ordering::Acquire)
            && (meta.level() <= Level::Info || meta.target().starts_with("qconvoy"))
    }

    fn push(&self, line: &str) {
        let line = line.strip_suffix('\n').unwrap_or(line).to_string();
        {
            let mut ring = lock(&self.ring);
            if ring.len() >= RING_LINES {
                ring.pop_front();
            }
            ring.push_back(line);
        }
        let listener = lock(&self.listener).clone();
        if let Some(listener) = listener {
            listener();
        }
    }
}

impl Log for Logs {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        meta.level() <= Level::Info || self.to_file(meta)
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = logfile::line(SystemTime::now(), record);
        if record.level() <= Level::Warn {
            self.warnings.fetch_add(1, Ordering::AcqRel);
            #[allow(
                clippy::disallowed_methods,
                reason = "a GUI program has no output module; WARN lines go to stderr"
            )]
            let _ = std::io::stderr().lock().write_all(line.as_bytes());
        }
        if self.to_file(record.metadata()) {
            let file = lock(&self.file).clone();
            if let Some(file) = file {
                file.write(line.as_bytes());
            }
        }
        if record.level() <= Level::Info {
            self.push(&line);
        }
    }

    fn flush(&self) {
        let file = lock(&self.file).clone();
        if let Some(file) = file {
            file.sync();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::testkit::TempDir;

    fn record(logs: &Logs, level: Level, target: &str, text: &str) {
        logs.log(
            &Record::builder()
                .args(format_args!("{text}"))
                .level(level)
                .target(target)
                .build(),
        );
    }

    #[test]
    fn the_ring_keeps_the_newest_info_lines_and_counts_warnings() {
        let dir = TempDir::new("logs");
        let logs = Logs::new(dir.path(), dir.path().join("q.log"));
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        logs.set_listener(Some(Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        })));
        for i in 0..RING_LINES + 2 {
            record(&logs, Level::Info, "qconvoy_app", &format!("line {i}"));
        }
        record(&logs, Level::Debug, "qconvoy_app", "hidden");
        record(&logs, Level::Warn, "qconvoy_app", "a\nforged");
        let lines = logs.lines();
        assert_eq!(lines.len(), RING_LINES);
        assert!(lines[0].ends_with("line 3"), "{}", lines[0]);
        assert!(lines.last().unwrap().ends_with("a\\u{a}forged"));
        assert_eq!(logs.warnings(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), RING_LINES + 3);
        assert!(!dir.path().join("q.log").exists());
    }

    #[test]
    fn naming_keeps_the_newest_lines_holding_the_word_alone() {
        let lines: Vec<String> = [
            "192.0.2.1:7655: sending 01ab a.txt (5 bytes)",
            "/src/a.txt: landed 01ab as a.txt",
            "/src/ba.txt: landed 02cd as ba.txt",
            "/src/a.txt.bak: landed 03ef as a.txt.bak",
            r"C:\\src\\a.txt: gave up",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            naming(&lines, "a.txt", 10),
            [lines[0].as_str(), &lines[1], &lines[4]]
        );
        assert_eq!(naming(&lines, "a.txt", 1), [lines[4].as_str()]);
        assert!(naming(&lines, "", 10).is_empty());
    }

    #[test]
    fn the_debug_file_holds_qconvoy_debug_lines_and_is_reused() {
        let dir = TempDir::new("logs");
        let logs_dir = dir.path().join("logs");
        let path = logs_dir.join("qconvoy-send-1.log");
        let logs = Logs::new(&logs_dir, path.clone());
        logs.set_debug_file(true).unwrap();
        record(&logs, Level::Debug, "qconvoy_core::sender", "mine");
        record(&logs, Level::Debug, "rustls", "theirs");
        logs.set_debug_file(false).unwrap();
        record(&logs, Level::Info, "qconvoy_app", "off");
        logs.set_debug_file(true).unwrap();
        record(&logs, Level::Info, "qconvoy_app", "on again");
        logs.flush();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("mine") && text.contains("on again"), "{text}");
        assert!(!text.contains("theirs") && !text.contains("off"), "{text}");
        // The ring never holds DEBUG lines.
        assert!(logs.lines().iter().all(|l| !l.contains("mine")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&logs_dir), mode(&path)), (0o700, 0o600));
        }
        drop(logs);
    }

    #[test]
    fn a_debug_file_that_cannot_open_names_its_path() {
        let dir = TempDir::new("logs");
        let blocker = dir.path().join("logs");
        std::fs::write(&blocker, b"").unwrap();
        let logs = Logs::new(&blocker, blocker.join("q.log"));
        let e = logs.set_debug_file(true).unwrap_err();
        assert!(e.contains("q.log"), "{e}");
        assert!(!logs.debug.load(Ordering::SeqCst));
    }
}
