//! The pre-shared key: from a key file, then the environment, then a prompt.
//! Never from the configuration file or the command line.

use std::fmt;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use qconvoy_proto::key::Psk;
use zeroize::Zeroizing;

use crate::durable::read_open_capped;
use crate::platform::platform;

/// The environment variable holding key text.
pub const KEY_ENV: &str = "QCONVOY_KEY";

/// The largest key file read; key text is 79 bytes plus a line ending.
pub const MAX_KEY_FILE: u64 = 4096;

/// [`MAX_KEY_FILE`] plus the byte that detects a longer file.
const KEY_READ_CAPACITY: usize = 4097;

/// Where the key came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySource {
    /// A key file.
    File(PathBuf),
    /// [`KEY_ENV`].
    Environment,
    /// The interactive prompt.
    Prompt,
}

impl fmt::Display for KeySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeySource::File(p) => write!(f, "key file {}", p.display()),
            KeySource::Environment => write!(f, "environment variable {KEY_ENV}"),
            KeySource::Prompt => f.write_str("prompt"),
        }
    }
}

/// A key and the warnings found while reading it.
#[derive(Debug)]
pub struct LoadedKey {
    /// The key.
    pub psk: Psk,
    /// Its source.
    pub source: KeySource,
    /// Operator warnings, such as a key file others can read.
    pub warnings: Vec<String>,
}

/// A key that could not be read. The text names the source, never key material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyError(pub String);

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KeyError {}

/// Reads key text from `path`, at most [`MAX_KEY_FILE`] bytes, and warns
/// when the file is readable by anyone but its owner. A path that is not a
/// regular file (a FIFO, a device, a socket) fails at once. The permission
/// check reads the handle the key was read through. The bytes read are
/// zeroized.
pub fn read_key_file(path: &Path) -> Result<(Psk, Vec<String>), KeyError> {
    let file = qconvoy_sys::file::open_regular(path)
        .map_err(|e| KeyError(format!("key file {}: {e}", path.display())))?;
    read_open_key(&file, path)
}

/// [`read_key_file`] for the open regular file `file`; `path` is for the
/// messages.
pub fn read_open_key(file: &File, path: &Path) -> Result<(Psk, Vec<String>), KeyError> {
    let fail = |what: String| KeyError(format!("key file {}: {what}", path.display()));
    let mut bytes = Zeroizing::new(Vec::with_capacity(KEY_READ_CAPACITY));
    read_open_capped(file, MAX_KEY_FILE, &mut bytes).map_err(|e| fail(e.to_string()))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| fail("not UTF-8 key text".into()))?;
    let psk = Psk::parse(text).map_err(|e| fail(e.to_string()))?;
    let mut warnings = Vec::new();
    match platform().readable_by_others(file) {
        Ok(true) => warnings.push(format!(
            "key file {} is readable by other users",
            path.display()
        )),
        Ok(false) => {}
        Err(e) => warnings.push(format!(
            "key file {}: cannot check who can read it: {e}",
            path.display()
        )),
    }
    Ok((psk, warnings))
}

/// The key from `file` when given, else from `env` (the value of
/// [`KEY_ENV`]), else from `prompt`. `prompt` returns `None` when no
/// terminal is available.
pub fn load_key(
    file: Option<&Path>,
    env: Option<&str>,
    prompt: &mut dyn FnMut() -> io::Result<Option<Zeroizing<String>>>,
) -> Result<LoadedKey, KeyError> {
    if let Some(path) = file {
        let (psk, warnings) = read_key_file(path)?;
        return Ok(LoadedKey {
            psk,
            source: KeySource::File(path.to_path_buf()),
            warnings,
        });
    }
    if let Some(text) = env.filter(|t| !t.is_empty()) {
        let psk = Psk::parse(text).map_err(|e| KeyError(format!("{KEY_ENV}: {e}")))?;
        return Ok(LoadedKey {
            psk,
            source: KeySource::Environment,
            warnings: Vec::new(),
        });
    }
    match prompt() {
        Ok(Some(text)) => {
            let psk = Psk::parse(&text).map_err(|e| KeyError(format!("prompt: {e}")))?;
            Ok(LoadedKey {
                psk,
                source: KeySource::Prompt,
                warnings: Vec::new(),
            })
        }
        Ok(None) => Err(KeyError(format!(
            "no key: give a key file, set {KEY_ENV}, or run on a terminal"
        ))),
        Err(e) => Err(KeyError(format!("prompt: {e}"))),
    }
}

/// Writes `psk` as key text to a new file readable by its owner only; an
/// existing file is not replaced.
pub fn write_key_file(path: &Path, psk: &Psk) -> io::Result<()> {
    let mut f = platform().create_private(path)?;
    f.write_all(psk.to_key_line().as_bytes())?;
    f.sync_all()
}

#[cfg(test)]
mod tests;
