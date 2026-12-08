//! The system message box.

use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TASKMODAL, MessageBoxW,
};
use windows::core::HSTRING;

/// Shows `text` under `title` in a modal error box owned by no window, and
/// returns once it is dismissed.
pub fn error_box(title: &str, text: &str) {
    // SAFETY: both strings are NUL-terminated and outlive the call; a null
    // owner is allowed.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_OK | MB_ICONERROR | MB_TASKMODAL | MB_SETFOREGROUND,
        );
    }
}
