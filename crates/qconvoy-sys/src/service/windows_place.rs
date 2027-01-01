//! Where the landing and staging folders may be.
//!
//! The service account gets the right to change the two folders and everything
//! in them, which must not reach the settings, the keys or a whole drive.
//! Folders are compared by their identity on the volume, so the spelling of a
//! path, an 8.3 name or a share does not matter.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf, absolute};

use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, READ_CONTROL, VOLUME_NAME_NT,
};

use super::names;
use super::paths::{beside, resolved};
use super::windows::plain;
use super::windows_path::{by_path, final_path};
use crate::file::identity;
use crate::windows_acl::owned_by_admins;

/// A folder that need not be there yet.
struct Place {
    /// Without links, the missing part as given.
    real: PathBuf,
    /// The levels of `real`, innermost first, with the identity of each that is
    /// there.
    levels: Vec<(PathBuf, Option<(u64, u128)>)>,
}

impl Place {
    fn new(dir: &Path) -> io::Result<Place> {
        let real = resolved(&absolute(dir)?)?;
        let mut levels = Vec::new();
        for level in real.ancestors() {
            let id = match by_path(level, FILE_READ_ATTRIBUTES, 0) {
                // A file system without file ids cannot hold the settings.
                Ok(folder) => identity(&folder).ok(),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => {
                    return Err(io::Error::new(
                        e.kind(),
                        format!("{}: {e}", level.display()),
                    ));
                }
            };
            levels.push((level.to_path_buf(), id));
        }
        Ok(Place { real, levels })
    }

    /// The path of `self` below `above`, empty for the same folder; `None` when
    /// it is not in it.
    fn below(&self, above: &Place) -> Option<PathBuf> {
        let id = above.levels.first().and_then(|(_, id)| *id);
        let (level, _) = self.levels.iter().find(|(level, there)| {
            (id.is_some() && *there == id) || same_text(level, &above.real)
        })?;
        self.real.strip_prefix(level).ok().map(Path::to_path_buf)
    }

    /// True for the root of a drive, of a share and of a volume that is mounted
    /// in a folder.
    fn is_root(&self) -> bool {
        let root = |folder: &File| {
            final_path(folder, VOLUME_NAME_NT)
                .is_ok_and(|path| path.as_os_str().as_encoded_bytes().ends_with(b"\\"))
        };
        self.real.parent().is_none()
            || by_path(&self.real, FILE_READ_ATTRIBUTES, 0).is_ok_and(|folder| root(&folder))
    }
}

fn same_text(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn refused(dir: &Path, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{} {why}", dir.display()),
    )
}

/// The first of the files that only an administrator's command writes in the folder
/// `dir`. A file of another owner has landed there under that name.
fn admin_file(dir: &Path) -> Option<&'static str> {
    names::ADMIN_FILES.into_iter().find(|name| {
        let file = by_path(&dir.join(name), READ_CONTROL, FILE_FLAG_OPEN_REPARSE_POINT);
        file.is_ok_and(|file| owned_by_admins(&file).unwrap_or(false))
    })
}

/// Checks a landing folder and its staging folder as [`own`] does. In the settings
/// folder `root`, the landing folder cannot be a staging folder or in one: that
/// holds the records of another landing folder.
pub(super) fn check(landing: &Path, staging: &Path, root: &Path) -> io::Result<()> {
    if own(landing, root)?
        && let Some(below) = Place::new(landing)?.below(&Place::new(root)?)
        && below
            .iter()
            .any(|name| names::is_staging(&name.to_string_lossy()))
    {
        return Err(refused(
            landing,
            "is a staging folder or in one; give another folder",
        ));
    }
    own(staging, root).map(|_| ())
}

/// Checks the landing or staging folder `dir`; true when it is in the settings folder
/// `root`, whose permissions give the service its access. `InvalidInput` for
///
/// - the root of a volume, `root` and a folder above it;
/// - a folder in `root` whose first level has one of the service's [`names`], except
///   the default landing and staging folder;
/// - a folder in `root` that holds a settings or key file.
pub(super) fn own(dir: &Path, root: &Path) -> io::Result<bool> {
    let (place, settings) = (Place::new(dir)?, Place::new(root)?);
    if place.is_root() {
        return Err(refused(dir, "is the root of a drive; give a folder on it"));
    }
    let above = || {
        let root = plain(root);
        let why = format!("is the service's folder {root}, or is above it; give another folder");
        refused(dir, &why)
    };
    let Some(below) = place.below(&settings) else {
        if settings.below(&place).is_none() {
            return Ok(false);
        }
        return Err(above());
    };
    let landing = Path::new(names::LANDING);
    if [landing, &beside(landing)]
        .iter()
        .any(|d| same_text(&below, d))
    {
        return Ok(true);
    }
    let Some(first) = below.iter().next() else {
        return Err(above());
    };
    // A `:` names a stream, or the folder itself.
    if names::is_own(&first.to_string_lossy()) || below.to_string_lossy().contains(':') {
        return Err(refused(
            dir,
            &format!(
                "has the name of a file or folder of the service in {}, or is in it; give another folder",
                plain(root)
            ),
        ));
    }
    if let Some(name) = admin_file(&place.real) {
        return Err(refused(
            dir,
            &format!("holds the settings or key file {name}; give another folder"),
        ));
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
