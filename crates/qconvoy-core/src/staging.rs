//! The staging file of one transfer: chunk writes, periodic sync, the resume
//! record and the incremental BLAKE3 hash.
//!
//! The periodic sync and its resume record run on the file's sync thread
//! ([`sync`]), so the session thread keeps reading its socket while the disk
//! flushes.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use qconvoy_proto::id::MessageId;
use qconvoy_proto::limits::{CHUNK_SIZE, SYNC_INTERVAL_CHUNKS, chunk_count};
use qconvoy_proto::receiver::Transfer;

use crate::clock::now_ms;
use crate::platform::platform;
use crate::receiver::space::Reservation;
use crate::records::{Records, ResumeEntry};
use crate::source::FileId;
use crate::workers::Workers;

mod sync;

#[cfg(test)]
mod tests;

/// Bytes of resumed prefix [`Staging::catch_up`] hashes per call.
pub const CATCH_UP_SLICE: u64 = 8 * 1024 * 1024;

/// The read buffer of [`Staging::catch_up`]: eight chunks, 256 KiB.
const CATCH_UP_BUFFER: usize = 8 * 32_768;

/// The identity and length of a staging file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StagedFile {
    /// Device and inode on Unix, volume serial number and file id on Windows.
    pub file: FileId,
    /// Length in bytes.
    pub len: u64,
}

impl StagedFile {
    fn of(file: &File) -> io::Result<StagedFile> {
        Ok(StagedFile {
            file: platform().file_id(file)?,
            len: file.metadata()?.len(),
        })
    }

    /// Of the regular file at `path`, not followed when it is a link.
    pub fn at(path: &Path) -> io::Result<StagedFile> {
        StagedFile::of(&crate::source::open_regular(path)?)
    }
}

/// An open staging file.
pub struct Staging {
    records: Records,
    id: MessageId,
    size: u64,
    file: File,
    written: u64,
    hasher: blake3::Hasher,
    hashed: u64,
    syncer: sync::Syncer,
    /// Released when the staging file closes.
    space: Option<Reservation>,
}

impl Staging {
    /// Opens the staging file of `t` at its first chunk, truncating anything
    /// past it, records the confirmed count as `t.first_chunk`, and starts
    /// the file's sync thread on `workers`.
    pub fn begin(records: &Records, t: &Transfer, workers: &Workers) -> io::Result<Staging> {
        let path = records.staging_file(t.id);
        let mut file = platform().open_staging(&path)?;
        // A resume past the last chunk starts at the file size, not the
        // chunk boundary, so `set_len` never pads the file.
        let start = t.first_chunk.saturating_mul(CHUNK_SIZE).min(t.size);
        file.set_len(start)?;
        file.seek(SeekFrom::Start(start))?;
        let entry = ResumeEntry {
            id: t.id,
            size: t.size,
            offered_name: t.offered_name.clone(),
            confirmed: t.first_chunk,
            touched_ms: now_ms(),
        };
        records.put_resume(&entry)?;
        let syncer = sync::Syncer::start(workers, records, file.try_clone()?, entry)?;
        Ok(Staging {
            records: records.clone(),
            id: t.id,
            size: t.size,
            file,
            written: t.first_chunk,
            hasher: blake3::Hasher::new(),
            hashed: 0,
            syncer,
            space: None,
        })
    }

    /// Holds `space` until the file closes, lowered by each chunk written.
    pub(crate) fn reserving(mut self, space: Option<Reservation>) -> Staging {
        self.space = space;
        self
    }

    /// Bytes of the reservation not written yet.
    pub(crate) fn unwritten(&self) -> u64 {
        self.space.as_ref().map_or(0, Reservation::left)
    }

    /// Writes chunk `index`, which must be the next one, and requests a sync
    /// every [`SYNC_INTERVAL_CHUNKS`] chunks and after the last. A request
    /// waits for the previous sync, so at most one is in flight. A failed sync
    /// fails the next call.
    pub fn stage(&mut self, index: u64, data: &[u8]) -> io::Result<()> {
        if index != self.written {
            return Err(io::Error::other("chunk out of order"));
        }
        self.syncer.check()?;
        self.file.write_all(data)?;
        if let Some(space) = &mut self.space {
            space.wrote(len_u64(data.len()));
        }
        if self.hashed == index.saturating_mul(CHUNK_SIZE) {
            self.hasher.update(data);
            self.hashed = self.hashed.saturating_add(len_u64(data.len()));
        }
        self.written = self.written.saturating_add(1);
        if self.written.saturating_sub(self.syncer.requested()) >= SYNC_INTERVAL_CHUNKS
            || self.written == chunk_count(self.size)
        {
            self.syncer.request(self.written)?;
        }
        Ok(())
    }

    /// The error of a finished sync, without waiting.
    pub fn check_sync(&mut self) -> io::Result<()> {
        self.syncer.check()
    }

    fn written_bytes(&self) -> u64 {
        self.written.saturating_mul(CHUNK_SIZE).min(self.size)
    }

    /// Hashes up to `budget` bytes written but not yet hashed, reading them
    /// back from the file. Returns true once the hash covers every written byte.
    pub fn catch_up(&mut self, budget: u64) -> io::Result<bool> {
        let end = self.written_bytes();
        if self.hashed >= end {
            return Ok(true);
        }
        let mut reader = platform().open_no_follow(&self.records.staging_file(self.id))?;
        reader.seek(SeekFrom::Start(self.hashed))?;
        let mut left = end.saturating_sub(self.hashed).min(budget);
        let mut buf = vec![0u8; CATCH_UP_BUFFER];
        while left > 0 {
            let n = usize::try_from(left).map_or(buf.len(), |l| l.min(buf.len()));
            let slice = buf.get_mut(..n).unwrap_or_default();
            reader.read_exact(slice)?;
            self.hasher.update(slice);
            self.hashed = self.hashed.saturating_add(len_u64(n));
            left = left.saturating_sub(len_u64(n));
        }
        Ok(self.hashed >= end)
    }

    /// The whole-file hash, once [`Self::catch_up`] has covered every byte of
    /// a fully written file.
    pub fn hash(&self) -> Option<[u8; 32]> {
        (self.hashed == self.size && self.written == chunk_count(self.size))
            .then(|| *self.hasher.finalize().as_bytes())
    }

    /// Waits for the sync in flight, then syncs the file and its metadata
    /// before placement. Returns the identity and length of the open file,
    /// which the landing thread compares with the staging path before it
    /// places the file.
    pub fn sync_all(&mut self) -> io::Result<StagedFile> {
        self.syncer.wait()?;
        self.file.sync_all()?;
        StagedFile::of(&self.file)
    }

    /// Message id.
    pub fn id(&self) -> MessageId {
        self.id
    }

    /// File size.
    pub fn size(&self) -> u64 {
        self.size
    }
}

/// Whether the confirmed prefix of `id` is intact after a staging failure:
/// the resume record reads back with a valid check line and the staging file
/// opens and holds at least the confirmed chunks.
pub fn prefix_intact(records: &Records, id: MessageId) -> bool {
    let Some(entry) = records.resume(id) else {
        return false;
    };
    let need = entry.confirmed.saturating_mul(CHUNK_SIZE).min(entry.size);
    platform()
        .open_no_follow(&records.staging_file(id))
        .and_then(|f| f.metadata())
        .is_ok_and(|m| m.is_file() && m.len() >= need)
}

/// Bytes of the staging file of `id` past `len`, by file length; 0 when it
/// cannot be read.
pub(crate) fn len_past(records: &Records, id: MessageId, len: u64) -> u64 {
    platform()
        .open_no_follow(&records.staging_file(id))
        .and_then(|f| f.metadata())
        .map_or(0, |m| m.len().saturating_sub(len))
}

/// Cuts the staging file of `id` to `len`; a shorter file stays as it is.
/// The caller holds the slot of `id` and no transfer has the file open.
pub(crate) fn cut(records: &Records, id: MessageId, len: u64) -> io::Result<()> {
    if len_past(records, id, len) > 0 {
        platform()
            .open_staging(&records.staging_file(id))?
            .set_len(len)?;
    }
    Ok(())
}

/// A buffer length as `u64`; `usize` is at most 64 bits on every target.
fn len_u64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}
