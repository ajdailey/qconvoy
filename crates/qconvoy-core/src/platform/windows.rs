//! Windows.

use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::source::FileId;

pub(crate) struct Windows;

impl super::Platform for Windows {
    // std cannot open a directory handle for FlushFileBuffers; NTFS journals
    // the rename itself.
    fn sync_dir(&self, _dir: &Path) -> io::Result<()> {
        Ok(())
    }

    fn readable_by_others(&self, file: &File) -> io::Result<bool> {
        qconvoy_sys::windows_acl::readable_by_others(file)
    }

    fn open_no_follow(&self, path: &Path) -> io::Result<File> {
        qconvoy_sys::file::open_no_follow(path)
    }

    fn file_id(&self, file: &File) -> io::Result<FileId> {
        let (volume, index) = qconvoy_sys::file::identity(file)?;
        Ok(FileId::new(volume, index))
    }

    // The empty file gets its owner-only DACL before the caller writes to it.
    fn create_private(&self, path: &Path) -> io::Result<File> {
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        if let Err(e) = qconvoy_sys::windows_acl::restrict_to_owner(path) {
            drop(file);
            let _ = std::fs::remove_file(path);
            return Err(e);
        }
        Ok(file)
    }

    // The log directory and files inherit the settings directory's ACL.
    fn create_log_dir(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)
    }

    fn open_log(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new().create(true).append(true).open(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        retry_held(|| std::fs::rename(from, to))
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        retry_held(|| std::fs::remove_file(path))
    }

    fn user_settings_dir(&self) -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("QConvoy"))
    }

    // The file index is not available through stable std.
    fn same_file(&self, _a: &Metadata, _b: &Metadata) -> Option<bool> {
        None
    }

    // ERROR_FILE_NOT_FOUND (2), ERROR_PATH_NOT_FOUND (3) and
    // ERROR_ACCESS_DENIED (5), which a pending delete also returns.
    // ERROR_SHARING_VIOLATION (32) and ERROR_LOCK_VIOLATION (33) clear when
    // the holder lets go.
    fn open_denied_or_missing(&self, e: &io::Error) -> bool {
        matches!(e.raw_os_error(), Some(2 | 3 | 5))
    }

    fn local_connect_hint(&self, _e: &io::Error) -> Option<&'static str> {
        None
    }
}

/// How long a rename or removal refused because the file is held is retried.
const HELD_RETRY: std::time::Duration = std::time::Duration::from_secs(2);

/// Repeats `op` every 50 ms for up to [`HELD_RETRY`] while it fails with
/// `ERROR_ACCESS_DENIED` (5), `ERROR_SHARING_VIOLATION` (32) or
/// `ERROR_LOCK_VIOLATION` (33), the errors of a file another process holds.
fn retry_held(mut op: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let start = std::time::Instant::now();
    loop {
        match op() {
            Err(e)
                if matches!(e.raw_os_error(), Some(5 | 32 | 33))
                    && start.elapsed() < HELD_RETRY =>
            {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            other => return other,
        }
    }
}
