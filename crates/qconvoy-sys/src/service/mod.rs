//! The receiver as a system service: a Windows service in the service
//! control manager, or a systemd unit on Linux. [`host`] returns the one
//! implementation for the build; macOS has none and every call there is
//! `Unsupported`.
//!
//! | Platform | Account | Settings, key | Landing (default) |
//! |---|---|---|---|
//! | Windows | `NT SERVICE\QConvoyReceive` | `%ProgramData%\QConvoy` | `%ProgramData%\QConvoy\landing` |
//! | Linux | `qconvoy` | `/etc/qconvoy` | `/var/lib/qconvoy/landing` |

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

mod change;
#[cfg(target_os = "linux")]
mod linux;
mod names;
#[cfg(not(any(windows, target_os = "linux")))]
mod other;
mod paths;
#[cfg(any(windows, target_os = "linux"))]
mod saved;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_change;
#[cfg(any(windows, test))]
mod windows_exit;
#[cfg(windows)]
mod windows_folder;
#[cfg(any(windows, test))]
mod windows_image;
#[cfg(windows)]
mod windows_lock;
#[cfg(windows)]
mod windows_move;
#[cfg(windows)]
mod windows_path;
#[cfg(windows)]
mod windows_place;
#[cfg(windows)]
mod windows_registry;
#[cfg(any(windows, test))]
mod windows_rule;
#[cfg(windows)]
mod windows_run;
#[cfg(windows)]
mod windows_scm;

pub use change::{Change, Lock, Pending, Program, Update};
#[cfg(target_os = "linux")]
pub use linux::{Linux, Ops, Owner};
pub use paths::{beside, is_under, unit_path_ok};

/// The Windows service name; its account is `NT SERVICE\QConvoyReceive`.
pub const SERVICE_NAME: &str = "QConvoyReceive";
/// The systemd unit name.
pub const UNIT_NAME: &str = "qconvoy-receive.service";

/// Where an installed service keeps its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// The settings directory the service runs with (`--settings`).
    pub settings_dir: PathBuf,
    /// The key the service reads, readable by the service account only
    /// (and on Windows by Administrators).
    pub key_file: PathBuf,
    /// A copy of the installed key for senders, readable by administrators.
    pub export_file: PathBuf,
    /// The landing directory when `--landing` is not given.
    pub default_landing: PathBuf,
    /// The log file the service writes.
    pub log_file: PathBuf,
    /// Where a change keeps the files it replaces until it is complete,
    /// readable by administrators only.
    pub saved_dir: PathBuf,
}

/// What `service install` registers.
pub struct Spec<'a> {
    /// The running `qconvoy` binary.
    pub exe: &'a Path,
    /// The TCP port the receiver listens on.
    pub port: u16,
    /// The landing directory, absolute.
    pub landing: &'a Path,
    /// The staging directory, absolute.
    pub staging: &'a Path,
    /// `qconvoy.toml` text.
    pub config: &'a [u8],
    /// Key text for [`Paths::key_file`] and [`Paths::export_file`].
    pub key: &'a [u8],
}

/// The installed service's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// True when the service process runs.
    pub running: bool,
    /// True when it runs, or the service manager is about to start it.
    pub active: bool,
    /// The service process id, 0 when none runs.
    pub pid: u32,
    /// The state in the service manager's terms, for the operator.
    pub text: String,
}

/// Reports a service's state to the service control manager.
pub trait Status {
    /// Reports the service running and accepting a stop.
    fn running(&self);
}

/// The body of a service process: runs until a stop request and returns the
/// exit code.
pub type ServiceMain = Box<dyn FnOnce(&dyn Status) -> u8 + Send>;

/// One implementation per platform, chosen once by [`host`].
pub trait Host: Change + Sync {
    /// The service's file locations.
    fn paths(&self) -> io::Result<Paths>;

    /// Where `path`, one of [`Paths`], is in this process's file system:
    /// under the test root on Linux, `path` itself elsewhere.
    fn local(&self, path: &Path) -> PathBuf;

    /// True when the process can install a service: root on Linux, an
    /// elevated administrator on Windows.
    fn elevated(&self) -> io::Result<bool>;

    /// True when a service is installed.
    fn installed(&self) -> io::Result<bool>;

    /// The staging directory the service uses for `landing`, absolute.
    fn staging(&self, landing: &Path) -> io::Result<PathBuf>;

    /// Writes the settings, key and directories and registers the service,
    /// not started. Returns lines for the operator. A step that fails after
    /// the registration removes it again.
    fn install(&self, spec: &Spec<'_>) -> io::Result<Vec<String>>;

    /// Starts the installed service; a running one is not an error. With
    /// `enable`, also starts it at boot, which a Windows service always does.
    fn start(&self, enable: bool) -> io::Result<()>;

    /// The installed service's state.
    fn state(&self) -> io::Result<State>;

    /// Lines the service manager logged for the service since `since`,
    /// oldest first; the receiver's own log file is not included.
    fn manager_log(&self, since: SystemTime) -> io::Result<Vec<String>>;

    /// Stops and removes the service this binary registered, with its
    /// firewall rule or the unit files and binary copy it wrote; keeps the
    /// settings, key and landing directory. Returns lines for the operator.
    fn remove(&self, exe: &Path) -> io::Result<Vec<String>>;

    /// Hands the process to the Windows service control manager, which runs
    /// `main` on a thread of its own; returns `main`'s exit code once the
    /// service stops. `Unsupported` outside Windows.
    fn dispatch(&self, main: ServiceMain) -> io::Result<u8>;
}

/// The implementation for this build.
pub fn host() -> &'static dyn Host {
    #[cfg(windows)]
    {
        &windows::Windows
    }
    #[cfg(target_os = "linux")]
    {
        linux::system()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        &other::Other
    }
}

/// The error of [`Change::lock`] while another command holds the lock.
#[cfg(any(windows, target_os = "linux"))]
fn busy() -> io::Error {
    io::Error::new(
        io::ErrorKind::ResourceBusy,
        "another qconvoy service command is running; run this one again when it ends",
    )
}

/// The settings or key file `file` that [`open_regular`](crate::file::open_regular)
/// opens, `None` when it is missing. An error is never `PermissionDenied`.
#[cfg(any(windows, target_os = "linux"))]
fn open_plain(file: &Path) -> io::Result<Option<std::fs::File>> {
    match crate::file::open_regular(file) {
        Ok(opened) => Ok(Some(opened)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io::Error::other(format!(
            "cannot read {}: {e}",
            file.display()
        ))),
    }
}

/// An error when the file `held` does not hold `config`.
#[cfg(any(windows, target_os = "linux"))]
fn same_config(held: &Path, config: &[u8]) -> io::Result<()> {
    if std::fs::metadata(held)?.len() == config.len() as u64 && std::fs::read(held)? == config {
        Ok(())
    } else {
        Err(io::Error::other(
            "the file changed while the command ran; run it again",
        ))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "a receive service is available on Linux and Windows",
    )
}
