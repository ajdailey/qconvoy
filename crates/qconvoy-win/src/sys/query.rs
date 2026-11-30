//! Class and style queries of a control.

use windows::Win32::UI::WindowsAndMessaging::ES_MULTILINE;

use super::window::Hwnd;

/// True when `control` is a static label.
pub fn is_label(control: Hwnd) -> bool {
    control.class().eq_ignore_ascii_case("Static")
}

/// True when `control` is a combo box.
pub fn is_combo(control: Hwnd) -> bool {
    control.class().eq_ignore_ascii_case("ComboBox")
}

/// True when `control` is a multi-line edit.
pub fn multiline(control: Hwnd) -> bool {
    control.style() & (ES_MULTILINE as u32) != 0
}
