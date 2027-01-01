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

use std::any::Any;
use std::fmt;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// The steps of a change, in the order `service install` runs them.
pub trait Change {
    /// Refuses a service that another folder's `qconvoy` registered, except
    /// the one in `from`: setup moves the install from that folder to `exe`'s.
    fn check_exe(&self, exe: &Path, from: Option<&Path>) -> io::Result<()>;

    /// Refuses directories the service cannot use. Changes nothing.
    fn check_landing(&self, landing: &Path, staging: &Path) -> io::Result<()>;

    /// Compares the program the service runs, and the files that start it,
    /// with this `qconvoy`, the running `exe`. Changes nothing. `landing` is
    /// the installed landing directory, or `None` when the change registers
    /// another one. An error when the service runs another program that a
    /// change must not replace: it could ignore a setting of the new
    /// `qconvoy.toml`.
    fn update(&self, exe: &Path, landing: Option<&Path>) -> io::Result<Update>;

    /// Keeps other `service` commands out until the result drops; an error
    /// when one runs. Only an administrator can take the lock. Runs before any
    /// access to the settings folder.
    fn lock(&self) -> io::Result<Lock>;

    /// Opens the settings or key file `file` for reading; `None` when it is
    /// missing. Refuses one in the settings folder that has another hard link, or
    /// that an account other than an administrator can have written: Windows lets
    /// the service account create files there. `PermissionDenied` is a refusal only,
    /// and every error names the file. Runs under [`Self::lock`]. Read the result,
    /// not the path, which can name another file by then.
    fn open_file(&self, file: &Path) -> io::Result<Option<File>>;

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

    /// Replaces the program and the files in `update`, each durable before
    /// the next step, and keeps the old ones for [`Self::restore`]. The caller
    /// must hold `qconvoy.toml`: an older program can ignore a setting of the
    /// new one.
    fn write_program(&self, update: &Update) -> io::Result<()>;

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

    /// A line for the operator when the firewall rule of the installation
    /// allows other ports than `port`, the installed one. `None` without such a
    /// rule, or when it cannot be read.
    fn port_note(&self, port: u16) -> Option<String>;

    /// Writes the new `qconvoy.toml`: the service can start again.
    fn commit(&self, config: &[u8]) -> io::Result<()>;

    /// Deletes a new key that a crash kept from its place, whether an
    /// installation or a change wrote it.
    fn clean(&self) -> io::Result<()>;

    /// The change a crash cut short, if any.
    fn pending(&self) -> io::Result<Option<Pending>>;

    /// Puts back everything the change replaced, `qconvoy.toml` last, and
    /// stops the service first when the change stopped or started it.
    fn restore(&self) -> io::Result<()>;

    /// Deletes the replaced program and the saved folder. `used` are the folders
    /// of the installed service, `None` when its settings cannot be read; a
    /// record of an unfinished change can name one, which another version's
    /// installation uses since then. Such a folder keeps its access and stays.
    fn finish(&self, used: Option<&[PathBuf]>) -> io::Result<()>;
}

/// The lock of a `service` command, with the settings folder it checked.
pub struct Lock {
    /// Whether there is a settings folder. Without one, read nothing from it:
    /// another process can create it. An error says why the folder there must
    /// not be opened: an account other than an administrator can have prepared
    /// it.
    pub folder: Result<bool, String>,
    _held: Box<dyn Any>,
}

impl Lock {
    /// The lock that `held` keeps.
    pub fn new(folder: Result<bool, String>, held: impl Any) -> Lock {
        Lock {
            folder,
            _held: Box::new(held),
        }
    }
}

/// What [`Change::write_program`] replaces; empty when the service runs this
/// `qconvoy` from files of this version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    /// The program, when the service runs another one.
    pub program: Option<Program>,
    /// The files that start the service and their new content.
    pub files: Vec<(PathBuf, String)>,
}

impl Update {
    /// True when nothing differs.
    pub fn is_empty(&self) -> bool {
        self.program.is_none() && self.files.is_empty()
    }
}

/// A program the service is to run in place of another.
#[derive(Clone, PartialEq, Eq)]
pub struct Program {
    /// The program the service runs now.
    pub old: PathBuf,
    /// What `old --version` prints; `None` when it does not name a version.
    pub old_version: Option<String>,
    /// The program the service will run.
    pub new: PathBuf,
    /// What to write to `new`; `None` when it is in place.
    pub content: Option<Vec<u8>>,
}

impl fmt::Debug for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Program")
            .field("old", &self.old)
            .field("old_version", &self.old_version)
            .field("new", &self.new)
            .field("bytes", &self.content.as_ref().map(Vec::len))
            .finish()
    }
}

/// What a crash left of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pending {
    /// `qconvoy.toml` is in the saved folder, and the settings folder has none
    /// that [`Change::open_file`] accepts: [`Change::restore`] undoes the
    /// change. Otherwise it had not begun or is complete.
    pub held: bool,
    /// The service ran when the change began.
    pub active: bool,
}
