//! The decoded window messages a handler receives.

use super::controls::{CustomDraw, TextSlot};
use super::window::{ColorKind, Dc, Hwnd, Mods, Rect};

/// A decoded `WM_NOTIFY`.
pub enum Notify<'a> {
    /// `LVN_ITEMCHANGED` or `LVN_ODSTATECHANGED`.
    ListSelection,
    /// `LVN_GETDISPINFOW`: the text of a virtual list's cell.
    ListText {
        /// Row.
        item: usize,
        /// Column.
        column: usize,
        /// Where the text goes.
        slot: TextSlot<'a>,
    },
    /// `LVN_GETINFOTIPW`: a row's tooltip.
    ListTip {
        /// Row.
        item: usize,
        /// Where the text goes.
        slot: TextSlot<'a>,
    },
    /// `NM_DBLCLK` or `NM_RETURN` on a list.
    ListActivate,
    /// `NM_CUSTOMDRAW` on a list.
    ListDraw(CustomDraw<'a>),
    /// `LVN_BEGINDRAG`: a row drag with the left button started on `item`.
    BeginDrag {
        /// Row.
        item: usize,
    },
    /// `TCN_SELCHANGE`: a tab control's selected tab changed.
    TabChanged,
    /// `NM_CLICK` or `NM_RETURN` on a SysLink.
    Link,
    /// Another code.
    Other,
}

/// A decoded window message.
pub enum Event<'a> {
    /// `WM_COMMAND`: a menu item or accelerator (`control` none), or a
    /// control notification.
    Command {
        /// Item or control id.
        id: u16,
        /// Notification code; 0 for a menu, 1 for an accelerator.
        code: u16,
        /// The control, or none.
        control: Hwnd,
    },
    /// `WM_NOTIFY` from `from`.
    Notify {
        /// The control.
        from: Hwnd,
        /// What it reports.
        what: Notify<'a>,
    },
    /// `WM_SIZE`.
    Size,
    /// `WM_GETMINMAXINFO`: the handler's reply is the minimum client size
    /// packed as `(w << 16) | h`.
    MinSize,
    /// `WM_CLOSE`.
    Close,
    /// `WM_DESTROY`.
    Destroy,
    /// `WM_SETCURSOR` over the window or a child.
    SetCursor,
    /// `WM_CONTEXTMENU` from `from`; `at` is none for the keyboard.
    ContextMenu {
        /// The window the menu is for.
        from: Hwnd,
        /// Screen point of a right click.
        at: Option<(i32, i32)>,
    },
    /// A key down in a subclassed control.
    Key {
        /// The control.
        from: Hwnd,
        /// Virtual key.
        vk: u16,
        /// Held modifiers.
        mods: Mods,
    },
    /// `WM_MOUSEMOVE` or `WM_LBUTTONUP` at a client point of the window.
    Mouse {
        /// Client x.
        x: i32,
        /// Client y.
        y: i32,
        /// True for the left button's release.
        up: bool,
    },
    /// `WM_CAPTURECHANGED`: the window lost the mouse capture.
    CaptureLost,
    /// `WM_TIMER`.
    Timer(usize),
    /// `WM_DPICHANGED` with the suggested window rectangle.
    DpiChanged(Rect),
    /// `WM_APP + n`.
    App(u32),
    /// `WM_SETTINGCHANGE`. Its parameters are not read: the frontend reads
    /// the setting it follows again.
    SettingChange,
    /// `WM_QUERYENDSESSION`.
    QueryEndSession,
    /// `WM_ENDSESSION`; true when the session ends.
    EndSession(bool),
    /// `WM_CTLCOLOR*`: the reply is a brush.
    Color {
        /// The control's device context.
        dc: Dc,
        /// The control.
        control: Hwnd,
        /// What asks.
        kind: ColorKind,
    },
    /// `WM_ERASEBKGND`: fill the client area.
    Erase(Dc),
    /// `WM_ACTIVATE`; true when activated.
    Activate(bool),
}
