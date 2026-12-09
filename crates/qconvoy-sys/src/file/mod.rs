//! Source-file opening without following a symbolic link, key and
//! settings files opened only when regular, the no-replace rename that places
//! a landed file, and Windows file identity, link count, directory flush and
//! sparse flag.

use std::fs::File;
use std::io;
use std::path::Path;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as imp;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(windows)]
pub use windows::{identity, link_count, rename_replace, set_sparse, sync_dir};

/// Opens `path` for reading without following it when it is a symbolic link
/// or another reparse point: such a path is `InvalidInput`. Unix opens with
/// `O_NOFOLLOW` and `O_NONBLOCK`, so a FIFO put in a file's place does not
/// block the call. Windows opens with `FILE_FLAG_OPEN_REPARSE_POINT` and
/// rejects a handle whose attributes carry `FILE_ATTRIBUTE_REPARSE_POINT`.
pub fn open_no_follow(path: &Path) -> io::Result<File> {
    imp::open_no_follow(path)
}

/// Opens `path` for reading, following links, when it is a regular file;
/// anything else is `InvalidInput` "not a regular file", returned without
/// waiting for a peer. Unix opens with `O_NONBLOCK`, so a FIFO without a
/// writer does not block, checks the handle, then clears `O_NONBLOCK`.
/// Windows refuses a handle whose `GetFileType` is not `FILE_TYPE_DISK` (a
/// pipe, a console or another device) and a directory.
pub fn open_regular(path: &Path) -> io::Result<File> {
    imp::open_regular(path)
}

/// Opens `path` for reading and writing, creating it owner-only (0600 on
/// Unix) when absent and keeping its content, without following it when it is
/// a symbolic link or another reparse point: such a path is `InvalidInput`.
pub fn open_or_create_no_follow(path: &Path) -> io::Result<File> {
    imp::open_or_create_no_follow(path)
}

/// Renames `from` to `to` in one step that fails with `AlreadyExists` rather
/// than replace an existing `to`. A file system or kernel without the call
/// returns `Unsupported`.
///
/// | Platform | Call | `Unsupported` for |
/// |---|---|---|
/// | Linux | `renameat2(RENAME_NOREPLACE)` | `EINVAL`, `ENOSYS`, `EOPNOTSUPP` |
/// | macOS | `renameatx_np(RENAME_EXCL)` | `EINVAL`, `ENOTSUP` |
/// | Windows | `MoveFileExW(MOVEFILE_WRITE_THROUGH)`, no `MOVEFILE_REPLACE_EXISTING` | `ERROR_INVALID_FUNCTION`, `ERROR_NOT_SUPPORTED` |
///
/// On Windows the call returns after the move is flushed to disk.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    imp::rename_no_replace(from, to)
}

fn not_regular() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "not a regular file")
}

fn link_error() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "a symbolic link")
}
