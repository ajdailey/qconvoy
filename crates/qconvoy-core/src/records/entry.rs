//! One landed entry in a log, as bytes.
//!
//! | Field | Bytes |
//! |---|---|
//! | `len`: bytes after this field (u16 LE) | 2 |
//! | version (1) | 1 |
//! | id | 16 |
//! | size (u64 LE) | 8 |
//! | landing time, ms (u64 LE) | 8 |
//! | BLAKE3 hash of the file | 32 |
//! | landed name, UTF-8 | 0 to 255 |
//! | check: first 16 bytes of the BLAKE3 hash of the bytes before it | 16 |

use qconvoy_proto::id::MessageId;

use super::LandedEntry;

const VERSION: u8 = 1;
const LEN_FIELD: usize = 2;
const CHECK: usize = 16;
/// `len` of an entry with an empty name.
const MIN_LEN: usize = 1 + 16 + 8 + 8 + 32 + CHECK;
/// The longest landed name an entry holds.
pub(crate) const MAX_NAME: usize = 255;
/// `len` of an entry with the longest name.
const MAX_LEN: usize = MIN_LEN + MAX_NAME;
/// The longest entry, `len` field included.
pub(crate) const MAX_ENTRY: usize = LEN_FIELD + MAX_LEN;

/// The entry of `e` and the file's `hash`; `None` for a name longer than
/// [`MAX_NAME`] bytes.
pub(crate) fn encode(e: &LandedEntry, hash: &[u8; 32]) -> Option<Vec<u8>> {
    let name = e.landed_name.as_bytes();
    if name.len() > MAX_NAME {
        return None;
    }
    let len = u16::try_from(MIN_LEN.checked_add(name.len())?).ok()?;
    let mut out = Vec::with_capacity(MAX_ENTRY);
    out.extend_from_slice(&len.to_le_bytes());
    out.push(VERSION);
    out.extend_from_slice(&e.id.0);
    out.extend_from_slice(&e.size.to_le_bytes());
    out.extend_from_slice(&e.landed_ms.to_le_bytes());
    out.extend_from_slice(hash);
    out.extend_from_slice(name);
    let check = blake3::hash(&out);
    out.extend_from_slice(check.as_bytes().get(..CHECK)?);
    Some(out)
}

/// The entry at the start of `bytes`, its file hash and its length in bytes.
/// `None` when `len` is out of range, `bytes` ends inside the entry, the
/// check does not match, or a field does not parse.
pub(crate) fn decode(bytes: &[u8]) -> Option<(LandedEntry, [u8; 32], usize)> {
    let mut t = Take(bytes);
    let len = usize::from(u16::from_le_bytes(t.array()?));
    if !(MIN_LEN..=MAX_LEN).contains(&len) {
        return None;
    }
    let total = LEN_FIELD.checked_add(len)?;
    let (signed, check) = bytes
        .get(..total)?
        .split_at_checked(total.checked_sub(CHECK)?)?;
    if blake3::hash(signed).as_bytes().get(..CHECK)? != check {
        return None;
    }
    let mut t = Take(signed.get(LEN_FIELD..)?);
    if t.array::<1>()? != [VERSION] {
        return None;
    }
    let id = MessageId(t.array()?);
    let size = u64::from_le_bytes(t.array()?);
    let landed_ms = u64::from_le_bytes(t.array()?);
    let hash = t.array()?;
    let landed_name = String::from_utf8(t.0.to_vec()).ok()?;
    let entry = LandedEntry {
        id,
        size,
        landed_name,
        landed_ms,
    };
    Some((entry, hash, total))
}

struct Take<'a>(&'a [u8]);

impl Take<'_> {
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_at_checked(N)?;
        self.0 = rest;
        head.try_into().ok()
    }
}
