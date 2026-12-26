//! Prints every Objective-C exception as it is thrown, for the display
//! tests only: the `test-input` feature builds this module. AppKit ends the
//! process on an exception inside its display flush without printing it.

use objc2::ffi::objc_setExceptionPreprocessor;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSException, NSThread};

/// The throwing thread's frames printed per exception.
const MAX_FRAMES: usize = 40;

unsafe extern "C" fn print(exception: *mut AnyObject) -> *mut AnyObject {
    // SAFETY: the runtime passes the object being thrown, or nil.
    if let Some(e) = unsafe { exception.as_ref() } {
        match e.downcast_ref::<NSException>() {
            Some(e) => println!(
                "gui: objc exception {}: {}",
                e.name(),
                e.reason().map(|r| r.to_string()).unwrap_or_default()
            ),
            None => println!("gui: objc exception {e:?}"),
        }
        for frame in NSThread::callStackSymbols().iter().take(MAX_FRAMES) {
            println!("gui:   {frame}");
        }
    }
    exception
}

/// Prints each exception's name, reason and throwing stack on stdout from
/// now on, caught ones included.
pub fn print_exceptions() {
    // SAFETY: `print` returns the exception it is passed, as a
    // preprocessor must, and throws nothing.
    unsafe { objc_setExceptionPreprocessor(print) };
}
