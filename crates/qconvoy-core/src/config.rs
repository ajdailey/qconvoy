//! The TOML configuration file. Command-line options override its values.
//!
//! A file that is larger than [`MAX_CONFIG`], is not UTF-8 or does not parse
//! is renamed to `<name>.invalid`, and the defaults load with one warning.

use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::durable::{read_capped, write_atomic};

/// The largest configuration file read.
pub const MAX_CONFIG: u64 = 1024 * 1024;

/// `[receive]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct ReceiveSection {
    /// Address to bind, `host:port`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Landing directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub landing_dir: Option<PathBuf>,
    /// Staging directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staging_dir: Option<PathBuf>,
    /// Maximum file size in bytes, 0 for no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_file_size: Option<u64>,
    /// Session limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sessions: Option<usize>,
    /// Key file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_file: Option<PathBuf>,
}

/// `[send]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SendSection {
    /// Receiver address, `host:port`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peer: Option<String>,
    /// Parallel sessions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sessions: Option<usize>,
    /// Seconds one file is retried before it is reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_for_secs: Option<u64>,
    /// Key file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_file: Option<PathBuf>,
    /// Directory of pending message ids.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outbox_dir: Option<PathBuf>,
    /// Directory watched for files to send.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watch_dir: Option<PathBuf>,
}

/// `[log]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct LogSection {
    /// Log file; DEBUG level when `debug` is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    /// Log at DEBUG level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debug: Option<bool>,
}

/// The whole file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    /// Receiver settings.
    #[serde(skip_serializing_if = "is_default")]
    pub receive: ReceiveSection,
    /// Sender settings.
    #[serde(skip_serializing_if = "is_default")]
    pub send: SendSection,
    /// Logging.
    #[serde(skip_serializing_if = "is_default")]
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
    let (config, warning) = load_file(path);
    Loaded { config, warning }
}

/// Reads a TOML file of type `T` from `path`, at most [`MAX_CONFIG`] bytes.
/// A missing file returns the defaults with no warning. A file that is
/// larger, not UTF-8 or does not parse is renamed to `<name>.invalid` and the
/// defaults return with one warning for the caller to log.
pub fn load_file<T: DeserializeOwned + Default>(path: &Path) -> (T, Option<String>) {
    let malformed = match read_capped(path, MAX_CONFIG) {
        Ok(bytes) => match std::str::from_utf8(&bytes) {
            Ok(text) => match toml::from_str::<T>(text) {
                Ok(value) => return (value, None),
                Err(e) => e.message().to_string(),
            },
            Err(_) => "not UTF-8".to_string(),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (T::default(), None),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => e.to_string(),
        Err(e) => {
            let warning = format!("cannot read {}: {e}; using defaults", path.display());
            return (T::default(), Some(warning));
        }
    };
    (T::default(), Some(set_aside(path, &malformed)))
}

/// Renames a malformed `path` to `<name>.invalid` and returns the warning
/// naming both.
pub fn set_aside(path: &Path, why: &str) -> String {
    let kept = invalid_path(path);
    match crate::durable::rename(path, &kept) {
        Ok(()) => format!(
            "{} is malformed ({why}); kept as {}, using defaults",
            path.display(),
            kept.display()
        ),
        Err(e) => format!(
            "{} is malformed ({why}) and cannot be renamed ({e}); using defaults",
            path.display()
        ),
    }
}

/// Writes `config` to `path` atomically, creating its directory. Fields that
/// are `None` are left out.
pub fn save(path: &Path, config: &Config) -> io::Result<()> {
    save_file(path, config)
}

/// Writes `value` as TOML to `path` atomically, creating its directory. A
/// text over [`MAX_CONFIG`] is refused and the file is left as it was, since
/// [`load_file`] would set it aside.
pub fn save_file<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = to_text(value)?;
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_CONFIG {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} bytes is over the {MAX_CONFIG}-byte limit", text.len()),
        ));
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    write_atomic(path, text.as_bytes())
}

/// `value` as the TOML text [`save_file`] writes.
pub fn to_text<T: Serialize>(value: &T) -> io::Result<String> {
    toml::to_string(value).map_err(io::Error::other)
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// `<name>.invalid` beside `path`.
pub fn invalid_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".invalid");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests;
