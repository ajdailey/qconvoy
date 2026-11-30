//! List view row geometry for a row drag (drop positions, the drop line,
//! scrolling, the mouse capture), cell rectangles, row redraw, and the tab
//! control's tabs.

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::core::PWSTR;

use super::window::{Hwnd, Rect};

/// The number of rows.
pub fn count(table: Hwnd) -> usize {
    usize::try_from(table.send(LVM_GETITEMCOUNT, 0, 0)).unwrap_or(0)
}

fn bounds(table: Hwnd, row: usize) -> Option<Rect> {
    let mut r = RECT {
        left: LVIR_BOUNDS as i32,
        ..Default::default()
    };
    let ok = table.send(LVM_GETITEMRECT, row, std::ptr::from_mut(&mut r) as isize);
    (ok != 0).then(|| Rect::from_raw(r))
}

/// The top visible row's index, its client top and the row height.
fn top(table: Hwnd) -> Option<(usize, i32, i32)> {
    let first = usize::try_from(table.send(LVM_GETTOPINDEX, 0, 0)).unwrap_or(0);
    if count(table) == 0 {
        return None;
    }
    let r = bounds(table, first)?;
    Some((first, r.y, r.h.max(1)))
}

/// The client y of the drop line before row `index` (`index` at the row
/// count is after the last row); the header's bottom with no row.
pub fn line_y(table: Hwnd, index: usize) -> i32 {
    match top(table) {
        Some((first, y, h)) => {
            let rows = i64::try_from(index).unwrap_or(0) - i64::try_from(first).unwrap_or(0);
            i32::try_from(i64::from(y) + rows * i64::from(h)).unwrap_or(y)
        }
        None => super::controls::header(table).window_rect().h,
    }
}

/// The drop position nearest the client point `y`: the row a drop line
/// there sits before, from 0 to the row count.
pub fn drop_index(table: Hwnd, y: i32) -> usize {
    let n = count(table);
    let Some((first, top_y, h)) = top(table) else {
        return 0;
    };
    let rel = i64::from(y) - i64::from(top_y) + i64::from(h / 2);
    let at = i64::try_from(first).unwrap_or(0) + rel.div_euclid(i64::from(h));
    usize::try_from(at.max(0)).unwrap_or(0).min(n)
}

/// Scrolls the rows by `dy` pixels; negative scrolls up.
pub fn scroll(table: Hwnd, dy: i32) {
    table.send(LVM_SCROLL, 0, dy as isize);
}

/// Repaints row `row`.
pub fn redraw_row(table: Hwnd, row: usize) {
    table.send(LVM_REDRAWITEMS, row, row as isize);
}

/// The client rectangle of a cell in a column after the first.
pub fn cell_rect(table: Hwnd, row: usize, column: usize) -> Option<Rect> {
    let mut r = RECT {
        top: i32::try_from(column).unwrap_or(0),
        left: LVIR_BOUNDS as i32,
        ..Default::default()
    };
    let ok = table.send(LVM_GETSUBITEMRECT, row, std::ptr::from_mut(&mut r) as isize);
    (ok != 0).then(|| Rect::from_raw(r))
}

impl Hwnd {
    /// A screen point in this window's client coordinates.
    pub fn from_screen(self, x: i32, y: i32) -> (i32, i32) {
        let mut p = POINT { x, y };
        // SAFETY: p is a valid in-out pointer.
        let _ = unsafe { ScreenToClient(self.raw(), &mut p) };
        (p.x, p.y)
    }

    /// Routes the mouse to this window until [`release_capture`].
    pub fn capture(self) {
        // SAFETY: plain handle call on the window's thread.
        let _ = unsafe { SetCapture(self.raw()) };
    }
}

/// Ends the mouse capture.
pub fn release_capture() {
    // SAFETY: plain call.
    let _ = unsafe { ReleaseCapture() };
}

/// Adds the tabs `titles` to a tab control.
pub fn add_tabs(tabs: Hwnd, titles: &[&str]) {
    for (i, t) in titles.iter().enumerate() {
        let mut text: Vec<u16> = t.encode_utf16().chain([0]).collect();
        let item = TCITEMW {
            mask: TCIF_TEXT,
            pszText: PWSTR(text.as_mut_ptr()),
            ..Default::default()
        };
        tabs.send(TCM_INSERTITEMW, i, std::ptr::from_ref(&item) as isize);
    }
}

/// The selected tab.
pub fn selected_tab(tabs: Hwnd) -> usize {
    usize::try_from(tabs.send(TCM_GETCURSEL, 0, 0)).unwrap_or(0)
}

/// Selects tab `i`; the control sends no change notification.
pub fn select_tab(tabs: Hwnd, i: usize) {
    tabs.send(TCM_SETCURSEL, i, 0);
}

/// The height of a tab control's strip of tabs.
pub fn tab_height(tabs: Hwnd) -> i32 {
    let mut r = RECT::default();
    let ok = tabs.send(TCM_GETITEMRECT, 0, std::ptr::from_mut(&mut r) as isize);
    if ok == 0 {
        0
    } else {
        r.bottom.saturating_add(2)
    }
}
