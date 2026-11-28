//! Linux, and the Unix operations macOS shares.

use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub(crate) struct Unix;

impl super::Platform for Unix {
    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        File::open(dir)?.sync_all()
    }

    fn readable_by_others(&self, _path: &Path, meta: &Metadata) -> io::Result<bool> {
        Ok(meta.permissions().mode() & 0o077 != 0)
    }

    fn create_private(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }

    fn user_settings_dir(&self) -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("qconvoy"))
    }

    fn same_file(&self, a: &Metadata, b: &Metadata) -> Option<bool> {
        Some(a.dev() == b.dev() && a.ino() == b.ino())
    }
}
