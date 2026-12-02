//! Source files a sender reads: opened without following a symbolic link,
//! and checked against the identity taken when the file was chosen, so a
//! file replaced in between (by a link to another file, or by another file)
//! is neither sent nor removed.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::Path;

use crate::platform::platform;

/// The identity of a file: device and inode on Unix, volume serial number and
/// file id on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId {
    volume: u64,
    index: u128,
}

impl FileId {
    pub(crate) fn new(volume: u64, index: u128) -> FileId {
        FileId { volume, index }
    }
}

/// The error inside an `io::Error` for a path that no longer names the
/// chosen regular file.
#[derive(Debug)]
struct Replaced(&'static str);

impl fmt::Display for Replaced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Replaced {}

fn replaced(why: &'static str) -> io::Error {
    io::Error::other(Replaced(why))
}

/// True when `e` came from [`open`], [`identify`] or [`remove`] finding a
/// link, a non-regular file or a different file at the path.
pub fn is_replaced(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<Replaced>())
}

/// True when `e` came from [`open`] finding no file at the path, or being
/// denied access to it. A sharing or lock violation is not such an error.
pub fn is_denied_or_missing(e: &io::Error) -> bool {
    platform().open_denied_or_missing(e)
}

/// Opens the regular file at `path` for reading without following a link.
pub(crate) fn open_regular(path: &Path) -> io::Result<File> {
    let file = match platform().open_no_follow(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
            return Err(replaced("a symbolic link"));
        }
        Err(e) => return Err(e),
    };
    if !file.metadata()?.is_file() {
        return Err(replaced("not a regular file"));
    }
    Ok(file)
}

/// The identity of the regular file at `path`, which is not followed when it
/// is a link.
pub fn identify(path: &Path) -> io::Result<FileId> {
    platform().file_id(&open_regular(path)?)
}

/// Opens the regular file at `path` for reading, without following a link,
/// when it is still the file `expect` identifies.
pub fn open(path: &Path, expect: FileId) -> io::Result<File> {
    let file = open_regular(path)?;
    if platform().file_id(&file)? != expect {
        return Err(replaced("replaced since it was chosen"));
    }
    Ok(file)
}

/// Removes `path` through [`crate::durable::remove`] when it is still the
/// file `expect` identifies.
pub fn remove(path: &Path, expect: FileId) -> io::Result<()> {
    drop(open(path, expect)?);
    crate::durable::remove(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn a_file_replaced_by_another_is_not_opened_or_removed() {
        let dir = TempDir::new("src");
        let path = dir.path().join("a");
        std::fs::write(&path, b"chosen").unwrap();
        let id = identify(&path).unwrap();
        assert_eq!(identify(&path).unwrap(), id);
        drop(open(&path, id).unwrap());
        // The chosen file stays alive under another name, so its inode or
        // file id is not reused for the replacement.
        std::fs::rename(&path, dir.path().join("kept")).unwrap();
        std::fs::write(&path, b"other").unwrap();
        assert!(is_replaced(&open(&path, id).unwrap_err()));
        assert!(is_replaced(&remove(&path, id).unwrap_err()));
        assert!(path.exists());
        let other = identify(&path).unwrap();
        remove(&path, other).unwrap();
        assert!(!path.exists());
    }

    #[cfg(unix)]
    fn symlink(target: &Path, at: &Path) -> bool {
        std::os::unix::fs::symlink(target, at).is_ok()
    }

    // Creating a link needs a privilege an unelevated Windows account lacks.
    #[cfg(windows)]
    fn symlink(target: &Path, at: &Path) -> bool {
        std::os::windows::fs::symlink_file(target, at).is_ok()
    }

    #[test]
    fn a_file_replaced_by_a_link_is_not_followed() {
        let dir = TempDir::new("src");
        let path = dir.path().join("a");
        let secret = dir.path().join("secret");
        std::fs::write(&path, b"chosen").unwrap();
        std::fs::write(&secret, b"not for the peer").unwrap();
        let id = identify(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        if !symlink(&secret, &path) {
            return;
        }
        assert!(is_replaced(&identify(&path).unwrap_err()));
        assert!(is_replaced(&open(&path, id).unwrap_err()));
        assert!(is_replaced(&remove(&path, id).unwrap_err()));
        let secret_id = identify(&secret).unwrap();
        assert!(is_replaced(&open(&path, secret_id).unwrap_err()));
        assert!(path.symlink_metadata().is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_in_place_of_the_file_is_refused_without_blocking() {
        let dir = TempDir::new("src");
        let path = dir.path().join("fifo");
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        assert!(is_replaced(&identify(&path).unwrap_err()));
    }
}
