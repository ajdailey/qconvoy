//! The message id of each file being sent, kept until the file is landed or
//! fails, so a restarted sender offers the same id again.
//!
//! A record holds the id, the source path and the [`Stamp`] (identity, size
//! and modification time) of the file the id was minted for. A file at the
//! same path with another stamp gets a new id. A record marked landed stays
//! until the source is removed, so a restart after a failed removal retries
//! the removal and sends nothing.

use std::io;
use std::path::{Path, PathBuf};

use log::{info, warn};
use qconvoy_proto::id::MessageId;

use crate::clock::new_id;
use crate::durable::{create_private_dir, remove_unsynced, write_atomic};
use crate::hex;
use crate::records::{encode, field, field_id, read_fields};
use crate::source::{FileId, Stamp};

/// Pending ids by source path, one record file per path; `None` keeps them in
/// memory only.
#[derive(Debug, Clone)]
pub struct Outbox {
    dir: Option<PathBuf>,
}

/// The id of a source and whether it already landed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    /// Message id.
    pub id: MessageId,
    /// The landed name as reported, once the id landed and before the source
    /// is removed.
    pub landed: Option<String>,
}

impl Outbox {
    /// An outbox in `dir`, created if absent; on Unix a created directory is
    /// 0700.
    pub fn open(dir: Option<&Path>) -> io::Result<Outbox> {
        if let Some(d) = dir {
            create_private_dir(d)?;
        }
        Ok(Outbox {
            dir: dir.map(Path::to_path_buf),
        })
    }

    fn record(&self, source: &Path) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        let key = std::path::absolute(source).unwrap_or_else(|_| source.to_path_buf());
        let hash = blake3::hash(key.as_os_str().as_encoded_bytes());
        Some(dir.join(hash.to_hex().get(..32).unwrap_or_default()))
    }

    /// The pending id of `source` when its record holds `stamp`, or a new
    /// id recorded for it.
    pub fn id_for(&self, source: &Path, stamp: &Stamp) -> io::Result<Pending> {
        let Some(record) = self.record(source) else {
            return Ok(Pending {
                id: new_id()?,
                landed: None,
            });
        };
        match read_fields(&record) {
            Ok(Some(fields)) => match parse(&fields) {
                Some((pending, kept)) if kept == *stamp => return Ok(pending),
                Some((pending, _)) => info!(
                    "{}: not the file id {} was minted for; new id",
                    crate::escape::path(source),
                    pending.id
                ),
                None => warn!(
                    "outbox record {} does not parse; replaced",
                    record.display()
                ),
            },
            Ok(None) => {}
            Err(c) => warn!("corrupt outbox record {}; replaced", c.0.display()),
        }
        let pending = Pending {
            id: new_id()?,
            landed: None,
        };
        write(&record, source, &pending, stamp)?;
        Ok(pending)
    }

    /// Marks the id of `source` landed as `name`, for the file `stamp`, until
    /// [`Self::finish`].
    pub fn mark_landed(
        &self,
        source: &Path,
        id: MessageId,
        stamp: &Stamp,
        name: &str,
    ) -> io::Result<()> {
        let Some(record) = self.record(source) else {
            return Ok(());
        };
        let pending = Pending {
            id,
            landed: Some(name.to_string()),
        };
        write(&record, source, &pending, stamp)
    }

    /// Forgets the id of `source` after a final outcome. The directory is not
    /// synced: a record back after a crash offers its id again, and the
    /// receiver answers a landed id "landed earlier".
    pub fn finish(&self, source: &Path) {
        if let Some(record) = self.record(source)
            && let Err(e) = remove_unsynced(&record)
        {
            warn!("cannot remove outbox record {}: {e}", record.display());
        }
    }
}

fn write(record: &Path, source: &Path, pending: &Pending, stamp: &Stamp) -> io::Result<()> {
    let mut fields = vec![
        ("id", pending.id.to_string()),
        ("path", hex::encode(source.as_os_str().as_encoded_bytes())),
        ("file", stamp.file.to_text()),
        ("size", stamp.size.to_string()),
        (
            "modified_ns",
            stamp
                .modified_ns
                .map_or_else(|| "-".into(), |t| t.to_string()),
        ),
    ];
    if let Some(name) = &pending.landed {
        fields.push(("landed", hex::encode(name.as_bytes())));
    }
    write_atomic(record, &encode("outbox", &fields))
}

fn parse(fields: &[(String, String)]) -> Option<(Pending, Stamp)> {
    let modified_ns = match field(fields, "modified_ns")? {
        "-" => None,
        t => Some(t.parse().ok()?),
    };
    let stamp = Stamp {
        file: FileId::parse(field(fields, "file")?)?,
        size: field(fields, "size")?.parse().ok()?,
        modified_ns,
    };
    let landed = match field(fields, "landed") {
        Some(name) => Some(String::from_utf8(hex::decode(name)?).ok()?),
        None => None,
    };
    let pending = Pending {
        id: field_id(fields)?,
        landed,
    };
    Some((pending, stamp))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{identify, stamp};
    use crate::testutil::TempDir;

    // A new file renamed into a path whose id is pending gets a new id, so
    // the receiver never answers it "landed earlier" for the old file.
    #[test]
    fn a_different_file_at_a_pending_path_gets_a_new_id() {
        let dir = TempDir::new("outbox");
        let outbox = Outbox::open(Some(&dir.path().join("outbox"))).unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, b"first").unwrap();
        let first = stamp(&path, identify(&path).unwrap()).unwrap();
        let pending = outbox.id_for(&path, &first).unwrap();
        assert_eq!(outbox.id_for(&path, &first).unwrap(), pending);
        // The first file stays alive, so the second gets another identity.
        std::fs::rename(&path, dir.path().join("kept")).unwrap();
        std::fs::write(&path, b"other").unwrap();
        let second = stamp(&path, identify(&path).unwrap()).unwrap();
        assert_eq!(second.size, first.size);
        let next = outbox.id_for(&path, &second).unwrap();
        assert_ne!(next.id, pending.id);
        assert_eq!(outbox.id_for(&path, &second).unwrap(), next);
    }

    #[test]
    fn a_landed_mark_stays_until_finish() {
        let dir = TempDir::new("outbox");
        let outbox = Outbox::open(Some(&dir.path().join("outbox"))).unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, b"x").unwrap();
        let s = stamp(&path, identify(&path).unwrap()).unwrap();
        let id = outbox.id_for(&path, &s).unwrap().id;
        outbox.mark_landed(&path, id, &s, "a (1).txt").unwrap();
        let reopened = Outbox::open(Some(&dir.path().join("outbox"))).unwrap();
        assert_eq!(
            reopened.id_for(&path, &s).unwrap(),
            Pending {
                id,
                landed: Some("a (1).txt".into())
            }
        );
        reopened.finish(&path);
        let fresh = reopened.id_for(&path, &s).unwrap();
        assert_ne!(fresh.id, id);
        assert_eq!(fresh.landed, None);
    }
}
