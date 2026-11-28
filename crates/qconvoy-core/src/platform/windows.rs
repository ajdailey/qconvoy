//! Windows.

use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

pub(crate) struct Windows;

impl super::Platform for Windows {
    // std cannot open a directory handle for FlushFileBuffers; NTFS journals
    // the rename itself.
    fn sync_dir(&self, _dir: &Path) -> io::Result<()> {
        Ok(())
    }

    // The ACL check needs Win32 security calls, which this crate does not make.
    fn readable_by_others(&self, _meta: &Metadata) -> Option<bool> {
        None
    }

    // The file inherits the directory's ACL.
    fn create_private(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new().write(true).create_new(true).open(path)
    }

    fn user_settings_dir(&self) -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("QConvoy"))
    }

    // The file index is not available through stable std.
    fn same_file(&self, _a: &Metadata, _b: &Metadata) -> Option<bool> {
        None
    }
}
