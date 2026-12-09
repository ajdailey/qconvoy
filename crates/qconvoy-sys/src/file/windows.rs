//! `FILE_FLAG_OPEN_REPARSE_POINT`, the regular-file check, the `FileIdInfo`
//! identity, the link count, `MoveFileExW` with write-through, the
//! directory flush and the sparse flag.

#![allow(
    unsafe_code,
    reason = "Win32 file information, move and sparse-flag calls"
)]

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::{ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_TYPE_DISK, FileIdInfo,
    GetFileInformationByHandle, GetFileInformationByHandleEx, GetFileType, MOVE_FILE_FLAGS,
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;

pub(super) fn open_no_follow(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    reject_reparse_point(file)
}

pub(super) fn open_or_create_no_follow(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    reject_reparse_point(file)
}

fn reject_reparse_point(file: File) -> io::Result<File> {
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(super::link_error());
    }
    Ok(file)
}

pub(super) fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    let unsupported = [ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED];
    match move_file(from, to, MOVEFILE_WRITE_THROUGH) {
        Err(e)
            if e.raw_os_error()
                .and_then(|c| u32::try_from(c).ok())
                .is_some_and(|c| unsupported.contains(&c)) =>
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("no-replace rename: {e}"),
            ))
        }
        other => other,
    }
}

/// Renames `from` to `to`, replacing `to`, and returns after the move is
/// flushed to disk (`MOVEFILE_WRITE_THROUGH`).
pub fn rename_replace(from: &Path, to: &Path) -> io::Result<()> {
    move_file(from, to, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)
}

fn move_file(from: &Path, to: &Path, flags: MOVE_FILE_FLAGS) -> io::Result<()> {
    let (from, to) = (verbatim(from)?, verbatim(to)?);
    // SAFETY: `from` and `to` are NUL-terminated UTF-16 paths that outlive
    // the call.
    let ok = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// `path` made absolute in the `\\?\` form, which lifts the `MAX_PATH`
/// limit, as NUL-terminated UTF-16.
fn verbatim(path: &Path) -> io::Result<Vec<u16>> {
    let abs: Vec<u16> = std::path::absolute(path)?
        .as_os_str()
        .encode_wide()
        .collect();
    let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let mut out = if abs.starts_with(&wide(r"\\?\")) {
        abs
    } else if let Some(share) = abs.strip_prefix(wide(r"\\").as_slice()) {
        [wide(r"\\?\UNC\").as_slice(), share].concat()
    } else {
        [wide(r"\\?\").as_slice(), abs.as_slice()].concat()
    };
    out.push(0);
    Ok(out)
}

/// Flushes the directory entries of `dir`: `FlushFileBuffers` on a handle
/// opened with `FILE_FLAG_BACKUP_SEMANTICS` and write access.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)?
        .sync_all()
}

// std's `is_file` holds for any handle that is neither a directory nor a
// link, a pipe included; GetFileType tells a disk file apart.
pub(super) fn open_regular(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    // SAFETY: the handle belongs to `file`, open for the call.
    let kind = unsafe { GetFileType(file.as_raw_handle()) };
    if kind != FILE_TYPE_DISK || file.metadata()?.is_dir() {
        return Err(super::not_regular());
    }
    Ok(file)
}

/// The volume serial number and the 128-bit file id of an open file.
pub fn identity(file: &File) -> io::Result<(u64, u128)> {
    let mut info = FILE_ID_INFO::default();
    let size = u32::try_from(size_of::<FILE_ID_INFO>()).map_err(io::Error::other)?;
    // SAFETY: the handle belongs to `file`, open for the call; `info` is a
    // writable FILE_ID_INFO and `size` is its size.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            size,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        info.VolumeSerialNumber,
        u128::from_le_bytes(info.FileId.Identifier),
    ))
}

/// The number of hard links to an open file (`nNumberOfLinks`).
pub fn link_count(file: &File) -> io::Result<u64> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle belongs to `file`, open for the call; `info` is a
    // writable BY_HANDLE_FILE_INFORMATION.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(u64::from(info.nNumberOfLinks))
}

/// Marks an open file sparse (`FSCTL_SET_SPARSE`), so a range never
/// written takes no disk space. A file system without sparse files fails
/// the call.
pub fn set_sparse(file: &File) -> io::Result<()> {
    let mut returned = 0u32;
    // SAFETY: the handle belongs to `file`, open for the call; no input or
    // output buffer; `returned` is writable; the call is synchronous.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &raw mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::windows::ffi::OsStrExt;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_OUTBOUND;
    use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT};

    use super::*;

    #[test]
    fn a_named_pipe_without_a_writer_is_refused_at_once() {
        let name = format!(r"\\.\pipe\qconvoy-sys-test-{}", std::process::id());
        let wide: Vec<u16> = std::ffi::OsStr::new(&name)
            .encode_wide()
            .chain(Some(0))
            .collect();
        // SAFETY: `wide` is a NUL-terminated name that outlives the call;
        // the null security attributes pointer is allowed.
        let server = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_OUTBOUND,
                PIPE_TYPE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(server, INVALID_HANDLE_VALUE);
        let start = Instant::now();
        let err = open_regular(Path::new(&name)).unwrap_err();
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        assert_eq!(err.to_string(), "not a regular file");
        // SAFETY: `server` is the pipe handle created above, closed once.
        unsafe { CloseHandle(server) };
    }

    #[test]
    fn the_null_device_and_a_directory_are_refused() {
        assert_eq!(
            open_regular(Path::new("NUL")).unwrap_err().to_string(),
            "not a regular file"
        );
        assert!(open_regular(&std::env::temp_dir()).is_err());
    }

    #[test]
    fn a_regular_file_opens() {
        let path = std::env::temp_dir().join(format!("qconvoy-sys-regular-{}", std::process::id()));
        std::fs::write(&path, b"text").unwrap();
        let opened = open_regular(&path).map(drop);
        std::fs::remove_file(&path).unwrap();
        opened.unwrap();
    }

    struct Dir(std::path::PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dir(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("qconvoy-sys-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    #[test]
    fn a_no_replace_rename_keeps_an_existing_target_past_max_path() {
        let d = dir("rename");
        // Past MAX_PATH (260), which `\\?\` lifts.
        let deep = d.0.join("d".repeat(200)).join("e".repeat(100));
        std::fs::create_dir_all(&deep).unwrap();
        let (from, to) = (deep.join("from"), deep.join("to"));
        std::fs::write(&from, b"new").unwrap();
        std::fs::write(&to, b"old").unwrap();
        let err = rename_no_replace(&from, &to).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&to).unwrap(), b"old");
        std::fs::remove_file(&to).unwrap();
        rename_no_replace(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        std::fs::write(&from, b"newer").unwrap();
        rename_replace(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"newer");
        sync_dir(&deep).unwrap();
    }

    #[test]
    fn a_staging_open_refuses_a_link() {
        let d = dir("staging");
        let path = d.0.join("x.part");
        drop(open_or_create_no_follow(&path).unwrap());
        let link = d.0.join("y.part");
        // Creating a link needs a privilege an unelevated account lacks.
        if std::os::windows::fs::symlink_file(&path, &link).is_ok() {
            let err = open_or_create_no_follow(&link).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        }
    }
}
