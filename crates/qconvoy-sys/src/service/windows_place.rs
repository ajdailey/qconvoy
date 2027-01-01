//! Where the landing and staging folders may be.
//!
//! The service account gets the right to change the two folders and everything
//! in them, which must not reach the settings, the keys or a whole drive.
//! Folders are compared by their identity on the volume, so the spelling of a
//! path, an 8.3 name or a share does not matter.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf, absolute};

use windows_sys::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES, VOLUME_NAME_NT};

use super::paths::{beside, resolved};
use super::windows::plain;
use super::windows_path::{by_path, final_path};
use crate::file::identity;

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

/// Checks the landing or staging folder `dir`; true for the default ones, which
/// are in the settings folder `root`. `InvalidInput` for the root of a volume, for
/// `root`, a folder above it and any other folder in it.
pub(super) fn own(dir: &Path, root: &Path) -> io::Result<bool> {
    let (place, settings) = (Place::new(dir)?, Place::new(root)?);
    let refused = |why: String| {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} {why}", dir.display()),
        ))
    };
    if place.is_root() {
        return refused("is the root of a drive; give a folder on it".into());
    }
    let landing = Path::new("landing");
    match place.below(&settings) {
        Some(below)
            if [landing, &beside(landing)]
                .iter()
                .any(|d| same_text(&below, d)) =>
        {
            Ok(true)
        }
        None if settings.below(&place).is_none() => Ok(false),
        _ => refused(format!(
            "is the service's folder {}, or is in it or above it; give another folder",
            plain(root)
        )),
    }
}

#[cfg(test)]
mod tests;
