//! File operations that differ by platform, behind [`Platform`].

use std::fs::File;
use std::io;
use std::path::Path;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// One implementation per platform, chosen once by [`platform`].
pub trait Platform: Sync {
    /// Creates `dir` and its parents; on Unix a created directory is 0700.
    fn create_log_dir(&self, dir: &Path) -> io::Result<()>;

    /// Opens `path` for appending, creating it; on Unix a created file is 0600.
    fn open_log(&self, path: &Path) -> io::Result<File>;
}

/// The implementation for this build.
pub fn platform() -> &'static dyn Platform {
    #[cfg(unix)]
    {
        &unix::Unix
    }
    #[cfg(windows)]
    {
        &windows::Windows
    }
}
