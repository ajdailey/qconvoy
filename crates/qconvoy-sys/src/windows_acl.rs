//! Key-file ACLs: the read check behind the key-file permission warning, and
//! the owner-only DACL a new key file gets.

#![allow(unsafe_code, reason = "Win32 security calls")]

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, GENERIC_ALL, GENERIC_READ, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
    GetSecurityDescriptorDacl, INHERIT_ONLY_ACE, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, WinBuiltinAdministratorsSid,
    WinCreatorOwnerRightsSid, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::FILE_READ_DATA;

const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const READ_RIGHTS: u32 = FILE_READ_DATA | GENERIC_READ | GENERIC_ALL;
/// Protected DACL, one ACE: full access for the file's owner (`OW`, the
/// Owner Rights SID).
const OWNER_ONLY: &str = "D:P(A;;FA;;;OW)";

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

/// Frees a buffer Windows allocated with `LocalAlloc` when dropped.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from a Win32 call documented to
            // allocate with LocalAlloc, and is freed once.
            unsafe { LocalFree(self.0) };
        }
    }
}

/// True when the DACL of the open `file` lets anyone but its owner, SYSTEM
/// and the Administrators group read it. Only access-allowed ACEs that apply
/// to the file itself count; a missing DACL grants everyone access. The
/// handle needs `READ_CONTROL`, which a handle opened for reading has.
pub fn readable_by_others(file: &File) -> io::Result<bool> {
    let mut owner: PSID = ptr::null_mut();
    let mut dacl: *mut ACL = ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: the handle belongs to `file`, open for the call; the out
    // pointers are valid. `owner` and `dacl` point into `sd`, which `Local`
    // frees after their last use.
    let status = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            ptr::null_mut(),
            &mut dacl,
            ptr::null_mut(),
            &mut sd,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let _sd = Local(sd);
    if dacl.is_null() {
        return Ok(true);
    }
    // SAFETY: `dacl` is non-null and points into the live descriptor.
    let count = unsafe { (*dacl).AceCount };
    for i in 0..u32::from(count) {
        let mut ace: *mut c_void = ptr::null_mut();
        // SAFETY: `i` is below the ACE count of a valid ACL.
        if unsafe { GetAce(dacl, i, &mut ace) } == 0 || ace.is_null() {
            return Err(io::Error::last_os_error());
        }
        let allowed = ace.cast::<ACCESS_ALLOWED_ACE>();
        // SAFETY: every ACE starts with an ACE_HEADER; the type is checked
        // before the ACE is read as ACCESS_ALLOWED_ACE, whose SID starts at
        // `SidStart`.
        let (header, mask) = unsafe { ((*allowed).Header, (*allowed).Mask) };
        if header.AceType != ACCESS_ALLOWED_ACE_TYPE
            || u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0
            || mask & READ_RIGHTS == 0
        {
            continue;
        }
        // SAFETY: as above.
        let sid: PSID = unsafe { ptr::addr_of_mut!((*allowed).SidStart) }.cast();
        // SAFETY: `sid` and `owner` are valid SIDs inside the live descriptor.
        let trusted = unsafe {
            (!owner.is_null() && EqualSid(sid, owner) != 0)
                || IsWellKnownSid(sid, WinCreatorOwnerRightsSid) != 0
                || IsWellKnownSid(sid, WinLocalSystemSid) != 0
                || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
        };
        if !trusted {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Replaces the DACL of `path` with a protected one granting its owner full
/// access and no one else any.
pub fn restrict_to_owner(path: &Path) -> io::Result<()> {
    let sddl = wide(std::ffi::OsStr::new(OWNER_ONLY));
    let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated; `sd` is a valid out pointer, freed by `Local`.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let _sd = Local(sd);
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl: *mut ACL = ptr::null_mut();
    // SAFETY: `sd` is a valid descriptor; the out pointers are valid.
    if unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if present == 0 || dacl.is_null() {
        return Err(io::Error::other("owner-only descriptor has no DACL"));
    }
    let name = wide(path.as_os_str());
    // SAFETY: `name` is NUL-terminated; `dacl` points into the live descriptor.
    let status = unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            dacl,
            ptr::null(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    Ok(())
}
