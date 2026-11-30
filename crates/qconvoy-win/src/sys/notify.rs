//! `WM_NOTIFY` decoding: a list view's text and tooltip requests, its row
//! drag and its custom draw, and a tab control's change.

use std::marker::PhantomData;

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect};
use windows::Win32::UI::Controls::*;

use super::window::{Hwnd, Notify, Rect};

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
/// The pre-paint reply that asks for each row's draw notification and the
/// control's post-paint one.
pub const DRAW_ROWS_AND_AFTER: isize = (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize;
/// The row reply that asks for each cell's draw notification.
pub const DRAW_CELLS: isize = CDRF_NOTIFYSUBITEMDRAW as isize;
/// The cell reply that asks for the cell's post-paint notification.
pub const DRAW_AFTER: isize = CDRF_NOTIFYPOSTPAINT as isize;

/// A list view custom draw stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Before the control paints.
    Before,
    /// Before a row paints.
    Row(usize),
    /// Before a cell paints.
    Cell {
        /// Row.
        row: usize,
        /// Column.
        column: usize,
    },
    /// After a cell painted.
    CellDone {
        /// Row.
        row: usize,
        /// Column.
        column: usize,
    },
    /// After the control painted.
    After,
    /// Another stage.
    Other,
}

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

    /// The stage being drawn.
    pub fn stage(&self) -> Stage {
        // SAFETY: the pointer is valid for the notification.
        let (nm, column) = unsafe { (&(*self.info).nmcd, (*self.info).iSubItem) };
        let row = nm.dwItemSpec;
        let column = usize::try_from(column).unwrap_or(0);
        let s = nm.dwDrawStage.0;
        if s == CDDS_PREPAINT.0 {
            Stage::Before
        } else if s == CDDS_POSTPAINT.0 {
            Stage::After
        } else if s == CDDS_ITEMPREPAINT.0 {
            Stage::Row(row)
        } else if s == CDDS_ITEMPREPAINT.0 | CDDS_SUBITEM.0 {
            Stage::Cell { row, column }
        } else if s == CDDS_ITEMPOSTPAINT.0 | CDDS_SUBITEM.0 {
            Stage::CellDone { row, column }
        } else {
            Stage::Other
        }
    }

    /// The list view being drawn.
    pub fn control(&self) -> Hwnd {
        // SAFETY: the pointer is valid for the notification.
        Hwnd::of(unsafe { (*self.info).nmcd.hdr.hwndFrom })
    }

    /// Fills `r`, in the list view's client pixels, with `rgb`.
    pub fn fill(&mut self, r: Rect, rgb: u32) {
        let raw = RECT {
            left: r.x,
            top: r.y,
            right: r.x.saturating_add(r.w),
            bottom: r.y.saturating_add(r.h),
        };
        // SAFETY: the DC belongs to the notification; the brush is deleted
        // after the fill.
        unsafe {
            let brush = CreateSolidBrush(COLORREF(rgb));
            FillRect((*self.info).nmcd.hdc, &raw, brush);
            let _ = DeleteObject(brush.into());
        }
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
        LVN_BEGINDRAG => {
            // SAFETY: per the contract, an NMLISTVIEW.
            let info = unsafe { &*(lparam as *const NMLISTVIEW) };
            Notify::BeginDrag {
                item: usize::try_from(info.iItem).unwrap_or(0),
            }
        }
        TCN_SELCHANGE => Notify::TabChanged,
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
