//! macOS: the Unix operations, with the settings directory under
//! `~/Library/Application Support`.

use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use super::Platform;
use super::unix::Unix;

pub(crate) struct MacOs;

impl Platform for MacOs {
    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        Unix.sync_dir(dir)
    }

    fn readable_by_others(&self, meta: &Metadata) -> Option<bool> {
        Unix.readable_by_others(meta)
    }

    fn create_private(&self, path: &Path) -> io::Result<File> {
        Unix.create_private(path)
    }

    fn user_settings_dir(&self) -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/Application Support/QConvoy"))
    }

    fn same_file(&self, a: &Metadata, b: &Metadata) -> Option<bool> {
        Unix.same_file(a, b)
    }
}
