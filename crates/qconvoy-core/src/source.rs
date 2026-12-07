//! Source files a sender reads: opened without following a symbolic link,
//! and checked against the identity taken when the file was chosen, so a
//! file replaced in between (by a link to another file, or by another file)
//! is neither sent nor removed. A landed source is removed only while its
//! identity, size and modification time match the [`Stamp`] sent.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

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

    /// `<volume>:<index>` in lowercase hexadecimal, as records store it.
    pub(crate) fn to_text(self) -> String {
        format!("{:x}:{:x}", self.volume, self.index)
    }

    /// The inverse of [`Self::to_text`].
    pub(crate) fn parse(text: &str) -> Option<FileId> {
        let (volume, index) = text.split_once(':')?;
        Some(FileId {
            volume: u64::from_str_radix(volume, 16).ok()?,
            index: u128::from_str_radix(index, 16).ok()?,
        })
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

/// The identity, size and modification time of an open source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// The file's identity.
    pub file: FileId,
    /// Size in bytes.
    pub size: u64,
    /// Modification time in nanoseconds since the Unix epoch; `None` where
    /// the platform reports none or a time before the epoch.
    pub modified_ns: Option<u128>,
}

impl Stamp {
    /// The stamp of the open file `file`, read from its handle.
    pub fn of(file: &File) -> io::Result<Stamp> {
        let meta = file.metadata()?;
        Ok(Stamp {
            file: platform().file_id(file)?,
            size: meta.len(),
            modified_ns: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos()),
        })
    }

    /// Fails with an error [`is_changed`] reports unless the open file `file`
    /// still has this stamp.
    pub fn check(&self, file: &File) -> io::Result<()> {
        if Stamp::of(file)? == *self {
            Ok(())
        } else {
            Err(io::Error::other(Changed))
        }
    }
}

/// The error inside an `io::Error` for a file whose size or modification
/// time differs from its [`Stamp`].
#[derive(Debug)]
struct Changed;

impl fmt::Display for Changed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("size or modification time changed since it was sent")
    }
}

impl std::error::Error for Changed {}

/// True when `e` came from [`Stamp::check`] or [`remove_sent`] finding a file
/// whose size or modification time changed.
pub fn is_changed(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<Changed>())
}

/// The stamp of the regular file at `path` when it is still the file
/// `expect` identifies.
pub fn stamp(path: &Path, expect: FileId) -> io::Result<Stamp> {
    Stamp::of(&open(path, expect)?)
}

/// Removes the landed source `path` when it still matches `sent`. The file is
/// first renamed to a hidden name beside it and checked there, then removed,
/// so a file renamed into `path` during the check is never removed; on a
/// mismatch it is renamed back. Where a no-replace rename is unsupported the
/// check and the removal run on `path` itself.
pub fn remove_sent(path: &Path, sent: &Stamp) -> io::Result<()> {
    sent.check(&open(path, sent.file)?)?;
    let key = crate::clock::random_key()?;
    let token = crate::hex::encode(key.get(..8).unwrap_or_default());
    let held = path.with_file_name(format!(".qconvoy-remove-{token}"));
    match crate::durable::rename_no_replace(path, &held) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::Unsupported => {
            return crate::durable::remove(path);
        }
        Err(e) => return Err(e),
    }
    match open(&held, sent.file).and_then(|f| sent.check(&f)) {
        Ok(()) => crate::durable::remove(&held),
        Err(e) => {
            if let Err(back) = crate::durable::rename_no_replace(&held, path) {
                log::warn!(
                    "{} kept as {}: {back}",
                    crate::escape::path(path),
                    crate::escape::path(&held)
                );
            }
            Err(e)
        }
    }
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
        assert!(is_replaced(&remove_sent(&path, &sent(id)).unwrap_err()));
        assert!(path.exists());
        let other = stamp(&path, identify(&path).unwrap()).unwrap();
        remove_sent(&path, &other).unwrap();
        assert!(!path.exists());
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "only `kept`: {left:?}");
    }

    fn sent(file: FileId) -> Stamp {
        Stamp {
            file,
            size: 6,
            modified_ns: None,
        }
    }

    // A source that grew after it was sent stays, under its own name.
    #[test]
    fn a_source_changed_after_it_was_sent_is_not_removed() {
        let dir = TempDir::new("src");
        let path = dir.path().join("a");
        std::fs::write(&path, b"sent").unwrap();
        let sent = stamp(&path, identify(&path).unwrap()).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut f, b" and more").unwrap();
        drop(f);
        assert!(is_changed(&remove_sent(&path, &sent).unwrap_err()));
        assert_eq!(std::fs::read(&path).unwrap(), b"sent and more");
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "no hidden name left: {left:?}");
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
        assert!(is_replaced(&remove_sent(&path, &sent(id)).unwrap_err()));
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
