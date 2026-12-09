//! Landed entries: an append-only log per hour of id time under
//! `records/landed/`, and the hash index that finds an id's entry.
//!
//! A log is `<hour>.<generation>.log`, where `<hour>` is the id's timestamp
//! divided by one hour. [`LandedLog::open`] reads every log into a new, empty
//! index and changes no log, so a crash or a restore never leaves the index
//! stale. Only the landing thread appends.
//!
//! | Log state at start | Effect |
//! |---|---|
//! | bytes that are no entry after the last valid entry | an append cut short: WARN; the next append to the log first truncates it to the last valid entry |
//! | bytes that are no entry before a valid entry, or an entry of another hour | damaged: ERROR, kept unchanged; appends for the hour go to the next generation; an id of the hour without an entry answers [`Corrupt`] until pruning deletes the log |
//!
//! Both locks are held across I/O, as recorded exceptions to "no lock across
//! I/O": `logs` across an append and its sync, taken only by the landing
//! thread and pruning; `lookup` across index block reads and slot writes,
//! whose read side a lookup takes. Lock order: `logs`, then `lookup`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::UNIX_EPOCH;

use log::{error, warn};
use qconvoy_proto::id::MessageId;

use super::entry::{MAX_ENTRY, decode, encode};
use super::index::{Index, Slot};
use super::scan::{Found, scan};
use super::{Corrupt, LandedEntry};
use crate::durable::{open_private, remove, sync_parent};
use crate::platform::platform;

const HOUR_MS: u64 = 3_600_000;
/// Slots gathered at start before they are indexed together: 2 MiB.
const BATCH: usize = 65_536;

/// The landed logs under one record directory and their index.
pub(crate) struct LandedLog {
    dir: PathBuf,
    logs: Mutex<BTreeMap<(u32, u8), Summary>>,
    lookup: RwLock<Lookup>,
}

struct Lookup {
    index: Index,
    /// Hours with a damaged log.
    damaged: BTreeSet<u32>,
}

/// One log, as the appends and pruning need it.
#[derive(Debug, Clone, Copy)]
struct Summary {
    /// End of the last valid entry: where the next append goes.
    end: u64,
    /// Bytes past `end` that the next append truncates.
    torn: bool,
    /// Latest landing time in the log; for a damaged log, also its
    /// modification time.
    newest_ms: u64,
    damaged: bool,
}

impl LandedLog {
    /// Reads every log under `records/landed/` and indexes its entries in a
    /// new file `index`, replacing any file there, sized for `cap` ids or
    /// the fewest the logs can hold, whichever is more.
    pub fn open(records: &Path, index: &Path, cap: u64) -> io::Result<LandedLog> {
        let dir = records.join("landed");
        let mut names: Vec<(u32, u8)> = Vec::new();
        let mut bytes = 0u64;
        for e in fs::read_dir(&dir)?.filter_map(|e| e.ok()) {
            if let Some(name) = e.file_name().to_str().and_then(parse_log_name) {
                names.push(name);
                bytes = bytes.saturating_add(e.metadata().map_or(0, |m| m.len()));
            }
        }
        names.sort_unstable();
        // Logs kept from a higher cap hold at least this many entries.
        let fewest = bytes
            .checked_div(u64::try_from(MAX_ENTRY).unwrap_or(1))
            .unwrap_or(0);
        let mut index = Index::create(index, cap.max(fewest))?;
        let mut logs = BTreeMap::new();
        let mut damaged = BTreeSet::new();
        let mut batch = Vec::with_capacity(BATCH);
        for (hour, generation) in names {
            let path = dir.join(log_name(hour, generation));
            let s = load(&path, hour, generation, &mut index, &mut batch)?;
            if s.damaged {
                error!(
                    "landed log {} is damaged; an id of its hour that it does not hold is \
                     refused ID_CONFLICT until the log expires",
                    path.display()
                );
                damaged.insert(hour);
            } else if s.torn {
                warn!(
                    "landed log {}: an entry cut short at the end, removed at the next append",
                    path.display()
                );
            }
            logs.insert((hour, generation), s);
        }
        index.insert_batch(&mut batch)?;
        Ok(LandedLog {
            dir,
            logs: Mutex::new(logs),
            lookup: RwLock::new(Lookup { index, damaged }),
        })
    }

    /// The number of ids held.
    pub fn count(&self) -> usize {
        usize::try_from(self.read().index.len()).unwrap_or(usize::MAX)
    }

    /// The entry of `id` and the file's hash. An index read that fails, an
    /// entry that fails its check, and an id of a damaged hour without an
    /// entry are [`Corrupt`].
    pub fn get(&self, id: MessageId) -> Result<Option<(LandedEntry, [u8; 32])>, Corrupt> {
        let hour = hour_of(id);
        let (slot, damaged) = {
            let l = self.read();
            (l.index.get(id), l.damaged.contains(&hour))
        };
        let slot = slot.map_err(|e| {
            error!("landed index read failed: {e}");
            Corrupt(self.dir.clone())
        })?;
        let Some(slot) = slot else {
            return if damaged {
                Err(Corrupt(self.path(hour, 0)))
            } else {
                Ok(None)
            };
        };
        let path = self.path(slot.hour, slot.generation);
        let mut bytes = vec![0u8; usize::from(slot.len)];
        let read = platform()
            .open_no_follow(&path)
            .and_then(|f| platform().read_at(&f, &mut bytes, slot.offset));
        match read.ok().and_then(|()| decode(&bytes)) {
            Some((entry, hash, n)) if entry.id == id && n == bytes.len() => Ok(Some((entry, hash))),
            _ => Err(Corrupt(path)),
        }
    }

    /// Appends the entry of `e` and syncs the log, and the directory when the
    /// log is new, then indexes it.
    pub fn put(&self, e: &LandedEntry, hash: &[u8; 32]) -> io::Result<()> {
        let bytes = encode(e, hash).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "landed name over 255 bytes")
        })?;
        let hour = hour_of(e.id);
        let mut logs = self.logs();
        let generation = append_generation(&logs, hour)?;
        let known = logs.get(&(hour, generation)).copied();
        let path = self.path(hour, generation);
        let file = open_private(&path)?;
        let offset = known.map_or(0, |s| s.end);
        if known.is_some_and(|s| s.torn) {
            file.set_len(offset)?;
        }
        let end = offset
            .checked_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX))
            .ok_or_else(|| io::Error::other("landed log too long"))?;
        if let Err(err) = platform()
            .write_at(&file, &bytes, offset)
            .and_then(|()| file.sync_all())
        {
            // The next append writes over what this one left.
            let _ = file.set_len(offset);
            return Err(err);
        }
        drop(file);
        if known.is_none() {
            sync_parent(&path)?;
        }
        logs.insert(
            (hour, generation),
            Summary {
                end,
                torn: false,
                newest_ms: known.map_or(0, |s| s.newest_ms).max(e.landed_ms),
                damaged: false,
            },
        );
        self.write().index.insert(Slot {
            id: e.id,
            hour,
            generation,
            offset,
            len: u16::try_from(bytes.len()).unwrap_or(u16::MAX),
        })?;
        Ok(())
    }

    /// Deletes each log whose hour ended, and whose latest landing time
    /// passed, more than `kept` ms before `now_ms`, after removing its ids
    /// from the index. Stops once `canceled` returns true, checked before
    /// each log. Returns the ids removed.
    pub fn prune(&self, now_ms: u64, kept: u64, canceled: &dyn Fn() -> bool) -> usize {
        let old = |ms: u64| now_ms.saturating_sub(ms) > kept;
        let mut logs = self.logs();
        let expired: Vec<(u32, u8)> = logs
            .iter()
            .filter(|((hour, _), s)| old(last_ms_of(*hour)) && old(s.newest_ms))
            .map(|(k, _)| *k)
            .collect();
        let mut removed = 0usize;
        for (hour, generation) in expired {
            if canceled() {
                break;
            }
            let path = self.path(hour, generation);
            match self.unindex(&path, hour, generation) {
                Ok(n) => removed = removed.saturating_add(n),
                Err(e) => {
                    warn!("cannot prune landed log {}: {e}", path.display());
                    continue;
                }
            }
            if let Err(e) = remove(&path) {
                warn!("cannot remove landed log {}: {e}", path.display());
                continue;
            }
            logs.remove(&(hour, generation));
            if !logs.iter().any(|((h, _), s)| *h == hour && s.damaged) {
                self.write().damaged.remove(&hour);
            }
        }
        removed
    }

    /// Removes the index slots that point into one log; returns how many.
    fn unindex(&self, path: &Path, hour: u32, generation: u8) -> io::Result<usize> {
        let file = match platform().open_no_follow(path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e),
        };
        let mut removed = 0usize;
        scan(io::BufReader::new(file), &mut |f: Found| {
            if self.write().index.remove(f.entry.id, hour, generation)? {
                removed = removed.saturating_add(1);
            }
            Ok(())
        })?;
        Ok(removed)
    }

    /// The number of logs and damaged hours held in memory.
    #[cfg(test)]
    pub fn memory_items(&self) -> usize {
        self.logs().len().saturating_add(self.read().damaged.len())
    }

    fn path(&self, hour: u32, generation: u8) -> PathBuf {
        self.dir.join(log_name(hour, generation))
    }

    fn logs(&self) -> MutexGuard<'_, BTreeMap<(u32, u8), Summary>> {
        self.logs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self) -> RwLockReadGuard<'_, Lookup> {
        self.lookup.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, Lookup> {
        self.lookup.write().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reads the entry of `id` from the logs under `records/landed/` without an
/// index or a change to any file, for a process other than the receiver.
pub(crate) fn read_entry(
    records: &Path,
    id: MessageId,
) -> Result<Option<(LandedEntry, [u8; 32])>, Corrupt> {
    let dir = records.join("landed");
    let hour = hour_of(id);
    let mut found = None;
    let mut damaged = None;
    for generation in 0..=u8::MAX {
        let path = dir.join(log_name(hour, generation));
        let file = match platform().open_no_follow(&path) {
            Ok(f) => f,
            // Pruning can delete a generation before a later one.
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err(Corrupt(path)),
        };
        let outcome = scan(io::BufReader::new(file), &mut |f: Found| {
            if f.entry.id == id {
                found = Some((f.entry, f.hash));
            }
            Ok(())
        })
        .map_err(|_| Corrupt(path.clone()))?;
        if outcome.damaged {
            damaged.get_or_insert(path);
        }
    }
    match (found, damaged) {
        (None, Some(path)) => Err(Corrupt(path)),
        (found, _) => Ok(found),
    }
}

/// Scans one log at start, adding each entry of its hour to `batch` and
/// indexing the batch once it holds [`BATCH`] slots.
fn load(
    path: &Path,
    hour: u32,
    generation: u8,
    index: &mut Index,
    batch: &mut Vec<Slot>,
) -> io::Result<Summary> {
    let file = platform().open_no_follow(path)?;
    let modified_ms = modified_ms(&file);
    let mut newest_ms = 0u64;
    let mut misfiled = false;
    let outcome = scan(io::BufReader::new(file), &mut |f: Found| {
        if hour_of(f.entry.id) != hour {
            misfiled = true;
            return Ok(());
        }
        newest_ms = newest_ms.max(f.entry.landed_ms);
        batch.push(Slot {
            id: f.entry.id,
            hour,
            generation,
            offset: f.offset,
            len: f.len,
        });
        if batch.len() >= BATCH {
            index.insert_batch(batch)?;
        }
        Ok(())
    })?;
    let damaged = outcome.damaged || misfiled;
    Ok(Summary {
        end: outcome.valid_end,
        torn: outcome.torn(),
        newest_ms: if damaged {
            newest_ms.max(modified_ms)
        } else {
            newest_ms
        },
        damaged,
    })
}

/// The generation the next entry of `hour` goes to: the highest one held,
/// or the one after it when that log is damaged.
fn append_generation(logs: &BTreeMap<(u32, u8), Summary>, hour: u32) -> io::Result<u8> {
    match logs.range((hour, 0)..=(hour, u8::MAX)).next_back() {
        None => Ok(0),
        Some(((_, g), s)) if s.damaged => g
            .checked_add(1)
            .ok_or_else(|| io::Error::other("every landed log generation of the hour is damaged")),
        Some(((_, g), _)) => Ok(*g),
    }
}

/// The hour of an id's timestamp.
fn hour_of(id: MessageId) -> u32 {
    u32::try_from(id.unix_ms().checked_div(HOUR_MS).unwrap_or(0)).unwrap_or(u32::MAX)
}

/// The last millisecond of `hour`.
fn last_ms_of(hour: u32) -> u64 {
    u64::from(hour)
        .saturating_add(1)
        .saturating_mul(HOUR_MS)
        .saturating_sub(1)
}

fn modified_ms(file: &File) -> u64 {
    file.metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn log_name(hour: u32, generation: u8) -> String {
    format!("{hour}.{generation}.log")
}

/// The hour and generation of a log name in the form [`log_name`] writes.
fn parse_log_name(name: &str) -> Option<(u32, u8)> {
    let (hour, generation) = name.strip_suffix(".log")?.split_once('.')?;
    let parsed = (hour.parse().ok()?, generation.parse().ok()?);
    (log_name(parsed.0, parsed.1) == name).then_some(parsed)
}

#[cfg(test)]
#[path = "landed_tests.rs"]
mod tests;
