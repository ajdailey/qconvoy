//! Linux, and the Unix operations macOS shares.

use std::fs::{DirBuilder, File, Metadata, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::source::FileId;

pub(crate) struct Unix;

impl super::Platform for Unix {
    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        File::open(dir)?.sync_all()
    }

    fn readable_by_others(&self, file: &File) -> io::Result<bool> {
        Ok(file.metadata()?.permissions().mode() & 0o077 != 0)
    }

    fn open_no_follow(&self, path: &Path) -> io::Result<File> {
        qconvoy_sys::file::open_no_follow(path)
    }

    fn file_id(&self, file: &File) -> io::Result<FileId> {
        let meta = file.metadata()?;
        Ok(FileId::new(meta.dev(), u128::from(meta.ino())))
    }

    fn create_private(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
    }

    fn create_log_dir(&self, dir: &Path) -> io::Result<()> {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }

    fn open_log(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .create(true)
            .append(true)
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

    fn open_denied_or_missing(&self, e: &io::Error) -> bool {
        matches!(
            e.kind(),
            io::ErrorKind::NotFound
                | io::ErrorKind::NotADirectory
                | io::ErrorKind::PermissionDenied
        )
    }
}
