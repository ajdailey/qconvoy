//! Who can change an open folder, read from its handle, and files created
//! with their final DACL.

use std::fs::File;
use std::io;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{GENERIC_ALL, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::{
    EqualSid, INHERIT_ONLY_ACE, IsWellKnownSid, PSID, SECURITY_ATTRIBUTES,
    WinBuiltinAdministratorsSid, WinCreatorOwnerRightsSid, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, DELETE, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_DELETE_CHILD,
    FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_WRITE_ATTRIBUTES, WRITE_DAC,
    WRITE_OWNER,
};

use super::{ACCESS_ALLOWED_ACE_TYPE, Ace, Security, aces, descriptor, string_sid, wide};

const ACCESS_DENIED_ACE_TYPE: u8 = 1;
/// The rights to change what is in a folder, or the folder itself.
const CHANGE_RIGHTS: u32 = FILE_ADD_FILE
    | FILE_ADD_SUBDIRECTORY
    | FILE_DELETE_CHILD
    | FILE_WRITE_ATTRIBUTES
    | DELETE
    | WRITE_DAC
    | WRITE_OWNER
    | GENERIC_WRITE
    | GENERIC_ALL;

/// True for the Administrators group and SYSTEM. `sid` is a valid SID.
fn admins(sid: PSID) -> bool {
    // SAFETY: the callers pass a valid SID inside a live descriptor.
    unsafe {
        IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
            || IsWellKnownSid(sid, WinLocalSystemSid) != 0
    }
}

/// True when the owner of the open `file` is the Administrators group or
/// SYSTEM.
pub fn owned_by_admins(file: &File) -> io::Result<bool> {
    let security = Security::of(file)?;
    Ok(!security.owner.is_null() && admins(security.owner))
}

/// True when the DACL of the open `folder` lets anyone but the Administrators
/// group, SYSTEM, its owner and the string-form SID `allowed` change the
/// folder or add or delete an entry. An ACE that only entries inherit does not
/// count; a missing DACL and an ACE type other than allowed and denied do.
pub fn changeable_by_others(folder: &File, allowed: Option<&str>) -> io::Result<bool> {
    let security = Security::of(folder)?;
    if security.dacl.is_null() {
        return Ok(true);
    }
    let allowed = allowed.map(string_sid).transpose()?;
    for Ace {
        kind,
        flags,
        mask,
        sid,
    } in aces(security.dacl)?
    {
        if kind == ACCESS_DENIED_ACE_TYPE
            || flags & INHERIT_ONLY_ACE != 0
            || mask & CHANGE_RIGHTS == 0
        {
            continue;
        }
        if kind != ACCESS_ALLOWED_ACE_TYPE {
            return Ok(true);
        }
        // SAFETY: `sid` is valid inside the live descriptor, and `allowed`
        // holds a valid SID.
        let trusted = admins(sid)
            || unsafe { IsWellKnownSid(sid, WinCreatorOwnerRightsSid) != 0 }
            || allowed
                .as_ref()
                .is_some_and(|a| unsafe { EqualSid(sid, a.0) != 0 });
        if !trusted {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Creates the file `path` for writing with the DACL of `sddl` from the
/// start; an error when anything, a link included, has the name. No other
/// process can open it until the handle closes, which deletes the file when
/// `temporary`.
pub fn create_file(path: &Path, sddl: &str, temporary: bool) -> io::Result<File> {
    let sd = descriptor(sddl)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    let name = wide(path.as_os_str());
    let (access, flags) = if temporary {
        (
            GENERIC_WRITE | DELETE,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_DELETE_ON_CLOSE,
        )
    } else {
        (GENERIC_WRITE, FILE_FLAG_OPEN_REPARSE_POINT)
    };
    // SAFETY: `name` is NUL-terminated; the descriptor outlives the call.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            access,
            0,
            &attributes,
            CREATE_NEW,
            flags,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `handle` is open and owned by nothing else.
    Ok(unsafe { File::from_raw_handle(handle) })
}
