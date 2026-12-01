//! The Send window's input: field edits, Browse and Sessions, the Text
//! tab, the key field's drop, and the table's selection, keys, menu, row
//! drag and file drops.

use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use qconvoy_app::catalog;
use qconvoy_app::keymap::Program;

use super::App;
use super::widgets::{PROGRESS, tag};
use crate::sys::{self, Dropped, FieldDelegate, TextDelegate};
use crate::table::{keyboard_menu, opens_menu};

/// The text of cell `col` of row `r`: name, size, status; the progress
/// column draws a bar.
fn cell(app: &App, r: usize, col: usize) -> String {
    let rows = app.w.rows.borrow();
    let Some(row) = rows.get(r) else {
        return String::new();
    };
    match col {
        0 => row.name.clone(),
        1 => catalog::size_text(row.size),
        2 => row.status.clone(),
        _ => String::new(),
    }
}

/// The progress of row `r` from 0 to 1 while it sends.
fn progress(app: &App, r: usize, col: usize) -> Option<f64> {
    if col != PROGRESS {
        return None;
    }
    let (done, total) = app.w.rows.borrow().get(r)?.progress?;
    Some(if total == 0 {
        0.0
    } else {
        done as f64 / total as f64
    })
}

/// Hands a drop before row position `at` to the controller: rows move,
/// files and folders queue there.
pub fn drop_on_table(app: &App, what: Dropped, at: usize) -> bool {
    match what {
        Dropped::Rows(rows) if !rows.is_empty() => {
            app.frame.shell.with("drop-rows", |c| c.drag(&rows, at));
            true
        }
        Dropped::Files(paths) if !paths.is_empty() => {
            app.frame
                .shell
                .with("drop-files", |c| c.add_paths(paths, Some(at)));
            true
        }
        _ => false,
    }
}

fn upgrade(weak: &Weak<App>, f: impl FnOnce(&Rc<App>)) {
    if let Some(app) = weak.upgrade() {
        f(&app);
    }
}

/// Connects every input of the window to the controller.
pub fn connect(app: &Rc<App>) {
    let f = &app.frame;
    let weak = Rc::downgrade(app);
    f.on_control(move |t| {
        upgrade(&weak, |app| match t {
            tag::BROWSE_KEY => {
                app.frame.shell.with("browse-key", |c| c.browse_key());
            }
            tag::SESSIONS => {
                let i = app.w.sessions.indexOfSelectedItem();
                let n = u8::try_from(i.saturating_add(1)).unwrap_or(1);
                app.frame
                    .shell
                    .with("sessions-changed", |c| c.set_sessions(n));
            }
            _ => {}
        });
    });
    let weak = Rc::downgrade(app);
    f.on_layout(move || upgrade(&weak, |app| app.w.layout(&app.frame)));
    let weak = Rc::downgrade(app);
    app.w.files_page.on_layout(move || {
        upgrade(&weak, |app| {
            app.w.layout_files(app.w.files_page.frame().size)
        });
    });
    let weak = Rc::downgrade(app);
    app.w.text_page.on_layout(move || {
        upgrade(&weak, |app| app.w.layout_text(app.w.text_page.frame().size));
    });

    let weak = Rc::downgrade(app);
    let fields = FieldDelegate::new(
        move |t| {
            upgrade(&weak, |app| match t {
                tag::HOST => {
                    let text = app.w.host.stringValue().to_string();
                    app.frame.shell.with("host-changed", |c| c.set_host(&text));
                }
                tag::PORT => {
                    let text = app.w.port.stringValue().to_string();
                    app.frame.shell.with("port-changed", |c| c.set_port(&text));
                }
                _ => {}
            });
        },
        |_, _| false,
    );
    for field in [&app.w.host, &app.w.port] {
        sys::set_field_delegate(field, &fields);
    }
    sys::keep(Retained::into_super(Retained::into_super(fields)));
    let weak = Rc::downgrade(app);
    let text = TextDelegate::new(move || {
        upgrade(&weak, |app| {
            let len = app.w.text.string().len();
            app.frame
                .shell
                .with("text-changed", |c| c.set_text_length(len));
        });
    });
    app.w
        .text
        .setDelegate(Some(ProtocolObject::from_ref(&*text)));
    sys::keep(Retained::into_super(Retained::into_super(text)));
    let weak = Rc::downgrade(app);
    app.w.key.on_drop(move |path| {
        upgrade(&weak, |app| {
            app.frame
                .shell
                .with("drop-key", |c| c.set_key_file(Some(path)));
        });
    });

    let (count, cells, tips, bars, selected, keys, menu, drops) = (
        Rc::downgrade(app),
        Rc::downgrade(app),
        Rc::downgrade(app),
        Rc::downgrade(app),
        Rc::downgrade(app),
        Rc::downgrade(app),
        Rc::downgrade(app),
        Rc::downgrade(app),
    );
    app.w.table.hooks(|h| {
        h.count = Some(Box::new(move || {
            count.upgrade().map_or(0, |app| app.w.rows.borrow().len())
        }));
        h.cell = Some(Box::new(move |r, c| {
            cells
                .upgrade()
                .map(|app| cell(&app, r, c))
                .unwrap_or_default()
        }));
        h.tip = Some(Box::new(move |r, c| {
            let app = tips.upgrade()?;
            Some(cell(&app, r, c)).filter(|t| !t.is_empty())
        }));
        h.progress = Some(Box::new(move |r, c| {
            let app = bars.upgrade()?;
            progress(&app, r, c)
        }));
        h.selected = Some(Box::new(move || {
            upgrade(&selected, |app| {
                let rows = app.w.selected();
                app.frame.shell.with("select-rows", |c| c.select(&rows));
            });
        }));
        h.key = Some(Box::new(move |k| {
            let Some(app) = keys.upgrade() else {
                return false;
            };
            if opens_menu(k) {
                keyboard_menu(&app.w.table);
                return true;
            }
            match crate::menus::table_command(Program::Send, k) {
                Some(id) => {
                    (app.frame.run)(id);
                    true
                }
                None => false,
            }
        }));
        h.menu = Some(Box::new(move || {
            upgrade(&menu, |app| keyboard_menu(&app.w.table));
        }));
        h.drop = Some(Box::new(move |what, at| {
            drops
                .upgrade()
                .is_some_and(|app| drop_on_table(&app, what, at))
        }));
    });
}
