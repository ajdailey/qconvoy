//! Core and crash dumps of this process, off for its lifetime. A dump holds
//! the pre-shared key and every session key in memory.
//!
//! | Platform | Calls |
//! |---|---|
//! | Linux | `setrlimit(RLIMIT_CORE, 0)` and `prctl(PR_SET_DUMPABLE, 0)` |
//! | macOS and other Unix | `setrlimit(RLIMIT_CORE, 0)` |
//! | Windows | `SetErrorMode` adding `SEM_NOGPFAULTERRORBOX`: Windows Error Reporting is not invoked for a fault |

use std::io;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(all(unix, not(target_os = "linux")))]
mod unix;
#[cfg(windows)]
mod windows;

/// One implementation per platform, chosen once by [`core_dumps`].
pub trait CoreDumps: Sync {
    /// Stops the operating system writing a core or crash dump of this
    /// process. Every setting is per process and ends with it. Each call is
    /// attempted; the first failure is returned.
    fn disable(&self) -> io::Result<()>;
}

/// The implementation for this build.
pub fn core_dumps() -> &'static dyn CoreDumps {
    #[cfg(target_os = "linux")]
    {
        &linux::Linux
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        &unix::Unix
    }
    #[cfg(windows)]
    {
        &windows::Windows
    }
}
