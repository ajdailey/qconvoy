//! Child controls: creation, and the edit, button, combo box, list box,
//! list view and tooltip messages the frontend sends.

use std::ffi::c_void;

use windows::Win32::Foundation::RECT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use super::gdi::{Font, Icon};
use super::window::{Hwnd, Rect};

// Static control styles (WinUser.h).
const SS_ICON: u32 = 0x3;
const SS_NOPREFIX: u32 = 0x80;
const SS_RIGHT: u32 = 0x2;
const SS_REALSIZEIMAGE: u32 = 0x800;
const SS_ENDELLIPSIS: u32 = 0x4000;

/// A child control kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A text label; `&` marks a mnemonic.
    Label,
    /// A form label, right-aligned against its field; `&` marks a mnemonic.
    FieldLabel,
    /// A word-wrapped paragraph shown as is, `&` included.
    Paragraph,
    /// A label whose text is shown as is, `&` included.
    Text,
    /// A single-line edit.
    Edit,
    /// A read-only single-line edit; its text can be selected and copied.
    ReadOnly,
    /// A masked single-line edit.
    Password,
    /// A read-only multi-line edit with scroll bars.
    Memo,
    /// An editable multi-line edit that wraps, with a vertical scroll bar.
    TextArea,
    /// A read-only multi-line edit that wraps, with a vertical scroll bar.
    Note,
    /// A push button.
    Button,
    /// The default push button of a dialog.
    DefaultButton,
    /// A button showing only an icon; its text is its accessible name.
    IconButton,
    /// A check box.
    Check,
    /// A drop-down list.
    Combo,
    /// A single-selection list box.
    List,
    /// A report list view with owner data.
    Table,
    /// A SysLink with one link.
    Link,
    /// A tab control's strip of tabs.
    Tabs,
    /// A static showing an icon.
    Image,
}

/// Creates control `id` of `kind` in `parent` with `text`.
pub fn create(parent: Hwnd, kind: Kind, id: u16, text: &str) -> Hwnd {
    let tab = WS_TABSTOP.0;
    let (class, style, ex): (PCWSTR, u32, u32) = match kind {
        Kind::Label => (w!("STATIC"), 0, 0),
        Kind::FieldLabel => (w!("STATIC"), SS_RIGHT, 0),
        Kind::Paragraph => (w!("STATIC"), SS_NOPREFIX, 0),
        Kind::Text => (w!("STATIC"), SS_NOPREFIX | SS_ENDELLIPSIS, 0),
        Kind::Edit => (w!("EDIT"), tab | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE.0),
        Kind::ReadOnly => (
            w!("EDIT"),
            tab | (ES_AUTOHSCROLL | ES_READONLY) as u32,
            WS_EX_CLIENTEDGE.0,
        ),
        Kind::Password => (
            w!("EDIT"),
            tab | (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
            WS_EX_CLIENTEDGE.0,
        ),
        Kind::Memo => (
            w!("EDIT"),
            tab | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32
                | WS_VSCROLL.0
                | WS_HSCROLL.0,
            WS_EX_CLIENTEDGE.0,
        ),
        Kind::Note => (
            w!("EDIT"),
            tab | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32 | WS_VSCROLL.0,
            WS_EX_CLIENTEDGE.0,
        ),
        Kind::TextArea => (
            w!("EDIT"),
            tab | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32 | WS_VSCROLL.0,
            WS_EX_CLIENTEDGE.0,
        ),
        Kind::Button => (w!("BUTTON"), tab | BS_PUSHBUTTON as u32, 0),
        Kind::DefaultButton => (w!("BUTTON"), tab | BS_DEFPUSHBUTTON as u32, 0),
        Kind::IconButton => (w!("BUTTON"), tab | (BS_PUSHBUTTON | BS_ICON) as u32, 0),
        Kind::Check => (w!("BUTTON"), tab | BS_AUTOCHECKBOX as u32, 0),
        Kind::Combo => (
            w!("COMBOBOX"),
            tab | (CBS_DROPDOWNLIST | CBS_HASSTRINGS) as u32 | WS_VSCROLL.0,
            0,
        ),
        Kind::List => (
            w!("LISTBOX"),
            tab | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32 | WS_VSCROLL.0,
            WS_EX_CLIENTEDGE.0,
        ),
        Kind::Table => (
            w!("SysListView32"),
            tab | LVS_REPORT | LVS_OWNERDATA | LVS_SHOWSELALWAYS,
            WS_EX_CLIENTEDGE.0,
        ),
        Kind::Link => (w!("SysLink"), tab, 0),
        Kind::Tabs => (w!("SysTabControl32"), tab, 0),
        Kind::Image => (w!("STATIC"), SS_ICON | SS_REALSIZEIMAGE, 0),
    };
    // SAFETY: system classes; the strings outlive the call.
    let made = unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(
            WINDOW_EX_STYLE(ex),
            class,
            &HSTRING::from(text),
            WINDOW_STYLE(style) | WS_CHILD | WS_VISIBLE,
            0,
            0,
            10,
            10,
            Some(parent.raw()),
            Some(HMENU(usize::from(id) as *mut c_void)),
            Some(instance.into()),
            None,
        )
    };
    let hwnd = made.map_or(Hwnd::NONE, Hwnd::of);
    if kind == Kind::Link {
        super::links::parent_colors(hwnd);
    }
    if kind == Kind::Table {
        let ex = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP | LVS_EX_INFOTIP;
        hwnd.send(LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
    }
    hwnd
}

/// Creates and destroys a hidden password edit on the calling thread. The
/// first password edit on a freshly started CI runner took 8-205 ms in
/// `CreateWindowExW`, a later one under 2 ms in the same or a later process
/// (measured); on a worker that first cost stays off the UI thread.
pub fn warm_password_edit() {
    // SAFETY: a system class; the window is never shown and is destroyed on
    // the thread that created it.
    unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        if let Ok(made) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("EDIT"),
            w!(""),
            WINDOW_STYLE((ES_AUTOHSCROLL | ES_PASSWORD) as u32) | WS_POPUP,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(instance.into()),
            None,
        ) {
            let _ = DestroyWindow(made);
        }
    }
}

/// Sets the control's font; an edit's margins return to 0.
pub fn set_font(control: Hwnd, font: &Font) {
    control.send(WM_SETFONT, font.raw() as usize, 1);
    if is_edit(control) {
        super::edits::zero_margins(control);
    }
}

/// The default button of a dialog: `BS_DEFPUSHBUTTON` look.
pub fn set_default(button: Hwnd, on: bool) {
    let style = if on { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON };
    button.send(BM_SETSTYLE, style as usize, 1);
}

/// Shows `icon` on a button, beside its text unless it is an icon button.
pub fn set_button_icon(button: Hwnd, icon: Option<&Icon>) {
    let raw = icon.map_or(0, |i| i.raw() as isize);
    button.send(BM_SETIMAGE, IMAGE_ICON.0 as usize, raw);
}

/// Shows a multi-line edit's vertical scroll bar only while its lines
/// overflow its height.
pub fn fit_scroll_bar(edit: Hwnd) {
    let mut info = SCROLLINFO {
        cbSize: u32::try_from(std::mem::size_of::<SCROLLINFO>()).unwrap_or(0),
        fMask: SIF_RANGE | SIF_PAGE,
        ..Default::default()
    };
    // SAFETY: info is a valid out struct with its size set; the edit keeps
    // its scroll range while the bar is hidden.
    unsafe {
        let _ = GetScrollInfo(edit.raw(), SB_VERT, &mut info);
        let overflow = info.nPage > 0
            && i64::from(info.nMax) - i64::from(info.nMin) + 1 > i64::from(info.nPage);
        let _ = ShowScrollBar(edit.raw(), SB_VERT, overflow);
    }
}

/// Shows `icon` in an image static.
pub fn set_image(image: Hwnd, icon: &Icon) {
    image.send(STM_SETICON, icon.raw() as usize, 0);
}

/// Clicks a button as the pointer would; a disabled button does nothing.
pub fn click(button: Hwnd) {
    button.send(BM_CLICK, 0, 0);
}

/// The check state of a check box.
pub fn checked(button: Hwnd) -> bool {
    button.send(BM_GETCHECK, 0, 0) == BST_CHECKED.0 as isize
}

/// Sets the check state of a check box.
pub fn set_checked(button: Hwnd, on: bool) {
    let state = if on { BST_CHECKED } else { BST_UNCHECKED };
    button.send(BM_SETCHECK, state.0 as usize, 0);
}

/// Edit clipboard and selection commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditOp {
    /// Cut.
    Cut,
    /// Copy.
    Copy,
    /// Paste.
    Paste,
    /// Select all.
    SelectAll,
}

/// True when `control` is an edit control.
pub fn is_edit(control: Hwnd) -> bool {
    control.class().eq_ignore_ascii_case("Edit")
}

/// True when `control` is a read-only edit.
pub fn read_only(control: Hwnd) -> bool {
    control.style() & (ES_READONLY as u32) != 0
}

/// Runs `op` on an edit control.
pub fn edit(control: Hwnd, op: EditOp) {
    match op {
        EditOp::Cut => control.send(WM_CUT, 0, 0),
        EditOp::Copy => control.send(WM_COPY, 0, 0),
        EditOp::Paste => control.send(WM_PASTE, 0, 0),
        EditOp::SelectAll => control.send(EM_SETSEL, 0, -1),
    };
}

/// True when an edit holds a selection.
pub fn has_selection(control: Hwnd) -> bool {
    let mut start = 0u32;
    let mut end = 0u32;
    control.send(
        EM_GETSEL,
        std::ptr::from_mut(&mut start) as usize,
        std::ptr::from_mut(&mut end) as isize,
    );
    end > start
}

/// An edit's text in a buffer zeroized on drop; the copies made while
/// reading are zeroized too. For key text.
pub fn secret_text(control: Hwnd) -> zeroize::Zeroizing<String> {
    let len = usize::try_from(control.send(WM_GETTEXTLENGTH, 0, 0)).unwrap_or(0);
    let mut buf = zeroize::Zeroizing::new(vec![0u16; len.saturating_add(1)]);
    let n = usize::try_from(control.send(WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize))
        .unwrap_or(0)
        .min(len);
    let mut out = zeroize::Zeroizing::new(String::with_capacity(n.saturating_mul(3)));
    for c in char::decode_utf16(buf.iter().take(n).copied()) {
        out.push(c.unwrap_or(char::REPLACEMENT_CHARACTER));
    }
    out
}

/// Limits an edit's text to `chars`.
pub fn limit(control: Hwnd, chars: usize) {
    control.send(EM_SETLIMITTEXT, chars, 0);
}

/// Sets an edit's cue text, shown while it is empty.
pub fn set_cue(control: Hwnd, text: &str) {
    let text = HSTRING::from(text);
    control.send(EM_SETCUEBANNER, 1, text.as_ptr() as isize);
}

/// The caret's client position in the focused edit, below its line.
pub fn caret_point(control: Hwnd) -> (i32, i32) {
    let mut p = windows::Win32::Foundation::POINT::default();
    // SAFETY: p is a valid out pointer; the caret belongs to this thread.
    let _ = unsafe { GetCaretPos(&mut p) };
    let line = control.window_rect().h.min(24);
    (p.x, p.y.saturating_add(line))
}

/// Replaces a combo box's or list box's items.
pub fn set_items(control: Hwnd, items: &[String], selected: Option<usize>) {
    let combo = control.class().eq_ignore_ascii_case("ComboBox");
    let (reset, add, select) = if combo {
        (CB_RESETCONTENT, CB_ADDSTRING, CB_SETCURSEL)
    } else {
        (LB_RESETCONTENT, LB_ADDSTRING, LB_SETCURSEL)
    };
    control.send(reset, 0, 0);
    for item in items {
        let text = HSTRING::from(item.as_str());
        control.send(add, 0, text.as_ptr() as isize);
    }
    let at = selected.unwrap_or(usize::MAX);
    control.send(select, at, 0);
}

/// The selected item of a combo box or list box.
pub fn selected_item(control: Hwnd) -> Option<usize> {
    let combo = control.class().eq_ignore_ascii_case("ComboBox");
    let msg = if combo { CB_GETCURSEL } else { LB_GETCURSEL };
    usize::try_from(control.send(msg, 0, 0)).ok()
}

/// Selects item `i` of a combo box or list box; the control sends no
/// change notification.
pub fn select_item(control: Hwnd, i: usize) {
    let combo = control.class().eq_ignore_ascii_case("ComboBox");
    control.send(if combo { CB_SETCURSEL } else { LB_SETCURSEL }, i, 0);
}

/// Opens or closes a combo box's list.
pub fn drop_down(control: Hwnd, open: bool) {
    control.send(CB_SHOWDROPDOWN, usize::from(open), 0);
}

/// The combo box notification of a changed selection.
pub const COMBO_CHANGED: u16 = CBN_SELCHANGE as u16;
/// The list box notification of a changed selection.
pub const LIST_CHANGED: u16 = LBN_SELCHANGE as u16;
/// The list box notification of a double click.
pub const LIST_DOUBLE: u16 = LBN_DBLCLK as u16;
/// The button notification of a click.
pub const CLICKED: u16 = BN_CLICKED as u16;
/// The edit notification of a changed text.
pub const EDIT_CHANGED: u16 = EN_CHANGE as u16;

/// A list view column.
pub struct Column<'a> {
    /// Header text.
    pub title: &'a str,
    /// Width in pixels.
    pub width: i32,
}

/// Replaces a list view's columns.
pub fn set_columns(table: Hwnd, columns: &[Column<'_>]) {
    while table.send(LVM_DELETECOLUMN, 0, 0) != 0 {}
    for (i, c) in columns.iter().enumerate() {
        let mut title: Vec<u16> = c.title.encode_utf16().chain([0]).collect();
        let col = LVCOLUMNW {
            mask: LVCF_TEXT | LVCF_WIDTH | LVCF_SUBITEM,
            cx: c.width,
            pszText: PWSTR(title.as_mut_ptr()),
            iSubItem: i32::try_from(i).unwrap_or(0),
            ..Default::default()
        };
        table.send(LVM_INSERTCOLUMNW, i, std::ptr::from_ref(&col) as isize);
    }
}

/// Sets column `i`'s width.
pub fn set_column_width(table: Hwnd, i: usize, width: i32) {
    table.send(LVM_SETCOLUMNWIDTH, i, isize::try_from(width).unwrap_or(0));
}

/// Sets a virtual list's row count, keeping the scroll position.
pub fn set_count(table: Hwnd, rows: usize) {
    table.send(
        LVM_SETITEMCOUNT,
        rows,
        (LVSICF_NOSCROLL | LVSICF_NOINVALIDATEALL) as isize,
    );
    table.invalidate();
}

/// The selected rows, in order.
pub fn selected_rows(table: Hwnd) -> Vec<usize> {
    // Select All on a full table: no walk of every row.
    let n = usize::try_from(table.send(LVM_GETITEMCOUNT, 0, 0)).unwrap_or(0);
    let selected = usize::try_from(table.send(LVM_GETSELECTEDCOUNT, 0, 0)).unwrap_or(0);
    if n > 0 && selected == n {
        return (0..n).collect();
    }
    let mut out = Vec::new();
    let mut at: isize = -1;
    loop {
        at = table.send(LVM_GETNEXTITEM, at as usize, LVNI_SELECTED as isize);
        match usize::try_from(at) {
            Ok(i) => out.push(i),
            Err(_) => return out,
        }
    }
}

fn set_state(table: Hwnd, row: Option<usize>, state: u32, mask: u32) {
    let item = LVITEMW {
        state: LIST_VIEW_ITEM_STATE_FLAGS(state),
        stateMask: LIST_VIEW_ITEM_STATE_FLAGS(mask),
        ..Default::default()
    };
    table.send(
        LVM_SETITEMSTATE,
        row.unwrap_or(usize::MAX),
        std::ptr::from_ref(&item) as isize,
    );
}

/// Selects exactly `rows`.
pub fn select_rows(table: Hwnd, rows: &[usize]) {
    set_state(table, None, 0, LVIS_SELECTED.0);
    for r in rows {
        set_state(table, Some(*r), LVIS_SELECTED.0, LVIS_SELECTED.0);
    }
}

/// Selects every row.
pub fn select_all_rows(table: Hwnd) {
    set_state(table, None, LVIS_SELECTED.0, LVIS_SELECTED.0);
}

/// Focuses and selects `row` alone and scrolls it into view.
pub fn focus_row(table: Hwnd, row: usize) {
    set_state(table, None, 0, LVIS_SELECTED.0);
    let both = LVIS_SELECTED.0 | LVIS_FOCUSED.0;
    set_state(table, Some(row), both, both);
    table.send(LVM_ENSUREVISIBLE, row, 0);
}

/// Gives `row` the focus mark, keeping the selection, and scrolls it into
/// view.
pub fn set_focused_row(table: Hwnd, row: usize) {
    set_state(table, Some(row), LVIS_FOCUSED.0, LVIS_FOCUSED.0);
    table.send(LVM_ENSUREVISIBLE, row, 0);
}

/// The focused row.
pub fn focused_row(table: Hwnd) -> Option<usize> {
    usize::try_from(table.send(LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as isize)).ok()
}

/// The client rectangle of row `row`'s label (first column text).
pub fn row_rect(table: Hwnd, row: usize) -> Option<Rect> {
    let mut r = RECT {
        left: LVIR_LABEL as i32,
        ..Default::default()
    };
    let ok = table.send(LVM_GETITEMRECT, row, std::ptr::from_mut(&mut r) as isize);
    (ok != 0).then(|| Rect::from_raw(r))
}

/// The top of an edit's text in its client area (`EM_GETRECT`).
pub fn text_top(edit: Hwnd) -> i32 {
    let mut r = RECT::default();
    edit.send(EM_GETRECT, 0, std::ptr::from_mut(&mut r) as isize);
    r.top
}

/// Sizes a drop-down list's closed height to `h` pixels; its height
/// otherwise follows its font, not its window size.
pub fn set_combo_height(combo: Hwnd, h: i32) {
    let field = combo.send(CB_GETITEMHEIGHT, usize::MAX, 0);
    let outer = isize::try_from(combo.window_rect().h).unwrap_or(0);
    let border = outer.saturating_sub(field).max(0);
    let want = isize::try_from(h).unwrap_or(0).saturating_sub(border);
    if want > 0 && want != field {
        combo.send(CB_SETITEMHEIGHT, usize::MAX, want);
    }
}

/// Sets a list view's colors; `None` restores the system's.
pub fn set_table_colors(table: Hwnd, colors: Option<(u32, u32)>) {
    // LVM_SETBKCOLOR documents no CLR_DEFAULT: with it an empty list drew
    // black on Windows 11.
    let (bg, fg) = colors.unwrap_or_else(|| {
        (
            super::gdi::system_color(super::gdi::SysColor::Window),
            super::gdi::system_color(super::gdi::SysColor::Text),
        )
    });
    table.send(LVM_SETBKCOLOR, 0, bg as isize);
    table.send(LVM_SETTEXTBKCOLOR, 0, bg as isize);
    table.send(LVM_SETTEXTCOLOR, 0, fg as isize);
}

/// The list view's header control.
pub fn header(table: Hwnd) -> Hwnd {
    Hwnd::from_value(table.send(LVM_GETHEADER, 0, 0))
}

/// Sends `WM_COMMAND` with `code` for `control` to its parent, as the
/// control does; tests drive controls through it.
pub fn notify_parent(parent: Hwnd, control: Hwnd, code: u16) {
    let wparam = (usize::from(code) << 16) | usize::from(control.id());
    parent.send(WM_COMMAND, wparam, control.raw().0 as isize);
}

pub(super) use super::notify::decode_notify;
pub use super::notify::{
    CustomDraw, DRAW_AFTER, DRAW_CELLS, DRAW_DEFAULT, DRAW_ROWS, DRAW_ROWS_AND_AFTER, Stage,
    TextSlot,
};
pub use super::tips::Tips;
