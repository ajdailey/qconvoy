//! macOS: the Unix operations, with the settings directory under
//! `~/Library/Application Support`.

use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use super::Platform;
use super::unix::Unix;
use crate::source::FileId;

pub(crate) struct MacOs;

impl Platform for MacOs {
    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        Unix.sync_dir(dir)
    }

    fn readable_by_others(&self, file: &File) -> io::Result<bool> {
        Unix.readable_by_others(file)
    }

    fn open_no_follow(&self, path: &Path) -> io::Result<File> {
        Unix.open_no_follow(path)
    }

    fn file_id(&self, file: &File) -> io::Result<FileId> {
        Unix.file_id(file)
    }

    fn create_private(&self, path: &Path) -> io::Result<File> {
        Unix.create_private(path)
    }

    fn create_log_dir(&self, dir: &Path) -> io::Result<()> {
        Unix.create_log_dir(dir)
    }

    fn open_log(&self, path: &Path) -> io::Result<File> {
        Unix.open_log(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        Unix.rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        Unix.remove_file(path)
    }

    fn user_settings_dir(&self) -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/Application Support/QConvoy"))
    }

    fn same_file(&self, a: &Metadata, b: &Metadata) -> Option<bool> {
        Unix.same_file(a, b)
    }

    fn open_denied_or_missing(&self, e: &io::Error) -> bool {
        Unix.open_denied_or_missing(e)
    }
}
