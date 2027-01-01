//! The steps of a change on Windows. The registration names `qconvoy.exe`
//! and the settings folder. A change edits the firewall rule's port, and the
//! program of both when setup moves the install.

use std::fs::{self, File};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
};
use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_ATTRIBUTE_DIRECTORY};
use windows_sys::Win32::System::Services::{
    SERVICE_CHANGE_CONFIG, SERVICE_QUERY_CONFIG, SERVICE_START,
};

use super::names::CONFIG;
use super::paths::{in_use, is_under, resolved};
use super::saved::{ACTIVE, GRANTED, INSTALLING, Saved, delete, delete_new};
use super::windows::{
    ACCOUNT, EDIT, READ, Windows, installed_exe, plain, registered_exe, rule_add, rule_delete,
    rule_exists, rule_mismatch, rule_port, unregister,
};
use super::windows_folder::{self, Changers};
use super::windows_lock;
use super::windows_move;
use super::windows_path;
use super::windows_place;
use super::windows_scm::{
    NO_RESTARTS, finish, finished, restarts, service, set_restarts, stop_and_wait,
};
use super::{Change, Host, Lock, Pending, Update, open_plain, same_config};
use crate::file::sync_dir;
use crate::windows_acl::{self, RECEIVE_SERVICE_SID};

/// The mark holding the restart actions the change turned off.
const RESTARTS: &str = "restarts";
/// The mark holding the firewall rule's port, or [`NO_RULE`].
const PORT: &str = "port";
const NO_RULE: &str = "none";
/// How long a file another process holds is retried.
const HELD: Duration = Duration::from_secs(5);

/// Runs `action` again for up to [`HELD`] while another process, such as a
/// virus scanner, holds the file.
pub(super) fn retry<T>(action: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let start = Instant::now();
    loop {
        let result = action();
        let held = result.as_ref().is_err_and(|e| {
            [
                ERROR_ACCESS_DENIED,
                ERROR_SHARING_VIOLATION,
                ERROR_LOCK_VIOLATION,
            ]
            .iter()
            .any(|&code| e.raw_os_error() == i32::try_from(code).ok())
        });
        if !held || start.elapsed() >= HELD {
            return result;
        }
        sleep(Duration::from_millis(100));
    }
}

/// Renames and syncs both folders. The service account can hold the settings
/// folder open so that a sync fails; the rename then counts without one.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    retry(|| fs::rename(from, to))?;
    for dir in [from.parent(), to.parent()].into_iter().flatten() {
        match sync_dir(dir) {
            Err(e) if e.raw_os_error() == i32::try_from(ERROR_SHARING_VIOLATION).ok() => {}
            other => other?,
        }
    }
    Ok(())
}

/// Deletes what has the name of the file `place`. The service account can have
/// created a folder or a junction there, which a rename does not replace; the
/// target of a junction stays.
pub(super) fn clear(place: &Path) -> io::Result<()> {
    retry(|| {
        if is_folder(place) {
            fs::remove_dir_all(place)
        } else {
            delete(place)
        }
    })
}

fn is_folder(place: &Path) -> bool {
    place
        .symlink_metadata()
        .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0)
}

/// [`Saved::put_back`] over a folder too.
fn put_back(saved: &Saved, place: &Path) -> io::Result<()> {
    if is_folder(place) {
        clear(place)?;
    }
    saved.put_back(place)
}

/// True when `file` is in the folder `root`, in any spelling. What `file` itself
/// links to does not matter.
fn inside(root: &Path, file: &Path) -> io::Result<bool> {
    let Some(parent) = file.parent() else {
        return Ok(false);
    };
    Ok(is_under(&plain(root), &plain(file)) || resolved(parent)?.starts_with(resolved(root)?))
}

/// Access to read and write the restart actions; setting a restart needs
/// `SERVICE_START`.
const ACTIONS: u32 = SERVICE_QUERY_CONFIG | SERVICE_CHANGE_CONFIG | SERVICE_START;

/// The owner and DACL of the saved folder.
const SAVED_SDDL: &str = "O:BAD:P(A;OICI;FA;;;BA)";

/// Takes the service account's access to the folders that were there back, and
/// deletes the empty ones that the installation or change created, except those
/// in `used`. `root` is the settings folder.
fn folders_back(saved: &Saved, root: &Path, used: Option<&[PathBuf]>) -> io::Result<()> {
    if let Some(granted) = saved.read(GRANTED)? {
        for dir in granted.lines().map(Path::new) {
            if in_use(dir, used) {
                continue;
            }
            match windows_path::open(dir, root, EDIT, false) {
                Ok(Some(folder)) => windows_acl::revoke(&folder, RECEIVE_SERVICE_SID)?,
                Ok(None) => {}
                // Something else took its place, or a link leads there now.
                Err(e) if e.kind() == io::ErrorKind::InvalidInput => {}
                Err(e) => return Err(e),
            }
        }
    }
    for dir in saved.created()? {
        if in_use(&dir, used) {
            continue;
        }
        if let Ok(Some(folder)) = windows_path::open(&dir, root, READ | DELETE, false) {
            let _ = windows_path::delete_empty(&folder);
        }
    }
    Ok(())
}

/// True when the registered service is complete, whatever a record says: an
/// installation that an older version made after a crash leaves the record. The
/// name of a service says that it is not finished until its last step. The
/// firewall rule is the step before, so with the rule only the name is owed.
fn complete() -> io::Result<bool> {
    let Some(finished) = finished()? else {
        return Ok(false);
    };
    if finished || !rule_exists() {
        return Ok(finished);
    }
    finish()?;
    Ok(true)
}

impl Windows {
    /// Runs the steps of a new installation, the registration included, once
    /// the settings folder is there. Records what they create, so that
    /// [`Change::finish`] undoes them after a crash. Returns their lines.
    pub(super) fn recorded(
        &self,
        steps: impl FnOnce() -> io::Result<Vec<String>>,
    ) -> io::Result<Vec<String>> {
        let saved = self.saved()?;
        windows_acl::create_dir(&saved.dir, SAVED_SDDL)?;
        let result = saved.mark(INSTALLING, "\n").and_then(|()| steps());
        match result {
            Ok(mut notes) => {
                if let Err(e) = self.finish(None) {
                    notes.push(format!("could not delete {}: {e}", saved.dir.display()));
                }
                Ok(notes)
            }
            Err(e) => {
                // `steps` deleted the registration and the rule.
                if folders_back(&saved, &self.paths()?.settings_dir, Some(&[])).is_ok() {
                    let _ = saved.delete();
                }
                Err(e)
            }
        }
    }

    fn saved(&self) -> io::Result<Saved> {
        Ok(Saved {
            dir: self.paths()?.saved_dir,
            rename,
        })
    }

    fn begin_in(&self, saved: &Saved, active: bool) -> io::Result<()> {
        if active {
            saved.mark(ACTIVE, "")?;
        }
        let svc = service(ACTIONS)?.ok_or(io::ErrorKind::NotFound)?;
        let Some(text) = restarts(&svc)? else {
            return Ok(());
        };
        saved.mark(RESTARTS, &text)?;
        set_restarts(&svc, NO_RESTARTS)
    }

    /// Sets the restart actions the change turned off.
    fn restarts_back(&self, saved: &Saved) -> io::Result<()> {
        match (saved.read(RESTARTS)?, service(ACTIONS)?) {
            (Some(text), Some(svc)) => set_restarts(&svc, &text),
            _ => Ok(()),
        }
    }
}

impl Change for Windows {
    fn check_exe(&self, exe: &Path, from: Option<&Path>) -> io::Result<()> {
        match registered_exe(exe)? {
            None => Ok(()),
            Some(other) if from.is_some_and(|dir| windows_move::is_in(&other, dir)) => Ok(()),
            Some(other) => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("the service runs {other}; change it with that qconvoy.exe"),
            )),
        }
    }

    fn check_landing(&self, landing: &Path, staging: &Path) -> io::Result<()> {
        let root = self.paths()?.settings_dir;
        windows_place::check(landing, staging, &root)?;
        for dir in [landing, staging] {
            windows_path::open(dir, &root, READ, false)?;
        }
        Ok(())
    }

    /// Setup replaces a program in its place. The service runs another one only
    /// when [`Self::check_exe`] accepted it, for a move.
    fn update(&self, exe: &Path, _landing: Option<&Path>) -> io::Result<Update> {
        match registered_exe(exe)? {
            None => Ok(Update::default()),
            Some(old) => Ok(windows_move::update(old, &installed_exe(exe)?)),
        }
    }

    /// A new installation reads what an earlier one left, so no other account
    /// may have been able to write it. The folder of an installed service gets
    /// the permissions of a new one.
    fn lock(&self) -> io::Result<Lock> {
        let held = windows_lock::take()?;
        let root = self.paths()?.settings_dir;
        let installed = self.installed()?;
        let changers = if installed {
            Changers::Anyone
        } else {
            Changers::Service
        };
        let pin = windows_folder::pin(&root, changers);
        if installed && let Ok(Some(_)) = &pin {
            windows_folder::keep(&root)
                .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", root.display())))?;
        }
        let folder = match &pin {
            Ok(pin) => Ok(pin.is_some()),
            Err(e) => Err(e.to_string()),
        };
        Ok(Lock::new(folder, (pin.ok(), held)))
    }

    fn open_file(&self, file: &Path) -> io::Result<Option<File>> {
        if inside(&self.paths()?.settings_dir, file)? {
            return windows_folder::open_trusted(file);
        }
        open_plain(file)
    }

    fn begin(&self, active: bool) -> io::Result<()> {
        let saved = self.saved()?;
        windows_acl::create_dir(&saved.dir, SAVED_SDDL)?;
        let begun = self.begin_in(&saved, active);
        if begun.is_err() {
            let _ = self.restarts_back(&saved);
            let _ = saved.delete();
        }
        begun
    }

    fn folders(&self, landing: &Path, staging: &Path) -> io::Result<Vec<String>> {
        let (saved, root) = (self.saved()?, self.paths()?.settings_dir);
        let sid = windows_acl::account_sid(ACCOUNT)?;
        let mut notes = Vec::new();
        for dir in [landing, staging] {
            let there = windows_path::open(dir, &root, READ, false)?;
            saved.note_created(dir)?;
            if let Some(folder) = there
                && !windows_place::own(dir, &root)?
                && !windows_acl::names(&folder, &sid)?
            {
                saved.add(GRANTED, dir)?;
            }
            notes.extend(self.folder(dir, &root, &sid)?);
        }
        Ok(notes)
    }

    fn hold(&self, config: &[u8]) -> io::Result<()> {
        let saved = self.saved()?;
        saved.take(&self.paths()?.settings_dir.join(CONFIG))?;
        same_config(&saved.dir.join(CONFIG), config)
    }

    fn stop(&self) -> io::Result<()> {
        stop_and_wait()
    }

    fn write_program(&self, update: &Update) -> io::Result<()> {
        match &update.program {
            Some(program) => windows_move::apply(&self.saved()?, &program.new),
            None => Ok(()),
        }
    }

    fn write_key(&self, key: &[u8]) -> io::Result<()> {
        let (paths, saved) = (self.paths()?, self.saved()?);
        saved.take(&paths.key_file)?;
        saved.take(&paths.export_file)?;
        self.write_keys(&paths, &windows_acl::account_sid(ACCOUNT)?, key)
    }

    /// Edits the rule's port in place, so other limits an administrator set
    /// on the rule stay; adds the rule when there is none.
    fn register(
        &self,
        exe: &Path,
        port: Option<(u16, u16)>,
        _landing: Option<&Path>,
    ) -> io::Result<Vec<String>> {
        let Some((old, new)) = port else {
            return Ok(Vec::new());
        };
        let saved = self.saved()?;
        let note = if rule_exists() {
            saved.mark(PORT, &old.to_string())?;
            // A failed edit leaves the rule as it was: nothing to undo.
            rule_port(new).or_else(|e| saved.forget(PORT).and(Err(e)))?
        } else {
            saved.mark(PORT, NO_RULE)?;
            rule_add(&fs::canonicalize(exe)?, new)?
        };
        Ok(vec![note])
    }

    fn port_note(&self, port: u16) -> Option<String> {
        rule_mismatch(port)
    }

    fn commit(&self, config: &[u8]) -> io::Result<()> {
        self.write_config(&self.paths()?, &windows_acl::account_sid(ACCOUNT)?, config)
    }

    fn clean(&self) -> io::Result<()> {
        let paths = self.paths()?;
        retry(|| delete_new(&[&paths.key_file, &paths.export_file]))
    }

    /// The service account can create entries in the settings folder, so a
    /// saved folder it made or moved there is refused. It cannot replace one
    /// that passes.
    fn pending(&self) -> io::Result<Option<Pending>> {
        let saved = self.saved()?;
        if !saved.exists() {
            return Ok(None);
        }
        windows_folder::trusted(&saved.dir, Changers::Nobody)?;
        let config = self.paths()?.settings_dir.join(CONFIG);
        Ok(Some(Pending {
            held: saved.has(CONFIG) && !matches!(windows_folder::trusted_file(&config), Ok(true)),
            active: saved.has(ACTIVE),
        }))
    }

    fn restore(&self) -> io::Result<()> {
        let (paths, saved) = (self.paths()?, self.saved()?);
        // Read before anything changes: a damaged mark stops the undo.
        let rule = saved.read(PORT)?;
        let port = match rule.as_deref() {
            None | Some(NO_RULE) => None,
            Some(port) => Some(port.parse::<u16>().map_err(|_| saved.damaged(PORT))?),
        };
        let moved = windows_move::recorded(&saved)?;
        let config = paths.settings_dir.join(CONFIG);
        let held = saved.has(CONFIG);
        if held {
            clear(&config)?;
        }
        if held || !saved.has(ACTIVE) {
            self.stop()?;
        }
        if let Some(port) = port {
            // `remove` of an older `qconvoy` deletes the rule.
            if rule_exists() {
                rule_port(port)?;
            }
        } else if rule.is_some() {
            let _ = rule_delete();
        }
        if let Some(moved) = &moved {
            windows_move::undo(moved)?;
        }
        for key in [&paths.key_file, &paths.export_file] {
            put_back(&saved, key)?;
        }
        // The settings put back name none of them.
        folders_back(&saved, &paths.settings_dir, Some(&[]))?;
        put_back(&saved, &config)
    }

    fn finish(&self, used: Option<&[PathBuf]>) -> io::Result<()> {
        let saved = self.saved()?;
        let new = saved.has(INSTALLING);
        let complete = if new { complete()? } else { saved.has(CONFIG) };
        if complete {
            retry(|| saved.keep_created())?;
            // The service account can hold the settings folder, not this one.
            sync_dir(&saved.dir)?;
        } else {
            let used = if new { Some([].as_slice()) } else { used };
            if new {
                unregister()?;
                let _ = rule_delete();
            }
            folders_back(&saved, &self.paths()?.settings_dir, used)?;
        }
        self.restarts_back(&saved)?;
        retry(|| saved.delete())
    }
}

#[cfg(test)]
mod tests;
