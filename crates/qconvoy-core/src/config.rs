//! The TOML configuration file. Command-line options override its values.
//!
//! A file that is larger than [`MAX_CONFIG`], is not UTF-8 or does not parse
//! is renamed to `<name>.invalid`, and the defaults load with one warning.

use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::durable::read_capped;

/// The largest configuration file read.
pub const MAX_CONFIG: u64 = 1024 * 1024;

/// `[receive]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ReceiveSection {
    /// Address to bind, `host:port`.
    pub address: Option<String>,
    /// Landing directory.
    pub landing_dir: Option<PathBuf>,
    /// Staging directory.
    pub staging_dir: Option<PathBuf>,
    /// Maximum file size in bytes, 0 for no limit.
    pub max_file_size: Option<u64>,
    /// Session limit.
    pub sessions: Option<usize>,
    /// Key file.
    pub key_file: Option<PathBuf>,
}

/// `[send]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SendSection {
    /// Receiver address, `host:port`.
    pub peer: Option<String>,
    /// Parallel sessions.
    pub sessions: Option<usize>,
    /// Seconds one file is retried before it is reported.
    pub retry_for_secs: Option<u64>,
    /// Key file.
    pub key_file: Option<PathBuf>,
    /// Directory of pending message ids.
    pub outbox_dir: Option<PathBuf>,
}

/// `[log]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct LogSection {
    /// Log file; DEBUG level when `debug` is set.
    pub file: Option<PathBuf>,
    /// Log at DEBUG level.
    pub debug: Option<bool>,
}

/// The whole file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Receiver settings.
    pub receive: ReceiveSection,
    /// Sender settings.
    pub send: SendSection,
    /// Logging.
    pub log: LogSection,
}

/// A loaded configuration and the warning for a malformed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// The values read, or the defaults.
    pub config: Config,
    /// Set when the file was malformed and kept as `<name>.invalid`.
    pub warning: Option<String>,
}

/// Reads `path`. A missing file loads the defaults with no warning.
pub fn load(path: &Path) -> Loaded {
    let malformed = match read_capped(path, MAX_CONFIG) {
        Ok(bytes) => match std::str::from_utf8(&bytes) {
            Ok(text) => match toml::from_str::<Config>(text) {
                Ok(config) => {
                    return Loaded {
                        config,
                        warning: None,
                    };
                }
                Err(e) => e.message().to_string(),
            },
            Err(_) => "not UTF-8".to_string(),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Loaded {
                config: Config::default(),
                warning: None,
            };
        }
        Err(e) if e.kind() == io::ErrorKind::InvalidData => e.to_string(),
        Err(e) => {
            return Loaded {
                config: Config::default(),
                warning: Some(format!(
                    "cannot read {}: {e}; using defaults",
                    path.display()
                )),
            };
        }
    };
    let kept = invalid_path(path);
    let moved = std::fs::rename(path, &kept);
    let warning = match moved {
        Ok(()) => format!(
            "{} is malformed ({malformed}); kept as {}, using defaults",
            path.display(),
            kept.display()
        ),
        Err(e) => format!(
            "{} is malformed ({malformed}) and cannot be renamed ({e}); using defaults",
            path.display()
        ),
    };
    Loaded {
        config: Config::default(),
        warning: Some(warning),
    }
}

/// `<name>.invalid` beside `path`.
pub fn invalid_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".invalid");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests;
