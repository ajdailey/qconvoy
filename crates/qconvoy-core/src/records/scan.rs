//! Reading every entry of a landed log.
//!
//! The scan decodes an entry at each position and moves past it; where no
//! entry decodes it moves one byte and tries again, so a valid entry after a
//! damaged one is still found. Memory is one read buffer of 64 KiB plus one
//! entry, whatever the log's length.

use std::io::{self, Read};

use super::LandedEntry;
use super::entry::{MAX_ENTRY, decode};

const READ: usize = 64 * 1024;

/// A valid entry and where it lies in the log.
pub(crate) struct Found {
    /// The entry.
    pub entry: LandedEntry,
    /// The landed file's BLAKE3 hash.
    pub hash: [u8; 32],
    /// Offset of the entry's first byte.
    pub offset: u64,
    /// Length of the entry in bytes.
    pub len: u16,
}

/// What a scan found besides the entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// Bytes read: the log's length.
    pub len: u64,
    /// End of the last valid entry.
    pub valid_end: u64,
    /// True when bytes that are no entry precede a valid entry.
    pub damaged: bool,
}

impl Outcome {
    /// True when bytes that are no entry follow the last valid entry and
    /// nothing before it is damaged: an append cut short.
    pub fn torn(&self) -> bool {
        !self.damaged && self.valid_end < self.len
    }
}

/// Reads `log` to its end and calls `found` with each valid entry in order;
/// stops at the first error from either.
pub(crate) fn scan(
    log: impl Read,
    found: &mut dyn FnMut(Found) -> io::Result<()>,
) -> io::Result<Outcome> {
    let mut w = Window {
        r: log,
        buf: Vec::with_capacity(READ.saturating_add(MAX_ENTRY)),
        at: 0,
        base: 0,
        eof: false,
    };
    let mut out = Outcome {
        len: 0,
        valid_end: 0,
        damaged: false,
    };
    let mut skipping = false;
    loop {
        let bytes = w.peek()?;
        if bytes.is_empty() {
            break;
        }
        let Some((entry, hash, n)) = decode(bytes) else {
            skipping = true;
            w.advance(1);
            continue;
        };
        out.damaged |= skipping;
        skipping = false;
        found(Found {
            entry,
            hash,
            offset: w.pos(),
            len: u16::try_from(n).unwrap_or(u16::MAX),
        })?;
        w.advance(n);
        out.valid_end = w.pos();
    }
    out.len = w.pos();
    Ok(out)
}

struct Window<R> {
    r: R,
    buf: Vec<u8>,
    /// Position in `buf`.
    at: usize,
    /// Log offset of `buf[0]`.
    base: u64,
    eof: bool,
}

impl<R: Read> Window<R> {
    /// The bytes from the position on: at least [`MAX_ENTRY`] unless the log
    /// ends first.
    fn peek(&mut self) -> io::Result<&[u8]> {
        while !self.eof && self.buf.len().saturating_sub(self.at) < MAX_ENTRY {
            if self.at > 0 {
                self.buf.drain(..self.at);
                self.base = self.base.saturating_add(as_u64(self.at));
                self.at = 0;
            }
            let start = self.buf.len();
            self.buf.resize(start.saturating_add(READ), 0);
            let read = loop {
                match self.r.read(self.buf.get_mut(start..).unwrap_or_default()) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    other => break other,
                }
            };
            let n = match read {
                Ok(n) => n,
                Err(e) => {
                    self.buf.truncate(start);
                    return Err(e);
                }
            };
            self.buf.truncate(start.saturating_add(n));
            self.eof = n == 0;
        }
        Ok(self.buf.get(self.at..).unwrap_or_default())
    }

    fn advance(&mut self, n: usize) {
        self.at = self.at.saturating_add(n).min(self.buf.len());
    }

    fn pos(&self) -> u64 {
        self.base.saturating_add(as_u64(self.at))
    }
}

fn as_u64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}
