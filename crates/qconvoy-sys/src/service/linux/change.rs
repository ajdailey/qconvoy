//! The steps of a change on the systemd host. The unit names neither the port
//! nor the key; only a landing directory outside [`STATE`] is registered,
//! through its drop-in. The program and unit files are in `update.rs`.

use std::fs::{self, DirBuilder, File, Permissions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use super::checks::check_dirs;
use super::update::program_mark;
use super::{
    COPY, LANDING_CONF, Linux, NEW_COPY, Owner, RECORD, SETTINGS, STATE, listed, sync_parent,
};
use crate::file::open_or_create_no_follow;
use crate::service::names::CONFIG;
use crate::service::paths::in_use;
use crate::service::saved::{ACTIVE, INSTALLING, Saved, delete, delete_new};
use crate::service::{
    Change, Host, Lock, Pending, UNIT_NAME, Update, busy, open_plain, same_config,
};

/// The file [`Change::lock`] locks. It stays until a restart.
const LOCK: &str = "/run/qconvoy-service.lock";
/// The mark holding the text of [`RECORD`].
const FILES: &str = "service-files";
/// The mark holding the [`identity`] of the [`COPY`] that a new installation
/// wrote.
const COPIED: &str = "copy";
/// The mark for a unit that was not enabled at boot.
const DISABLED: &str = "disabled";

/// Renames and syncs both directories.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)?;
    for dir in [from.parent(), to.parent()].into_iter().flatten() {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// The file `path` itself: its inode, size and time of change. Another file in
/// its place differs in one of them, also when it gets the same inode.
fn identity(path: &Path) -> io::Result<String> {
    let meta = path.symlink_metadata()?;
    let (ino, len) = (meta.ino(), meta.len());
    Ok(format!(
        "{ino} {len} {}.{:09}",
        meta.mtime(),
        meta.mtime_nsec()
    ))
}

impl Linux {
    /// Records that a new installation wrote the program `file`, which is or
    /// becomes [`COPY`].
    pub(super) fn note_copy(&self, file: &Path) -> io::Result<()> {
        self.saved()?.mark(COPIED, &identity(file)?)
    }

    /// Deletes the [`COPY`] that an unfinished installation wrote. Another
    /// program there stays, and so does the running one.
    fn delete_copy(&self, saved: &Saved) -> io::Result<()> {
        delete(&self.at(Path::new(NEW_COPY)))?;
        let copy = self.at(Path::new(COPY));
        let wrote = saved.read(COPIED)?;
        if wrote.is_none() || identity(&copy).ok() != wrote {
            return Ok(());
        }
        let running = self.ops.open_exe(Path::new("/proc/self/exe"))?.metadata()?;
        let there = copy.symlink_metadata()?;
        if (running.dev(), running.ino()) == (there.dev(), there.ino()) {
            self.copy_kept.store(true, Ordering::SeqCst);
            return Ok(());
        }
        delete(&copy)
    }

    pub(super) fn saved(&self) -> io::Result<Saved> {
        Ok(Saved {
            dir: self.at(&self.paths()?.saved_dir),
            rename,
        })
    }

    /// Records, while a change runs, a unit that is not enabled, which the
    /// caller is about to enable.
    pub(super) fn note_disabled(&self) -> io::Result<()> {
        let saved = self.saved()?;
        let enabled = || {
            self.ops
                .run("systemctl", &["is-enabled", "--quiet", UNIT_NAME])
        };
        if saved.exists() && enabled().is_err() {
            saved.mark(DISABLED, "")?;
        }
        Ok(())
    }

    fn begin_in(&self, saved: &Saved, active: bool) -> io::Result<()> {
        let dir = File::open(&saved.dir)?;
        dir.set_permissions(Permissions::from_mode(0o700))?;
        self.ops.chown(&dir, Owner::Root)?;
        if active {
            saved.mark(ACTIVE, "")?;
        }
        Ok(())
    }

    /// Deletes the empty folders that the installation or change created and
    /// that are not in `used`.
    fn folders_back(&self, saved: &Saved, used: Option<&[PathBuf]>) -> io::Result<()> {
        for dir in saved.created()? {
            if in_use(&dir, used) {
                continue;
            }
            if let Ok(dir) = dir.strip_prefix(&self.root) {
                let _ = self.remove_empty(&Path::new("/").join(dir));
            }
        }
        Ok(())
    }
}

impl Change for Linux {
    /// Any `qconvoy` may change the service, as any may remove it: only root
    /// can run either. No setup moves an install, so `from` is refused.
    fn check_exe(&self, _exe: &Path, from: Option<&Path>) -> io::Result<()> {
        if from.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "--moved-from is for the Windows setup",
            ));
        }
        Ok(())
    }

    fn check_landing(&self, landing: &Path, staging: &Path) -> io::Result<()> {
        check_dirs(landing, staging)?;
        for dir in [landing, staging] {
            if fs::metadata(self.at(dir)).is_ok_and(|m| !m.is_dir()) {
                return Err(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    format!("{} is not a folder", dir.display()),
                ));
            }
        }
        Ok(())
    }

    fn update(&self, exe: &Path, landing: Option<&Path>) -> io::Result<Update> {
        self.compare(exe, landing)
    }

    /// A file only root can open, so the service account cannot hold it.
    fn lock(&self) -> io::Result<Lock> {
        if let Some(dir) = Path::new(LOCK).parent() {
            self.dir_plain(dir)?;
        }
        let file = open_or_create_no_follow(&self.at(Path::new(LOCK)))?;
        match file.try_lock() {
            Ok(()) => Ok(Lock::new(Ok(self.at(Path::new(SETTINGS)).is_dir()), file)),
            Err(TryLockError::WouldBlock) => Err(busy()),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    /// Only root can create a file in the settings folder.
    fn open_file(&self, file: &Path) -> io::Result<Option<File>> {
        open_plain(file)
    }

    fn begin(&self, active: bool) -> io::Result<()> {
        let saved = self.saved()?;
        DirBuilder::new().mode(0o700).create(&saved.dir)?;
        let begun = self.begin_in(&saved, active);
        if begun.is_err() {
            let _ = saved.delete();
        }
        begun
    }

    fn folders(&self, landing: &Path, staging: &Path) -> io::Result<Vec<String>> {
        let saved = self.saved()?;
        let mut notes = Vec::new();
        for dir in [landing, staging] {
            saved.note_created(&self.at(dir))?;
            self.landing_dir(dir, &mut notes)?;
        }
        Ok(notes)
    }

    fn hold(&self, config: &[u8]) -> io::Result<()> {
        let saved = self.saved()?;
        saved.take(&self.at(&self.paths()?.settings_dir).join(CONFIG))?;
        same_config(&saved.dir.join(CONFIG), config)
    }

    fn stop(&self) -> io::Result<()> {
        if !self.installed()? {
            return Ok(());
        }
        self.ops.run("systemctl", &["stop", UNIT_NAME])
    }

    fn write_program(&self, update: &Update) -> io::Result<()> {
        self.replace_program(&self.saved()?, update)
    }

    fn write_key(&self, key: &[u8]) -> io::Result<()> {
        let (paths, saved) = (self.paths()?, self.saved()?);
        saved.take(&self.at(&paths.key_file))?;
        saved.take(&self.at(&paths.export_file))?;
        self.write_keys(&paths, key)
    }

    fn register(
        &self,
        _exe: &Path,
        _port: Option<(u16, u16)>,
        landing: Option<&Path>,
    ) -> io::Result<Vec<String>> {
        let Some(landing) = landing else {
            return Ok(Vec::new());
        };
        let saved = self.saved()?;
        let mut record = fs::read_to_string(self.record())?;
        if !record.ends_with('\n') {
            record.push('\n');
        }
        saved.mark(FILES, &record)?;
        saved.take(&self.at(Path::new(LANDING_CONF)))?;
        let mut written: Vec<String> = record
            .lines()
            .filter(|l| *l != LANDING_CONF)
            .map(str::to_string)
            .collect();
        // Recorded first: `remove` deletes a file that is recorded and missing.
        if !landing.starts_with(STATE) {
            written.push(LANDING_CONF.to_string());
        }
        self.write_record(&written)?;
        self.write_drop_in(landing, &mut Vec::new())?;
        self.ops.run("systemctl", &["daemon-reload"])?;
        Ok(Vec::new())
    }

    /// The installation adds no firewall rule.
    fn port_note(&self, _port: u16) -> Option<String> {
        None
    }

    fn commit(&self, config: &[u8]) -> io::Result<()> {
        self.write_config(&self.paths()?, config)
    }

    fn clean(&self) -> io::Result<()> {
        let paths = self.paths()?;
        delete_new(&[&self.at(&paths.key_file), &self.at(&paths.export_file)])
    }

    fn pending(&self) -> io::Result<Option<Pending>> {
        let saved = self.saved()?;
        if !saved.exists() {
            return Ok(None);
        }
        let config = self.at(&self.paths()?.settings_dir).join(CONFIG);
        Ok(Some(Pending {
            held: saved.has(CONFIG) && !config.exists(),
            active: saved.has(ACTIVE),
        }))
    }

    fn restore(&self) -> io::Result<()> {
        let (paths, saved) = (self.paths()?, self.saved()?);
        // Read before anything changes: a damaged mark stops the undo.
        let record = saved.read(FILES)?;
        if record.as_ref().is_some_and(|r| !r.ends_with('\n')) {
            return Err(saved.damaged(FILES));
        }
        let program = program_mark(&saved)?;
        let config = self.at(&paths.settings_dir).join(CONFIG);
        let held = saved.has(CONFIG);
        if held {
            delete(&config)?;
            // Before the old program is back: it can ignore a setting in it.
            sync_parent(&config)?;
        }
        if held || !saved.has(ACTIVE) {
            self.stop()?;
        }
        self.restore_program(&saved, program.as_deref())?;
        // An older `qconvoy` can have removed the service since then: only the
        // settings and keys are put back.
        let installed = self.installed()?;
        if let Some(record) = record.filter(|_| installed) {
            saved.put_back(&self.at(Path::new(LANDING_CONF)))?;
            self.write_at(Path::new(RECORD), record.as_bytes(), 0o644, Owner::Root)?;
            self.ops.run("systemctl", &["daemon-reload"])?;
        }
        if installed && saved.has(DISABLED) {
            self.ops
                .run("systemctl", &["disable", "--quiet", UNIT_NAME])?;
        }
        saved.put_back(&self.at(&paths.key_file))?;
        saved.put_back(&self.at(&paths.export_file))?;
        // The settings put back name none of them.
        self.folders_back(&saved, Some(&[]))?;
        saved.put_back(&config)
    }

    fn finish(&self, used: Option<&[PathBuf]>) -> io::Result<()> {
        // Removes only an empty folder.
        if let Some(dir) = Path::new(LANDING_CONF).parent() {
            let _ = fs::remove_dir(self.at(dir));
        }
        let saved = self.saved()?;
        let new = saved.read(INSTALLING)?;
        let complete = match new {
            Some(_) => self.installed()?,
            None => saved.has(CONFIG),
        };
        if complete {
            saved.keep_created()?;
            sync_parent(&saved.dir.join(INSTALLING))?;
        } else {
            let used = if new.is_some() {
                Some([].as_slice())
            } else {
                used
            };
            if let Some(files) = new {
                self.delete(&listed(&files));
                self.delete_copy(&saved)?;
            }
            self.folders_back(&saved, used)?;
        }
        self.forget_program(&saved)?;
        saved.delete()
    }
}
