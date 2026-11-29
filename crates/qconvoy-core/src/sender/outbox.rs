//! The message id of each file being sent, kept until the file is landed or
//! fails, so a restarted sender offers the same id again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use log::warn;
use qconvoy_proto::id::MessageId;

use crate::clock::new_id;
use crate::durable::{remove, write_atomic};
use crate::hex;
use crate::records::{encode, field_id, read_fields};

/// Pending ids by source path, one record file per path; `None` keeps them in
/// memory only.
#[derive(Debug, Clone)]
pub struct Outbox {
    dir: Option<PathBuf>,
}

impl Outbox {
    /// An outbox in `dir`, created if absent.
    pub fn open(dir: Option<&Path>) -> io::Result<Outbox> {
        if let Some(d) = dir {
            fs::create_dir_all(d)?;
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

    /// The pending id of `source`, or a new id recorded for it.
    pub fn id_for(&self, source: &Path) -> io::Result<MessageId> {
        let Some(record) = self.record(source) else {
            return new_id();
        };
        match read_fields(&record) {
            Ok(Some(fields)) => {
                if let Some(id) = field_id(&fields) {
                    return Ok(id);
                }
                warn!("outbox record {} has no id; replaced", record.display());
            }
            Ok(None) => {}
            Err(c) => warn!("corrupt outbox record {}; replaced", c.0.display()),
        }
        let id = new_id()?;
        let path = hex::encode(source.as_os_str().as_encoded_bytes());
        let fields = [("id", id.to_string()), ("path", path)];
        write_atomic(&record, &encode("outbox", &fields))?;
        Ok(id)
    }

    /// Forgets the id of `source` after a final outcome.
    pub fn finish(&self, source: &Path) {
        if let Some(record) = self.record(source)
            && let Err(e) = remove(&record)
        {
            warn!("cannot remove outbox record {}: {e}", record.display());
        }
    }
}
