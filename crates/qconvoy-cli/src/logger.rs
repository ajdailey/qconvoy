//! The process logger behind the `log` facade: WARN and above to stderr, and
//! an optional file at INFO, or DEBUG for QConvoy's own crates with
//! `--debug`; other crates log to the file at INFO at most. Lines and the
//! file come from `qconvoy_core::logfile`.

use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use log::{Level, LevelFilter, Log, Metadata, Record};
use qconvoy_core::logfile::{self, Target};

use crate::output;

struct Logger {
    file: Option<Target>,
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
        let line = logfile::line(SystemTime::now(), record);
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
            file.sync();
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
            logfile::create_dir(dir)?;
            logfile::prune(dir, SystemTime::now());
            Some(dir.join(format!("qconvoy-{}.log", std::process::id())))
        }
    };
    let target = match &path {
        Some(p) => Some(Target::open(p, logfile::ROLL_SIZE)?),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TempDir;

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
            file: Some(Target::open(&dir.path().join("q.log"), logfile::ROLL_SIZE).unwrap()),
            file_level: LevelFilter::Debug,
        };
        assert!(logger.to_file(&meta("qconvoy_core::receiver")));
        assert!(!logger.to_file(&meta("snow")));
    }
}
