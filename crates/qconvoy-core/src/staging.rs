//! The staging file of one transfer: chunk writes, periodic sync, the resume
//! record and the incremental BLAKE3 hash.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};

use qconvoy_proto::id::MessageId;
use qconvoy_proto::limits::{CHUNK_SIZE, SYNC_INTERVAL_CHUNKS, chunk_count};
use qconvoy_proto::listener::Transfer;

use crate::clock::now_ms;
use crate::records::{Records, ResumeEntry};

/// Bytes of resumed prefix [`Staging::catch_up`] hashes per call.
pub const CATCH_UP_SLICE: u64 = 8 * 1024 * 1024;

/// An open staging file.
pub struct Staging {
    records: Records,
    id: MessageId,
    size: u64,
    offered_name: Vec<u8>,
    file: File,
    written: u64,
    confirmed: u64,
    hasher: blake3::Hasher,
    hashed: u64,
}

impl Staging {
    /// Opens the staging file of `t` at its first chunk, truncating anything
    /// past it, and records the confirmed count as `t.first_chunk`.
    pub fn begin(records: &Records, t: &Transfer) -> io::Result<Staging> {
        let path = records.staging_file(t.id);
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        // A resume past the last chunk starts at the file size, not the
        // chunk boundary, so `set_len` never pads the file.
        let start = t.first_chunk.saturating_mul(CHUNK_SIZE).min(t.size);
        file.set_len(start)?;
        file.seek(SeekFrom::Start(start))?;
        let staging = Staging {
            records: records.clone(),
            id: t.id,
            size: t.size,
            offered_name: t.offered_name.clone(),
            file,
            written: t.first_chunk,
            confirmed: t.first_chunk,
            hasher: blake3::Hasher::new(),
            hashed: 0,
        };
        staging.put_record()?;
        Ok(staging)
    }

    fn put_record(&self) -> io::Result<()> {
        self.records.put_resume(&ResumeEntry {
            id: self.id,
            size: self.size,
            offered_name: self.offered_name.clone(),
            confirmed: self.confirmed,
            touched_ms: now_ms(),
        })
    }

    /// Writes chunk `index`, which must be the next one, and syncs every
    /// [`SYNC_INTERVAL_CHUNKS`] chunks and after the last.
    pub fn stage(&mut self, index: u64, data: &[u8]) -> io::Result<()> {
        if index != self.written {
            return Err(io::Error::other("chunk out of order"));
        }
        self.file.write_all(data)?;
        if self.hashed == index * CHUNK_SIZE {
            self.hasher.update(data);
            self.hashed += data.len() as u64;
        }
        self.written += 1;
        if self.written - self.confirmed >= SYNC_INTERVAL_CHUNKS
            || self.written == chunk_count(self.size)
        {
            self.sync()?;
        }
        Ok(())
    }

    /// Syncs the written chunks and records them as confirmed.
    pub fn sync(&mut self) -> io::Result<()> {
        self.file.sync_data()?;
        self.confirmed = self.written;
        self.put_record()
    }

    fn written_bytes(&self) -> u64 {
        (self.written * CHUNK_SIZE).min(self.size)
    }

    /// Hashes up to `budget` bytes written but not yet hashed, reading them
    /// back from the file. Returns true once the hash covers every written byte.
    pub fn catch_up(&mut self, budget: u64) -> io::Result<bool> {
        let end = self.written_bytes();
        if self.hashed >= end {
            return Ok(true);
        }
        let mut reader = File::open(self.records.staging_file(self.id))?;
        reader.seek(SeekFrom::Start(self.hashed))?;
        let want = (end - self.hashed).min(budget);
        let mut buf = vec![0u8; CHUNK_SIZE as usize * 8];
        let mut left = want;
        while left > 0 {
            let n = (left as usize).min(buf.len());
            reader.read_exact(&mut buf[..n])?;
            self.hasher.update(&buf[..n]);
            self.hashed += n as u64;
            left -= n as u64;
        }
        Ok(self.hashed >= end)
    }

    /// The whole-file hash, once [`Self::catch_up`] has covered every byte of
    /// a fully written file.
    pub fn hash(&self) -> Option<[u8; 32]> {
        (self.hashed == self.size && self.written == chunk_count(self.size))
            .then(|| *self.hasher.finalize().as_bytes())
    }

    /// Syncs the file and its metadata before placement.
    pub fn sync_all(&self) -> io::Result<()> {
        self.file.sync_all()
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
    let need = (entry.confirmed * CHUNK_SIZE).min(entry.size);
    File::open(records.staging_file(id))
        .and_then(|f| f.metadata())
        .is_ok_and(|m| m.is_file() && m.len() >= need)
}
