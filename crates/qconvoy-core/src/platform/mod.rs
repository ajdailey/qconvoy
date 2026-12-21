//! File-system and connect-error operations that differ by platform, behind
//! [`Platform`].

use std::fs::File;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};

use crate::source::FileId;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// One implementation per platform, chosen once by [`platform`].
pub(crate) trait Platform: Sync {
    /// Makes the directory entries of `dir` durable.
    fn sync_dir(&self, dir: &Path) -> io::Result<()>;

    /// True when the open key file is readable by anyone but its owner (on
    /// Windows: its owner, this process's account, SYSTEM, the Administrators
    /// group and the receive service's account).
    fn readable_by_others(&self, file: &File) -> io::Result<bool>;

    /// Opens `path` for reading without following a symbolic link or another
    /// reparse point; such a path is `InvalidInput`.
    fn open_no_follow(&self, path: &Path) -> io::Result<File>;

    /// The identity of an open file: device and inode on Unix, volume serial
    /// number and file id on Windows.
    fn file_id(&self, file: &File) -> io::Result<FileId>;

    /// The number of hard links to an open file.
    fn link_count(&self, file: &File) -> io::Result<u64>;

    /// Creates `path`, failing if it exists, readable and writable by its
    /// owner only.
    fn create_private(&self, path: &Path) -> io::Result<File>;

    /// Creates `dir` and its parents; on Unix a created directory is 0700.
    /// On Windows a created directory inherits its parent's ACL.
    fn create_private_dir(&self, dir: &Path) -> io::Result<()>;

    /// Opens the staging file `path` for reading and writing, creating it
    /// owner-only, without following a symbolic link or another reparse
    /// point; such a path is `InvalidInput`.
    fn open_staging(&self, path: &Path) -> io::Result<File>;

    /// Opens `path` for appending, creating it; on Unix a created file is
    /// 0600.
    fn open_log(&self, path: &Path) -> io::Result<File>;

    /// Fills `buf` from `file` at `offset` without using the file position;
    /// `UnexpectedEof` when the file ends first.
    fn read_at(&self, file: &File, buf: &mut [u8], offset: u64) -> io::Result<()>;

    /// Writes all of `buf` to `file` at `offset` without using the file
    /// position.
    fn write_at(&self, file: &File, buf: &[u8], offset: u64) -> io::Result<()>;

    /// Makes a range of `file` that `set_len` adds and nothing writes take
    /// no disk space. Windows sets the NTFS sparse flag, which fails on a
    /// file system without sparse files; elsewhere nothing, since ext4 and
    /// APFS leave such a range unallocated.
    fn set_sparse(&self, file: &File) -> io::Result<()>;

    /// Renames `from` to `to`, replacing `to`. On Windows the move is
    /// written through to disk, and a move refused because another process
    /// holds either file (a scanner, an indexer) is retried for up to 2 s;
    /// elsewhere it is tried once.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;

    /// Renames `from` to `to` in one step that fails with `AlreadyExists`
    /// when `to` exists, through [`qconvoy_sys::file::rename_no_replace`];
    /// `Unsupported` where the file system lacks the call. Retried on Windows
    /// as [`Self::rename`] is.
    fn rename_no_replace(&self, from: &Path, to: &Path) -> io::Result<()>;

    /// Removes the file `path`, retried as [`Self::rename`] is.
    fn remove_file(&self, path: &Path) -> io::Result<()>;

    /// The per-user settings directory, from the environment; `None` when
    /// the variables it needs are unset.
    fn user_settings_dir(&self) -> Option<PathBuf>;

    /// True when an open of a source failed because the path is not found or
    /// access is denied; false for a sharing or lock violation and any other
    /// error.
    fn open_denied_or_missing(&self, e: &io::Error) -> bool;

    /// Text appended to the error `e` of a failed connect to an address on
    /// the local network; `None` adds nothing.
    fn local_connect_hint(&self, e: &io::Error) -> Option<&'static str>;
}

/// True for a private or link-local IPv4 address, a link-local or unique
/// local IPv6 address, or such an IPv4 address mapped into IPv6. Loopback is
/// not on the local network.
pub(crate) fn on_local_network(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unicast_link_local() || v6.is_unique_local(),
    }
}

/// The implementation for this build.
pub(crate) fn platform() -> &'static dyn Platform {
    #[cfg(target_os = "macos")]
    {
        &macos::MacOs
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        &unix::Unix
    }
    #[cfg(windows)]
    {
        &windows::Windows
    }
}

/// Text appended to the error `e` of a failed connect to `addr`: this
/// platform's [`Platform::local_connect_hint`] when `addr` is on the local
/// network.
pub(crate) fn connect_hint(addr: &SocketAddr, e: &io::Error) -> Option<&'static str> {
    if on_local_network(addr.ip()) {
        platform().local_connect_hint(e)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::on_local_network;

    #[test]
    fn local_network_addresses_are_private_link_local_and_unique_local() {
        let local = [
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.1.20",
            "169.254.7.8",
            "fe80::1",
            "fd12:3456::1",
            "fc00::1",
            "::ffff:192.168.1.20",
        ];
        let other = [
            "127.0.0.1",
            "::1",
            "172.32.0.1",
            "8.8.8.8",
            "2001:db8::1",
            "2606:4700::1111",
            "0.0.0.0",
            "::ffff:8.8.8.8",
        ];
        for a in local {
            assert!(on_local_network(a.parse().unwrap()), "{a}");
        }
        for a in other {
            assert!(!on_local_network(a.parse().unwrap()), "{a}");
        }
    }
}
