//! Windows, the window procedure, control subclassing and the message loop.
//!
//! Every window of the crate's class carries an `Rc<dyn Handler>` in its
//! `GWLP_USERDATA`, set at `WM_NCCREATE` and freed at `WM_NCDESTROY`. The
//! window procedure decodes the messages the frontend handles into an
//! [`Event`] and passes it to the handler; `None` from the handler runs
//! `DefWindowProcW`. A subclassed control forwards its keys and its context
//! menu to the handler of its top-level window.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, HDC, InvalidateRect, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
    RedrawWindow, ScreenToClient,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetActiveWindow, GetFocus, GetKeyState, IsWindowEnabled, SetFocus, VK_CONTROL,
    VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::SetWindowSubclass;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

pub(super) const CLASS: PCWSTR = w!("QConvoyWindow");
const SUBCLASS_ID: usize = 0x5143;

/// A window handle. A plain number, so it crosses threads for a post; a
/// call on a destroyed window does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Hwnd(isize);

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    /// Left.
    pub x: i32,
    /// Top.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Rect {
    pub(super) fn from_raw(r: RECT) -> Rect {
        Rect {
            x: r.left,
            y: r.top,
            w: r.right.saturating_sub(r.left),
            h: r.bottom.saturating_sub(r.top),
        }
    }
}

/// Modifier keys held during a key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    /// Ctrl.
    pub ctrl: bool,
    /// Shift.
    pub shift: bool,
    /// Alt.
    pub alt: bool,
}

/// A `WM_CTLCOLOR*` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorKind {
    /// A static control or a read-only edit.
    Static,
    /// A hint label, weaker than ordinary text.
    Hint,
    /// A SysLink.
    Link,
    /// An edit control.
    Edit,
    /// A list box, a combo box list.
    List,
    /// A button.
    Button,
}

/// A device context for one paint or color request.
#[derive(Debug, Clone, Copy)]
pub struct Dc(pub(super) HDC);

/// What one window does with its messages.
pub trait Handler {
    /// Handles `event` of `hwnd`; `None` runs the default.
    fn event(&self, hwnd: Hwnd, event: Event<'_>) -> Option<isize>;
}

impl Hwnd {
    /// No window.
    pub const NONE: Hwnd = Hwnd(0);

    pub(super) fn of(h: HWND) -> Hwnd {
        Hwnd(h.0 as isize)
    }

    pub(super) fn raw(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }

    pub(super) fn value(self) -> isize {
        self.0
    }

    pub(super) fn from_value(v: isize) -> Hwnd {
        Hwnd(v)
    }

    /// True for no window.
    pub fn is_none(self) -> bool {
        self.0 == 0
    }

    /// True while the window exists.
    pub fn exists(self) -> bool {
        // SAFETY: IsWindow accepts any handle value.
        !self.is_none() && unsafe { IsWindow(Some(self.raw())) }.as_bool()
    }

    /// Sets the window text.
    pub fn set_text(self, text: &str) {
        // SAFETY: the HSTRING outlives the call.
        let _ = unsafe { SetWindowTextW(self.raw(), &HSTRING::from(text)) };
    }

    /// The window text.
    pub fn text(self) -> String {
        // SAFETY: the buffer is sized from the length and written within it.
        unsafe {
            let len = usize::try_from(GetWindowTextLengthW(self.raw())).unwrap_or(0);
            let mut buf = vec![0u16; len.saturating_add(1)];
            let n = usize::try_from(GetWindowTextW(self.raw(), &mut buf)).unwrap_or(0);
            String::from_utf16_lossy(buf.get(..n).unwrap_or_default())
        }
    }

    /// Enables or disables the window.
    pub fn enable(self, on: bool) {
        // SAFETY: plain handle call.
        let _ = unsafe { EnableWindow(self.raw(), on) };
    }

    /// True while enabled.
    pub fn enabled(self) -> bool {
        // SAFETY: plain handle call.
        unsafe { IsWindowEnabled(self.raw()) }.as_bool()
    }

    /// Shows or hides the window.
    pub fn show(self, on: bool) {
        let cmd = if on { SW_SHOW } else { SW_HIDE };
        // SAFETY: plain handle call.
        let _ = unsafe { ShowWindow(self.raw(), cmd) };
    }

    /// True while visible.
    pub fn visible(self) -> bool {
        // SAFETY: plain handle call.
        unsafe { IsWindowVisible(self.raw()) }.as_bool()
    }

    /// Moves and sizes a child within its parent's client area.
    pub fn place(self, r: Rect) {
        // SAFETY: plain handle call.
        let _ = unsafe {
            SetWindowPos(
                self.raw(),
                None,
                r.x,
                r.y,
                r.w.max(0),
                r.h.max(0),
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }

    /// Sets the outer size of a top-level window, keeping its position.
    pub fn resize(self, w: i32, h: i32) {
        // SAFETY: plain handle call.
        let _ = unsafe {
            SetWindowPos(
                self.raw(),
                None,
                0,
                0,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE,
            )
        };
    }

    /// Centers a top-level window over `owner`.
    pub fn center_over(self, owner: Hwnd) {
        let o = owner.window_rect();
        let me = self.window_rect();
        let x = o.x.saturating_add((o.w.saturating_sub(me.w)) / 2);
        let y = o.y.saturating_add((o.h.saturating_sub(me.h)) / 3);
        // SAFETY: plain handle call.
        let _ = unsafe {
            SetWindowPos(
                self.raw(),
                None,
                x.max(0),
                y.max(0),
                0,
                0,
                SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
    }

    /// The outer rectangle in screen pixels.
    pub fn window_rect(self) -> Rect {
        let mut r = RECT::default();
        // SAFETY: r is a valid out pointer.
        let _ = unsafe { GetWindowRect(self.raw(), &mut r) };
        Rect::from_raw(r)
    }

    /// The client size in pixels.
    pub fn client_size(self) -> (i32, i32) {
        let mut r = RECT::default();
        // SAFETY: r is a valid out pointer.
        let _ = unsafe { GetClientRect(self.raw(), &mut r) };
        (r.right, r.bottom)
    }

    /// The window's rectangle in the client coordinates of `parent`.
    pub fn rect_in(self, parent: Hwnd) -> Rect {
        let r = self.window_rect();
        let mut p = POINT { x: r.x, y: r.y };
        // SAFETY: p is a valid in-out pointer.
        let _ = unsafe { ScreenToClient(parent.raw(), &mut p) };
        Rect {
            x: p.x,
            y: p.y,
            ..r
        }
    }

    /// A client point of this window in screen coordinates.
    pub fn to_screen(self, x: i32, y: i32) -> (i32, i32) {
        let mut p = POINT { x, y };
        // SAFETY: p is a valid in-out pointer.
        let _ = unsafe { ClientToScreen(self.raw(), &mut p) };
        (p.x, p.y)
    }

    /// The window's DPI.
    pub fn dpi(self) -> u32 {
        // SAFETY: plain handle call.
        let dpi = unsafe { GetDpiForWindow(self.raw()) };
        if dpi == 0 { 96 } else { dpi }
    }

    /// The top-level window holding this one.
    pub fn root(self) -> Hwnd {
        // SAFETY: plain handle call.
        Hwnd::of(unsafe { GetAncestor(self.raw(), GA_ROOT) })
    }

    /// The window owning this top-level window.
    pub fn owner(self) -> Hwnd {
        // SAFETY: plain handle call.
        unsafe { GetWindow(self.raw(), GW_OWNER) }.map_or(Hwnd::NONE, Hwnd::of)
    }

    /// Gives the window the keyboard focus.
    pub fn focus(self) {
        // SAFETY: plain handle call.
        let _ = unsafe { SetFocus(Some(self.raw())) };
    }

    /// The window holding the keyboard focus on this thread.
    pub fn focused() -> Hwnd {
        // SAFETY: plain call.
        Hwnd::of(unsafe { GetFocus() })
    }

    /// The active top-level window of this thread.
    pub fn active() -> Hwnd {
        // SAFETY: plain call.
        Hwnd::of(unsafe { GetActiveWindow() })
    }

    /// Brings a top-level window to the foreground.
    pub fn activate(self) {
        // SAFETY: plain handle call.
        let _ = unsafe { SetForegroundWindow(self.raw()) };
    }

    /// Sends `WM_NULL` from another thread and waits for the window's
    /// thread to answer it; the wait, or `None` past `bound` or when the
    /// window is gone. The wait is the time that thread does not read its
    /// messages.
    pub fn answer_time(self, bound: std::time::Duration) -> Option<std::time::Duration> {
        let start = std::time::Instant::now();
        let ms = u32::try_from(bound.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: SendMessageTimeoutW accepts any handle; WM_NULL carries
        // no pointers.
        let answered = unsafe {
            SendMessageTimeoutW(
                self.raw(),
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_NORMAL,
                ms,
                None,
            )
        };
        (answered.0 != 0).then(|| start.elapsed())
    }

    /// Queues `WM_APP + code` for the window; false when it is gone. Safe
    /// from any thread.
    pub fn post_app(self, code: u32) -> bool {
        // SAFETY: PostMessageW is safe to call from any thread with any handle.
        unsafe {
            PostMessageW(
                Some(self.raw()),
                WM_APP.saturating_add(code),
                WPARAM(0),
                LPARAM(0),
            )
        }
        .is_ok()
    }

    /// Posts `WM_CLOSE`.
    pub fn post_close(self) {
        // SAFETY: as post_app.
        let _ = unsafe { PostMessageW(Some(self.raw()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }

    /// Sends `msg` and returns the reply.
    pub(super) fn send(self, msg: u32, wparam: usize, lparam: isize) -> isize {
        // SAFETY: callers pass only messages whose parameters are values or
        // pointers they keep alive for the call.
        unsafe { SendMessageW(self.raw(), msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
    }

    /// Sends `WM_CLOSE`, which runs the window's close.
    pub fn close(self) {
        self.send(WM_CLOSE, 0, 0);
    }

    /// Destroys the window.
    pub fn destroy(self) {
        // SAFETY: plain handle call on the creating thread.
        let _ = unsafe { DestroyWindow(self.raw()) };
    }

    /// Repaints the window, its frame and its children.
    pub fn redraw(self) {
        // SAFETY: plain handle call.
        let _ = unsafe {
            RedrawWindow(
                Some(self.raw()),
                None,
                None,
                RDW_ERASE | RDW_FRAME | RDW_INVALIDATE | RDW_ALLCHILDREN,
            )
        };
    }

    /// Invalidates the client area.
    pub fn invalidate(self) {
        // SAFETY: plain handle call.
        let _ = unsafe { InvalidateRect(Some(self.raw()), None, true) };
    }

    /// Starts or restarts timer `id`.
    pub fn set_timer(self, id: usize, ms: u32) {
        // SAFETY: plain handle call; no callback.
        unsafe { SetTimer(Some(self.raw()), id, ms, None) };
    }

    /// Stops timer `id`.
    pub fn kill_timer(self, id: usize) {
        // SAFETY: plain handle call.
        let _ = unsafe { KillTimer(Some(self.raw()), id) };
    }

    /// The control id.
    pub fn id(self) -> u16 {
        // SAFETY: plain handle call.
        u16::try_from(unsafe { GetDlgCtrlID(self.raw()) }).unwrap_or(0)
    }

    /// The window class name.
    pub fn class(self) -> String {
        let mut buf = [0u16; 64];
        // SAFETY: the buffer bounds the write.
        let n = usize::try_from(unsafe { GetClassNameW(self.raw(), &mut buf) }).unwrap_or(0);
        String::from_utf16_lossy(buf.get(..n).unwrap_or_default())
    }

    /// The window's style bits.
    pub fn style(self) -> u32 {
        // SAFETY: plain handle call.
        let s = unsafe { GetWindowLongPtrW(self.raw(), GWL_STYLE) };
        u32::try_from(s & 0xffff_ffff).unwrap_or(0)
    }

    /// The direct children, in z-order.
    pub fn children(self) -> Vec<Hwnd> {
        let mut out = Vec::new();
        // SAFETY: GetWindow walks the child list; plain handle calls.
        unsafe {
            let mut next = GetWindow(self.raw(), GW_CHILD).ok();
            while let Some(h) = next.filter(|h| !h.0.is_null()) {
                out.push(Hwnd::of(h));
                next = GetWindow(h, GW_HWNDNEXT).ok();
            }
        }
        out
    }

    /// Forwards the keys and context menu of this control to its top-level
    /// window's handler as [`Event::Key`] and [`Event::ContextMenu`].
    pub fn subclass(self) {
        // SAFETY: the subclass procedure reads only the root's handler.
        let _ = unsafe {
            SetWindowSubclass(
                self.raw(),
                Some(super::wndproc::subclass_proc),
                SUBCLASS_ID,
                0,
            )
        };
    }
}

/// The modifier keys held now.
pub fn mods() -> Mods {
    // SAFETY: plain calls.
    let down = |vk: i32| unsafe { GetKeyState(vk) } < 0;
    Mods {
        ctrl: down(i32::from(VK_CONTROL.0)),
        shift: down(i32::from(VK_SHIFT.0)),
        alt: down(i32::from(VK_MENU.0)),
    }
}

/// The pointer position in screen pixels.
pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: p is a valid out pointer.
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// The top-level window under the pointer.
pub fn window_under_cursor() -> Hwnd {
    let mut p = POINT::default();
    // SAFETY: p is a valid out pointer; WindowFromPoint takes a value.
    unsafe {
        let _ = GetCursorPos(&mut p);
        Hwnd::of(WindowFromPoint(p)).root()
    }
}

pub use super::event::{Event, Notify};
pub use super::msgloop::*;
pub use super::wndproc::{Kind, create};
