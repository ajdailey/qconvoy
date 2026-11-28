//! Windows: the log directory and files inherit the settings directory's ACL.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

pub struct Windows;

impl super::Platform for Windows {
    fn create_log_dir(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)
    }

    fn open_log(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new().create(true).append(true).open(path)
    }
}
