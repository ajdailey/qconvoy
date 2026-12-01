//! File-system operations that differ by platform, behind [`Platform`].

use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use crate::source::FileId;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// One implementation per platform, chosen once by [`platform`].
pub(crate) trait Platform: Sync {
    /// Makes the directory entries of `dir` durable.
    fn sync_dir(&self, dir: &Path) -> io::Result<()>;

    /// True when the open key file is readable by anyone but its owner (on
    /// Windows: its owner, SYSTEM and the Administrators group).
    fn readable_by_others(&self, file: &File) -> io::Result<bool>;

    /// Opens `path` for reading without following a symbolic link or another
    /// reparse point; such a path is `InvalidInput`.
    fn open_no_follow(&self, path: &Path) -> io::Result<File>;

    /// The identity of an open file: device and inode on Unix, volume serial
    /// number and file id on Windows.
    fn file_id(&self, file: &File) -> io::Result<FileId>;

    /// Creates `path`, failing if it exists, readable and writable by its
    /// owner only.
    fn create_private(&self, path: &Path) -> io::Result<File>;

    /// Creates `dir` and its parents; on Unix a created directory is 0700.
    fn create_log_dir(&self, dir: &Path) -> io::Result<()>;

    /// Opens `path` for appending, creating it; on Unix a created file is
    /// 0600.
    fn open_log(&self, path: &Path) -> io::Result<File>;

    /// Renames `from` to `to`, replacing `to`. On Windows a move refused
    /// because another process holds either file (a scanner, an indexer) is
    /// retried for up to 2 s; elsewhere it is tried once.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;

    /// Removes the file `path`, retried as [`Self::rename`] is.
    fn remove_file(&self, path: &Path) -> io::Result<()>;

    /// The per-user settings directory, from the environment; `None` when
    /// the variables it needs are unset.
    fn user_settings_dir(&self) -> Option<PathBuf>;

    /// True when `a` and `b` are the same file; `None` when the platform
    /// cannot tell from metadata.
    fn same_file(&self, a: &Metadata, b: &Metadata) -> Option<bool>;

    /// True when an open of a source failed because the path is not found or
    /// access is denied; false for a sharing or lock violation and any other
    /// error.
    fn open_denied_or_missing(&self, e: &io::Error) -> bool;
}

/// The implementation for this build.
pub(crate) fn platform() -> &'static dyn Platform {
    #[cfg(target_os = "macos")]
    {
        &macos::MacOs
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        &unix::Unix
    }
    #[cfg(windows)]
    {
        &windows::Windows
    }
}
