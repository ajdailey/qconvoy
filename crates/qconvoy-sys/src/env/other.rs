//! Platforms whose thread count is not read: no environment write.

use std::ffi::OsStr;
use std::io;

/// Every platform but Linux.
pub struct Other;

impl super::Environment for Other {
    fn set_alone(&self, name: &str, _value: &OsStr) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("{name} not set: the thread count is read on Linux only"),
        ))
    }
}
