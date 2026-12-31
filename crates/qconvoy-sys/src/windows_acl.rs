//! File ACLs: the read check behind the key-file permission warning, the
//! owner-only DACL a new key file gets, and the receive service's folder and
//! key DACLs.

#![allow(unsafe_code, reason = "Win32 security calls")]

use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_SUCCESS, GENERIC_ALL, GENERIC_READ, HANDLE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ACCESS_MODE, ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    ConvertStringSidToSidW, DENY_ACCESS, EXPLICIT_ACCESS_W, GRANT_ACCESS, GetSecurityInfo,
    NO_MULTIPLE_TRUSTEE, REVOKE_ACCESS, SDDL_REVISION_1, SE_FILE_OBJECT, SetEntriesInAclW,
    SetNamedSecurityInfoW, SetSecurityInfo, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_FLAGS, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
    GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, GetTokenInformation, INHERIT_ONLY_ACE,
    IsWellKnownSid, LookupAccountNameW, NO_INHERITANCE, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    SID_NAME_USE, SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_QUERY, TOKEN_USER, TokenUser,
    WinBuiltinAdministratorsSid, WinCreatorOwnerRightsSid, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{CreateDirectoryW, DELETE, FILE_READ_DATA};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

mod trust;

pub use trust::{changeable_by_others, create_file, owned_by_admins};

const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;
const READ_RIGHTS: u32 = FILE_READ_DATA | GENERIC_READ | GENERIC_ALL;
/// Protected DACL, one ACE: full access for the file's owner (`OW`, the
/// Owner Rights SID).
const OWNER_ONLY: &str = "D:P(A;;FA;;;OW)";
/// The service SID of `NT SERVICE\QConvoyReceive`: `S-1-5-80-` and the SHA-1
/// of the upper-case service name in UTF-16LE, as five little-endian
/// sub-authorities. Fixed, so the read check needs no account lookup and
/// holds when the service is not installed.
pub const RECEIVE_SERVICE_SID: &str =
    "S-1-5-80-966669534-3002874599-2061339743-3010407530-2150011206";

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

/// Frees a buffer Windows allocated with `LocalAlloc` when dropped.
pub(crate) struct Local(pub(crate) *mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from a Win32 call documented to
            // allocate with LocalAlloc, and is freed once.
            unsafe { LocalFree(self.0) };
        }
    }
}

fn check(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

/// The owner and DACL of an open file, both inside `_sd`.
struct Security {
    owner: PSID,
    dacl: *mut ACL,
    _sd: Local,
}

impl Security {
    /// The handle needs `READ_CONTROL`.
    fn of(file: &File) -> io::Result<Security> {
        let mut owner: PSID = ptr::null_mut();
        let mut dacl: *mut ACL = ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: the handle belongs to `file`, open for the call; the out
        // pointers are valid. `owner` and `dacl` point into `sd`, which
        // `Local` frees with this value.
        check(unsafe {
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
        })?;
        Ok(Security {
            owner,
            dacl,
            _sd: Local(sd),
        })
    }
}

/// One ACE of a DACL. `sid` is a valid SID only for an access-allowed or
/// access-denied ACE.
struct Ace {
    kind: u8,
    flags: u32,
    mask: u32,
    sid: PSID,
}

/// The ACEs of `dacl`, which is not null and points into a descriptor that
/// outlives the result.
fn aces(dacl: *mut ACL) -> io::Result<Vec<Ace>> {
    // SAFETY: the caller passes a valid ACL.
    let count = unsafe { (*dacl).AceCount };
    let mut found = Vec::new();
    for i in 0..u32::from(count) {
        let mut ace: *mut c_void = ptr::null_mut();
        // SAFETY: `i` is below the ACE count of a valid ACL.
        if unsafe { GetAce(dacl, i, &mut ace) } == 0 || ace.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
        // SAFETY: every ACE starts with an ACE_HEADER and an access mask; the
        // address of `SidStart` is taken without a read.
        let (header, mask, sid) = unsafe {
            (
                (*ace).Header,
                (*ace).Mask,
                ptr::addr_of_mut!((*ace).SidStart),
            )
        };
        found.push(Ace {
            kind: header.AceType,
            flags: u32::from(header.AceFlags),
            mask,
            sid: sid.cast(),
        });
    }
    Ok(found)
}

/// True when the DACL of the open `file` lets anyone but its owner, this
/// process's account, SYSTEM, the Administrators group and the receive
/// service's account ([`RECEIVE_SERVICE_SID`]) read it. Only
/// access-allowed ACEs that apply to the file itself count; a missing DACL
/// grants everyone access. The handle needs `READ_CONTROL`, which a handle
/// opened for reading has.
pub fn readable_by_others(file: &File) -> io::Result<bool> {
    let Security { owner, dacl, _sd } = Security::of(file)?;
    if dacl.is_null() {
        return Ok(true);
    }
    // The receive service's virtual account reads its key without owning it.
    let user = process_user().ok();
    let me: PSID = user.as_deref().map_or(ptr::null_mut(), sid_in);
    let service = string_sid(RECEIVE_SERVICE_SID)?;
    for Ace {
        kind,
        flags,
        mask,
        sid,
    } in aces(dacl)?
    {
        if kind != ACCESS_ALLOWED_ACE_TYPE
            || flags & INHERIT_ONLY_ACE != 0
            || mask & READ_RIGHTS == 0
        {
            continue;
        }
        // SAFETY: `sid` and `owner` are valid SIDs inside the live
        // descriptor; `me` is null or a valid SID inside `user`; `service`
        // holds a valid SID.
        let trusted = unsafe {
            (!owner.is_null() && EqualSid(sid, owner) != 0)
                || (!me.is_null() && EqualSid(sid, me) != 0)
                || EqualSid(sid, service.0) != 0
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
    apply(path, OWNER_ONLY)
}

/// The security descriptor of the string form `sddl`, freed when dropped.
pub(crate) fn descriptor(sddl: &str) -> io::Result<Local> {
    let sddl = wide(OsStr::new(sddl));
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
    Ok(Local(sd))
}

/// Creates the folder `path` with the owner and DACL of `sddl` from the
/// start; an error when anything has the name.
pub fn create_dir(path: &Path, sddl: &str) -> io::Result<()> {
    let sd = descriptor(sddl)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    let name = wide(path.as_os_str());
    // SAFETY: `name` is NUL-terminated; the descriptor outlives the call.
    if unsafe { CreateDirectoryW(name.as_ptr(), &attributes) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Sets the protected DACL of `path`, and its owner when `sddl` names one,
/// from the security descriptor string `sddl`. A folder's inheritable ACEs
/// reach the entries already inside it.
pub fn apply(path: &Path, sddl: &str) -> io::Result<()> {
    let descriptor = descriptor(sddl)?;
    let sd: PSECURITY_DESCRIPTOR = descriptor.0;
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl: *mut ACL = ptr::null_mut();
    let mut owner: PSID = ptr::null_mut();
    // SAFETY: `sd` is a valid descriptor; the out pointers are valid.
    if unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) } == 0
        // SAFETY: as above.
        || unsafe { GetSecurityDescriptorOwner(sd, &mut owner, &mut defaulted) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if present == 0 || dacl.is_null() {
        return Err(io::Error::other("security descriptor has no DACL"));
    }
    let mut info = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
    if !owner.is_null() {
        info |= OWNER_SECURITY_INFORMATION;
    }
    let name = wide(path.as_os_str());
    // SAFETY: `name` is NUL-terminated; `owner` is null or points, as `dacl`
    // does, into the live descriptor.
    check(unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            info,
            owner,
            ptr::null_mut(),
            dacl,
            ptr::null(),
        )
    })
}

/// Adds to the DACL of the open `folder` an ACE granting `access` to the
/// string-form SID `sid`, inherited by the files and folders inside; the
/// other ACEs stay. The handle needs `READ_CONTROL` and `WRITE_DAC`.
pub fn grant(folder: &File, sid: &str, access: u32) -> io::Result<()> {
    let inherit = SUB_CONTAINERS_AND_OBJECTS_INHERIT;
    edit(folder, sid, access, GRANT_ACCESS, inherit)
}

/// Denies the string-form SID `sid` the right to delete or rename the open
/// `folder`; what is in it stays as it is. Nothing to do when an ACE says so.
/// The handle needs `READ_CONTROL` and `WRITE_DAC`.
pub fn deny_delete(folder: &File, sid: &str) -> io::Result<()> {
    let denied = |a: &Ace| {
        a.kind == ACCESS_DENIED_ACE_TYPE && a.mask & DELETE != 0 && a.flags & INHERIT_ONLY_ACE == 0
    };
    if any_ace(folder, sid, denied)? {
        return Ok(());
    }
    edit(folder, sid, DELETE, DENY_ACCESS, NO_INHERITANCE)
}

/// Removes the ACEs of `sid` from the DACL of the open `folder` and from what
/// inherited them. The handle needs `READ_CONTROL` and `WRITE_DAC`.
pub fn revoke(folder: &File, sid: &str) -> io::Result<()> {
    let inherit = SUB_CONTAINERS_AND_OBJECTS_INHERIT;
    edit(folder, sid, 0, REVOKE_ACCESS, inherit)
}

/// True when an access-allowed ACE of the open `file` names `sid`. The handle
/// needs `READ_CONTROL`.
pub fn names(file: &File, sid: &str) -> io::Result<bool> {
    any_ace(file, sid, |a| a.kind == ACCESS_ALLOWED_ACE_TYPE)
}

/// True when an ACE of `file` that `wanted` accepts names `sid`. `wanted` must
/// accept access-allowed and access-denied ACEs only.
fn any_ace(file: &File, sid: &str, wanted: impl Fn(&Ace) -> bool) -> io::Result<bool> {
    let psid = string_sid(sid)?;
    let security = Security::of(file)?;
    if security.dacl.is_null() {
        return Ok(false);
    }
    // SAFETY: `psid` holds a valid SID, and the SID of an ACE that `wanted`
    // accepts is valid inside the live descriptor.
    Ok(aces(security.dacl)?
        .iter()
        .any(|a| wanted(a) && unsafe { EqualSid(a.sid, psid.0) != 0 }))
}

fn edit(
    folder: &File,
    sid: &str,
    access: u32,
    mode: ACCESS_MODE,
    inherit: ACE_FLAGS,
) -> io::Result<()> {
    let psid = string_sid(sid)?;
    let security = Security::of(folder)?;
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: access,
        grfAccessMode: mode,
        grfInheritance: inherit,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: ptr::null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_UNKNOWN,
            ptstrName: psid.0.cast(),
        },
    };
    let mut new: *mut ACL = ptr::null_mut();
    // SAFETY: one valid entry whose SID outlives the call; the old DACL is null
    // or points into the live descriptor; `new` is freed by `Local`.
    check(unsafe { SetEntriesInAclW(1, &entry, security.dacl, &mut new) })?;
    let _new = Local(new.cast());
    // SAFETY: the handle belongs to `folder`, open for the call; `new` is a
    // valid ACL.
    check(unsafe {
        SetSecurityInfo(
            folder.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            new,
            ptr::null(),
        )
    })
}

/// The string-form SID of the account `name`, such as
/// `NT SERVICE\QConvoyReceive`.
pub fn account_sid(name: &str) -> io::Result<String> {
    let account = wide(OsStr::new(name));
    // SECURITY_MAX_SID_SIZE is 68 bytes; u64 elements align the SID.
    let mut sid = [0u64; 9];
    let mut sid_len = 72u32;
    let mut domain = [0u16; 256];
    let mut domain_len = 256u32;
    let mut kind: SID_NAME_USE = 0;
    // SAFETY: each buffer holds at least the length passed with it;
    // `account` is NUL-terminated.
    if unsafe {
        LookupAccountNameW(
            ptr::null(),
            account.as_ptr(),
            sid.as_mut_ptr().cast(),
            &mut sid_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    sid_text(sid.as_mut_ptr().cast())
}

/// The SID of the string form `sid`, freed when dropped.
pub(crate) fn string_sid(sid: &str) -> io::Result<Local> {
    let text = wide(OsStr::new(sid));
    let mut psid: PSID = ptr::null_mut();
    // SAFETY: `text` is NUL-terminated; `psid` is freed by `Local`.
    if unsafe { ConvertStringSidToSidW(text.as_ptr(), &mut psid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Local(psid))
}

fn sid_text(sid: PSID) -> io::Result<String> {
    let mut text: *mut u16 = ptr::null_mut();
    // SAFETY: `sid` is a valid SID; `text` is freed by `Local`.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _text = Local(text.cast());
    let mut len = 0usize;
    // SAFETY: Windows returns a NUL-terminated string; the walk stops at the NUL.
    while unsafe { *text.add(len) } != 0 {
        len = len.saturating_add(1);
    }
    // SAFETY: the `len` characters before the NUL are initialized.
    let chars = unsafe { std::slice::from_raw_parts(text, len) };
    Ok(String::from_utf16_lossy(chars))
}

/// This process's `TOKEN_USER`, in a buffer aligned for it.
fn process_user() -> io::Result<Vec<u64>> {
    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: the pseudo handle needs no closing; `token` is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0u64; 64];
    let mut needed = 0u32;
    // SAFETY: `buffer` holds 512 bytes, the length passed.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            512,
            &mut needed,
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: `token` came from OpenProcessToken and is closed once.
    unsafe { CloseHandle(token) };
    if ok == 0 {
        return Err(error);
    }
    Ok(buffer)
}

/// The SID inside a [`process_user`] buffer.
fn sid_in(buffer: &[u64]) -> PSID {
    // SAFETY: the buffer holds the TOKEN_USER GetTokenInformation wrote,
    // aligned for it; its SID points into the same buffer.
    unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid }
}
