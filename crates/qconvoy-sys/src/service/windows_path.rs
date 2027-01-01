//! The landing and staging folders, reached level by level.
//!
//! Another account may be able to replace a folder on the way at any moment. A
//! walk opens and creates each level relative to the handle of the one above it,
//! follows no link, and checks that the level is where that handle is. The
//! caller changes the last folder through the returned handle only.

#![allow(unsafe_code, reason = "NT and Win32 file handle calls")]

use std::ffi::OsStr;
use std::fs::{File, OpenOptions, read_link};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Component, Path, PathBuf, absolute};
use std::ptr;

use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_CREATE, FILE_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_FOR_BACKUP_INTENT,
    FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
};
use windows_sys::Win32::Foundation::{
    HANDLE, OBJ_CASE_INSENSITIVE, RtlNtStatusToDosError, UNICODE_STRING,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo,
    GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW, SYNCHRONIZE,
    SetFileInformationByHandle, VOLUME_NAME_DOS, VOLUME_NAME_NT,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

use super::windows::plain;
use super::windows_change::retry;

/// Access to a folder that is only passed.
const PASS: u32 = FILE_READ_ATTRIBUTES | SYNCHRONIZE;
/// The most characters of a path.
const MAX_PATH_CHARS: usize = 32_768;

fn invalid(shown: &Path, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{} {why}", shown.display()),
    )
}

/// The path of the open `file` without links.
pub(super) fn final_path(file: &File, form: GETFINALPATHNAMEBYHANDLE_FLAGS) -> io::Result<PathBuf> {
    let mut text = vec![0u16; MAX_PATH_CHARS];
    let size = u32::try_from(text.len()).map_err(io::Error::other)?;
    // SAFETY: the handle belongs to `file`, open for the call; `text` holds
    // `size` characters.
    let len =
        unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), text.as_mut_ptr(), size, form) };
    match text.get(..len as usize) {
        Some(text) if len > 0 && len < size => {
            Ok(PathBuf::from(std::ffi::OsString::from_wide(text)))
        }
        _ => Err(io::Error::last_os_error()),
    }
}

/// Opens or, with `create`, creates `name` in the folder `at`. A link there is
/// opened itself.
fn child(at: &File, name: &OsStr, access: u32, create: bool) -> io::Result<File> {
    let mut text: Vec<u16> = name.encode_wide().collect();
    let bytes = u16::try_from(text.len().saturating_mul(2)).map_err(io::Error::other)?;
    let name = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: text.as_mut_ptr(),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: u32::try_from(size_of::<OBJECT_ATTRIBUTES>()).unwrap_or(0),
        RootDirectory: at.as_raw_handle(),
        ObjectName: &name,
        Attributes: OBJ_CASE_INSENSITIVE,
        SecurityDescriptor: ptr::null(),
        SecurityQualityOfService: ptr::null(),
    };
    let (disposition, kind) = if create {
        (FILE_CREATE, FILE_DIRECTORY_FILE)
    } else {
        (FILE_OPEN, 0)
    };
    let mut handle: HANDLE = ptr::null_mut();
    let mut done = IO_STATUS_BLOCK::default();
    // SAFETY: `attributes`, the name it points to and the handle of `at` outlive
    // the call, which is synchronous; the out pointers are valid.
    let status = unsafe {
        NtCreateFile(
            &mut handle,
            access | SYNCHRONIZE,
            &attributes,
            &mut done,
            ptr::null(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            disposition,
            kind | FILE_SYNCHRONOUS_IO_NONALERT
                | FILE_OPEN_REPARSE_POINT
                | FILE_OPEN_FOR_BACKUP_INTENT,
            ptr::null(),
            0,
        )
    };
    if status != 0 {
        // SAFETY: a plain value.
        let code = unsafe { RtlNtStatusToDosError(status) };
        return Err(io::Error::from_raw_os_error(
            i32::try_from(code).unwrap_or_default(),
        ));
    }
    // SAFETY: `handle` is open and owned by nothing else.
    Ok(unsafe { File::from_raw_handle(handle) })
}

pub(super) fn by_path(path: &Path, access: u32, flags: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | flags)
        .open(path)
}

/// Deletes the empty folder `file`, opened with `DELETE`.
pub(super) fn delete_empty(file: &File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    let size = u32::try_from(size_of::<FILE_DISPOSITION_INFO>()).unwrap_or(0);
    // SAFETY: the handle belongs to `file`, open for the call; `info` is the
    // structure the class names, of `size` bytes.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            ptr::from_ref(&info).cast(),
            size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// `path` for a message. Another account chose the target of a link, which can hold
/// a line break.
fn one_line(path: &Path) -> String {
    let mut text = String::new();
    for c in path.display().to_string().chars() {
        if c.is_control() {
            text.extend(c.escape_unicode());
        } else {
            text.push(c);
        }
    }
    text
}

/// The target of a link at `shown`, and a volume's own path for a volume that is
/// mounted there. `rest` is what the caller's path has below the link.
fn leads_to(shown: &Path, rest: &Path) -> Option<PathBuf> {
    let target = read_link(shown).ok()?;
    let target = shown.parent().unwrap_or(shown).join(target);
    let target = if volume(&target) {
        final_path(&by_path(shown, PASS, 0).ok()?, VOLUME_NAME_DOS).ok()?
    } else {
        absolute(target).ok()?
    };
    let whole = if rest.as_os_str().is_empty() {
        target
    } else {
        target.join(rest)
    };
    Some(PathBuf::from(plain(&whole)))
}

/// True for `\\?\Volume{...}\`, the root of a local volume.
fn volume(target: &Path) -> bool {
    let text = target.to_string_lossy();
    text.starts_with(r"\\?\Volume{") && text.trim_end_matches('\\').matches('\\').count() == 3
}

/// The root of the volume mounted in the folder `link`, at `shown`, when that is
/// the volume's own path: it has no other. A junction can lead to a volume too.
fn mounted(link: &File, shown: &Path, access: u32) -> Option<File> {
    if !volume(&read_link(shown).ok()?) {
        return None;
    }
    let root = by_path(shown, access, 0).ok()?;
    let same =
        final_path(&root, VOLUME_NAME_DOS).ok()? == final_path(link, VOLUME_NAME_DOS).ok()?;
    same.then_some(root)
}

/// Opens the folder `dir` with `access`; `None` when it or a folder above it is
/// missing, which `create` creates. `InvalidInput` for a link, a junction or a
/// file at any level, before anything is created below it.
///
/// `trusted` is a folder whose own path the caller has checked: a walk to a
/// folder below it starts there, else at the root of the volume. While a handle
/// with the right to list the folder is open, no process can rename or delete
/// the folder or one above it.
pub(super) fn open(
    dir: &Path,
    trusted: &Path,
    access: u32,
    create: bool,
) -> io::Result<Option<File>> {
    let dir = &absolute(dir)?;
    let top = if dir.starts_with(trusted) {
        trusted
    } else {
        dir.ancestors().last().unwrap_or(dir)
    };
    let below = dir.strip_prefix(top).unwrap_or(Path::new(""));
    let mut names = below.components().peekable();
    let mut shown = top.to_path_buf();
    let want = if names.peek().is_some() { PASS } else { access };
    let found = |shown: &Path, e: io::Error| {
        if e.kind() == io::ErrorKind::NotFound && !create {
            return Ok(None);
        }
        Err(io::Error::new(
            e.kind(),
            format!("{}: {e}", shown.display()),
        ))
    };
    let mut at = match by_path(top, want, FILE_FLAG_OPEN_REPARSE_POINT) {
        Ok(at) => at,
        Err(e) => return found(&shown, e),
    };
    let mut here = None;
    loop {
        let kind = at.metadata()?.file_type();
        if kind.is_symlink() {
            let want = if names.peek().is_some() { PASS } else { access };
            let Some(root) = mounted(&at, &shown, want) else {
                let real = leads_to(&shown, &names.collect::<PathBuf>());
                let real = real.map(|real| {
                    format!(
                        "; without it, the path of the folder is {}",
                        one_line(&real)
                    )
                });
                let why = format!("is a link or junction{}", real.unwrap_or_default());
                return Err(invalid(&shown, &why));
            };
            at = root;
            here = None;
        } else if !kind.is_dir() {
            return Err(invalid(&shown, "is not a folder"));
        }
        let Some(name) = names.next() else {
            return Ok(Some(at));
        };
        let Component::Normal(name) = name else {
            return Err(invalid(dir, "is not a plain path"));
        };
        let above = match here.take() {
            Some(path) => path,
            None => final_path(&at, VOLUME_NAME_NT)?,
        };
        shown.push(name);
        let want = if names.peek().is_some() { PASS } else { access };
        let (next, made) = match retry(|| child(&at, name, want, false)) {
            Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
                match child(&at, name, want | DELETE, true) {
                    // Another process made it first.
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                        (child(&at, name, want, false), false)
                    }
                    made => (made, true),
                }
            }
            there => (there, false),
        };
        let next = match next {
            Ok(next) => next,
            Err(e) => return found(&shown, e),
        };
        // The folder above can have been moved, or made a junction, since it was
        // checked. From here on this handle keeps it in place.
        let path = final_path(&next, VOLUME_NAME_NT)?;
        if path.parent() != Some(above.as_path()) {
            if made {
                let _ = delete_empty(&next);
            }
            return Err(invalid(&shown, "was moved while it was opened"));
        }
        here = Some(path);
        at = next;
    }
}

#[cfg(test)]
pub(super) mod tests;
