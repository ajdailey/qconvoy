//! The Receive window's input: field edits, Browse, the staging clear
//! button and keys, the Received log's selection, keys and menus.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_foundation::NSPoint;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::receive::ReceiveControl;

use super::App;
use super::widgets::tag;
use crate::sys::{self, FieldDelegate, KeyPress, Table};
use crate::table;

/// How far above the requested point AppKit shows a pop-up menu's top
/// (6 pt, measured on the macOS 15 runners by QLogg); a keyboard menu asks
/// for a point this much lower, so its top lands on the row's bottom.
pub const POPUP_RISE: f64 = 6.0;

/// The Delete key (backspace) and forward delete.
const DELETE: [char; 2] = ['\u{7f}', '\u{F728}'];
/// F10 and AppKit's Menu key.
const F10: char = '\u{F70D}';
const MENU: char = '\u{F735}';

/// Opens the row menu of `table` at [`menu_point`].
pub fn keyboard_menu(table: &Table) {
    if let Some(menu) = table.menu() {
        sys::popup(&menu, menu_point(table), table);
    }
}

/// Where a keyboard-opened row menu is requested: below the first selected
/// row at the left edge of its first cell, or at the table's top left
/// without a selection, lowered by [`POPUP_RISE`].
pub fn menu_point(table: &Table) -> NSPoint {
    match table::selected(table)
        .first()
        .and_then(|r| isize::try_from(*r).ok())
    {
        Some(row) => {
            let cell = table.frameOfCellAtColumn_row(0, row);
            NSPoint::new(cell.origin.x, cell.origin.y + cell.size.height + POPUP_RISE)
        }
        None => {
            let v = table.visibleRect();
            NSPoint::new(v.origin.x, v.origin.y + POPUP_RISE)
        }
    }
}

/// True for a press that opens the row menu: Shift+F10 or the Menu key.
pub fn opens_menu(k: KeyPress) -> bool {
    (k.key == F10 && k.shift && !k.command && !k.option && !k.control) || k.key == MENU
}

fn reset_staging(app: &App) {
    app.frame
        .shell
        .with("reset-staging", |c| c.set_staging(None));
}

/// Connects every input of the window to the controller.
pub fn connect(app: &Rc<App>) {
    let f = &app.frame;
    let weak = Rc::downgrade(app);
    f.on_control(move |t| {
        let Some(app) = weak.upgrade() else { return };
        let browse = |field| {
            app.frame.shell.with("browse", |c| c.browse(field));
        };
        match t {
            tag::BROWSE_LANDING => browse(ReceiveControl::BrowseLanding),
            tag::BROWSE_STAGING => browse(ReceiveControl::BrowseStaging),
            tag::BROWSE_KEY => browse(ReceiveControl::BrowseKey),
            tag::STAGING_RESET => reset_staging(&app),
            _ => {}
        }
    });
    let weak = Rc::downgrade(app);
    f.on_layout(move || {
        if let Some(app) = weak.upgrade() {
            app.w.layout(&app.frame);
        }
    });
    let changed = Rc::downgrade(app);
    let command = Rc::downgrade(app);
    let delegate = FieldDelegate::new(
        move |t| {
            let Some(app) = changed.upgrade() else { return };
            match t {
                tag::BIND => {
                    let text = app.w.bind.stringValue().to_string();
                    app.frame.shell.with("bind-changed", |c| c.set_bind(&text));
                }
                tag::PORT => {
                    let text = app.w.port.stringValue().to_string();
                    app.frame.shell.with("port-changed", |c| c.set_port(&text));
                }
                _ => {}
            }
        },
        move |t, sel| {
            let Some(app) = command.upgrade() else {
                return false;
            };
            if t == tag::STAGING && matches!(sel, "deleteBackward:" | "deleteForward:") {
                reset_staging(&app);
                return true;
            }
            false
        },
    );
    for field in [&app.w.bind, &app.w.port, &app.w.staging] {
        sys::set_field_delegate(field, &delegate);
    }
    sys::keep(Retained::into_super(Retained::into_super(delegate)));

    let rows = Rc::clone(&app.w.rows);
    let cells = Rc::clone(&app.w.rows);
    let selected = Rc::downgrade(app);
    let keys = Rc::downgrade(app);
    let menu = Rc::downgrade(app);
    app.w.table.hooks(|h| {
        h.count = Some(Box::new(move || rows.borrow().len()));
        h.cell = Some(Box::new(move |r, c| {
            cells
                .borrow()
                .get(r)
                .and_then(|row| row.cells.get(c))
                .cloned()
                .unwrap_or_default()
        }));
        h.selected = Some(Box::new(move || {
            if let Some(app) = selected.upgrade() {
                let ids = app.w.selected();
                app.frame.shell.with("select-received", |c| c.select(&ids));
            }
        }));
        h.key = Some(Box::new(move |k| {
            let Some(app) = keys.upgrade() else {
                return false;
            };
            if opens_menu(k) {
                keyboard_menu(&app.w.table);
                return true;
            }
            if DELETE.contains(&k.key) && !k.shift && !k.command && !k.option && !k.control {
                (app.frame.run)(CommandId::RemoveFromLog);
                return true;
            }
            false
        }));
        h.menu = Some(Box::new(move || {
            if let Some(app) = menu.upgrade() {
                keyboard_menu(&app.w.table);
            }
        }));
    });
}
