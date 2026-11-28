//! File-system operations that differ by platform, behind [`Platform`].

use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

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

    /// `Some(true)` when a key file with this metadata is readable by anyone
    /// but its owner; `None` when the platform check is not implemented.
    fn readable_by_others(&self, meta: &Metadata) -> Option<bool>;

    /// Creates `path`, failing if it exists, readable and writable by its
    /// owner only.
    fn create_private(&self, path: &Path) -> io::Result<File>;

    /// The per-user settings directory, from the environment; `None` when
    /// the variables it needs are unset.
    fn user_settings_dir(&self) -> Option<PathBuf>;

    /// True when `a` and `b` are the same file; `None` when the platform
    /// cannot tell from metadata.
    fn same_file(&self, a: &Metadata, b: &Metadata) -> Option<bool>;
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
