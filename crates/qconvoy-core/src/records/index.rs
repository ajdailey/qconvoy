//! The on-disk hash index of landed entries: id to log and offset.
//!
//! Open addressing with linear probing over 32-byte slots, in a sparse file
//! sized at creation (2,097,152 slots, 64 MiB, for the receiver's default cap
//! of 1,000,000). An insert that would fill more than half the slots first
//! doubles the table under the caller's lock; only more ids than the cap
//! reach that. A slot's home is a BLAKE3 hash of the id keyed with random
//! bytes drawn when the index is created, so ids a peer chooses do not build
//! long probe runs. The index is created empty at each start, filled from the
//! logs and never synced; process memory does not grow with its entries,
//! which stay in the file and the OS page cache.
//!
//! | Slot bytes | Field |
//! |---|---|
//! | 0 to 15 | id |
//! | 16 to 19 | hour (u32 LE) |
//! | 20 | generation |
//! | 21 to 28 | offset (u64 LE) |
//! | 29 to 30 | length (u16 LE) |
//! | 31 | 1 when in use, 0 when empty |

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use log::debug;
use qconvoy_proto::id::MessageId;
use zeroize::Zeroizing;

use crate::durable::{open_private, remove_unsynced, rename, tmp_path};
use crate::platform::platform;

const SLOT: u64 = 32;
const BLOCK_SLOTS: u64 = 128;
/// Slots in a new index: 128 KiB.
pub(crate) const MIN_SLOTS: u64 = 4096;

/// Where an entry lies: log `<hour>.<generation>.log`, `len` bytes at
/// `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slot {
    /// The entry's id.
    pub id: MessageId,
    /// The log's hour.
    pub hour: u32,
    /// The log's generation.
    pub generation: u8,
    /// Offset of the entry in the log.
    pub offset: u64,
    /// Length of the entry.
    pub len: u16,
}

/// The index file and its size.
pub(crate) struct Index {
    file: File,
    path: PathBuf,
    key: Zeroizing<[u8; 32]>,
    slots: u64,
    used: u64,
}

impl Index {
    /// Creates an empty index at `path`, replacing any file there, with
    /// [`MIN_SLOTS`] or the power of two at or above `2 x ids` slots,
    /// whichever is larger, so `ids` ids fit without growing.
    pub fn create(path: &Path, ids: u64) -> io::Result<Index> {
        let key = crate::clock::random_key()?;
        let slots = ids
            .checked_mul(2)
            .and_then(u64::checked_next_power_of_two)
            .ok_or_else(|| io::Error::other("landed index too large"))?
            .max(MIN_SLOTS);
        let file = fresh(path, slots)?;
        Ok(Index {
            file,
            path: path.to_path_buf(),
            key,
            slots,
            used: 0,
        })
    }

    /// The number of ids held.
    pub fn len(&self) -> u64 {
        self.used
    }

    /// The slot count.
    #[cfg(test)]
    pub fn slots(&self) -> u64 {
        self.slots
    }

    /// The slot of `id`.
    pub fn get(&self, id: MessageId) -> io::Result<Option<Slot>> {
        Ok(self.table().find(id)?.map(|(_, s)| s))
    }

    /// Adds `slot`, replacing the slot of the same id. Returns true when the
    /// id was not held.
    pub fn insert(&mut self, slot: Slot) -> io::Result<bool> {
        if self.used.saturating_add(1).saturating_mul(2) > self.slots {
            self.grow()?;
        }
        let new = self.table().put(slot)?;
        if new {
            self.used = self.used.saturating_add(1);
        }
        Ok(new)
    }

    /// Adds every slot of `batch` as [`Self::insert`] adds one, in order of
    /// home slot, and empties `batch`. Each table block a batch touches is
    /// read and written once, through the deferred writes of [`Table`]. A
    /// later slot of an id replaces an earlier one, as with `insert`.
    pub fn insert_batch(&mut self, batch: &mut Vec<Slot>) -> io::Result<()> {
        let n = u64::try_from(batch.len()).unwrap_or(u64::MAX);
        while self.used.saturating_add(n).saturating_mul(2) > self.slots {
            self.grow()?;
        }
        let mut t = self.table();
        let mut homed: Vec<(u64, Slot)> = batch.drain(..).map(|s| (t.home(s.id), s)).collect();
        // Stable, so slots of one id keep their order.
        homed.sort_by_key(|(home, _)| *home);
        t.deferred = true;
        let mut added = 0u64;
        for (home, s) in homed {
            if t.put_from(home, s)? {
                added = added.saturating_add(1);
            }
        }
        t.flush()?;
        self.used = self.used.saturating_add(added);
        Ok(())
    }

    /// Removes the slot of `id` when it points into log `hour`.`generation`;
    /// returns true when one was removed.
    pub fn remove(&mut self, id: MessageId, hour: u32, generation: u8) -> io::Result<bool> {
        let mut t = self.table();
        let Some((at, s)) = t.find(id)? else {
            return Ok(false);
        };
        if (s.hour, s.generation) != (hour, generation) {
            return Ok(false);
        }
        t.delete(at)?;
        self.used = self.used.saturating_sub(1);
        Ok(true)
    }

    /// Doubles the slot count: every slot goes into a new file, which then
    /// replaces the index by rename. The old handle closes first, since
    /// Windows refuses a rename over an open file.
    fn grow(&mut self) -> io::Result<()> {
        let slots = self
            .slots
            .checked_mul(2)
            .ok_or_else(|| io::Error::other("landed index full"))?;
        let tmp = tmp_path(&self.path);
        let file = fresh(&tmp, slots)?;
        {
            let mut next = Table::new(&file, slots, &self.key);
            let mut old = self.table();
            for i in 0..self.slots {
                if let Some(s) = old.read(i)? {
                    next.put(s)?;
                }
            }
        }
        self.file = file;
        self.slots = slots;
        rename(&tmp, &self.path)
    }

    fn table(&self) -> Table<'_> {
        Table::new(&self.file, self.slots, &self.key)
    }
}

impl Drop for Index {
    fn drop(&mut self) {
        let _ = remove_unsynced(&self.path);
    }
}

/// An empty sparse file of `slots` slots at `path`, replacing any file
/// there. Where the file system has no sparse files, the file is allocated.
fn fresh(path: &Path, slots: u64) -> io::Result<File> {
    remove_unsynced(path)?;
    let file = open_private(path)?;
    if let Err(e) = platform().set_sparse(&file) {
        debug!("landed index {} not sparse: {e}", path.display());
    }
    let len = slots
        .checked_mul(SLOT)
        .ok_or_else(|| io::Error::other("landed index too large"))?;
    file.set_len(len)?;
    Ok(file)
}

/// Slot operations through positional reads and writes, keeping the last
/// block read for the probes that follow. With `deferred` set, a write
/// changes only that block, written when another block is read or on
/// [`Table::flush`].
struct Table<'a> {
    file: &'a File,
    mask: u64,
    key: &'a [u8; 32],
    block: Option<(u64, Vec<u8>)>,
    deferred: bool,
    dirty: bool,
}

impl<'a> Table<'a> {
    fn new(file: &'a File, slots: u64, key: &'a [u8; 32]) -> Table<'a> {
        Table {
            file,
            mask: slots.saturating_sub(1),
            key,
            block: None,
            deferred: false,
            dirty: false,
        }
    }

    fn home(&self, id: MessageId) -> u64 {
        let h = blake3::keyed_hash(self.key, &id.0);
        let mut first = [0u8; 8];
        if let Some(b) = h.as_bytes().get(..8) {
            first.copy_from_slice(b);
        }
        u64::from_le_bytes(first) & self.mask
    }

    fn next(&self, i: u64) -> u64 {
        i.wrapping_add(1) & self.mask
    }

    /// The slot number and slot of `id`.
    fn find(&mut self, id: MessageId) -> io::Result<Option<(u64, Slot)>> {
        let mut i = self.home(id);
        for _ in 0..=self.mask {
            match self.read(i)? {
                None => return Ok(None),
                Some(s) if s.id == id => return Ok(Some((i, s))),
                Some(_) => i = self.next(i),
            }
        }
        Ok(None)
    }

    /// Writes `slot` over the slot of its id or into the first empty slot of
    /// its probe run; true when the id was not held.
    fn put(&mut self, slot: Slot) -> io::Result<bool> {
        self.put_from(self.home(slot.id), slot)
    }

    /// [`Self::put`] with the home slot computed.
    fn put_from(&mut self, home: u64, slot: Slot) -> io::Result<bool> {
        let mut i = home;
        for _ in 0..=self.mask {
            match self.read(i)? {
                None => {
                    self.write(i, Some(slot))?;
                    return Ok(true);
                }
                Some(s) if s.id == slot.id => {
                    self.write(i, Some(slot))?;
                    return Ok(false);
                }
                Some(_) => i = self.next(i),
            }
        }
        Err(io::Error::other("landed index full"))
    }

    /// Empties slot `at` by backward-shift deletion: each later slot of the
    /// run whose home allows it moves back into the gap, so every remaining
    /// id stays reachable from its home without a tombstone.
    fn delete(&mut self, mut at: u64) -> io::Result<()> {
        let mut j = at;
        for _ in 0..=self.mask {
            j = self.next(j);
            let Some(s) = self.read(j)? else {
                break;
            };
            let home = self.home(s.id);
            // The slot stays when its home lies cyclically in (at, j].
            let stays = if at <= j {
                at < home && home <= j
            } else {
                at < home || home <= j
            };
            if !stays {
                self.write(at, Some(s))?;
                at = j;
            }
        }
        self.write(at, None)
    }

    /// Makes `block` the cached block, writing a changed one first.
    fn load(&mut self, block: u64) -> io::Result<()> {
        if self.block.as_ref().is_some_and(|(b, _)| *b == block) {
            return Ok(());
        }
        self.flush()?;
        let slots = BLOCK_SLOTS.min(self.mask.saturating_add(1));
        let mut bytes = vec![0u8; usize::try_from(slots.saturating_mul(SLOT)).unwrap_or(0)];
        platform().read_at(self.file, &mut bytes, block_offset(block))?;
        self.block = Some((block, bytes));
        Ok(())
    }

    /// Writes the cached block when a deferred write changed it.
    fn flush(&mut self) -> io::Result<()> {
        if let Some((block, bytes)) = self.block.as_ref().filter(|_| self.dirty) {
            platform().write_at(self.file, bytes, block_offset(*block))?;
        }
        self.dirty = false;
        Ok(())
    }

    fn read(&mut self, i: u64) -> io::Result<Option<Slot>> {
        self.load(i / BLOCK_SLOTS)?;
        let start = slot_start(i);
        let bytes = self
            .block
            .as_ref()
            .and_then(|(_, b)| b.get(start..start.saturating_add(32)))
            .and_then(|b| <&[u8; 32]>::try_from(b).ok())
            .ok_or_else(|| io::Error::other("landed index slot out of range"))?;
        Ok(decode(bytes))
    }

    fn write(&mut self, i: u64, slot: Option<Slot>) -> io::Result<()> {
        let bytes = slot.map_or([0u8; 32], |s| encode(&s));
        if self.deferred {
            self.load(i / BLOCK_SLOTS)?;
            self.dirty = true;
        } else {
            platform().write_at(self.file, &bytes, i.saturating_mul(SLOT))?;
        }
        let start = slot_start(i);
        if let Some((b, cached)) = self.block.as_mut()
            && *b == i / BLOCK_SLOTS
            && let Some(dst) = cached.get_mut(start..start.saturating_add(32))
        {
            dst.copy_from_slice(&bytes);
        }
        Ok(())
    }
}

/// Offset of `block` in the file.
fn block_offset(block: u64) -> u64 {
    block.saturating_mul(BLOCK_SLOTS).saturating_mul(SLOT)
}

/// Offset of slot `i` within its block.
fn slot_start(i: u64) -> usize {
    usize::try_from((i % BLOCK_SLOTS).saturating_mul(SLOT)).unwrap_or(usize::MAX)
}

fn encode(s: &Slot) -> [u8; 32] {
    let mut b = [0u8; 32];
    let fields: [&[u8]; 5] = [
        &s.id.0,
        &s.hour.to_le_bytes(),
        &[s.generation],
        &s.offset.to_le_bytes(),
        &s.len.to_le_bytes(),
    ];
    let mut at = 0usize;
    for f in fields {
        let end = at.saturating_add(f.len());
        if let Some(dst) = b.get_mut(at..end) {
            dst.copy_from_slice(f);
        }
        at = end;
    }
    if let Some(used) = b.last_mut() {
        *used = 1;
    }
    b
}

fn decode(b: &[u8; 32]) -> Option<Slot> {
    if b.last() != Some(&1) {
        return None;
    }
    let mut at = 0usize;
    let mut take = |n: usize| {
        let end = at.saturating_add(n);
        let field = b.get(at..end);
        at = end;
        field
    };
    Some(Slot {
        id: MessageId(take(16)?.try_into().ok()?),
        hour: u32::from_le_bytes(take(4)?.try_into().ok()?),
        generation: *take(1)?.first()?,
        offset: u64::from_le_bytes(take(8)?.try_into().ok()?),
        len: u16::from_le_bytes(take(2)?.try_into().ok()?),
    })
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
