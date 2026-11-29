//! Setting an environment variable for this process. `std::env::set_var`
//! is unsound while another thread reads the environment, so the write
//! happens only while the process runs one thread.
//!
//! | Platform | Thread count |
//! |---|---|
//! | Linux | the entries of `/proc/self/task` |
//! | other | not read: every call fails with `Unsupported` |

use std::ffi::OsStr;
use std::io;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
mod other;

/// One implementation per platform, chosen once by [`environment`].
pub trait Environment: Sync {
    /// Sets `name` to `value` when this process runs exactly one thread;
    /// otherwise returns an error and changes nothing.
    fn set_alone(&self, name: &str, value: &OsStr) -> io::Result<()>;
}

/// The implementation for this build.
pub fn environment() -> &'static dyn Environment {
    #[cfg(target_os = "linux")]
    {
        &linux::Linux
    }
    #[cfg(not(target_os = "linux"))]
    {
        &other::Other
    }
}
