//! Log lines and log files shared by the CLI and the GUI programs.
//!
//! [`line`] formats one event as one line: a line break inside a message is
//! written as `\u{a}`, so a peer-supplied name cannot forge a second line.
//! [`Target`] appends each line in one unbuffered write and rolls the file to
//! `<name>.1` at its roll size. The handle is locked only to clone or swap
//! it, never across a write or the roll.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use log::Record;

use crate::durable;
use crate::platform::platform;

/// Debug log files older than this are removed at startup.
pub const RETENTION: Duration = Duration::from_secs(7 * 24 * 3600);
/// Size at which a log file is renamed to `<name>.1` and a new one started.
pub const ROLL_SIZE: u64 = 10 * 1024 * 1024;
/// After a failed roll, the file grows by this much before the next attempt.
const ROLL_RETRY: u64 = 1024 * 1024;

/// Creates `dir` and its parents; on Unix a created directory is 0700.
pub fn create_dir(dir: &Path) -> io::Result<()> {
    durable::create_private_dir(dir)
}

/// An appended log file.
pub struct Target {
    path: PathBuf,
    current: Mutex<Arc<File>>,
    size: AtomicU64,
    next_roll: AtomicU64,
    rolling: AtomicBool,
    roll_size: u64,
}

impl Target {
    /// Opens `path` for appending, creating it owner-only on Unix; the file
    /// rolls at `roll_size` bytes.
    pub fn open(path: &Path, roll_size: u64) -> io::Result<Target> {
        let f = durable::open_log(path)?;
        let size = f.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(Target {
            path: path.to_path_buf(),
            current: Mutex::new(Arc::new(f)),
            size: AtomicU64::new(size),
            next_roll: AtomicU64::new(roll_size),
            rolling: AtomicBool::new(false),
            roll_size,
        })
    }

    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn handle(&self) -> Arc<File> {
        Arc::clone(&self.current.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Appends `line` in one write, then rolls the file when it reached the
    /// roll size.
    pub fn write(&self, line: &[u8]) {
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

    /// Syncs the file's data.
    pub fn sync(&self) {
        let _ = self.handle().sync_data();
    }

    /// Renames the file to `<name>.1` and opens a new one. On failure keeps
    /// appending, writes one WARN line and retries after [`ROLL_RETRY`].
    fn roll(&self, size: u64) {
        let mut old = self.path.clone().into_os_string();
        old.push(".1");
        let rolled = durable::rename(&self.path, Path::new(&old))
            .and_then(|()| durable::open_log(&self.path));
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
                    crate::escape::path(&self.path)
                );
                let _ = (&*self.handle()).write_all(line.as_bytes());
            }
        }
    }
}

/// Removes `qconvoy-*.log` files in `dir` last modified before
/// [`RETENTION`] ago.
pub fn prune(dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else {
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
            .is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > RETENTION));
        if old {
            let _ = platform().remove_file(&entry.path());
        }
    }
}

/// One event as one line, ending in a line break:
/// `<UTC time> <LEVEL> [<thread>] <target>: <message>`.
pub fn line(now: SystemTime, record: &Record<'_>) -> String {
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
pub fn utc(t: SystemTime) -> String {
    let since = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs();
    let (y, m, d) = civil_from_days(i64::try_from(secs / 86_400).unwrap_or(i64::MAX));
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
    let z = z.saturating_add(719_468);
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
    use std::fs;

    use log::Level;

    use super::*;
    use crate::testutil::TempDir;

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
        let line = line(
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
        let gui = dir.path().join("qconvoy-send-2.log");
        for p in [&keep, &old, &gui] {
            fs::write(p, b"").unwrap();
        }
        prune(dir.path(), SystemTime::now() + RETENTION * 2);
        assert!(keep.exists() && !old.exists() && !gui.exists());
    }

    #[test]
    fn the_file_rolls_once_past_its_size() {
        let dir = TempDir::new("log");
        let path = dir.path().join("q.log");
        let target = Target::open(&path, 100).unwrap();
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

    #[test]
    fn a_failed_roll_warns_once_and_keeps_appending() {
        let dir = TempDir::new("log");
        let path = dir.path().join("q.log");
        let mut rolled = path.clone().into_os_string();
        rolled.push(".1");
        // A non-empty directory at `<name>.1` fails the rename.
        fs::create_dir_all(Path::new(&rolled).join("held")).unwrap();
        let target = Target::open(&path, 100).unwrap();
        for _ in 0..4 {
            target.write(&[b'x'; 40]);
        }
        drop(target);
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("cannot roll").count(), 1, "{text}");
        assert!(text.contains("WARN"), "{text}");
        // Runs, not single bytes: the WARN line's temp path can hold an `x`.
        assert_eq!(text.matches(&"x".repeat(40)[..]).count(), 4, "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn log_directory_and_file_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("log");
        let logs = dir.path().join("logs");
        create_dir(&logs).unwrap();
        let file = logs.join("q.log");
        drop(Target::open(&file, ROLL_SIZE).unwrap());
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&logs), mode(&file)), (0o700, 0o600));
    }
}
