//! The lock between `service` commands: a mutex in a private namespace that
//! only a process with the Administrators group in its token can create or
//! open, so the service account can neither hold the name nor open it. The
//! objects end with the last handle, a crash included.

#![allow(unsafe_code, reason = "Win32 private namespace and mutex calls")]

use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HANDLE,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Threading::{
    AddSIDToBoundaryDescriptor, ClosePrivateNamespace, CreateBoundaryDescriptorW, CreateMutexW,
    CreatePrivateNamespaceW, DeleteBoundaryDescriptor, OpenPrivateNamespaceW,
};

use super::busy;
use super::windows::wide_str;
use crate::windows_acl::{descriptor, string_sid};

const BOUNDARY: &str = "QConvoyServiceCommand";
const ADMINISTRATORS: &str = "S-1-5-32-544";
/// The DACL of the namespace and the mutex.
const ADMINS_ONLY: &str = "D:P(A;;GA;;;BA)(A;;GA;;;SY)";
/// Tries to create or open the namespace, which can end between the two.
const TRIES: u32 = 100;

struct Boundary(HANDLE);

impl Drop for Boundary {
    fn drop(&mut self) {
        // SAFETY: the descriptor came from CreateBoundaryDescriptorW and is
        // deleted once.
        unsafe { DeleteBoundaryDescriptor(self.0) };
    }
}

struct Namespace(HANDLE);

impl Drop for Namespace {
    fn drop(&mut self) {
        // SAFETY: the handle came from a private namespace call and is closed
        // once.
        unsafe { ClosePrivateNamespace(self.0, 0) };
    }
}

/// The held lock, released on drop.
pub(super) struct Held {
    _mutex: OwnedHandle,
    _namespace: Namespace,
}

fn failed(code: u32) -> bool {
    io::Error::last_os_error().raw_os_error() == i32::try_from(code).ok()
}

/// Takes the lock; [`busy`] while another command holds it.
pub(super) fn take() -> io::Result<Held> {
    named(BOUNDARY)
}

/// [`take`] for the lock `name`.
pub(super) fn named(name: &str) -> io::Result<Held> {
    let sd = descriptor(ADMINS_ONLY)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    let (namespace, alias) = namespace(name, &attributes)?;
    let mutex = wide_str(&format!("{alias}\\command"));
    // SAFETY: `mutex` is NUL-terminated; the descriptor outlives the call.
    let handle = unsafe { CreateMutexW(&attributes, 0, mutex.as_ptr()) };
    let exists = failed(ERROR_ALREADY_EXISTS);
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `handle` is open and owned by nothing else.
    let mutex = unsafe { OwnedHandle::from_raw_handle(handle) };
    if exists {
        return Err(busy());
    }
    Ok(Held {
        _mutex: mutex,
        _namespace: namespace,
    })
}

/// The namespace `name` and this process's prefix for its objects.
fn namespace(name: &str, attributes: &SECURITY_ATTRIBUTES) -> io::Result<(Namespace, String)> {
    static ALIAS: AtomicU32 = AtomicU32::new(0);
    let alias = format!("{name}{}", ALIAS.fetch_add(1, Ordering::Relaxed));
    let (name, prefix) = (wide_str(name), wide_str(&alias));
    let admins = string_sid(ADMINISTRATORS)?;
    // SAFETY: `name` is NUL-terminated.
    let mut boundary = Boundary(unsafe { CreateBoundaryDescriptorW(name.as_ptr(), 0) });
    // SAFETY: the descriptor is checked for null first; `admins` holds a valid
    // SID. The call can replace the handle, which `boundary` then owns.
    if boundary.0.is_null() || unsafe { AddSIDToBoundaryDescriptor(&mut boundary.0, admins.0) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    for _ in 0..TRIES {
        // SAFETY: the descriptor and the prefix outlive the call.
        let created = unsafe { CreatePrivateNamespaceW(attributes, boundary.0, prefix.as_ptr()) };
        if !created.is_null() {
            return Ok((Namespace(created), alias));
        }
        if !failed(ERROR_ALREADY_EXISTS) {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: as above.
        let opened = unsafe { OpenPrivateNamespaceW(boundary.0, prefix.as_ptr()) };
        if !opened.is_null() {
            return Ok((Namespace(opened), alias));
        }
        if !failed(ERROR_PATH_NOT_FOUND) && !failed(ERROR_FILE_NOT_FOUND) {
            return Err(io::Error::last_os_error());
        }
    }
    Err(busy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_command_holds_the_lock_until_it_ends() {
        let name = format!("QConvoyTest{}", std::process::id());
        let held = match named(&name) {
            Ok(held) => held,
            // An account that is not an elevated administrator.
            Err(e) => {
                assert!(std::env::var_os("CI").is_none(), "{e}");
                return;
            }
        };
        for _ in 0..2 {
            let e = named(&name).err().unwrap();
            assert_eq!(e.kind(), io::ErrorKind::ResourceBusy);
        }
        assert!(named(&format!("{name}-other")).is_ok());
        drop(held);
        drop(named(&name).unwrap());
        drop(named(&name).unwrap());
    }
}
