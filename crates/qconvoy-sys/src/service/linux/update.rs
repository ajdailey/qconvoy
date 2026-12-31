//! The program and unit files of an installed service, compared with the
//! running `qconvoy` and replaced as one step of a change.
//!
//! Only the files listed in [`RECORD`] are replaced. A package's program and
//! an administrator's drop-ins are not in it. The old program stays beside the
//! new one until the change is complete, since the saved folder can be on
//! another file system.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use super::{
    COPY, LANDING_CONF, Linux, Owner, PACKAGE_EXEC, STATE, SYSUSERS, SYSUSERS_FILE, TMPFILES,
    TMPFILES_FILE, UNIT_FILE, landing_conf, sync_parent, unit_text,
};
use crate::service::saved::{Saved, delete};
use crate::service::{Host, Program, Update, unit_path_ok};

/// The replaced [`COPY`], a hard link beside it.
const OLD: &str = "/usr/local/bin/.qconvoy.service-old";
/// The new [`COPY`] before its rename.
const NEW: &str = "/usr/local/bin/.qconvoy.service-new";
/// The mark for a replaced [`COPY`]: [`KEPT`], or [`MISSING`] when there was
/// none.
const PROGRAM: &str = "program";
const KEPT: &str = "kept";
const MISSING: &str = "missing";
/// The mark for replaced unit files.
const UNITS: &str = "units";
/// The files that start the service, each with its name in the saved folder.
const PLACES: [(&str, &str); 4] = [
    ("unit", UNIT_FILE),
    ("sysusers", SYSUSERS_FILE),
    ("tmpfiles", TMPFILES_FILE),
    ("landing.conf", LANDING_CONF),
];
/// The largest program read.
const MAX_PROGRAM: u64 = 256 * 1024 * 1024;

impl Linux {
    /// The content of the running program, `exe`, read from one open file.
    pub(super) fn running(&self, exe: &Path) -> io::Result<Vec<u8>> {
        read(self.ops.open_exe(exe)?)
            .map_err(|e| io::Error::new(e.kind(), format!("read {}: {e}", exe.display())))
    }

    /// [`crate::service::Change::update`].
    pub(super) fn compare(&self, exe: &Path, landing: Option<&Path>) -> io::Result<Update> {
        let record = fs::read_to_string(self.record())?;
        let ours = |path: &str| record.lines().any(|l| l == path);
        let mut update = Update::default();
        let mut want = Vec::new();
        if ours(UNIT_FILE) {
            let (exec, program) = self.program(exe, ours(COPY))?;
            update.program = program;
            want.push((UNIT_FILE, unit_text(&exec)));
        } else if !self.runs(Path::new(PACKAGE_EXEC), &self.running(exe)?)? {
            return Err(other_program(format!(
                "the service runs {PACKAGE_EXEC} of the installed package; upgrade the package and use its qconvoy"
            )));
        }
        want.push((SYSUSERS_FILE, SYSUSERS.to_string()));
        want.push((TMPFILES_FILE, TMPFILES.to_string()));
        if let Some(landing) = landing.filter(|dir| !dir.starts_with(STATE)) {
            want.push((LANDING_CONF, landing_conf(landing)));
        }
        for (path, text) in want {
            if ours(path) && !self.holds(path, text.as_bytes())? {
                update.files.push((PathBuf::from(path), text));
            }
        }
        Ok(update)
    }

    /// The program the unit must name, and what to replace for it. `copied`
    /// is true when `install` wrote [`COPY`].
    fn program(&self, exe: &Path, copied: bool) -> io::Result<(String, Option<Program>)> {
        let old = if copied {
            PathBuf::from(COPY)
        } else {
            self.unit_program()?
        };
        let named = old.display().to_string();
        let content = self.running(exe)?;
        if self.runs(&old, &content)? {
            return Ok((named, None));
        }
        let (new, content) = if copied {
            (named.clone(), Some(content))
        } else if exe != old && !self.user_writable(exe, Path::new("/"))? && unit_path_ok(exe) {
            (exe.display().to_string(), None)
        } else {
            return Err(other_program(format!(
                "the service runs {named}, which qconvoy service install did not write; replace that file with this qconvoy and restart the service"
            )));
        };
        // The version query runs the old program as root, by the path that was
        // checked: a link in `old` can lead elsewhere by then.
        let real = self.only_roots(&self.at(&old), &self.root);
        let program = Program {
            old_version: real.ok().flatten().and_then(|real| self.version(&real)),
            old,
            new: PathBuf::from(&new),
            content,
        };
        Ok((new, Some(program)))
    }

    /// The program [`UNIT_FILE`] starts.
    fn unit_program(&self) -> io::Result<PathBuf> {
        fs::read_to_string(self.at(Path::new(UNIT_FILE)))?
            .lines()
            .find_map(|l| l.strip_prefix("ExecStart=")?.split_whitespace().next())
            .map(PathBuf::from)
            .filter(|path| unit_path_ok(path))
            .ok_or_else(|| io::Error::other(format!("{UNIT_FILE} names no program")))
    }

    /// True when `program` holds `content`. The running `qconvoy` started from
    /// `program` proves nothing: a recovery can have put the old one back.
    fn runs(&self, program: &Path, content: &[u8]) -> io::Result<bool> {
        let program = self.at(program);
        // Opening a pipe would wait for its writer.
        match fs::metadata(&program) {
            Ok(meta) if meta.is_file() && meta.len() == len(content) => {
                Ok(read(File::open(&program)?)? == content)
            }
            Ok(_) => Ok(false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// True when the file `path` holds `text`.
    fn holds(&self, path: &str, text: &[u8]) -> io::Result<bool> {
        match File::open(self.at(Path::new(path))) {
            Ok(file) => Ok(read(file)? == text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// The version `program --version` prints.
    fn version(&self, program: &Path) -> Option<String> {
        let text = self.ops.output(program.to_str()?, &["--version"]).ok()?;
        let version = text.lines().next()?.strip_prefix("qconvoy ")?;
        let plain = |c: char| c.is_ascii_alphanumeric() || ".+-~".contains(c);
        (!version.is_empty() && version.len() <= 64 && version.chars().all(plain))
            .then(|| version.to_string())
    }

    /// [`crate::service::Change::write_program`].
    pub(super) fn replace_program(&self, saved: &Saved, update: &Update) -> io::Result<()> {
        let content = update.program.as_ref().and_then(|p| p.content.as_deref());
        if let Some(content) = content {
            let (copy, old) = (self.at(Path::new(COPY)), self.at(Path::new(OLD)));
            let there = copy.symlink_metadata().is_ok();
            delete(&old)?;
            // The mark comes first: `restore` and `finish` look for both
            // files only with it.
            saved.mark(PROGRAM, if there { KEPT } else { MISSING })?;
            if there {
                fs::hard_link(&copy, &old)?;
                sync_parent(&old)?;
            }
            self.replace(&copy, &self.at(Path::new(NEW)), content, 0o755, Owner::Root)?;
        }
        if update.files.is_empty() {
            return Ok(());
        }
        saved.mark(UNITS, "")?;
        for (path, text) in &update.files {
            let at = self.at(path);
            let name = PLACES.iter().find(|(_, p)| Path::new(p) == path);
            let (name, _) = name.ok_or(io::ErrorKind::InvalidInput)?;
            if let Some(dir) = path.parent() {
                self.dir_plain(dir)?;
            }
            saved.take_as(OsStr::new(name), &at)?;
            self.write_at(path, text.as_bytes(), 0o644, Owner::Root)?;
        }
        let replaced = |path: &str| update.files.iter().any(|(p, _)| p == Path::new(path));
        if replaced(SYSUSERS_FILE) {
            self.ops.run("systemd-sysusers", &[SYSUSERS_FILE])?;
        }
        if replaced(TMPFILES_FILE) {
            self.ops
                .run("systemd-tmpfiles", &["--create", TMPFILES_FILE])?;
        }
        self.ops.run("systemctl", &["daemon-reload"])
    }

    /// Undoes [`Self::replace_program`]; `program` is from [`program_mark`]. A
    /// service that an older `qconvoy` removed since then keeps no program or
    /// unit.
    pub(super) fn restore_program(&self, saved: &Saved, program: Option<&str>) -> io::Result<()> {
        if !self.installed()? {
            return Ok(());
        }
        let copy = self.at(Path::new(COPY));
        let old = self.at(Path::new(OLD));
        match program {
            Some(KEPT) if old.symlink_metadata().is_ok() => {
                fs::rename(&old, &copy)?;
                sync_parent(&copy)?;
            }
            Some(MISSING) => {
                delete(&copy)?;
                sync_parent(&copy)?;
            }
            _ => {}
        }
        if saved.has(UNITS) {
            for (name, path) in PLACES {
                saved.put_back_as(OsStr::new(name), &self.at(Path::new(path)))?;
            }
            self.ops.run("systemctl", &["daemon-reload"])?;
        }
        Ok(())
    }

    /// Deletes what [`Self::replace_program`] left beside [`COPY`].
    pub(super) fn forget_program(&self, saved: &Saved) -> io::Result<()> {
        if saved.has(PROGRAM) {
            delete(&self.at(Path::new(OLD)))?;
            delete(&self.at(Path::new(NEW)))?;
        }
        Ok(())
    }
}

/// The mark [`PROGRAM`].
pub(super) fn program_mark(saved: &Saved) -> io::Result<Option<String>> {
    match saved.read(PROGRAM)? {
        Some(text) if text != KEPT && text != MISSING => Err(saved.damaged(PROGRAM)),
        mark => Ok(mark),
    }
}

fn other_program(text: String) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, text)
}

fn len(content: &[u8]) -> u64 {
    u64::try_from(content.len()).unwrap_or(u64::MAX)
}

/// The content of `file`, at most [`MAX_PROGRAM`] bytes.
fn read(file: File) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    file.take(MAX_PROGRAM.saturating_add(1))
        .read_to_end(&mut content)?;
    if len(&content) > MAX_PROGRAM {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "larger than 256 MiB",
        ));
    }
    Ok(content)
}
