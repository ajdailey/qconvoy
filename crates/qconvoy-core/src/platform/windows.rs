//! Windows.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::source::FileId;

pub(crate) struct Windows;

impl super::Platform for Windows {
    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        qconvoy_sys::file::sync_dir(dir)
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

    fn link_count(&self, file: &File) -> io::Result<u64> {
        qconvoy_sys::file::link_count(file)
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

    // A created directory and its files inherit the parent's ACL.
    fn create_private_dir(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)
    }

    fn open_staging(&self, path: &Path) -> io::Result<File> {
        qconvoy_sys::file::open_or_create_no_follow(path)
    }

    fn open_log(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new().create(true).append(true).open(path)
    }

    // `seek_read` and `seek_write` move the file position, which no caller
    // of these two uses.
    fn read_at(&self, file: &File, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
        use std::os::windows::fs::FileExt;
        while !buf.is_empty() {
            match file.seek_read(buf, offset) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    buf = std::mem::take(&mut buf).get_mut(n..).unwrap_or_default();
                    offset = offset.saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn write_at(&self, file: &File, mut buf: &[u8], mut offset: u64) -> io::Result<()> {
        use std::os::windows::fs::FileExt;
        while !buf.is_empty() {
            match file.seek_write(buf, offset) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    buf = buf.get(n..).unwrap_or_default();
                    offset = offset.saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn set_sparse(&self, file: &File) -> io::Result<()> {
        qconvoy_sys::file::set_sparse(file)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        retry_held(|| qconvoy_sys::file::rename_replace(from, to))
    }

    fn rename_no_replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        retry_held(|| qconvoy_sys::file::rename_no_replace(from, to))
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        retry_held(|| std::fs::remove_file(path))
    }

    fn user_settings_dir(&self) -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("QConvoy"))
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
