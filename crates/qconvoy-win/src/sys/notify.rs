//! `WM_NOTIFY` decoding: a list view's text and tooltip requests and its
//! custom draw.

use std::marker::PhantomData;

use windows::Win32::Foundation::COLORREF;
use windows::Win32::UI::Controls::*;

use super::window::{Hwnd, Notify};

/// Where a list view's cell text goes during a notification.
pub struct TextSlot<'a> {
    buf: *mut u16,
    len: usize,
    _call: PhantomData<&'a mut [u16]>,
}

impl TextSlot<'_> {
    /// Writes `text`, cut to the buffer, with its terminator.
    pub fn set(&mut self, text: &str) {
        if self.buf.is_null() || self.len == 0 {
            return;
        }
        let max = self.len.saturating_sub(1);
        let mut n = 0;
        for (i, u) in text.encode_utf16().take(max).enumerate() {
            // SAFETY: i < len - 1; the buffer belongs to the notification.
            unsafe { *self.buf.add(i) = u };
            n = i.saturating_add(1);
        }
        // SAFETY: n <= len - 1.
        unsafe { *self.buf.add(n) = 0 };
    }
}

/// A list view row being drawn.
pub struct CustomDraw<'a> {
    info: *mut NMLVCUSTOMDRAW,
    _call: PhantomData<&'a mut NMLVCUSTOMDRAW>,
}

/// The reply that asks for each row's draw notification.
pub const DRAW_ROWS: isize = CDRF_NOTIFYITEMDRAW as isize;
/// The reply that draws as set.
pub const DRAW_DEFAULT: isize = CDRF_DODEFAULT as isize;

impl CustomDraw<'_> {
    /// The row, or none at the pre-paint stage.
    pub fn row(&self) -> Option<usize> {
        // SAFETY: the pointer is valid for the notification.
        let nm = unsafe { &(*self.info).nmcd };
        (nm.dwDrawStage == CDDS_ITEMPREPAINT).then_some(nm.dwItemSpec)
    }

    /// Sets the row's text color.
    pub fn set_text_color(&mut self, rgb: u32) {
        // SAFETY: the pointer is valid and writable for the notification.
        unsafe { (*self.info).clrText = COLORREF(rgb) };
    }
}

/// Decodes a `WM_NOTIFY`.
///
/// # Safety
/// `lparam` must be the notification's pointer and `hdr` its header.
pub(super) unsafe fn decode_notify<'a>(hdr: &NMHDR, lparam: isize) -> Notify<'a> {
    let code = hdr.code;
    match code {
        LVN_ITEMCHANGED | LVN_ODSTATECHANGED => Notify::ListSelection,
        LVN_GETDISPINFOW => {
            // SAFETY: per the contract, an NMLVDISPINFOW.
            let info = unsafe { &mut *(lparam as *mut NMLVDISPINFOW) };
            if !info.item.mask.contains(LVIF_TEXT) {
                return Notify::Other;
            }
            Notify::ListText {
                item: usize::try_from(info.item.iItem).unwrap_or(0),
                column: usize::try_from(info.item.iSubItem).unwrap_or(0),
                slot: TextSlot {
                    buf: info.item.pszText.0,
                    len: usize::try_from(info.item.cchTextMax).unwrap_or(0),
                    _call: PhantomData,
                },
            }
        }
        LVN_GETINFOTIPW => {
            // SAFETY: per the contract, an NMLVGETINFOTIPW.
            let info = unsafe { &mut *(lparam as *mut NMLVGETINFOTIPW) };
            Notify::ListTip {
                item: usize::try_from(info.iItem).unwrap_or(0),
                slot: TextSlot {
                    buf: info.pszText.0,
                    len: usize::try_from(info.cchTextMax).unwrap_or(0),
                    _call: PhantomData,
                },
            }
        }
        NM_DBLCLK | NM_RETURN if is_table(hdr) => Notify::ListActivate,
        NM_CUSTOMDRAW if is_table(hdr) => Notify::ListDraw(CustomDraw {
            info: lparam as *mut NMLVCUSTOMDRAW,
            _call: PhantomData,
        }),
        NM_CLICK | NM_RETURN => Notify::Link,
        _ => Notify::Other,
    }
}

fn is_table(hdr: &NMHDR) -> bool {
    Hwnd::of(hdr.hwndFrom)
        .class()
        .eq_ignore_ascii_case("SysListView32")
}
