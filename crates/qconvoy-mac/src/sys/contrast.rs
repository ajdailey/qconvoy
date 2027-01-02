//! The system's Increase Contrast setting, for the display tests: AppKit gives
//! its high contrast appearances only while the setting is on.

use std::ffi::{CStr, c_char, c_int, c_void};

use objc2_app_kit::NSWorkspace;

const FRAMEWORK: &CStr =
    c"/System/Library/PrivateFrameworks/UniversalAccess.framework/UniversalAccess";

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// Whether Increase Contrast is on.
pub fn increase_contrast() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
}

/// Turns Increase Contrast on or off for the whole login session, as System
/// Settings does; false when the system has no such call. AppKit follows
/// from a later turn of the run loop.
pub fn set_increase_contrast(on: bool) -> bool {
    const RTLD_NOW: c_int = 2;
    // SAFETY: both strings end in NUL; a missing framework or symbol gives
    // null, which is checked. The symbol is a C function that takes one
    // boolean and returns nothing, and the framework stays loaded.
    unsafe {
        let framework = dlopen(FRAMEWORK.as_ptr(), RTLD_NOW);
        if framework.is_null() {
            return false;
        }
        let set = dlsym(framework, c"UAIncreaseContrastSetEnabled".as_ptr());
        if set.is_null() {
            return false;
        }
        let set = std::mem::transmute::<*mut c_void, extern "C" fn(c_int)>(set);
        set(c_int::from(on));
    }
    true
}
