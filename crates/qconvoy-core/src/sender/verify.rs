//! Checks on an open source file around one delivery: before `DIGEST`, the
//! read ended at the offered size and the handle's [`Stamp`] is unchanged; on
//! `ACK`, the receiver's hash equals the sender's.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use super::Attempt;
use crate::cancel::CancelToken;
use crate::source::Stamp;

/// Read buffer for [`hash_whole`].
const HASH_BUFFER: usize = 1024 * 1024;

/// After the last chunk: one more read returns no byte, and the open file
/// still has `stamp`. A file that grew, shrank or was rewritten after the
/// offer fails.
pub(super) fn at_end(file: &mut File, stamp: &Stamp) -> io::Result<()> {
    let mut byte = [0u8; 1];
    if file.read(&mut byte)? != 0 {
        return Err(io::Error::other("grew past its offered size"));
    }
    stamp.check(file)
}

/// The BLAKE3 hash of the open file from its start. Fails unless the read
/// ends at `stamp.size` and the file still has `stamp`, or when `token` is
/// canceled.
pub(super) fn hash_whole(
    file: &mut File,
    stamp: &Stamp,
    token: &CancelToken,
) -> Result<[u8; 32], String> {
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let (hash, len) = hash_to_end(file, token)?;
    if len != stamp.size {
        return Err(format!("read {len} bytes, offered {}", stamp.size));
    }
    stamp.check(file).map_err(|e| e.to_string())?;
    Ok(hash)
}

/// The BLAKE3 hash of `file` from its position to its end, and the bytes
/// read.
pub(super) fn hash_to_end(file: &mut File, token: &CancelToken) -> Result<([u8; 32], u64), String> {
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; HASH_BUFFER];
    let mut len = 0u64;
    loop {
        if token.is_canceled() {
            return Err("canceled".into());
        }
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok((*hasher.finalize().as_bytes(), len));
        }
        hasher.update(buf.get(..n).unwrap_or_default());
        len = len.saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
    }
}

/// Checks the hash of an `ACK` naming `name` against `digest`, the hash the
/// attempt sent, or without one against a hash of the open file.
pub(super) fn landed(
    name: &[u8],
    hash: &[u8; 32],
    digest: Option<[u8; 32]>,
    file: &mut File,
    stamp: &Stamp,
    token: &CancelToken,
) -> Result<(), Attempt> {
    let own = match digest {
        Some(d) => d,
        None => match hash_whole(file, stamp, token) {
            Ok(h) => h,
            Err(_) if token.is_canceled() => return Err(Attempt::Canceled),
            Err(e) => return Err(Attempt::SourceChanged(format!("source changed: {e}"))),
        },
    };
    if own == *hash {
        Ok(())
    } else {
        Err(Attempt::Conflict(conflict(name, hash, &own)))
    }
}

/// Text for an `ACK` whose hash differs from the sender's.
fn conflict(name: &[u8], receiver: &[u8; 32], sender: &[u8; 32]) -> String {
    format!(
        "the receiver landed this id as {} with other content (receiver hash {}, source \
         hash {}); source kept",
        crate::escape::escape(name),
        crate::hex::encode(receiver),
        crate::hex::encode(sender)
    )
}
