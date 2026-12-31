//! The folder a change keeps the replaced files in, and what to undo.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The mark for a service that ran when the change began.
pub(super) const ACTIVE: &str = "active";
/// The mark of a new installation. Linux lists in it the files `remove`
/// deletes, each before it is written.
pub(super) const INSTALLING: &str = "new-install";
const CREATED: &str = "created";
/// The mark listing the folders the service account was granted.
pub(super) const GRANTED: &str = "granted";

/// The saved folder: the replaced files under their own names, and marks,
/// small files that record what to undo.
pub(super) struct Saved {
    pub dir: PathBuf,
    /// Renames a file, replacing the target, and syncs both folders.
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

/// The name a replacement of `path` is written under before its rename.
pub(super) fn new_name(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    path.with_file_name(name)
}

/// Deletes the [`new_name`] file of each of `places`, which a crash before
/// the rename leaves.
pub(super) fn delete_new(places: &[&Path]) -> io::Result<()> {
    for place in places {
        let new = new_name(place);
        // On Windows the service account can create a folder of that name.
        if new.symlink_metadata().is_ok_and(|m| m.is_file()) {
            delete(&new)?;
        }
    }
    Ok(())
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

    /// Writes the mark `name` holding `text`. A crash leaves the old mark, or
    /// none, or the whole new one. Durable on return.
    pub fn mark(&self, name: &str, text: &str) -> io::Result<()> {
        self.write(&self.at(name), text)
    }

    fn write(&self, mark: &Path, text: &str) -> io::Result<()> {
        let new = new_name(mark);
        let mut f = File::create(&new)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        (self.rename)(&new, mark)
    }

    /// Deletes the mark `name`.
    pub fn forget(&self, name: &str) -> io::Result<()> {
        delete(&self.at(name))
    }

    /// The text of the mark `name`; an error when it is empty.
    pub fn read(&self, name: &str) -> io::Result<Option<String>> {
        match fs::read_to_string(self.at(name)) {
            Ok(text) if text.is_empty() => Err(self.damaged(name)),
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The error for a mark `name` that does not say what to undo.
    pub fn damaged(&self, name: &str) -> io::Error {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{} is damaged; run qconvoy service remove, move the folder {} away and install the service again",
                self.at(name).display(),
                self.dir.display()
            ),
        )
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
            self.write(&none, "")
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

    /// The directories [`Self::note_created`] recorded, innermost first. The
    /// undo deletes the empty ones.
    pub fn created(&self) -> io::Result<Vec<PathBuf>> {
        let text = self.read(CREATED)?.unwrap_or_default();
        Ok(text.lines().rev().map(PathBuf::from).collect())
    }

    /// Deletes the marks from which a later run would undo the folders of a
    /// complete installation or change. [`Self::delete`] can stop halfway, so
    /// the caller must make this durable first.
    pub fn keep_created(&self) -> io::Result<()> {
        for name in [CREATED, GRANTED, INSTALLING] {
            self.forget(name)?;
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

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    struct Dir(PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn saved(tag: &str) -> (Dir, Saved) {
        let dir = std::env::temp_dir().join(format!("qconvoy-saved-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let saved = Saved {
            dir: dir.clone(),
            rename: |from, to| fs::rename(from, to),
        };
        (Dir(dir), saved)
    }

    #[test]
    fn a_mark_appears_whole_under_its_name() {
        let (dir, saved) = saved("mark");
        saved.mark("mock", "old").unwrap();
        let mut old = File::open(dir.0.join("mock")).unwrap();
        saved.mark("mock", "new text").unwrap();
        let mut text = String::new();
        old.read_to_string(&mut text).unwrap();
        assert_eq!(text, "old", "replaced, not rewritten");
        assert_eq!(saved.read("mock").unwrap().as_deref(), Some("new text"));

        // A write that does not complete leaves no mark.
        for name in ["other.new", "absent.none.new"] {
            fs::create_dir(dir.0.join(name)).unwrap();
        }
        assert!(saved.mark("other", "text").is_err());
        assert!(!saved.has("other"));
        assert!(saved.take(&dir.0.join("absent")).is_err());
        assert!(!saved.has("absent.none"));
    }

    #[test]
    fn an_empty_mark_is_an_error_that_names_it() {
        let (dir, saved) = saved("empty");
        fs::write(dir.0.join("mock"), "").unwrap();
        let e = saved.read("mock").unwrap_err().to_string();
        let path = dir.0.join("mock").display().to_string();
        assert!(e.starts_with(&format!("{path} is damaged")), "{e}");
        assert_eq!(saved.read("none").unwrap(), None);
    }
}
