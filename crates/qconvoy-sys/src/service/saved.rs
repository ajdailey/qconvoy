//! The folder a change keeps the replaced files in, and what to undo.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The mark for a service that ran when the change began.
pub(super) const ACTIVE: &str = "active";
const CREATED: &str = "created";

/// The saved folder: the replaced files under their own names, and marks,
/// small files that record what to undo.
pub(super) struct Saved {
    pub dir: PathBuf,
    /// Renames a file, replacing the target.
    pub rename: fn(&Path, &Path) -> io::Result<()>,
}

fn present(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Deletes `path`; a missing file is not an error.
pub(super) fn delete(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

impl Saved {
    fn at(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Where a file is kept as `name`, and the mark that it did not exist.
    fn slot(&self, name: &OsStr) -> (PathBuf, PathBuf) {
        let mut none = name.to_os_string();
        none.push(".none");
        (self.dir.join(name), self.dir.join(none))
    }

    pub fn exists(&self) -> bool {
        present(&self.dir)
    }

    pub fn has(&self, name: &str) -> bool {
        present(&self.at(name))
    }

    /// Writes the mark `name` holding `text`.
    pub fn mark(&self, name: &str, text: &str) -> io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(self.at(name))?;
        f.write_all(text.as_bytes())?;
        f.sync_all()
    }

    /// Deletes the mark `name`.
    #[cfg(windows)]
    pub fn forget(&self, name: &str) -> io::Result<()> {
        delete(&self.at(name))
    }

    /// The text of the mark `name`.
    pub fn read(&self, name: &str) -> io::Result<Option<String>> {
        match fs::read_to_string(self.at(name)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Adds the line `path` to the mark `name`.
    pub fn add(&self, name: &str, path: &Path) -> io::Result<()> {
        let mut text = self.read(name)?.unwrap_or_default();
        text.push_str(&path.to_string_lossy());
        text.push('\n');
        self.mark(name, &text)
    }

    /// Moves the file `place` here, with its owner and permissions, or
    /// records that there is none.
    pub fn take(&self, place: &Path) -> io::Result<()> {
        self.take_as(place.file_name().unwrap_or_default(), place)
    }

    /// [`Self::take`], kept as `name`.
    pub fn take_as(&self, name: &OsStr, place: &Path) -> io::Result<()> {
        let (kept, none) = self.slot(name);
        if present(place) {
            (self.rename)(place, &kept)
        } else {
            File::create(none)?.sync_all()
        }
    }

    /// Undoes [`Self::take`]; nothing to do when it did not run.
    pub fn put_back(&self, place: &Path) -> io::Result<()> {
        self.put_back_as(place.file_name().unwrap_or_default(), place)
    }

    /// Undoes [`Self::take_as`] with the same `name`.
    pub fn put_back_as(&self, name: &OsStr, place: &Path) -> io::Result<()> {
        let (kept, none) = self.slot(name);
        if present(&kept) {
            (self.rename)(&kept, place)
        } else if present(&none) {
            delete(place)
        } else {
            Ok(())
        }
    }

    /// Records the directories a `create_dir_all` of `dir` will create.
    pub fn note_created(&self, dir: &Path) -> io::Result<()> {
        let mut missing: Vec<&Path> = dir.ancestors().take_while(|d| !present(d)).collect();
        missing.reverse();
        for dir in missing {
            self.add(CREATED, dir)?;
        }
        Ok(())
    }

    /// Removes the directories [`Self::note_created`] recorded; one that is
    /// not empty stays.
    pub fn remove_created(&self) -> io::Result<()> {
        let text = self.read(CREATED)?.unwrap_or_default();
        for dir in text.lines().rev() {
            let _ = fs::remove_dir(dir);
        }
        Ok(())
    }

    /// Deletes the folder and what is in it.
    pub fn delete(&self) -> io::Result<()> {
        match fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}
