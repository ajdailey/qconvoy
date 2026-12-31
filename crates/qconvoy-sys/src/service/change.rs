//! Changing an installed service in place: the steps a platform supplies,
//! and the folder that holds what a change replaced until it is complete.
//!
//! A change moves `qconvoy.toml` out of the settings folder before it touches
//! a key or the registration, and writes the new file last. A receiver with
//! no `qconvoy.toml` has no landing folder and exits before it binds, so no
//! start in between runs an old key with a new allow list, or the reverse.
//!
//! [`Change::restore`] works from the saved folder alone, so it also undoes a
//! change that a crash cut short.

use std::fs::File;
use std::io;
use std::path::Path;

/// The steps of a change, in the order `service install` runs them.
pub trait Change {
    /// Refuses a service that another folder's `qconvoy` registered.
    fn check_exe(&self, exe: &Path) -> io::Result<()>;

    /// Refuses directories the service cannot use. Changes nothing.
    fn check_landing(&self, landing: &Path, staging: &Path) -> io::Result<()>;

    /// Keeps other `service` commands out while the file is open; an error
    /// when one runs. `None` before a settings folder exists.
    fn lock(&self) -> io::Result<Option<File>>;

    /// Creates the saved folder, readable by administrators only, and
    /// records whether the service manager runs the service. Until
    /// [`Self::finish`], Windows does not restart a service that fails.
    fn begin(&self, active: bool) -> io::Result<()>;

    /// Creates the landing and staging directories that are missing and lets
    /// the service account change them. Returns lines for the operator.
    fn folders(&self, landing: &Path, staging: &Path) -> io::Result<Vec<String>>;

    /// Moves `qconvoy.toml` to the saved folder, after which the service
    /// cannot start; an error when it does not hold `config`.
    fn hold(&self, config: &[u8]) -> io::Result<()>;

    /// Stops the service through its ordered shutdown and waits for the end
    /// of its process. A stopped service is not an error.
    fn stop(&self) -> io::Result<()>;

    /// Replaces the service's key and the copy for senders.
    fn write_key(&self, key: &[u8]) -> io::Result<()>;

    /// Points the registration at `port`, the old and the new one, and at
    /// `landing`; `None` keeps each.
    fn register(
        &self,
        exe: &Path,
        port: Option<(u16, u16)>,
        landing: Option<&Path>,
    ) -> io::Result<Vec<String>>;

    /// Writes the new `qconvoy.toml`: the service can start again.
    fn commit(&self, config: &[u8]) -> io::Result<()>;

    /// The change a crash cut short, if any.
    fn pending(&self) -> io::Result<Option<Pending>>;

    /// Puts back everything the change replaced, `qconvoy.toml` last, and
    /// stops the service first when the change stopped or started it.
    fn restore(&self) -> io::Result<()>;

    /// Deletes the saved folder.
    fn finish(&self) -> io::Result<()>;
}

/// What a crash left of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pending {
    /// `qconvoy.toml` is in the saved folder only: [`Change::restore`] undoes
    /// the change. Otherwise it had not begun or is complete.
    pub held: bool,
    /// The service ran when the change began.
    pub active: bool,
}
