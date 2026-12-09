//! Linux, and the Unix operations macOS shares.

use std::ffi::OsString;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::source::FileId;

pub(crate) struct Unix;

impl super::Platform for Unix {
    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        File::open(dir)?.sync_all()
    }

    fn readable_by_others(&self, file: &File) -> io::Result<bool> {
        Ok(file.metadata()?.permissions().mode() & 0o077 != 0)
    }

    fn open_no_follow(&self, path: &Path) -> io::Result<File> {
        qconvoy_sys::file::open_no_follow(path)
    }

    fn file_id(&self, file: &File) -> io::Result<FileId> {
        let meta = file.metadata()?;
        Ok(FileId::new(meta.dev(), u128::from(meta.ino())))
    }

    fn link_count(&self, file: &File) -> io::Result<u64> {
        Ok(file.metadata()?.nlink())
    }

    fn create_private(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
    }

    fn create_private_dir(&self, dir: &Path) -> io::Result<()> {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }

    fn open_staging(&self, path: &Path) -> io::Result<File> {
        qconvoy_sys::file::open_or_create_no_follow(path)
    }

    fn open_log(&self, path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)
    }

    fn read_at(&self, file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
        file.read_exact_at(buf, offset)
    }

    fn write_at(&self, file: &File, buf: &[u8], offset: u64) -> io::Result<()> {
        file.write_all_at(buf, offset)
    }

    fn set_sparse(&self, _file: &File) -> io::Result<()> {
        Ok(())
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }

    fn rename_no_replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        qconvoy_sys::file::rename_no_replace(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }

    fn user_settings_dir(&self) -> Option<PathBuf> {
        config_dir(
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
        )
    }

    fn open_denied_or_missing(&self, e: &io::Error) -> bool {
        matches!(
            e.kind(),
            io::ErrorKind::NotFound
                | io::ErrorKind::NotADirectory
                | io::ErrorKind::PermissionDenied
        )
    }

    fn local_connect_hint(&self, _e: &io::Error) -> Option<&'static str> {
        None
    }
}

/// `qconvoy` under `XDG_CONFIG_HOME`, or under `HOME/.config` when that is
/// unset, empty or relative, as the XDG Base Directory specification requires.
fn config_dir(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let base = xdg
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home.map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("qconvoy"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_or_empty_xdg_config_home_falls_back_to_home() {
        let home = Some(OsString::from("/home/u"));
        let fallback = Some(PathBuf::from("/home/u/.config/qconvoy"));
        assert_eq!(
            config_dir(Some("/xdg".into()), home.clone()),
            Some(PathBuf::from("/xdg/qconvoy"))
        );
        for xdg in [None, Some(""), Some("conf"), Some("./conf")] {
            assert_eq!(
                config_dir(xdg.map(OsString::from), home.clone()),
                fallback,
                "{xdg:?}"
            );
        }
        assert_eq!(config_dir(Some("conf".into()), None), None);
    }
}
