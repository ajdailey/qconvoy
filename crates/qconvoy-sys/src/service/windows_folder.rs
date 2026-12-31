//! Folders checked by handle and kept in place: while a handle from [`hold`]
//! or [`pin`] is open, no process can rename or delete the folder or one above
//! it, so its path keeps naming the folder that was checked.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_GENERIC_READ, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
};

use super::windows_change::retry;
use crate::windows_acl::{self, RECEIVE_SERVICE_SID, changeable_by_others, owned_by_admins};

/// The DACL of the file [`pin`] opens.
const ADMINS_ONLY: &str = "D:P(A;;FA;;;BA)";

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

/// Checks the folder `dir`; false when nothing has the name.
/// `PermissionDenied` for a reparse point or a file, and for a folder that
/// Administrators or SYSTEM does not own or that an account outside `changers`
/// can change.
pub(super) fn trusted(dir: &Path, changers: Changers) -> io::Result<bool> {
    // Rights that no other handle's sharing mode can refuse.
    let opened = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir);
    let folder = match opened {
        Ok(folder) => folder,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(refused(dir, &format!("cannot be checked: {e}"))),
    };
    let meta = folder.metadata()?;
    let why = if meta.file_type().is_symlink() {
        "is a link or junction"
    } else if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        "is a reparse point"
    } else if !meta.is_dir() {
        "is not a folder"
    } else if !owned_by_admins(&folder)? {
        "is not owned by Administrators or SYSTEM"
    } else {
        let others = match changers {
            Changers::Nobody => changeable_by_others(&folder, None)?,
            Changers::Service => changeable_by_others(&folder, Some(RECEIVE_SERVICE_SID))?,
            Changers::Anyone => false,
        };
        if !others {
            return Ok(true);
        }
        "can be changed by accounts other than Administrators and SYSTEM"
    };
    Err(refused(dir, &format!("{why}; move or delete it")))
}

/// Checks the settings folder `root` as [`trusted`] does and opens a new file
/// in it; `None` when there is no folder. While the file is open, no process
/// can rename or delete the folder. Unlike [`hold`], no other handle to the
/// folder makes this fail. Windows deletes the file when it closes.
pub(super) fn pin(root: &Path, changers: Changers) -> io::Result<Option<File>> {
    if !trusted(root, changers)? {
        return Ok(None);
    }
    let file = pin_file(root)?;
    // The folder the file keeps in place is the one checked now.
    if !trusted(root, changers)? {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(Some(file))
}

fn pin_file(root: &Path) -> io::Result<File> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let nanos = now.unwrap_or_default().as_nanos();
    for n in 0..100 {
        let name = format!("command-{}-{nanos}-{n}.tmp", std::process::id());
        match windows_acl::create_file(&root.join(name), ADMINS_ONLY, true) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            other => return other,
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Creates the settings folder `root` with the owner and DACL of `sddl`, or
/// sets them on a [`trusted`] one that is there, and pins it.
pub(super) fn settings(root: &Path, sddl: &str) -> io::Result<File> {
    match windows_acl::create_dir(root, sddl) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        other => other?,
    }
    let pinned = pin(root, Changers::Service)?.ok_or(io::ErrorKind::NotFound)?;
    // A new folder too: without this, Windows does not mark what its entries
    // inherit as inherited, and a later change here would not reach them.
    windows_acl::apply(root, sddl)?;
    Ok(pinned)
}

#[cfg(test)]
mod tests;
