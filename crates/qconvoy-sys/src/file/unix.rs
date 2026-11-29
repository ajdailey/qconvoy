//! `open(2)` with `O_NOFOLLOW` through rustix.

use std::fs::File;
use std::io;
use std::path::Path;

use rustix::fs::{Mode, OFlags, open};
use rustix::io::Errno;

pub(super) fn open_no_follow(path: &Path) -> io::Result<File> {
    // O_NONBLOCK has no effect on reads of a regular file.
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    match open(path, flags, Mode::empty()) {
        Ok(fd) => Ok(File::from(fd)),
        Err(Errno::LOOP) => Err(super::link_error()),
        Err(e) => Err(e.into()),
    }
}
