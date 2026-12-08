//! File creation, durable writes, renames and removals, and bounded reads.
//! Every file the crate creates is created here.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::platform::platform;

/// Replaces `path` with `bytes` so that a crash leaves the old content or the
/// new, never a mix: write a `.tmp` sibling, sync it, rename it over `path`,
/// sync the directory. The `.tmp` is created with `create_new` after a stale
/// one is removed, so a link planted under its name is removed, not followed.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = tmp_path(path);
    remove(&tmp)?;
    {
        let mut f = create_new(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    rename(&tmp, path)?;
    sync_parent(path)
}

/// Opens `path` for reading and writing, creating it when absent and keeping
/// its content.
pub(crate) fn open_or_create(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

/// Opens `path` for reading and writing, creating it owner-only (0600 on
/// Unix) when absent and keeping its content, without following a symbolic
/// link or another reparse point: such a path is `InvalidInput`.
pub(crate) fn open_private(path: &Path) -> io::Result<File> {
    platform().open_staging(path)
}

/// Creates the empty file `path`, failing when it exists.
pub(crate) fn create_new(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Creates `path` readable and writable by its owner only, failing when it
/// exists.
pub fn create_private(path: &Path) -> io::Result<File> {
    platform().create_private(path)
}

/// Creates `dir` and its parents; on Unix a created directory is 0700.
pub(crate) fn create_private_dir(dir: &Path) -> io::Result<()> {
    platform().create_private_dir(dir)
}

/// Opens the log file `path` for appending, creating it; on Unix a created
/// file is 0600.
pub(crate) fn open_log(path: &Path) -> io::Result<File> {
    platform().open_log(path)
}

/// Links `to` to the file `from`, failing when `to` exists.
pub(crate) fn hard_link(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::hard_link(from, to)
}

/// Renames `from` to `to`, replacing `to`. On Windows the move is written
/// through to disk, and a move refused because another process holds a file
/// is retried for up to 2 s.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    platform().rename(from, to)
}

/// Renames `from` to `to`, failing with `AlreadyExists` when `to` exists and
/// with `Unsupported` where the file system cannot rename that way.
pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    platform().rename_no_replace(from, to)
}

/// Removes `path` and syncs its directory; a missing file is not an error.
/// Retried on Windows as [`rename`] is.
pub fn remove(path: &Path) -> io::Result<()> {
    if remove_file(path)? {
        sync_parent(path)?;
    }
    Ok(())
}

/// Removes `path` without syncing its directory, so the file can be back
/// after a crash; a missing file is not an error. Retried on Windows as
/// [`rename`] is.
pub(crate) fn remove_unsynced(path: &Path) -> io::Result<()> {
    remove_file(path).map(|_| ())
}

/// True when `path` was removed, false when it did not exist.
fn remove_file(path: &Path) -> io::Result<bool> {
    match platform().remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Syncs the directory holding `path`.
pub(crate) fn sync_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => platform().sync_dir(dir),
        _ => platform().sync_dir(Path::new(".")),
    }
}

/// The temporary sibling [`write_atomic`] writes first.
pub(crate) fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Reads at most `cap` bytes of a regular file; a longer file is
/// `InvalidData`, and any other kind of file is `InvalidInput` at once.
pub fn read_capped(path: &Path, cap: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    read_open_capped(&qconvoy_sys::file::open_regular(path)?, cap, &mut bytes)?;
    Ok(bytes)
}

/// Appends at most `cap` bytes of the open regular file `file` to `bytes`;
/// a longer file is `InvalidData`. Reserve `cap + 1` bytes first to read
/// without reallocating.
pub(crate) fn read_open_capped(file: &File, cap: u64, bytes: &mut Vec<u8>) -> io::Result<()> {
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let read = file.take(cap.saturating_add(1)).read_to_end(bytes)?;
    if u64::try_from(read).map_or(true, |n| n > cap) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("larger than {cap} bytes"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn replace_and_remove_work_and_a_missing_file_is_not_an_error() {
        let dir = TempDir::new("dur");
        let path = dir.path().join("f");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        std::fs::write(tmp_path(&path), b"stale").unwrap();
        write_atomic(&path, b"three").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"three");
        assert!(!tmp_path(&path).exists());
        remove(&path).unwrap();
        remove(&path).unwrap();
        assert!(!path.exists());
    }

    // A link planted under the `.tmp` name is replaced, and its target is
    // left alone.
    #[cfg(unix)]
    #[test]
    fn a_link_at_the_tmp_name_is_not_followed() {
        let dir = TempDir::new("dur");
        let path = dir.path().join("f");
        let target = dir.path().join("target");
        std::fs::write(&target, b"untouched").unwrap();
        std::os::unix::fs::symlink(&target, tmp_path(&path)).unwrap();
        write_atomic(&path, b"record").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"untouched");
        assert_eq!(std::fs::read(&path).unwrap(), b"record");
    }

    // A file opened with no sharing refuses rename and delete until closed.
    #[cfg(windows)]
    #[test]
    #[allow(clippy::disallowed_methods, reason = "a test thread")]
    fn a_held_file_is_replaced_and_removed_once_released() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::new("dur");
        let path = dir.path().join("f");
        std::fs::write(&path, b"old").unwrap();
        for step in 0..2 {
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&path)
                .unwrap();
            let release = std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                drop(held);
            });
            if step == 0 {
                write_atomic(&path, b"new").unwrap();
                assert_eq!(std::fs::read(&path).unwrap(), b"new");
            } else {
                remove(&path).unwrap();
                assert!(!path.exists());
            }
            release.join().unwrap();
        }
    }
}
