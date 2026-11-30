//! The message loop, the accelerator table, the cursor and the window
//! helpers the frame calls between messages.

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::window::{Hwnd, Rect, cursor_pos};

/// The accelerator table and the main window it acts on.
pub struct Accel {
    pub(super) table: HACCEL,
}

impl Drop for Accel {
    fn drop(&mut self) {
        // SAFETY: the table is owned here.
        let _ = unsafe { DestroyAcceleratorTable(self.table) };
    }
}

/// Handles one message the way the loop does: `accel` for `main`, the
/// dialog keys (Tab, mnemonics, Enter, Escape) for every top-level window.
fn dispatch(msg: &MSG, main: Hwnd, accel: Option<&Accel>) {
    // SAFETY: msg came from GetMessageW or PeekMessageW on this thread.
    unsafe {
        let root = GetAncestor(msg.hwnd, GA_ROOT);
        if let Some(a) = accel
            && Hwnd::of(root) == main
            && TranslateAcceleratorW(main.raw(), a.table, msg) != 0
        {
            return;
        }
        if !root.0.is_null() && IsDialogMessageW(root, msg).as_bool() {
            return;
        }
        let _ = TranslateMessage(msg);
        DispatchMessageW(msg);
    }
}

/// Runs the message loop until `WM_QUIT`.
pub fn run_loop(main: Hwnd, accel: Option<&Accel>) {
    let mut msg = MSG::default();
    // SAFETY: msg is a valid out pointer.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        dispatch(&msg, main, accel);
    }
}

/// Handles every queued message, then returns; false after `WM_QUIT`.
pub fn pump(main: Hwnd, accel: Option<&Accel>) -> bool {
    let mut msg = MSG::default();
    // SAFETY: msg is a valid out pointer.
    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
        if msg.message == WM_QUIT {
            return false;
        }
        dispatch(&msg, main, accel);
    }
    true
}

/// Ends the message loop.
pub fn quit_loop() {
    // SAFETY: plain call.
    unsafe { PostQuitMessage(0) };
}

/// Sets the arrow, I-beam or busy cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    /// The arrow with an hourglass: busy, still taking input.
    Busy,
}

/// Shows `cursor` now.
pub fn set_cursor(cursor: Cursor) {
    let id = match cursor {
        Cursor::Busy => IDC_APPSTARTING,
    };
    // SAFETY: a system cursor; plain calls.
    unsafe {
        let c = LoadCursorW(None, id).ok();
        SetCursor(c);
    }
}

/// Reapplies the cursor of the window under the pointer.
pub fn refresh_cursor() {
    let (x, y) = cursor_pos();
    // SAFETY: SetCursorPos to the same point sends WM_SETCURSOR.
    let _ = unsafe { SetCursorPos(x, y) };
}

/// Writes `packed` (`(w << 16) | h`) as the minimum tracking size; the
/// handler's [`Event::MinSize`] reply.
pub fn min_size(w: i32, h: i32) -> isize {
    let w = isize::try_from(w.clamp(0, 0xffff)).unwrap_or(0);
    let h = isize::try_from(h.clamp(0, 0xffff)).unwrap_or(0);
    (w << 16) | h
}

/// The next Tab stop after `from` in `root`, as Tab moves the focus.
pub fn next_tab_stop(root: Hwnd, from: Hwnd) -> Hwnd {
    // SAFETY: plain handle call.
    unsafe { GetNextDlgTabItem(root.raw(), Some(from.raw()), false) }.map_or(Hwnd::NONE, Hwnd::of)
}

/// Queues a press and release of the space bar for `hwnd`, as typed;
/// tests press a focused button through the loop with it.
pub fn post_space(hwnd: Hwnd) {
    const VK_SPACE: usize = 0x20;
    // SAFETY: PostMessageW is safe to call with any handle.
    unsafe {
        let _ = PostMessageW(Some(hwnd.raw()), WM_KEYDOWN, WPARAM(VK_SPACE), LPARAM(1));
        let _ = PostMessageW(
            Some(hwnd.raw()),
            WM_KEYUP,
            WPARAM(VK_SPACE),
            LPARAM(isize::try_from(0xC000_0001_u32).unwrap_or(1)),
        );
    }
}

/// Sends `WM_QUERYENDSESSION` and `WM_ENDSESSION` as a logoff does; tests
/// run the session-end path through it.
pub fn send_end_session(hwnd: Hwnd) {
    hwnd.send(WM_QUERYENDSESSION, 0, 0);
    hwnd.send(WM_ENDSESSION, 1, 0);
}

/// Sends `WM_SIZE`, which lays the window out again.
pub fn relayout(hwnd: Hwnd) {
    hwnd.send(WM_SIZE, 0, 0);
}

impl Hwnd {
    /// Moves and sizes a top-level window in screen pixels.
    pub fn place_window(self, r: Rect) {
        // SAFETY: plain handle call.
        let _ = unsafe {
            SetWindowPos(
                self.raw(),
                None,
                r.x,
                r.y,
                r.w,
                r.h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }

    /// The work area (the monitor without the taskbar) of the monitor
    /// holding most of the window, in screen pixels.
    pub fn work_area(self) -> Rect {
        let mut info = MONITORINFO {
            cbSize: u32::try_from(std::mem::size_of::<MONITORINFO>()).unwrap_or(0),
            ..Default::default()
        };
        // SAFETY: info is a valid out struct with its size set.
        let ok = unsafe {
            let monitor = MonitorFromWindow(self.raw(), MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info).as_bool()
        };
        if ok {
            Rect::from_raw(info.rcWork)
        } else {
            self.window_rect()
        }
    }

    /// Shrinks a top-level window to its monitor's work area and moves it
    /// inside, so no edge is off screen.
    pub fn fit_to_work_area(self) {
        let work = self.work_area();
        let r = self.window_rect();
        let w = r.w.min(work.w);
        let h = r.h.min(work.h);
        let right = work.x.saturating_add(work.w);
        let bottom = work.y.saturating_add(work.h);
        let x = r.x.min(right.saturating_sub(w)).max(work.x);
        let y = r.y.min(bottom.saturating_sub(h)).max(work.y);
        if (x, y, w, h) != (r.x, r.y, r.w, r.h) {
            self.place_window(Rect { x, y, w, h });
        }
    }

    /// Grows the window to the minimum the window's handler reports
    /// (`WM_GETMINMAXINFO`), within the work area.
    pub fn grow_to_min(self) {
        let mut info = MINMAXINFO::default();
        self.send(WM_GETMINMAXINFO, 0, std::ptr::from_mut(&mut info) as isize);
        // The tracking size is the whole window, frame included.
        let r = self.window_rect();
        let (min_w, min_h) = (info.ptMinTrackSize.x, info.ptMinTrackSize.y);
        if r.w < min_w || r.h < min_h {
            self.resize(r.w.max(min_w), r.h.max(min_h));
            self.fit_to_work_area();
        }
    }

    /// Sizes a top-level window so its client area is `w` by `h` pixels.
    pub fn set_client_size(self, w: i32, h: i32) {
        let outer = self.window_rect();
        let (cw, ch) = self.client_size();
        self.resize(
            w.saturating_add(outer.w.saturating_sub(cw)),
            h.saturating_add(outer.h.saturating_sub(ch)),
        );
    }
}

/// Puts `controls` in this z-order, which is the Tab order and the order a
/// screen reader reads, and a field's label must come right before it.
pub fn order(controls: &[Hwnd]) {
    let mut after = HWND_TOP;
    for c in controls.iter().filter(|c| !c.is_none()) {
        // SAFETY: plain handle calls.
        let _ = unsafe {
            SetWindowPos(
                c.raw(),
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
        after = c.raw();
    }
}
