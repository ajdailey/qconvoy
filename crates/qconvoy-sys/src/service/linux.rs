//! The systemd unit. Every path is joined to a root, `/` for the system and
//! a temporary directory in tests, and every command and ownership change
//! goes through [`Ops`].
//!
//! `install` uses the unit, `sysusers.d` and `tmpfiles.d` files a package
//! put under `/usr/lib` when present, and otherwise writes them under `/etc`
//! with `ExecStart` naming the binary. It lists each file it writes, the
//! binary copy included, in `/etc/qconvoy/service-files`; `remove` deletes
//! those and keeps the settings, key and landing directory. A change replaces
//! the ones that differ from this version, in `update.rs`.
//!
//! A landing directory outside `/var/lib/qconvoy` gets a drop-in naming it in
//! `ReadWritePaths=`, and the service stages in `.qconvoy-staging` inside it.
//! Under `ProtectSystem=strict` systemd mounts each `ReadWritePaths=` entry
//! separately, so a rename from a staging directory beside the landing
//! directory fails with `EXDEV`.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::names::{self, CONFIG, SAVED};
use super::saved::{INSTALLING, new_name};
use super::{Change, Host, Paths, ServiceMain, Spec, State, UNIT_NAME, beside, unit_path_ok};

mod change;
mod checks;
mod folders;
mod system;
mod update;
use checks::{check_dirs, parse_show};
use system::System;

const UNIT: &str = include_str!("../../../../packaging/systemd/qconvoy-receive.service");
const SYSUSERS: &str = include_str!("../../../../packaging/systemd/qconvoy.sysusers");
const TMPFILES: &str = include_str!("../../../../packaging/systemd/qconvoy.tmpfiles");
const PACKAGE_EXEC: &str = "/usr/bin/qconvoy";
const COPY: &str = "/usr/local/bin/qconvoy";
/// The new [`COPY`] before its rename.
const NEW_COPY: &str = "/usr/local/bin/.qconvoy.service-new";
const SETTINGS: &str = "/etc/qconvoy";
const STATE: &str = "/var/lib/qconvoy";
/// The files `install` writes under `/etc` without a package.
const UNIT_FILE: &str = "/etc/systemd/system/qconvoy-receive.service";
const SYSUSERS_FILE: &str = "/etc/sysusers.d/qconvoy.conf";
const TMPFILES_FILE: &str = "/etc/tmpfiles.d/qconvoy.conf";
const RECORD: &str = "/etc/qconvoy/service-files";
const ACCOUNT: &str = "qconvoy";
/// The drop-in that opens a landing directory outside [`STATE`].
const LANDING_CONF: &str = "/etc/systemd/system/qconvoy-receive.service.d/landing.conf";
/// The staging directory inside a landing directory outside [`STATE`].
pub const INSIDE_STAGING: &str = ".qconvoy-staging";
/// The journal lines [`Host::manager_log`] reads at most.
const JOURNAL_LINES: &str = "50";

/// Who owns a file `install` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// root:root.
    Root,
    /// root:qconvoy.
    RootGroup,
    /// qconvoy:qconvoy.
    Service,
}

/// The commands and ownership changes `install`, `start` and `remove` make.
pub trait Ops: Sync + Send {
    /// Runs `program` with `args`; a nonzero exit is an error.
    fn run(&self, program: &str, args: &[&str]) -> io::Result<()>;
    /// Runs `program` with `args` and returns its standard output; a
    /// nonzero exit is an error.
    fn output(&self, program: &str, args: &[&str]) -> io::Result<String>;
    /// Sets the owner and group of the open `file`.
    fn chown(&self, file: &File, owner: Owner) -> io::Result<()>;
    /// The user who owns `path`, following a link.
    fn owner(&self, path: &Path) -> io::Result<u32>;
    /// Opens the running program, `exe`.
    fn open_exe(&self, exe: &Path) -> io::Result<File>;
    /// The effective user id.
    fn euid(&self) -> u32;
}

/// The systemd host under a root directory.
pub struct Linux {
    root: PathBuf,
    ops: Box<dyn Ops>,
    /// Set when the undo of an unfinished installation left its [`COPY`], which
    /// is the running program: the next installation takes it over.
    copy_kept: AtomicBool,
}

pub(super) fn system() -> &'static Linux {
    static SYSTEM: OnceLock<Linux> = OnceLock::new();
    SYSTEM.get_or_init(|| Linux::new(PathBuf::from("/"), Box::new(System)))
}

impl Linux {
    /// The host under `root`, with `ops` for commands and ownership.
    pub fn new(root: PathBuf, ops: Box<dyn Ops>) -> Linux {
        Linux {
            root,
            ops,
            copy_kept: AtomicBool::new(false),
        }
    }

    /// `path`, absolute on the system, under the root.
    fn at(&self, path: &Path) -> PathBuf {
        let rel: PathBuf = path
            .components()
            .filter(|c| matches!(c, Component::Normal(_)))
            .collect();
        self.root.join(rel)
    }

    /// The first of `candidates` present under the root.
    fn packaged(&self, candidates: &[&str]) -> Option<String> {
        candidates
            .iter()
            .find(|p| self.at(Path::new(p)).is_file())
            .map(|p| (*p).to_string())
    }

    fn install_steps(&self, spec: &Spec<'_>, written: &mut Vec<String>) -> io::Result<Vec<String>> {
        let mut notes = Vec::new();
        let unit = self.packaged(&[
            "/usr/lib/systemd/system/qconvoy-receive.service",
            "/lib/systemd/system/qconvoy-receive.service",
        ]);
        let (sysusers, tmpfiles) = match unit {
            Some(_) => (
                self.packaged(&["/usr/lib/sysusers.d/qconvoy.conf"]),
                self.packaged(&["/usr/lib/tmpfiles.d/qconvoy.conf"]),
            ),
            None => (None, None),
        };
        if unit.is_none() {
            let exec = self.exec_path(spec.exe, written)?;
            let text = unit_text(&exec);
            self.write(UNIT_FILE, text.as_bytes(), 0o644, Owner::Root, written)?;
            notes.push(format!("wrote {UNIT_FILE}, ExecStart {exec}"));
        }
        let sysusers = match sysusers {
            Some(p) => p,
            None => {
                let p = SYSUSERS_FILE;
                self.write(p, SYSUSERS.as_bytes(), 0o644, Owner::Root, written)?;
                p.to_string()
            }
        };
        let tmpfiles = match tmpfiles {
            Some(p) => p,
            None => {
                let p = TMPFILES_FILE;
                self.write(p, TMPFILES.as_bytes(), 0o644, Owner::Root, written)?;
                p.to_string()
            }
        };
        self.ops.run("systemd-sysusers", &[&sysusers])?;
        self.ops.run("systemd-tmpfiles", &["--create", &tmpfiles])?;
        self.dir(Path::new(SETTINGS), 0o750, Owner::RootGroup, false)?;
        let paths = self.paths()?;
        self.write_config(&paths, spec.config)?;
        self.write_keys(&paths, spec.key)?;
        notes.extend(self.folders(spec.landing, spec.staging)?);
        self.write_drop_in(spec.landing, written)?;
        self.ops.run("systemctl", &["daemon-reload"])?;
        Ok(notes)
    }

    fn write_config(&self, paths: &Paths, config: &[u8]) -> io::Result<()> {
        let path = paths.settings_dir.join(CONFIG);
        self.write_at(&path, config, 0o640, Owner::RootGroup)
    }

    fn write_keys(&self, paths: &Paths, key: &[u8]) -> io::Result<()> {
        self.write_at(&paths.key_file, key, 0o600, Owner::Service)?;
        self.write_at(&paths.export_file, key, 0o600, Owner::Root)
    }

    /// Creates `dir` for the service account; one that exists keeps its
    /// owner and mode, with a note.
    fn landing_dir(&self, dir: &Path, notes: &mut Vec<String>) -> io::Result<()> {
        if self.at(dir).exists() {
            notes.push(format!(
                "{} exists: the {ACCOUNT} user must be able to write it",
                dir.display()
            ));
            return Ok(());
        }
        self.dir(dir, 0o750, Owner::Service, true)
    }

    /// Writes [`LANDING_CONF`] for a landing directory outside [`STATE`].
    fn write_drop_in(&self, landing: &Path, written: &mut Vec<String>) -> io::Result<()> {
        if landing.starts_with(STATE) {
            return Ok(());
        }
        self.write(
            LANDING_CONF,
            landing_conf(landing).as_bytes(),
            0o644,
            Owner::Root,
            written,
        )
    }

    /// Lists the files `remove` deletes in [`RECORD`].
    fn write_record(&self, written: &[String]) -> io::Result<()> {
        let mut list = written.join("\n");
        list.push('\n');
        self.write_at(Path::new(RECORD), list.as_bytes(), 0o644, Owner::Root)
    }

    /// The binary the unit starts: `exe` itself when only root can change it
    /// and the folders above it, else a copy at [`COPY`], root-owned 0755.
    fn exec_path(&self, exe: &Path, written: &mut Vec<String>) -> io::Result<String> {
        let target = self.at(Path::new(COPY));
        if self.copy_kept.load(Ordering::SeqCst) {
            self.note_copy(&target)?;
            written.push(COPY.to_string());
            return Ok(COPY.to_string());
        }
        if !self.user_writable(exe, Path::new("/"))? && unit_path_ok(exe) {
            return Ok(exe.display().to_string());
        }
        if target.symlink_metadata().is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!(
                    "{} can be changed by a user other than root and {COPY} exists; remove {COPY} or run qconvoy from a root-owned folder",
                    exe.display()
                ),
            ));
        }
        let bytes = self.running(exe)?;
        if let Some(parent) = Path::new(COPY).parent() {
            self.dir_plain(parent)?;
        }
        let new = self.at(Path::new(NEW_COPY));
        self.replace(&target, &new, &bytes, 0o755, Owner::Root, &|| {
            self.note_copy(&new)
        })?;
        written.push(COPY.to_string());
        Ok(COPY.to_string())
    }

    /// Creates `dir` and its parents with mode 0755 owned by root.
    fn dir_plain(&self, dir: &Path) -> io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(self.at(dir))
    }

    /// [`Self::write_at`] after creating the parents, and records `path` for
    /// `remove`; a new installation also in its mark, before it is written.
    fn write(
        &self,
        path: &str,
        bytes: &[u8],
        mode: u32,
        owner: Owner,
        written: &mut Vec<String>,
    ) -> io::Result<()> {
        if let Some(parent) = Path::new(path).parent() {
            self.dir_plain(parent)?;
        }
        let saved = self.saved()?;
        if saved.has(INSTALLING) {
            saved.add(INSTALLING, Path::new(path))?;
        }
        self.write_at(Path::new(path), bytes, mode, owner)?;
        written.push(path.to_string());
        Ok(())
    }

    /// [`Self::replace`] through `<path>.new`.
    fn write_at(&self, path: &Path, bytes: &[u8], mode: u32, owner: Owner) -> io::Result<()> {
        let at = self.at(path);
        self.replace(&at, &new_name(&at), bytes, mode, owner, &|| Ok(()))
    }

    /// Replaces `at` with `bytes`: the new file `tmp` in the same folder, with
    /// `mode` and `owner`, synced, renamed over it. Durable on return. `whole`
    /// runs before the rename, when `tmp` has its final content.
    fn replace(
        &self,
        at: &Path,
        tmp: &Path,
        bytes: &[u8],
        mode: u32,
        owner: Owner,
        whole: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        let _ = fs::remove_file(tmp);
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(tmp)?;
        // `open` applies the caller's umask, which can hide a file from the
        // service account.
        let done = f
            .set_permissions(fs::Permissions::from_mode(mode))
            .and_then(|()| f.write_all(bytes))
            .and_then(|()| self.ops.chown(&f, owner))
            .and_then(|()| f.sync_all())
            .and_then(|()| whole())
            .and_then(|()| fs::rename(tmp, at));
        if done.is_err() {
            let _ = fs::remove_file(tmp);
        }
        done.and_then(|()| sync_parent(at))
    }

    fn record(&self) -> PathBuf {
        self.at(Path::new(RECORD))
    }

    fn delete(&self, written: &[String]) {
        for path in written.iter().rev() {
            let _ = fs::remove_file(self.at(Path::new(path)));
        }
        let _ = fs::remove_dir(self.at(Path::new("/etc/systemd/system/qconvoy-receive.service.d")));
    }
}

/// The files a list of [`RECORD`]'s form names.
fn listed(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.starts_with('/') && !l.contains(".."))
        .map(str::to_string)
        .collect()
}

/// Syncs the folder `path` is in, so a rename or deletion there is durable.
fn sync_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(dir) => File::open(dir)?.sync_all(),
        None => Ok(()),
    }
}

/// The unit `install` writes, starting `exec`.
fn unit_text(exec: &str) -> String {
    UNIT.replacen(
        &format!("ExecStart={PACKAGE_EXEC} "),
        &format!("ExecStart={exec} "),
        1,
    )
}

/// The text of [`LANDING_CONF`] for `landing`.
fn landing_conf(landing: &Path) -> String {
    format!("[Service]\nReadWritePaths={}\n", landing.display())
}

impl Host for Linux {
    fn paths(&self) -> io::Result<Paths> {
        let settings = PathBuf::from(SETTINGS);
        Ok(Paths {
            key_file: settings.join(names::RECEIVE_KEY),
            export_file: settings.join(names::SENDER_KEY),
            saved_dir: settings.join(SAVED),
            settings_dir: settings,
            default_landing: Path::new(STATE).join("landing"),
            log_file: PathBuf::from("/var/log/qconvoy/qconvoy.log"),
        })
    }

    fn local(&self, path: &Path) -> PathBuf {
        self.at(path)
    }

    fn elevated(&self) -> io::Result<bool> {
        Ok(self.ops.euid() == 0)
    }

    fn installed(&self) -> io::Result<bool> {
        Ok(self.record().is_file())
    }

    fn staging(&self, landing: &Path) -> io::Result<PathBuf> {
        Ok(
            if landing.starts_with(STATE) && landing != Path::new(STATE) {
                beside(landing)
            } else {
                landing.join(INSIDE_STAGING)
            },
        )
    }

    fn install(&self, spec: &Spec<'_>) -> io::Result<Vec<String>> {
        check_dirs(spec.landing, spec.staging)?;
        self.dir(Path::new(SETTINGS), 0o750, Owner::Root, false)?;
        self.begin(false)?;
        let saved = self.saved()?;
        saved.mark(INSTALLING, "\n")?;
        let mut written = Vec::new();
        let mut result = self.install_steps(spec, &mut written).and_then(|notes| {
            self.write_record(&written)?;
            Ok(notes)
        });
        if result.is_err() {
            // Without it, `finish` undoes the installation.
            let _ = fs::remove_file(self.record());
        }
        if let (Err(e), Ok(notes)) = (self.finish(None), &mut result) {
            notes.push(format!("could not delete {}: {e}", saved.dir.display()));
        }
        result
    }

    fn start(&self, enable: bool) -> io::Result<()> {
        if !enable {
            return self.ops.run("systemctl", &["start", UNIT_NAME]);
        }
        self.note_disabled()?;
        self.ops.run("systemctl", &["enable", "--now", UNIT_NAME])
    }

    fn state(&self) -> io::Result<State> {
        let text = self.ops.output(
            "systemctl",
            &[
                "show",
                UNIT_NAME,
                "-p",
                "ActiveState",
                "-p",
                "SubState",
                "-p",
                "MainPID",
                "-p",
                "Result",
            ],
        )?;
        Ok(parse_show(&text))
    }

    fn manager_log(&self, since: SystemTime) -> io::Result<Vec<String>> {
        let secs = since
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let text = self.ops.output(
            "journalctl",
            &[
                "-u",
                UNIT_NAME,
                &format!("--since=@{secs}"),
                "-o",
                "cat",
                "-n",
                JOURNAL_LINES,
                "--no-pager",
                "-q",
            ],
        )?;
        Ok(text.lines().map(str::to_string).collect())
    }

    fn remove(&self, _exe: &Path) -> io::Result<Vec<String>> {
        let record = self.record();
        let written = listed(&fs::read_to_string(&record)?);
        let mut notes = Vec::new();
        if let Err(e) = self.ops.run("systemctl", &["disable", "--now", UNIT_NAME]) {
            notes.push(format!("systemctl disable: {e}"));
        }
        self.delete(&written);
        fs::remove_file(&record)?;
        self.ops.run("systemctl", &["daemon-reload"])?;
        for path in &written {
            notes.push(format!("removed {path}"));
        }
        notes.push(format!("kept {SETTINGS} and {STATE}"));
        Ok(notes)
    }

    fn dispatch(&self, _main: ServiceMain) -> io::Result<u8> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the systemd unit runs qconvoy receive",
        ))
    }
}

#[cfg(test)]
mod tests;
