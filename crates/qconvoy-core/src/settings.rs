//! The settings directory and how paths stored in settings resolve.
//!
//! One directory holds the configuration file and `logs/`:
//!
//! | Mode | Chosen when | Directory |
//! |---|---|---|
//! | [`Mode::Explicit`] | `--settings <dir>` is given | that directory, a relative one against the working directory |
//! | [`Mode::Portable`] | the binary's directory holds `portable.txt` or `qconvoy.toml` | the binary's directory |
//! | [`Mode::PerUser`] | otherwise | the per-user directory of the platform |
//!
//! A stored path resolves against the base directory: the settings directory
//! in explicit mode, the binary's directory otherwise. In explicit and
//! portable mode a path at or under the base is written relative to it, so a
//! moved settings or portable folder keeps working.

use std::path::{Component, Path, PathBuf};

use crate::platform::platform;

/// The marker file that makes a binary's directory portable.
pub const PORTABLE_MARKER: &str = "portable.txt";
/// The configuration file name in the settings directory.
pub const CONFIG_FILE: &str = "qconvoy.toml";

/// How the settings directory was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Named on the command line.
    Explicit,
    /// The binary's directory, marked portable.
    Portable,
    /// The platform's per-user directory.
    PerUser,
}

/// The resolved settings directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// How it was chosen.
    pub mode: Mode,
    /// The directory.
    pub dir: PathBuf,
    /// The binary's directory.
    pub install_dir: PathBuf,
}

/// Resolves the settings directory from `--settings` and the binary's
/// directory; a relative `--settings` resolves against the working
/// directory now, and stays relative only when that cannot be read. `None`
/// when per-user mode applies and the platform's environment names no home
/// directory.
pub fn resolve(explicit: Option<&Path>, install_dir: &Path) -> Option<Settings> {
    let (mode, dir) = if let Some(dir) = explicit {
        (
            Mode::Explicit,
            std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()),
        )
    } else if install_dir.join(PORTABLE_MARKER).is_file() || install_dir.join(CONFIG_FILE).is_file()
    {
        (Mode::Portable, install_dir.to_path_buf())
    } else {
        (Mode::PerUser, platform().user_settings_dir()?)
    };
    Some(Settings {
        mode,
        dir,
        install_dir: install_dir.to_path_buf(),
    })
}

impl Settings {
    /// The configuration file.
    pub fn config_file(&self) -> PathBuf {
        self.dir.join(CONFIG_FILE)
    }

    /// The log directory.
    pub fn log_dir(&self) -> PathBuf {
        self.dir.join("logs")
    }

    /// The directory relative stored paths resolve against: [`Self::dir`] in
    /// explicit mode, [`Self::install_dir`] otherwise.
    pub fn base(&self) -> &Path {
        match self.mode {
            Mode::Explicit => &self.dir,
            Mode::Portable | Mode::PerUser => &self.install_dir,
        }
    }

    /// A stored path as an absolute path: a relative value resolves against
    /// [`Self::base`], never the working directory.
    pub fn resolve_path(&self, stored: &Path) -> PathBuf {
        absolute_under(self.base(), stored)
    }

    /// The text to store for `path`. In explicit and portable mode, a path
    /// whose real path is at or under the real [`Self::base`] is stored
    /// relative to it, `/`-separated, `.` for the directory itself. Per-user
    /// mode stores the path as given.
    pub fn store_path(&self, path: &Path) -> String {
        if self.mode == Mode::PerUser {
            return path.to_string_lossy().into_owned();
        }
        let base = real_path(self.base());
        let target = real_path(&self.resolve_path(path));
        match target.strip_prefix(&base) {
            Ok(rel) if rel.as_os_str().is_empty() => ".".to_string(),
            Ok(rel) => rel
                .components()
                .filter_map(|c| match c {
                    Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/"),
            Err(_) => path.to_string_lossy().into_owned(),
        }
    }
}

/// The real path of `path`: the deepest existing ancestor canonicalized, with
/// the components below it appended, so a file not created yet compares
/// against a canonical base (macOS `/var` is a link to `/private/var`;
/// Windows canonical paths carry `\\?\` and long names). A missing tail with
/// `..` or `.` is returned as given, since appending it lexically could move
/// the path.
fn real_path(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut tail = Vec::new();
    loop {
        if let Ok(real) = std::fs::canonicalize(existing) {
            if tail.iter().any(|c| !matches!(c, Component::Normal(_))) {
                return path.to_path_buf();
            }
            return tail.iter().rev().fold(real, |p, c| p.join(c));
        }
        match (existing.parent(), existing.components().next_back()) {
            (Some(parent), Some(last)) => {
                tail.push(last);
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn absolute_under(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn a_marker_makes_the_binary_directory_portable() {
        let dir = TempDir::new("set");
        let install = dir.path().join("app");
        std::fs::create_dir_all(&install).unwrap();
        assert_ne!(
            resolve(None, &install).map(|s| s.mode),
            Some(Mode::Portable)
        );
        std::fs::write(install.join(PORTABLE_MARKER), b"").unwrap();
        let s = resolve(None, &install).unwrap();
        assert_eq!(
            (s.mode, s.dir.as_path()),
            (Mode::Portable, install.as_path())
        );
        let other = dir.path().join("elsewhere");
        let s = resolve(Some(&other), &install).unwrap();
        assert_eq!((s.mode, s.dir), (Mode::Explicit, other));
    }

    #[test]
    fn a_relative_settings_folder_is_under_the_working_directory() {
        let dir = TempDir::new("set");
        let install = dir.path().join("app");
        let s = resolve(Some(Path::new("conf")), &install).unwrap();
        let cwd = std::env::current_dir().unwrap();
        assert_eq!((s.mode, s.dir), (Mode::Explicit, cwd.join("conf")));
    }

    #[test]
    fn a_moved_portable_folder_keeps_its_paths() {
        let dir = TempDir::new("set");
        let first = dir.path().join("first");
        std::fs::create_dir_all(first.join("in")).unwrap();
        std::fs::write(first.join(CONFIG_FILE), b"").unwrap();
        let s = resolve(None, &first).unwrap();
        let stored = s.store_path(&first.join("in"));
        assert_eq!(stored, "in");
        assert_eq!(s.store_path(&first), ".");
        let outside = dir.path().join("out");
        assert_eq!(s.store_path(&outside), outside.to_string_lossy());
        let moved = dir.path().join("moved");
        std::fs::rename(&first, &moved).unwrap();
        let s = resolve(None, &moved).unwrap();
        assert_eq!(s.mode, Mode::Portable);
        assert_eq!(s.resolve_path(Path::new(&stored)), moved.join("in"));
        assert!(s.resolve_path(Path::new(&stored)).is_dir());
    }

    #[test]
    fn an_explicit_settings_folder_is_the_base() {
        let dir = TempDir::new("set");
        let install = dir.path().join("app");
        let first = dir.path().join("conf");
        std::fs::create_dir_all(first.join("keys")).unwrap();
        let s = resolve(Some(&first), &install).unwrap();
        let stored = s.store_path(&first.join("keys"));
        assert_eq!(stored, "keys");
        assert_eq!(s.store_path(&install), install.to_string_lossy());
        let moved = dir.path().join("moved");
        std::fs::rename(&first, &moved).unwrap();
        let s = resolve(Some(&moved), &install).unwrap();
        assert_eq!(s.resolve_path(Path::new(&stored)), moved.join("keys"));
    }

    // Regression: a file not yet created under a base reached through a
    // link (macOS temp folders) was stored absolute, since only the base
    // canonicalized.
    #[cfg(unix)]
    #[test]
    fn a_missing_file_under_a_linked_base_is_stored_relative() {
        let dir = TempDir::new("set");
        let real = dir.path().join("real");
        std::fs::create_dir_all(&real).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let s = resolve(Some(&link), &dir.path().join("app")).unwrap();
        assert_eq!(
            s.store_path(&link.join("keys").join("peer.key")),
            "keys/peer.key"
        );
        assert_eq!(s.store_path(&real.join("new.key")), "new.key");
        let up = link.join("keys").join("..").join("..").join("x.key");
        assert_eq!(s.store_path(&up), up.to_string_lossy());
    }

    #[test]
    fn a_missing_file_under_the_base_is_stored_relative() {
        let dir = TempDir::new("set");
        let conf = dir.path().join("conf");
        std::fs::create_dir_all(&conf).unwrap();
        let s = resolve(Some(&conf), &dir.path().join("app")).unwrap();
        assert_eq!(
            s.store_path(&conf.join("keys").join("peer.key")),
            "keys/peer.key"
        );
    }

    #[test]
    fn per_user_mode_stores_paths_as_given() {
        let s = Settings {
            mode: Mode::PerUser,
            dir: PathBuf::from("/u"),
            install_dir: PathBuf::from("/opt/qconvoy"),
        };
        assert_eq!(
            s.store_path(Path::new("/opt/qconvoy/in")),
            "/opt/qconvoy/in"
        );
    }
}
