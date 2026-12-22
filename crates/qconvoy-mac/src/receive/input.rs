//! The Receive window's input: field edits, Browse, the staging clear
//! button and keys, the Received log's selection, keys and menus.

use std::rc::Rc;

use objc2::rc::Retained;
use qconvoy_app::keymap::Program;
use qconvoy_app::receive::ReceiveControl;

use super::App;
use super::widgets::tag;
use crate::sys::{self, FieldDelegate};
use crate::table::{keyboard_menu, opens_menu};

fn reset_staging(app: &App) {
    app.frame
        .shell
        .with("reset-staging", |c| c.set_staging(None));
}

/// Connects every input of the window to the controller.
pub fn connect(app: &Rc<App>) {
    let f = &app.frame;
    crate::keydrop::connect(f, &app.w.key);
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
                tag::ALLOW => {
                    let text = app.w.allow.stringValue().to_string();
                    app.frame
                        .shell
                        .with("allow-changed", |c| c.set_allow(&text));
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
    for field in [&app.w.bind, &app.w.port, &app.w.allow, &app.w.staging] {
        sys::set_field_delegate(field, &delegate);
    }
    sys::keep(Retained::into_super(Retained::into_super(delegate)));

    let rows = Rc::clone(&app.w.rows);
    let cells = Rc::clone(&app.w.rows);
    let tips = Rc::clone(&app.w.rows);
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
        // A truncated cell shows its full text.
        h.tip = Some(Box::new(move |r, c| {
            tips.borrow()
                .get(r)
                .and_then(|row| row.cells.get(c))
                .filter(|t| !t.is_empty())
                .cloned()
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
            match crate::menus::table_command(Program::Receive, k) {
                Some(id) => {
                    (app.frame.run)(id);
                    true
                }
                None => false,
            }
        }));
        h.menu = Some(Box::new(move || {
            if let Some(app) = menu.upgrade() {
                keyboard_menu(&app.w.table);
            }
        }));
    });
}
