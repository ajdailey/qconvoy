//! `keygen`, `fingerprint` and the key for `send` and `receive`.

use std::ffi::OsString;
use std::path::Path;

use log::{info, warn};
use qconvoy_core::clock::random_key;
use qconvoy_core::keyfile::{self, KEY_ENV, LoadedKey};
use qconvoy_proto::key::Psk;
use qconvoy_sys::prompt::read_hidden;
use zeroize::Zeroizing;

use crate::run::Run;

/// The key from `file`, then [`KEY_ENV`], then a prompt on the terminal
/// that ends early on a stop request. Logs the source and fingerprint and
/// every warning.
pub fn load(file: Option<&Path>, run: &mut Run) -> Result<Psk, String> {
    // The process environment keeps its own copy; this one is zeroized.
    let env = match std::env::var_os(KEY_ENV).map(OsString::into_string) {
        Some(Err(_)) => return Err(format!("{KEY_ENV} is not UTF-8")),
        Some(Ok(v)) => Some(Zeroizing::new(v)),
        None => None,
    };
    let mut prompt = || read_hidden("QConvoy key: ", &mut || run.poll_stop());
    let LoadedKey {
        psk,
        source,
        warnings,
    } = keyfile::load_key(file, env.as_deref().map(String::as_str), &mut prompt)
        .map_err(|e| e.to_string())?;
    for w in warnings {
        warn!("{w}");
    }
    info!("key from {source}, fingerprint {}", psk.fingerprint());
    Ok(psk)
}

/// Writes a new key to `path`, owner-only, and returns its fingerprint.
pub fn keygen(path: &Path) -> Result<String, String> {
    let psk = Psk::from_bytes(*random_key().map_err(|e| format!("random source: {e}"))?);
    keyfile::write_key_file(path, &psk).map_err(|e| format!("key file {}: {e}", path.display()))?;
    Ok(psk.fingerprint().to_string())
}
