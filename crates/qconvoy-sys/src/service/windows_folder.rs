//! Folders opened by handle. While the handle is open, no process can rename
//! or delete the folder or a folder above it, so its path keeps naming the
//! folder that was checked.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;
use windows_sys::Win32::Foundation::GENERIC_WRITE;
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_DELETE_ON_CLOSE,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

use super::busy;
use super::windows_change::retry;
use crate::windows_acl::{self, RECEIVE_SERVICE_SID, changeable_by_others, owned_by_admins};

/// The file [`lock`] holds open.
const LOCK: &str = "service.lock";

/// Who, besides Administrators and SYSTEM, may be able to change a folder
/// that [`trusted`] accepts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Changers {
    /// No one.
    Nobody,
    /// The receive service's account.
    Service,
    /// Anyone: an administrator can have changed the DACL.
    Anyone,
}

fn refused(dir: &Path, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("{} {why}", dir.display()),
    )
}

/// Opens the folder `dir` without delete sharing; `None` when nothing has the
/// name. A link, a junction or a file in its place is `InvalidInput`.
pub(super) fn hold(dir: &Path) -> io::Result<Option<File>> {
    // The right to list the folder makes the missing delete sharing count:
    // a handle that only reads attributes blocks nothing.
    let open = || {
        OpenOptions::new()
            .access_mode(FILE_GENERIC_READ)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(dir)
    };
    let folder = match retry(open) {
        Ok(folder) => folder,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", dir.display()))),
    };
    let kind = folder.metadata()?.file_type();
    let why = if kind.is_symlink() {
        "is a link or junction"
    } else if !kind.is_dir() {
        "is not a folder"
    } else {
        return Ok(Some(folder));
    };
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{} {why}", dir.display()),
    ))
}

/// [`hold`]; `PermissionDenied` for a reparse point of any kind, and for a
/// folder that Administrators or SYSTEM does not own or that an account
/// outside `changers` can change.
pub(super) fn trusted(dir: &Path, changers: Changers) -> io::Result<Option<File>> {
    let held = hold(dir).map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e));
    let Some(folder) = held? else {
        return Ok(None);
    };
    if folder.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(refused(dir, "is a reparse point; move or delete it"));
    }
    if !owned_by_admins(&folder)? {
        return Err(refused(
            dir,
            "is not owned by Administrators or SYSTEM; move or delete it",
        ));
    }
    let others = match changers {
        Changers::Nobody => changeable_by_others(&folder, None)?,
        Changers::Service => changeable_by_others(&folder, Some(RECEIVE_SERVICE_SID))?,
        Changers::Anyone => false,
    };
    if others {
        return Err(refused(
            dir,
            "can be changed by accounts other than Administrators and SYSTEM; move or delete it",
        ));
    }
    Ok(Some(folder))
}

/// Holds the settings folder `root` and its lock file; `None` when there is no
/// folder. Windows deletes the lock file when the handle closes, a crash
/// included.
pub(super) fn lock(root: &Path, changers: Changers) -> io::Result<Option<Vec<File>>> {
    let Some(folder) = trusted(root, changers)? else {
        return Ok(None);
    };
    let opened = OpenOptions::new()
        .write(true)
        .access_mode(GENERIC_WRITE | DELETE)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(root.join(LOCK));
    match opened {
        Ok(file) => Ok(Some(vec![file, folder])),
        Err(e) if e.raw_os_error() == i32::try_from(ERROR_SHARING_VIOLATION).ok() => Err(busy()),
        Err(e) => Err(io::Error::new(
            e.kind(),
            format!("{}: {e}", root.join(LOCK).display()),
        )),
    }
}

/// Creates the settings folder `root` with the owner and DACL of `sddl`, or
/// sets them on a [`trusted`] one that is there, and holds it.
pub(super) fn settings(root: &Path, sddl: &str) -> io::Result<File> {
    let created = match windows_acl::create_dir(root, sddl) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        other => other.map(|()| true)?,
    };
    let folder = trusted(root, Changers::Service)?.ok_or(io::ErrorKind::NotFound)?;
    if !created {
        windows_acl::apply(root, sddl)?;
    }
    Ok(folder)
}

#[cfg(test)]
mod tests;
