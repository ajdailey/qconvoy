//! `FILE_FLAG_OPEN_REPARSE_POINT`, the regular-file check and the
//! `FileIdInfo` identity.

#![allow(unsafe_code, reason = "Win32 file information calls")]

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_TYPE_DISK,
    FileIdInfo, GetFileInformationByHandleEx, GetFileType,
};

pub(super) fn open_no_follow(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(super::link_error());
    }
    Ok(file)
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
}
