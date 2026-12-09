//! macOS: the Unix operations, with the settings directory under
//! `~/Library/Application Support` and a Local Network privacy hint on a
//! failed connect.

use std::fs::File;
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

    fn link_count(&self, file: &File) -> io::Result<u64> {
        Unix.link_count(file)
    }

    fn create_private(&self, path: &Path) -> io::Result<File> {
        Unix.create_private(path)
    }

    fn create_private_dir(&self, dir: &Path) -> io::Result<()> {
        Unix.create_private_dir(dir)
    }

    fn open_staging(&self, path: &Path) -> io::Result<File> {
        Unix.open_staging(path)
    }

    fn open_log(&self, path: &Path) -> io::Result<File> {
        Unix.open_log(path)
    }

    fn read_at(&self, file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
        Unix.read_at(file, buf, offset)
    }

    fn write_at(&self, file: &File, buf: &[u8], offset: u64) -> io::Result<()> {
        Unix.write_at(file, buf, offset)
    }

    fn set_sparse(&self, file: &File) -> io::Result<()> {
        Unix.set_sparse(file)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        Unix.rename(from, to)
    }

    fn rename_no_replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        Unix.rename_no_replace(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        Unix.remove_file(path)
    }

    fn user_settings_dir(&self) -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/Application Support/QConvoy"))
    }

    fn open_denied_or_missing(&self, e: &io::Error) -> bool {
        Unix.open_denied_or_missing(e)
    }

    // macOS refuses a local network connect from an app the user has not
    // allowed with EHOSTUNREACH, the error of a missing route.
    fn local_connect_hint(&self, e: &io::Error) -> Option<&'static str> {
        (e.kind() == io::ErrorKind::HostUnreachable).then_some(LOCAL_NETWORK_HINT)
    }
}

/// Appended to a connect the Local Network privacy setting may have refused.
const LOCAL_NETWORK_HINT: &str = "if macOS blocked local network access, turn on the app \
     (QConvoy Send, or the terminal running qconvoy) in System Settings > Privacy & \
     Security > Local Network";

#[cfg(test)]
mod tests {
    use std::io;

    use super::super::connect_hint;

    fn unreachable() -> io::Error {
        io::Error::from(io::ErrorKind::HostUnreachable)
    }

    #[test]
    fn an_unreachable_local_address_gets_the_local_network_hint() {
        for a in ["192.168.1.20:7655", "169.254.1.1:7655", "[fe80::1]:7655"] {
            assert_eq!(
                connect_hint(&a.parse().unwrap(), &unreachable()),
                Some(
                    "if macOS blocked local network access, turn on the app (QConvoy \
                     Send, or the terminal running qconvoy) in System Settings > \
                     Privacy & Security > Local Network"
                ),
                "{a}"
            );
        }
    }

    #[test]
    fn a_public_or_loopback_address_or_another_error_gets_no_hint() {
        let refused = io::Error::from(io::ErrorKind::ConnectionRefused);
        let local = "10.0.0.5:7655".parse().unwrap();
        assert_eq!(connect_hint(&local, &refused), None);
        for a in ["8.8.8.8:7655", "127.0.0.1:7655", "[::1]:7655"] {
            let addr = a.parse().unwrap();
            assert_eq!(connect_hint(&addr, &unreachable()), None, "{a}");
        }
    }
}
