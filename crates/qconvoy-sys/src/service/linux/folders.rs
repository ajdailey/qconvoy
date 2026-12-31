//! Directories reached level by level through open handles.
//!
//! The service account owns [`STATE`](super::STATE) and every landing
//! directory, so it can replace a name in them at any moment. A walk follows a
//! link only in a directory that only root can change, and makes each change
//! through the handle of the directory it is in.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use rustix::fs::{AtFlags, Dir, Mode, OFlags, mkdirat, open, openat, readlinkat, unlinkat};
use rustix::io::Errno;

use super::{Linux, Owner};

/// The most links in one path, as in Linux.
const LINKS: u32 = 40;
const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC);

fn named(shown: &Path, e: impl Into<io::Error>) -> io::Error {
    let e = e.into();
    io::Error::new(e.kind(), format!("{}: {e}", shown.display()))
}

fn invalid(shown: &Path, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{} {why}", shown.display()),
    )
}

/// True when only root can add, replace or delete a name in `dir`. This
/// process runs as root outside tests.
fn only_root_changes(dir: &File) -> io::Result<bool> {
    let meta = dir.metadata()?;
    let me = rustix::process::geteuid().as_raw();
    Ok([0, me].contains(&meta.uid()) && meta.mode() & 0o022 == 0)
}

/// The target of `name` in `dir`; `None` when it is not a link.
fn link(dir: &File, name: &OsStr) -> Option<PathBuf> {
    let target = readlinkat(dir, name, Vec::new()).ok()?;
    Some(PathBuf::from(OsStr::from_bytes(target.as_bytes())))
}

/// Opens `name` in `dir`; an error for a link.
fn enter(dir: &File, name: &OsStr) -> Result<File, Errno> {
    openat(dir, name, DIRECTORY | OFlags::NOFOLLOW, Mode::empty()).map(File::from)
}

/// Walks `path` from `at`, the directory `shown`. `create` makes missing
/// directories with mode 0755, though none in the target of a link.
fn walk(
    mut at: File,
    mut shown: PathBuf,
    path: &Path,
    create: bool,
    links: u32,
) -> io::Result<File> {
    for part in path.components() {
        let name = match part {
            Component::Normal(name) => name,
            Component::ParentDir => OsStr::new(".."),
            Component::RootDir => {
                at = File::from(open("/", DIRECTORY, Mode::empty())?);
                shown = PathBuf::from("/");
                continue;
            }
            Component::CurDir | Component::Prefix(_) => continue,
        };
        shown.push(name);
        let mut next = enter(&at, name);
        if create && matches!(next, Err(Errno::NOENT)) {
            match mkdirat(&at, name, Mode::from_raw_mode(0o755)) {
                Ok(()) | Err(Errno::EXIST) => next = enter(&at, name),
                Err(e) => return Err(named(&shown, e)),
            }
        }
        at = match (next, link(&at, name)) {
            (Ok(dir), _) => dir,
            (Err(e), None) => return Err(named(&shown, e)),
            (Err(_), Some(_)) if links == 0 => return Err(named(&shown, Errno::LOOP)),
            (Err(_), Some(target)) => {
                if !only_root_changes(&at)? {
                    return Err(invalid(
                        &shown,
                        "is a symbolic link in a directory that not only root can change; give the directory it leads to",
                    ));
                }
                let from = shown.parent().unwrap_or(Path::new("/")).to_path_buf();
                walk(at, from, &target, false, links.saturating_sub(1))?
            }
        };
    }
    Ok(at)
}

impl Linux {
    /// The handle of the directory that holds `path`, and the last name in
    /// `path`. `create` makes missing directories, mode 0755 owned by root.
    fn parent<'a>(&self, path: &'a Path, create: bool) -> io::Result<(File, &'a OsStr)> {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(invalid(path, "is not a directory the service can use"));
        };
        let root = File::from(open(&self.root, DIRECTORY, Mode::empty())?);
        let below = parent.strip_prefix("/").unwrap_or(parent);
        let dir = walk(root, PathBuf::from("/"), below, create, LINKS)?;
        Ok((dir, name))
    }

    /// Creates `path` (its parents 0755) with `mode` and `owner`. One that is
    /// there gets both, or is an error when `new`.
    pub(super) fn dir(&self, path: &Path, mode: u32, owner: Owner, new: bool) -> io::Result<()> {
        let (parent, name) = self.parent(path, true)?;
        match mkdirat(&parent, name, Mode::from_raw_mode(mode)) {
            Ok(()) => {}
            Err(Errno::EXIST) if link(&parent, name).is_some() => {
                return Err(invalid(path, "is a symbolic link"));
            }
            Err(Errno::EXIST) if !new => {}
            Err(e) => return Err(named(path, e)),
        }
        let dir = enter(&parent, name).map_err(|e| named(path, e))?;
        // The name can lead to another directory by now.
        if new && !(dir.metadata()?.uid() == rustix::process::geteuid().as_raw() && empty(&dir)?) {
            return Err(invalid(path, "was replaced while it was created"));
        }
        dir.set_permissions(fs::Permissions::from_mode(mode))?;
        self.ops.chown(&dir, owner)
    }

    /// Deletes the directory `path` when it is empty.
    pub(super) fn remove_empty(&self, path: &Path) -> io::Result<()> {
        let (parent, name) = self.parent(path, false)?;
        unlinkat(&parent, name, AtFlags::REMOVEDIR).map_err(|e| named(path, e))
    }
}

fn empty(dir: &File) -> io::Result<bool> {
    for entry in Dir::read_from(dir)? {
        if ![c".", c".."].contains(&entry?.file_name()) {
            return Ok(false);
        }
    }
    Ok(true)
}
