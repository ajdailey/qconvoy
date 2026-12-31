//! The steps of a change on Windows. The registration names `qconvoy.exe`
//! and the settings folder, so a change leaves the service control manager
//! entry alone and edits the firewall rule's port.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, GENERIC_WRITE,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT,
};
use windows_sys::Win32::System::Services::{
    SERVICE_CHANGE_CONFIG, SERVICE_QUERY_CONFIG, SERVICE_START,
};

use super::saved::{ACTIVE, Saved, delete, delete_new};
use super::windows::{
    ACCOUNT, Windows, registered_exe, rule_add, rule_delete, rule_exists, rule_port,
};
use super::windows_scm::{NO_RESTARTS, restarts, service, set_restarts, stop_and_wait};
use super::{CONFIG, Change, Host, Pending, Update, busy, same_config};
use crate::file::sync_dir;
use crate::windows_acl;

/// The mark holding the restart actions the change turned off.
const RESTARTS: &str = "restarts";
/// The mark holding the firewall rule's port, or [`NO_RULE`].
const PORT: &str = "port";
const NO_RULE: &str = "none";
/// The mark listing the folders the change granted the service account.
const GRANTED: &str = "granted";
/// The file [`Change::lock`] holds open.
const LOCK: &str = "service.lock";
/// How long a file another process holds is retried.
const HELD: Duration = Duration::from_secs(5);

/// Runs `action` again for up to [`HELD`] while another process, such as a
/// virus scanner, holds the file.
pub(super) fn retry(action: impl Fn() -> io::Result<()>) -> io::Result<()> {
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

/// Renames and syncs both folders.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    retry(|| fs::rename(from, to))?;
    for dir in [from.parent(), to.parent()].into_iter().flatten() {
        sync_dir(dir)?;
    }
    Ok(())
}

/// Access to read and write the restart actions; setting a restart needs
/// `SERVICE_START`.
const ACTIONS: u32 = SERVICE_QUERY_CONFIG | SERVICE_CHANGE_CONFIG | SERVICE_START;

impl Windows {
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
    fn check_exe(&self, exe: &Path) -> io::Result<()> {
        match registered_exe(exe)? {
            None => Ok(()),
            Some(other) => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("the service runs {other}; change it with that qconvoy.exe"),
            )),
        }
    }

    fn check_landing(&self, landing: &Path, staging: &Path) -> io::Result<()> {
        for dir in [landing, staging] {
            match fs::symlink_metadata(dir) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", dir.display()))),
                Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::NotADirectory,
                        format!("{} is not a folder", dir.display()),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Nothing differs: [`Self::check_exe`] passed, so the service runs this
    /// program, which setup replaces.
    fn update(&self, _exe: &Path, _landing: Option<&Path>) -> io::Result<Update> {
        Ok(Update::default())
    }

    /// Windows deletes the file when the handle closes, a crash included.
    fn lock(&self) -> io::Result<Option<File>> {
        let root = self.paths()?.settings_dir;
        if !root.exists() {
            return Ok(None);
        }
        let opened = OpenOptions::new()
            .write(true)
            .access_mode(GENERIC_WRITE | DELETE)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(root.join(LOCK));
        match opened {
            Ok(file) => Ok(Some(file)),
            Err(e) if e.raw_os_error() == i32::try_from(ERROR_SHARING_VIOLATION).ok() => {
                Err(busy())
            }
            Err(e) => Err(e),
        }
    }

    fn begin(&self, active: bool) -> io::Result<()> {
        let saved = self.saved()?;
        windows_acl::create_dir(&saved.dir, "O:BAD:P(A;OICI;FA;;;BA)")?;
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
            saved.note_created(dir)?;
            if dir.exists() && !dir.starts_with(&root) && !windows_acl::names(dir, &sid)? {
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

    fn write_program(&self, _update: &Update) -> io::Result<()> {
        Ok(())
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

    fn commit(&self, config: &[u8]) -> io::Result<()> {
        self.write_config(&self.paths()?, &windows_acl::account_sid(ACCOUNT)?, config)
    }

    fn clean(&self) -> io::Result<()> {
        let paths = self.paths()?;
        retry(|| delete_new(&[&paths.key_file, &paths.export_file]))
    }

    /// The service account can create entries in the settings folder, so a
    /// saved folder it made is refused.
    fn pending(&self) -> io::Result<Option<Pending>> {
        let saved = self.saved()?;
        if !saved.exists() {
            return Ok(None);
        }
        let link = fs::symlink_metadata(&saved.dir)?.file_type().is_symlink();
        if link || !windows_acl::owned_by_admins(&saved.dir)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "{} is not owned by Administrators; delete it",
                    saved.dir.display()
                ),
            ));
        }
        let config = self.paths()?.settings_dir.join(CONFIG);
        Ok(Some(Pending {
            held: saved.has(CONFIG) && !config.exists(),
            active: saved.has(ACTIVE),
        }))
    }

    fn restore(&self) -> io::Result<()> {
        let (paths, saved) = (self.paths()?, self.saved()?);
        // Read before anything changes: a damaged mark stops the undo.
        let rule = saved.read(PORT)?;
        let port = match rule.as_deref() {
            None | Some(NO_RULE) => None,
            Some(port) => Some(port.parse().map_err(|_| saved.damaged(PORT))?),
        };
        let granted = saved.read(GRANTED)?;
        let config = paths.settings_dir.join(CONFIG);
        let held = saved.has(CONFIG);
        if held {
            retry(|| delete(&config))?;
        }
        if held || !saved.has(ACTIVE) {
            self.stop()?;
        }
        if let Some(port) = port {
            rule_port(port)?;
        } else if rule.is_some() {
            let _ = rule_delete();
        }
        saved.put_back(&paths.key_file)?;
        saved.put_back(&paths.export_file)?;
        if let Some(granted) = granted {
            let sid = windows_acl::account_sid(ACCOUNT)?;
            for dir in granted.lines().map(Path::new).filter(|d| d.exists()) {
                windows_acl::revoke(dir, &sid)?;
            }
        }
        saved.remove_created()?;
        saved.put_back(&config)
    }

    fn finish(&self) -> io::Result<()> {
        let saved = self.saved()?;
        self.restarts_back(&saved)?;
        retry(|| saved.delete())
    }
}
