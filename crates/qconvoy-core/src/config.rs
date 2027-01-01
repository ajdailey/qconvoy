//! The TOML configuration file. Command-line options override its values.
//!
//! [`load`] and [`load_for_receiver`] leave a file that is larger than
//! [`MAX_CONFIG`], is not UTF-8 or does not parse in place. Renamed, it would
//! leave the next receiver with the defaults, which admit every address.
//! [`load`] uses the defaults with one warning; [`load_for_receiver`] returns
//! an error, also for a section or setting this build does not know.
//! [`load_file`], for the other settings files, renames a malformed file to
//! `<name>.invalid`.

use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::allow::AllowList;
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
    /// Addresses and prefixes a connection must come from; empty for any.
    #[serde(skip_serializing_if = "AllowList::is_empty")]
    pub allow: AllowList,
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
    /// Set when the file is malformed or cannot be read; with `bad_allow`,
    /// when the rest of the file is malformed too.
    pub warning: Option<String>,
    /// Set, naming the entry, when `[receive]` `allow` does not parse. The
    /// file stays in place, and `config` holds the rest of it with an empty
    /// allow list, or the defaults when the rest is malformed. A receiver must
    /// not start.
    pub bad_allow: Option<String>,
}

/// Reads `path`. A missing file loads the defaults with no warning; a file
/// that cannot be read or is malformed loads them with one, and stays in
/// place. A section or setting this build does not know is ignored.
pub fn load(path: &Path) -> Loaded {
    if let Some((config, warning, why)) = check_allow(path) {
        return Loaded {
            config,
            warning,
            bad_allow: Some(why),
        };
    }
    let (config, warning) = match read(path).and_then(|bytes| parse(path, &bytes)) {
        Ok((config, _)) => (config, None),
        Err(why) => (Config::default(), Some(format!("{why}; using defaults"))),
    };
    Loaded {
        config,
        warning,
        bad_allow: None,
    }
}

/// Reads `path` for a command that starts a receiver. A missing file loads
/// the defaults. A file that cannot be read, is larger than [`MAX_CONFIG`],
/// is not UTF-8 or does not parse, an `allow` entry included, or that holds a
/// section or setting this build does not know, is an error naming the file,
/// and the file stays in place.
pub fn load_for_receiver(path: &Path) -> Result<Config, String> {
    parse_for_receiver(path, &read(path)?)
}

/// [`load_for_receiver`] for the content `bytes` of the file `path`, which this
/// does not open.
pub fn parse_for_receiver(path: &Path, bytes: &[u8]) -> Result<Config, String> {
    let (config, table) = parse(path, bytes)?;
    match unknown(&table) {
        Some(what) => Err(format!("{}: {what}", path.display())),
        None => Ok(config),
    }
}

/// The content of `path`, empty for a missing file, or the message naming the
/// file.
fn read(path: &Path) -> Result<Vec<u8>, String> {
    match read_capped(path, MAX_CONFIG) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        read => read.map_err(|e| format!("cannot read {}: {e}", path.display())),
    }
}

/// The values and the TOML table of `bytes`, the content of `path`, or the
/// message naming the file and what is wrong with it.
fn parse(path: &Path, bytes: &[u8]) -> Result<(Config, toml::Table), String> {
    let malformed = |why: &str| format!("{} is malformed ({why})", path.display());
    let text = std::str::from_utf8(bytes).map_err(|_| malformed("not UTF-8"))?;
    let config = toml::from_str(text).map_err(|e| malformed(&with_line(text, &e)))?;
    let table = toml::from_str(text).map_err(|e| malformed(&with_line(text, &e)))?;
    Ok((config, table))
}

/// The message of `e`, after the number of the line of `text` it is about.
fn with_line(text: &str, e: &toml::de::Error) -> String {
    let before = e.span().and_then(|at| text.as_bytes().get(..at.start));
    match before {
        Some(before) => {
            let line = before.split(|&b| b == b'\n').count();
            format!("line {line}: {}", e.message())
        }
        None => e.message().to_string(),
    }
}

/// Every section and setting of [`Config`].
const KNOWN: [(&str, &[&str]); 3] = [
    (
        "receive",
        &[
            "address",
            "landing_dir",
            "staging_dir",
            "max_file_size",
            "sessions",
            "key_file",
            "allow",
        ],
    ),
    (
        "send",
        &[
            "peer",
            "sessions",
            "retry_for_secs",
            "key_file",
            "outbox_dir",
            "watch_dir",
        ],
    ),
    ("log", &["file", "debug"]),
];

/// Names the first section or setting of `table` that is not in [`KNOWN`].
fn unknown(table: &toml::Table) -> Option<String> {
    let shown = |name: &str| crate::escape::escape(name.as_bytes());
    for (name, value) in table {
        let Some((section, settings)) = KNOWN.iter().find(|(s, _)| s == name) else {
            return Some(if value.is_table() {
                format!("unknown section [{}]", shown(name))
            } else {
                format!("unknown setting {} outside a section", shown(name))
            });
        };
        let mut names = value.as_table().into_iter().flat_map(toml::Table::keys);
        if let Some(key) = names.find(|k| !settings.contains(&k.as_str())) {
            return Some(format!("unknown setting {} in [{section}]", shown(key)));
        }
    }
    None
}

/// When `path` is TOML whose `[receive]` `allow` does not parse: the rest of
/// the file or the defaults, the warning when the rest is malformed, and the
/// message naming the entry.
fn check_allow(path: &Path) -> Option<(Config, Option<String>, String)> {
    let bytes = read_capped(path, MAX_CONFIG).ok()?;
    let mut table: toml::Table = std::str::from_utf8(&bytes).ok()?.parse().ok()?;
    let allow = table.get_mut("receive")?.as_table_mut()?.remove("allow")?;
    let why = match allow.try_into::<Vec<String>>() {
        Ok(texts) => AllowList::from_entries(texts.iter().map(String::as_str))
            .err()?
            .to_string(),
        Err(_) => "is not a list of addresses".to_string(),
    };
    let why = format!("{}: [receive] allow {why}", path.display());
    match toml::Value::Table(table).try_into() {
        Ok(rest) => Some((rest, None, why)),
        Err(e) => {
            let warning = format!(
                "{} is malformed ({}); using defaults",
                path.display(),
                e.message()
            );
            Some((Config::default(), Some(warning), why))
        }
    }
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
