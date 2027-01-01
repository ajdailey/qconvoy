//! The settings folder, checked by handle and kept in place: while a file from
//! [`pin`] is open, no process can rename or delete the folder or one above it,
//! so its path keeps naming the folder that was checked.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_GENERIC_READ, FILE_READ_ATTRIBUTES, READ_CONTROL, WRITE_DAC,
};

use super::names::PIN;
use crate::file::link_count;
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

/// Checks the folder `dir`; false when nothing has the name.
/// `PermissionDenied` for a reparse point or a file, and for a folder that
/// Administrators or SYSTEM does not own or that an account outside `changers`
/// can change.
pub(super) fn trusted(dir: &Path, changers: Changers) -> io::Result<bool> {
    check(dir, true, changers)
}

/// Checks the file `file` as [`trusted`] does a folder that no one else may
/// change, and refuses one with another hard link, whose owner and DACL say
/// nothing about who gave it this name. `service install` makes none.
pub(super) fn trusted_file(file: &Path) -> io::Result<bool> {
    check(file, false, Changers::Nobody)
}

/// Opens the file `file` for reading when [`trusted_file`] accepts it; `None` when
/// nothing has the name. The open file is the one that was checked.
pub(super) fn open_trusted(file: &Path) -> io::Result<Option<File>> {
    checked(file, FILE_GENERIC_READ, false, Changers::Nobody)
}

fn check(path: &Path, folder: bool, changers: Changers) -> io::Result<bool> {
    // Rights that no other handle's sharing mode can refuse.
    let access = READ_CONTROL | FILE_READ_ATTRIBUTES;
    checked(path, access, folder, changers).map(|opened| opened.is_some())
}

fn checked(path: &Path, access: u32, folder: bool, changers: Changers) -> io::Result<Option<File>> {
    let opened = OpenOptions::new()
        .access_mode(access)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path);
    let opened = match opened {
        Ok(opened) => opened,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(refused(path, &format!("cannot be checked: {e}"))),
    };
    let meta = opened.metadata()?;
    let why = if meta.file_type().is_symlink() {
        "is a link or junction"
    } else if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        "is a reparse point"
    } else if meta.is_dir() != folder {
        if folder {
            "is not a folder"
        } else {
            "is not a file"
        }
    } else if !folder && link_count(&opened)? > 1 {
        "has more than one hard link"
    } else if !owned_by_admins(&opened)? {
        "is not owned by Administrators or SYSTEM"
    } else {
        let others = match changers {
            Changers::Nobody => changeable_by_others(&opened, None)?,
            Changers::Service => changeable_by_others(&opened, Some(RECEIVE_SERVICE_SID))?,
            Changers::Anyone => false,
        };
        if !others {
            return Ok(Some(opened));
        }
        "can be changed by accounts other than Administrators and SYSTEM"
    };
    let action = if folder { "; move or delete it" } else { "" };
    Err(refused(path, &format!("{why}{action}")))
}

/// Checks the settings folder `root` as [`trusted`] does and opens a new file
/// in it; `None` when there is no folder. While the file is open, no process
/// can rename or delete the folder. No other handle to the folder makes this
/// fail. Windows deletes the file when it closes.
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
        let name = format!("{}{}-{nanos}-{n}{}", PIN.0, std::process::id(), PIN.1);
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

/// Denies the service account the right to delete or rename the folder `root`,
/// which the caller has pinned.
pub(super) fn keep(root: &Path) -> io::Result<()> {
    let folder = OpenOptions::new()
        .access_mode(READ_CONTROL | WRITE_DAC)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(root)?;
    windows_acl::deny_delete(&folder, RECEIVE_SERVICE_SID)
}

#[cfg(test)]
mod tests;
