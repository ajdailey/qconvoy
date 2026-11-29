//! Source-file opening without following a symbolic link, and Windows file
//! identity.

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
pub use windows::identity;

/// Opens `path` for reading without following it when it is a symbolic link
/// or another reparse point: such a path is `InvalidInput`. Unix opens with
/// `O_NOFOLLOW` and `O_NONBLOCK`, so a FIFO put in a file's place does not
/// block the call. Windows opens with `FILE_FLAG_OPEN_REPARSE_POINT` and
/// rejects a handle whose attributes carry `FILE_ATTRIBUTE_REPARSE_POINT`.
pub fn open_no_follow(path: &Path) -> io::Result<File> {
    imp::open_no_follow(path)
}

fn link_error() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "a symbolic link")
}
