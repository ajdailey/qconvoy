//! The process logger behind the `log` facade: WARN and above to stderr, and
//! an optional file at INFO, or DEBUG for QConvoy's own crates with
//! `--debug`; other crates log to the file at INFO at most. One event per
//! line, each line one unbuffered append: a line break inside a message is
//! written as `\u{a}`. The file rolls to `<name>.1` at [`ROLL_SIZE`].

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Log, Metadata, Record};

use crate::output;
use crate::platform::platform;

/// Debug log files older than this are removed at startup.
pub const LOG_RETENTION: Duration = Duration::from_secs(7 * 24 * 3600);
/// Size at which the log file is renamed to `<name>.1` and a new one started.
pub const ROLL_SIZE: u64 = 10 * 1024 * 1024;
/// After a failed roll, the file grows by this much before the next attempt.
const ROLL_RETRY: u64 = 1024 * 1024;

/// The log file. `current` is locked only to clone or swap the handle, never
/// across a write or the roll.
struct LogTarget {
    path: PathBuf,
    current: Mutex<Arc<fs::File>>,
    size: AtomicU64,
    next_roll: AtomicU64,
    rolling: AtomicBool,
    roll_size: u64,
}

impl LogTarget {
    fn open(path: &Path, roll_size: u64) -> io::Result<LogTarget> {
        let f = platform().open_log(path)?;
        let size = f.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(LogTarget {
            path: path.to_path_buf(),
            current: Mutex::new(Arc::new(f)),
            size: AtomicU64::new(size),
            next_roll: AtomicU64::new(roll_size),
            rolling: AtomicBool::new(false),
            roll_size,
        })
    }

    fn handle(&self) -> Arc<fs::File> {
        Arc::clone(&self.current.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn write(&self, line: &[u8]) {
        let _ = (&*self.handle()).write_all(line);
        let len = u64::try_from(line.len()).unwrap_or(u64::MAX);
        let size = self
            .size
            .fetch_add(len, Ordering::SeqCst)
            .saturating_add(len);
        if size >= self.next_roll.load(Ordering::SeqCst)
            && !self.rolling.swap(true, Ordering::SeqCst)
        {
            self.roll(size);
            self.rolling.store(false, Ordering::SeqCst);
        }
    }

    /// Renames the file to `<name>.1` and opens a new one. On failure keeps
    /// appending, writes one WARN line and retries after [`ROLL_RETRY`].
    fn roll(&self, size: u64) {
        let mut old = self.path.clone().into_os_string();
        old.push(".1");
        let rolled = qconvoy_core::durable::rename(&self.path, Path::new(&old))
            .and_then(|()| platform().open_log(&self.path));
        match rolled {
            Ok(file) => {
                *self.current.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(file);
                self.size.store(0, Ordering::SeqCst);
                self.next_roll.store(self.roll_size, Ordering::SeqCst);
            }
            Err(e) => {
                self.next_roll
                    .store(size.saturating_add(ROLL_RETRY), Ordering::SeqCst);
                let line = format!(
                    "{} WARN  [-] qconvoy::logger: cannot roll {}: {e}; appending\n",
                    utc(SystemTime::now()),
                    self.path.display()
                );
                let _ = (&*self.handle()).write_all(line.as_bytes());
            }
        }
    }
}

struct Logger {
    file: Option<LogTarget>,
    file_level: LevelFilter,
}

impl Logger {
    fn to_file(&self, meta: &Metadata<'_>) -> bool {
        if self.file.is_none() || meta.level() > self.file_level {
            return false;
        }
        meta.level() <= Level::Info || meta.target().starts_with("qconvoy")
    }
}

impl Log for Logger {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        meta.level() <= Level::Warn || self.to_file(meta)
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_line(SystemTime::now(), record);
        if record.level() <= Level::Warn {
            output::err(line.as_bytes());
        }
        if let Some(file) = &self.file
            && self.to_file(record.metadata())
        {
            file.write(line.as_bytes());
        }
    }

    fn flush(&self) {
        output::flush_err();
        if let Some(file) = &self.file {
            let _ = file.handle().sync_data();
        }
    }
}

/// Where the log file goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogFile {
    /// No file: WARN and above to stderr only.
    None,
    /// `--log <file>`, appended to.
    Named(PathBuf),
    /// `--debug` without `--log`: `<dir>/qconvoy-<pid>.log`; older debug
    /// logs in `<dir>` are pruned first.
    Debug(PathBuf),
}

/// Installs the logger. Returns the file in use, if any.
pub fn init(file: &LogFile, debug: bool) -> io::Result<Option<PathBuf>> {
    let path = match file {
        LogFile::None => None,
        LogFile::Named(p) => Some(p.clone()),
        LogFile::Debug(dir) => {
            platform().create_log_dir(dir)?;
            prune(dir, SystemTime::now());
            Some(dir.join(format!("qconvoy-{}.log", std::process::id())))
        }
    };
    let target = match &path {
        Some(p) => Some(LogTarget::open(p, ROLL_SIZE)?),
        None => None,
    };
    let file_level = if debug {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    };
    let max = if target.is_some() {
        file_level
    } else {
        LevelFilter::Warn
    };
    let logger = Box::leak(Box::new(Logger {
        file: target,
        file_level,
    }));
    log::set_logger(logger).map_err(|e| io::Error::other(e.to_string()))?;
    log::set_max_level(max);
    Ok(path)
}

/// Removes `qconvoy-*.log` files in `dir` last modified before
/// [`LOG_RETENTION`] ago.
fn prune(dir: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with("qconvoy-") && name.ends_with(".log")) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > LOG_RETENTION));
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn format_line(now: SystemTime, record: &Record<'_>) -> String {
    let message = record
        .args()
        .to_string()
        .replace('\r', "\\u{d}")
        .replace('\n', "\\u{a}");
    let thread = std::thread::current();
    format!(
        "{} {:<5} [{}] {}: {message}\n",
        utc(now),
        record.level(),
        thread.name().unwrap_or("-"),
        record.target(),
    )
}

/// `YYYY-MM-DDTHH:MM:SS.mmmZ`.
fn utc(t: SystemTime) -> String {
    let since = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs();
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    let day = secs % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        day / 3600,
        day / 60 % 60,
        day % 60,
        since.subsec_millis()
    )
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's
/// `civil_from_days`).
#[allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "`z` is at most u64::MAX / 86400 days, far from i64 overflow; \
              `d` is 1 to 31 and `m` 1 to 12"
)]
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TempDir;

    #[test]
    fn timestamps_are_utc() {
        assert_eq!(utc(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        let t = UNIX_EPOCH + Duration::from_millis(1_795_885_262_123);
        assert_eq!(utc(t), "2026-11-28T17:01:02.123Z");
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(utc(leap), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn a_line_break_in_a_message_stays_on_one_line() {
        let line = format_line(
            UNIX_EPOCH,
            &Record::builder()
                .args(format_args!("a\nERROR forged\r"))
                .level(Level::Warn)
                .target("t")
                .build(),
        );
        assert_eq!(line.matches('\n').count(), 1);
        assert!(line.ends_with("t: a\\u{a}ERROR forged\\u{d}\n"), "{line}");
    }

    #[test]
    fn old_debug_logs_are_pruned() {
        let dir = TempDir::new("log");
        let keep = dir.path().join("other.log");
        let old = dir.path().join("qconvoy-1.log");
        fs::write(&keep, b"").unwrap();
        fs::write(&old, b"").unwrap();
        prune(dir.path(), SystemTime::now() + LOG_RETENTION * 2);
        assert!(keep.exists() && !old.exists());
    }

    #[test]
    fn the_file_rolls_once_past_its_size() {
        let dir = TempDir::new("log");
        let path = dir.path().join("q.log");
        let target = LogTarget::open(&path, 100).unwrap();
        for _ in 0..3 {
            target.write(&[b'x'; 40]);
        }
        let mut rolled = path.clone().into_os_string();
        rolled.push(".1");
        assert_eq!(fs::metadata(&rolled).unwrap().len(), 120);
        assert_eq!(fs::metadata(&path).unwrap().len(), 0);
        target.write(b"y\n");
        drop(target);
        assert_eq!(fs::read(&path).unwrap(), b"y\n");
    }

    #[cfg(unix)]
    #[test]
    fn log_directory_and_file_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("log");
        let logs = dir.path().join("logs");
        platform().create_log_dir(&logs).unwrap();
        let file = logs.join("q.log");
        drop(platform().open_log(&file).unwrap());
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&logs), mode(&file)), (0o700, 0o600));
    }

    #[test]
    fn other_crates_stay_at_info_in_the_debug_file() {
        let logger = Logger {
            file: None,
            file_level: LevelFilter::Debug,
        };
        let meta = |target| {
            Metadata::builder()
                .level(Level::Debug)
                .target(target)
                .build()
        };
        assert!(!logger.to_file(&meta("qconvoy_core")));
        let dir = TempDir::new("log");
        let logger = Logger {
            file: Some(LogTarget::open(&dir.path().join("q.log"), ROLL_SIZE).unwrap()),
            file_level: LevelFilter::Debug,
        };
        assert!(logger.to_file(&meta("qconvoy_core::receiver")));
        assert!(!logger.to_file(&meta("snow")));
    }
}
