//! SysLink text color. A SysLink draws its link in `COLOR_HOTLIGHT`, too dark
//! for the dark background; one set to `LIS_DEFAULTCOLORS` takes the text
//! color of its parent's `WM_CTLCOLORSTATIC` reply.

use windows::Win32::UI::Controls::{
    LIF_ITEMINDEX, LIF_STATE, LIS_DEFAULTCOLORS, LITEM, LM_SETITEM,
};

use super::window::Hwnd;

/// Lets the parent of the SysLink `link` color its first link.
pub fn parent_colors(link: Hwnd) {
    let item = LITEM {
        mask: LIF_ITEMINDEX | LIF_STATE,
        iLink: 0,
        state: LIS_DEFAULTCOLORS,
        stateMask: LIS_DEFAULTCOLORS,
        ..Default::default()
    };
    // The item outlives the send, and the control copies it.
    link.send(LM_SETITEM, 0, (&raw const item) as isize);
}

/// True when `control` is a SysLink.
pub fn is_link(control: Hwnd) -> bool {
    control.class().eq_ignore_ascii_case("SysLink")
}
