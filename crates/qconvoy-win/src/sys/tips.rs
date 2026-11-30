//! One window's tooltip control.

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PWSTR, w};

use super::controls::set_font;
use super::gdi::Font;
use super::window::Hwnd;

/// One window's tooltips: every tool shows text without `&` prefixes.
pub struct Tips {
    tip: Hwnd,
    owner: Hwnd,
}

impl Tips {
    /// The tooltip control of `owner`.
    pub fn new(owner: Hwnd) -> Tips {
        // SAFETY: a system class; the window is owned by `owner`.
        let tip = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                w!("tooltips_class32"),
                None,
                WS_POPUP | WINDOW_STYLE(TTS_NOPREFIX | TTS_ALWAYSTIP),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                Some(owner.raw()),
                None,
                None,
                None,
            )
        }
        .map_or(Hwnd::NONE, Hwnd::of);
        tip.send(TTM_SETMAXTIPWIDTH, 0, 480);
        Tips { tip, owner }
    }

    fn info(&self, control: Hwnd, text: &mut Vec<u16>, by_rect: bool) -> TTTOOLINFOW {
        let rect = if by_rect {
            let r = control.rect_in(self.owner);
            RECT {
                left: r.x,
                top: r.y,
                right: r.x.saturating_add(r.w),
                bottom: r.y.saturating_add(r.h),
            }
        } else {
            RECT::default()
        };
        TTTOOLINFOW {
            cbSize: u32::try_from(std::mem::size_of::<TTTOOLINFOW>()).unwrap_or(0),
            uFlags: if by_rect {
                TTF_SUBCLASS
            } else {
                TTF_IDISHWND | TTF_SUBCLASS
            },
            hwnd: self.owner.raw(),
            uId: if by_rect {
                // A rectangle tool on the owner: a disabled control passes the
                // pointer's messages to its parent.
                usize::from(control.id()).saturating_add(0x10000)
            } else {
                control.raw().0 as usize
            },
            rect,
            lpszText: PWSTR(text.as_mut_ptr()),
            ..Default::default()
        }
    }

    /// Adds or updates the tooltip of `control`.
    pub fn set(&self, control: Hwnd, text: &str) {
        for by_rect in [false, true] {
            let mut buf: Vec<u16> = text.encode_utf16().chain([0]).collect();
            let info = self.info(control, &mut buf, by_rect);
            let p = std::ptr::from_ref(&info) as isize;
            // Adding an existing tool fails; the update then sets its text.
            self.tip.send(TTM_ADDTOOLW, 0, p);
            self.tip.send(TTM_UPDATETIPTEXTW, 0, p);
        }
    }

    /// Moves the rectangle tool of `control` after a layout.
    pub fn moved(&self, control: Hwnd) {
        let mut buf = vec![0u16];
        let info = self.info(control, &mut buf, true);
        self.tip
            .send(TTM_NEWTOOLRECTW, 0, std::ptr::from_ref(&info) as isize);
    }

    /// The text of `control`'s tooltip.
    pub fn text(&self, control: Hwnd) -> String {
        let mut buf = vec![0u16; 1024];
        let info = self.info(control, &mut buf, false);
        // TTM_GETTEXTW reads the buffer size from wParam.
        self.tip
            .send(TTM_GETTEXTW, buf.len(), std::ptr::from_ref(&info) as isize);
        let n = buf.iter().position(|u| *u == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(buf.get(..n).unwrap_or_default())
    }

    /// Sets the font of the tips.
    pub fn set_font(&self, font: &Font) {
        set_font(self.tip, font);
    }
}

impl Drop for Tips {
    fn drop(&mut self) {
        self.tip.destroy();
    }
}
