//! Landed records in append-only logs ([`landed`]); resume and landing
//! records one small file per id.
//!
//! A resume or landing record is UTF-8 text: a header line, `key=value` lines
//! and a final `check=` line holding the BLAKE3 hash of every byte before it.
//! It is replaced through [`crate::durable::write_atomic`], so a crash leaves
//! the previous record or the new one; a `.tmp` file left by a crash is
//! ignored and removed by [`Records::prune`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use log::warn;
use qconvoy_proto::id::MessageId;

use crate::durable::{create_private_dir, read_capped, remove, remove_unsynced, write_atomic};
use crate::hex;
use crate::source::FileId;
use crate::staging::StagedFile;

pub(crate) mod entry;
mod index;
mod landed;
pub(crate) mod scan;

use landed::LandedLog;

const HEADER: &str = "qconvoy-record-v2";
const MAX_RECORD: u64 = 4096;

/// The landed record of an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandedEntry {
    /// Message id.
    pub id: MessageId,
    /// File size.
    pub size: u64,
    /// Name in the landing directory.
    pub landed_name: String,
    /// Landing time, milliseconds since the Unix epoch.
    pub landed_ms: u64,
}

/// The resume record of a staged id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeEntry {
    /// Message id.
    pub id: MessageId,
    /// Offered file size.
    pub size: u64,
    /// Offered name as received.
    pub offered_name: Vec<u8>,
    /// Chunks synced and recorded.
    pub confirmed: u64,
    /// Time of the most recent chunk received, milliseconds since the Unix epoch.
    pub touched_ms: u64,
}

/// A landing past hash verification and the staging sync, written before the
/// file is placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntentEntry {
    /// Message id.
    pub id: MessageId,
    /// File size.
    pub size: u64,
    /// Chosen name in the landing directory.
    pub landed_name: String,
    /// Landed name before collision handling, the base for another candidate.
    pub base_name: String,
    /// BLAKE3 hash of the file, verified against `DIGEST`.
    pub hash: [u8; 32],
    /// The staging file when its hash verified.
    pub staged: StagedFile,
}

/// A record file whose check line does not match or whose fields do not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Corrupt(pub PathBuf);

/// The record directories under a staging directory. Clones share one landed
/// store and its index.
#[derive(Clone)]
pub struct Records {
    staging: PathBuf,
    landed: Arc<LandedLog>,
    /// File name of this store's index under `records/`.
    index_name: String,
}

impl std::fmt::Debug for Records {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Records")
            .field("staging", &self.staging)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Landed,
    Resume,
    Landing,
}

impl Kind {
    fn dir(self) -> &'static str {
        match self {
            Kind::Landed => "landed",
            Kind::Resume => "resume",
            Kind::Landing => "landing",
        }
    }
}

impl Records {
    /// Opens or creates the staging directory and the record directories
    /// under it; on Unix a created directory is 0700. Reads every landed log
    /// into a new index `records/landed-<random>.index` sized for
    /// `max_landed` ids, removed when the last clone drops; logs are not
    /// changed. A receiver opens its records only while it holds the staging
    /// lock.
    pub fn open(staging: &Path, max_landed: usize) -> io::Result<Records> {
        for kind in [Kind::Landed, Kind::Resume, Kind::Landing] {
            create_private_dir(&staging.join("records").join(kind.dir()))?;
        }
        let tag = crate::clock::random_key()?;
        let index_name = format!("landed-{}.index", hex::encode(tag.get(..8).unwrap_or(&[])));
        let records_dir = staging.join("records");
        let cap = u64::try_from(max_landed).unwrap_or(u64::MAX);
        let landed = LandedLog::open(&records_dir, &records_dir.join(&index_name), cap)?;
        Ok(Records {
            staging: staging.to_path_buf(),
            landed: Arc::new(landed),
            index_name,
        })
    }

    /// The number of landed ids held: those read by [`Self::open`], plus
    /// those written since, less those pruned.
    pub fn landed_count(&self) -> usize {
        self.landed.count()
    }

    /// The staging directory.
    pub fn staging_dir(&self) -> &Path {
        &self.staging
    }

    /// The staging file of `id`.
    pub fn staging_file(&self, id: MessageId) -> PathBuf {
        self.staging.join(format!("{id}.part"))
    }

    /// The record directories: `records` and each kind under it.
    pub fn dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.staging.join("records")];
        dirs.extend([Kind::Landed, Kind::Resume, Kind::Landing].map(|k| self.dir(k)));
        dirs
    }

    fn dir(&self, kind: Kind) -> PathBuf {
        self.staging.join("records").join(kind.dir())
    }

    fn path(&self, kind: Kind, id: MessageId) -> PathBuf {
        self.dir(kind).join(id.to_string())
    }

    /// The landed record of `id`.
    pub fn landed(&self, id: MessageId) -> Result<Option<LandedEntry>, Corrupt> {
        self.landed_with_hash(id).map(|e| e.map(|(entry, _)| entry))
    }

    /// The landed record of `id` and the file's BLAKE3 hash it holds.
    pub fn landed_with_hash(
        &self,
        id: MessageId,
    ) -> Result<Option<(LandedEntry, [u8; 32])>, Corrupt> {
        self.landed.get(id)
    }

    /// Appends the landed record with the file's BLAKE3 `hash` and syncs it;
    /// a lookup finds it once this returns. A name over 255 bytes is
    /// `InvalidInput`.
    pub fn put_landed(&self, e: &LandedEntry, hash: &[u8; 32]) -> io::Result<()> {
        self.landed.put(e, hash)
    }

    /// The resume record of `id`. A corrupt record is removed with its staging
    /// file and reads as absent.
    pub fn resume(&self, id: MessageId) -> Option<ResumeEntry> {
        let path = self.path(Kind::Resume, id);
        let fields = match read_fields(&path) {
            Ok(Some(fields)) => fields,
            Ok(None) => return None,
            Err(Corrupt(p)) => {
                warn!("discarding corrupt resume record {}", p.display());
                self.discard(id);
                return None;
            }
        };
        let entry = (|| {
            Some(ResumeEntry {
                id: field_id(&fields)?,
                size: field(&fields, "size")?.parse().ok()?,
                offered_name: hex::decode(field(&fields, "name")?)?,
                confirmed: field(&fields, "confirmed")?.parse().ok()?,
                touched_ms: field(&fields, "touched_ms")?.parse().ok()?,
            })
        })();
        match entry {
            Some(e) if e.id == id => Some(e),
            _ => {
                warn!("discarding corrupt resume record {}", path.display());
                self.discard(id);
                None
            }
        }
    }

    /// Writes the resume record durably.
    pub fn put_resume(&self, e: &ResumeEntry) -> io::Result<()> {
        let fields = [
            ("id", e.id.to_string()),
            ("size", e.size.to_string()),
            ("name", hex::encode(&e.offered_name)),
            ("confirmed", e.confirmed.to_string()),
            ("touched_ms", e.touched_ms.to_string()),
        ];
        write_atomic(&self.path(Kind::Resume, e.id), &encode("resume", &fields))
    }

    /// Removes the staging file and the resume record of `id`. Failures are
    /// logged; [`Self::prune`] retries them.
    pub fn discard(&self, id: MessageId) {
        for path in [self.staging_file(id), self.path(Kind::Resume, id)] {
            if let Err(e) = remove(&path) {
                warn!("cannot remove {}: {e}", path.display());
            }
        }
    }

    /// Removes the staging file and the resume record of `id` once its landed
    /// record is written. The resume record's directory is not synced: a
    /// record back after a crash is ignored at `OFFER`, where the landed
    /// record answers first, and removed by recovery or [`Self::prune`].
    pub fn discard_landed(&self, id: MessageId) {
        let staging = self.staging_file(id);
        if let Err(e) = remove(&staging) {
            warn!("cannot remove {}: {e}", staging.display());
        }
        let resume = self.path(Kind::Resume, id);
        if let Err(e) = remove_unsynced(&resume) {
            warn!("cannot remove {}: {e}", resume.display());
        }
    }

    /// Writes the landing record durably.
    pub fn put_intent(&self, e: &IntentEntry) -> io::Result<()> {
        let fields = [
            ("id", e.id.to_string()),
            ("size", e.size.to_string()),
            ("name", e.landed_name.clone()),
            ("base", e.base_name.clone()),
            ("hash", hex::encode(&e.hash)),
            ("staged", e.staged.file.to_text()),
            ("staged_len", e.staged.len.to_string()),
        ];
        write_atomic(&self.path(Kind::Landing, e.id), &encode("landing", &fields))
    }

    /// True when a landing record of `id` exists, readable or not.
    pub fn has_intent(&self, id: MessageId) -> bool {
        self.path(Kind::Landing, id).symlink_metadata().is_ok()
    }

    /// Removes the landing record of `id`.
    pub fn remove_intent(&self, id: MessageId) -> io::Result<()> {
        remove(&self.path(Kind::Landing, id))
    }

    /// Removes the landing record of `id` once its landed record is written,
    /// without syncing the directory: recovery removes a record back after a
    /// crash.
    pub fn remove_landed_intent(&self, id: MessageId) -> io::Result<()> {
        remove_unsynced(&self.path(Kind::Landing, id))
    }

    /// Every landing record; corrupt ones are reported and skipped.
    pub fn intents(&self) -> Vec<Result<IntentEntry, Corrupt>> {
        self.ids(Kind::Landing)
            .into_iter()
            .filter_map(|id| {
                let path = self.path(Kind::Landing, id);
                let fields = match read_fields(&path) {
                    Ok(Some(f)) => f,
                    Ok(None) => return None,
                    Err(c) => return Some(Err(c)),
                };
                let entry = (|| {
                    Some(IntentEntry {
                        id: field_id(&fields)?,
                        size: field(&fields, "size")?.parse().ok()?,
                        landed_name: field(&fields, "name")?.to_string(),
                        base_name: field(&fields, "base")?.to_string(),
                        hash: field_hash(&fields)?,
                        staged: StagedFile {
                            file: FileId::parse(field(&fields, "staged")?)?,
                            len: field(&fields, "staged_len")?.parse().ok()?,
                        },
                    })
                })();
                Some(entry.filter(|e| e.id == id).ok_or(Corrupt(path)))
            })
            .collect()
    }

    fn ids(&self, kind: Kind) -> Vec<MessageId> {
        let Ok(read) = fs::read_dir(self.dir(kind)) else {
            return Vec::new();
        };
        read.filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().to_str().and_then(parse_id))
            .collect()
    }

    /// Deletes each landed log whose hour ended, and whose latest landing
    /// time passed, more than `landed_ms_kept` ago; removes resume records
    /// and staging files not touched for `resume_ms_kept`, staging files with
    /// no resume record, `.tmp` files, the index files of other stores, and
    /// one-file landed records of an earlier layout. Ids in `active` are
    /// skipped. Stops early once `canceled` returns true, checked before each
    /// log and each record. Returns the landed and resume records removed.
    pub fn prune(
        &self,
        now_ms: u64,
        landed_ms_kept: u64,
        resume_ms_kept: u64,
        active: &dyn Fn(MessageId) -> bool,
        canceled: &dyn Fn() -> bool,
    ) -> usize {
        let mut removed = self.landed.prune(now_ms, landed_ms_kept, canceled);
        for id in self.ids(Kind::Resume) {
            if canceled() {
                return removed;
            }
            if active(id) {
                continue;
            }
            if let Some(e) = self.resume(id)
                && now_ms.saturating_sub(e.touched_ms) > resume_ms_kept
            {
                self.discard(id);
                removed = removed.saturating_add(1);
            }
        }
        self.remove_strays(active, canceled);
        removed
    }

    fn remove_strays(&self, active: &dyn Fn(MessageId) -> bool, canceled: &dyn Fn() -> bool) {
        let records = self.staging.join("records");
        let mut dirs = vec![self.staging.clone(), records.clone()];
        dirs.extend([Kind::Landed, Kind::Resume, Kind::Landing].map(|k| self.dir(k)));
        for dir in dirs {
            let Ok(read) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in read.filter_map(|e| e.ok()) {
                if canceled() {
                    return;
                }
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                let path = entry.path();
                let removed = if dir == records {
                    // Unsynced: an index file back after a crash is removed again.
                    let other_index = name.starts_with("landed-")
                        && (name.ends_with(".index") || name.ends_with(".index.tmp"))
                        && !name.starts_with(&self.index_name);
                    other_index.then(|| remove_unsynced(&path))
                } else if dir == self.dir(Kind::Landed) && parse_id(name).is_some() {
                    // A record of the one-file-per-id layout, which no lookup
                    // reads. Unsynced, as above.
                    Some(remove_unsynced(&path))
                } else if let Some(stem) = name.strip_suffix(".part") {
                    parse_id(stem)
                        .is_some_and(|id| !active(id) && !self.path(Kind::Resume, id).exists())
                        .then(|| remove(&path))
                } else {
                    name.ends_with(".tmp").then(|| remove(&path))
                };
                if let Some(Err(e)) = removed {
                    warn!("cannot remove {}: {e}", path.display());
                }
            }
        }
    }
}

/// The landed record of `id` and its hash, read from the logs under
/// `staging` without an index and without changing a file: for a process
/// other than the receiver, which may be appending.
pub fn landed_in(
    staging: &Path,
    id: MessageId,
) -> Result<Option<(LandedEntry, [u8; 32])>, Corrupt> {
    landed::read_entry(&staging.join("records"), id)
}

/// Parses the hyphenated UUID form of a message id.
pub fn parse_id(text: &str) -> Option<MessageId> {
    if text.len() != 36 {
        return None;
    }
    let digits: String = text.chars().filter(|&c| c != '-').collect();
    let bytes = hex::decode(&digits)?;
    let id = MessageId(bytes.try_into().ok()?);
    (id.to_string() == text).then_some(id)
}

pub(crate) fn encode(kind: &str, fields: &[(&str, String)]) -> Vec<u8> {
    let mut text = format!("{HEADER} {kind}\n");
    for (k, v) in fields {
        text.push_str(&format!("{k}={v}\n"));
    }
    let check = blake3::hash(text.as_bytes());
    text.push_str(&format!("check={}\n", check.to_hex()));
    text.into_bytes()
}

pub(crate) fn read_fields(path: &Path) -> Result<Option<Vec<(String, String)>>, Corrupt> {
    let bytes = match read_capped(path, MAX_RECORD) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Corrupt(path.to_path_buf())),
    };
    decode(&bytes)
        .map(Some)
        .ok_or_else(|| Corrupt(path.to_path_buf()))
}

pub(crate) fn decode(bytes: &[u8]) -> Option<Vec<(String, String)>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let body_end = text.trim_end_matches('\n').rfind('\n')?.checked_add(1)?;
    let (body, last) = text.split_at(body_end);
    let check = last.strip_prefix("check=")?.trim_end_matches('\n');
    if blake3::hash(body.as_bytes()).to_hex().as_str() != check {
        return None;
    }
    // Split on LF alone, as `encode` writes: `lines` would also drop a CR
    // before each LF.
    let mut lines = body.strip_suffix('\n')?.split('\n');
    lines.next()?.strip_prefix(HEADER)?;
    lines
        .map(|l| {
            l.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
        })
        .collect()
}

pub(crate) fn field<'a>(fields: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

pub(crate) fn field_id(fields: &[(String, String)]) -> Option<MessageId> {
    parse_id(field(fields, "id")?)
}

fn field_hash(fields: &[(String, String)]) -> Option<[u8; 32]> {
    hex::decode(field(fields, "hash")?)?.try_into().ok()
}

#[cfg(test)]
#[path = "records_tests.rs"]
mod tests;
