//! The Send window's input: field edits, buttons, the table's selection,
//! keys and context menu, drops, and the window's close.

use std::path::PathBuf;
use std::rc::{Rc, Weak};

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use qconvoy_app::keymap::{CommandId, Program};

use super::{App, commands};
use crate::menus;

fn on(app: &Rc<App>, f: impl Fn(&Rc<App>) + 'static) -> impl Fn() + 'static {
    let weak: Weak<App> = Rc::downgrade(app);
    move || {
        if let Some(app) = weak.upgrade() {
            f(&app);
        }
    }
}

fn button(app: &Rc<App>, b: &gtk4::Button, id: CommandId) {
    let run = on(app, move |app| commands::run(app, id));
    b.connect_clicked(move |_| run());
}

fn paths(list: &gdk::FileList) -> Vec<PathBuf> {
    list.files().iter().filter_map(gio::File::path).collect()
}

/// Opens the table's context menu pointing at `(x, y)` in table
/// coordinates.
fn popup(app: &App, x: f64, y: f64) {
    #[allow(clippy::cast_possible_truncation, reason = "a widget coordinate")]
    let at = gdk::Rectangle::new(x as i32, y as i32, 1, 1);
    app.w.context.set_pointing_to(Some(&at));
    app.w.context.popup();
}

/// Opens the context menu at the focused row, or the table's top left.
fn popup_at_focus(app: &App) {
    let w = &app.w;
    let bounds = GtkWindowExt::focus(&w.window)
        .filter(|f| f.is_ancestor(&w.table) || f == w.table.upcast_ref::<gtk4::Widget>())
        .and_then(|f| f.compute_bounds(&w.table));
    match bounds {
        Some(b) => popup(app, f64::from(b.x()) + 16.0, f64::from(b.y() + b.height())),
        None => popup(app, 16.0, 16.0),
    }
}

/// Connects every input of the window to the controller.
pub fn connect(app: &Rc<App>) {
    let w = &app.w;
    let weak = Rc::downgrade(app);
    w.host.connect_changed(move |e| {
        if let Some(app) = weak.upgrade() {
            let text = e.text();
            app.shell.with("host-changed", |c| c.set_host(&text));
        }
    });
    let weak = Rc::downgrade(app);
    w.port.connect_changed(move |e| {
        if let Some(app) = weak.upgrade() {
            let text = e.text();
            app.shell.with("port-changed", |c| c.set_port(&text));
        }
    });
    let weak = Rc::downgrade(app);
    w.sessions.connect_value_changed(move |s| {
        if let Some(app) = weak.upgrade() {
            let n = u8::try_from(s.value_as_int()).unwrap_or(1);
            app.shell.with("sessions-changed", |c| c.set_sessions(n));
        }
    });
    let weak = Rc::downgrade(app);
    w.profiles.connect_selected_notify(move |d| {
        let i = d.selected();
        if let (Some(app), Ok(i)) = (weak.upgrade(), usize::try_from(i))
            && i != gtk4::INVALID_LIST_POSITION as usize
        {
            app.shell.with("switch-profile", |c| c.switch_profile(i));
        }
    });
    let browse = on(app, |app| {
        app.shell.with("browse-key", |c| c.browse_key());
    });
    w.browse.connect_clicked(move |_| browse());
    for (b, id) in [
        (&w.show_key, CommandId::ShowKey),
        (&w.enter_key, CommandId::EnterKey),
        (&w.add_files, CommandId::AddFiles),
        (&w.add_folder, CommandId::AddFolder),
        (&w.remove, CommandId::RemoveSelected),
        (&w.delete, CommandId::DeleteRows),
        (&w.queue_text, CommandId::QueueText),
        (&w.copy_details, CommandId::CopyDetails),
        (&w.test, CommandId::TestConnection),
        (&w.send, CommandId::Send),
        (&w.cancel, CommandId::Cancel),
    ] {
        button(app, b, id);
    }
    let show_log = on(app, |app| app.show_log());
    w.warning.connect_clicked(move |_| show_log());

    let weak = Rc::downgrade(app);
    w.text.buffer().connect_changed(move |buf| {
        if let Some(app) = weak.upgrade() {
            let len = buf.text(&buf.start_iter(), &buf.end_iter(), false).len();
            app.shell.with("text-changed", |c| c.set_text_length(len));
        }
    });

    let weak = Rc::downgrade(app);
    w.selection.connect_selection_changed(move |_, _, _| {
        if let Some(app) = weak.upgrade() {
            let rows = app.w.selected();
            app.shell.with("select-rows", |c| c.select(&rows));
        }
    });
    connect_table(app);
    connect_drops(app);
    menus::text_context_keys(&w.host);
    menus::text_context_keys(&w.port);
    menus::text_context_keys(&w.key);
    menus::text_context_keys(&w.text);

    let weak = Rc::downgrade(app);
    w.window.connect_close_request(move |_| {
        if let Some(app) = weak.upgrade() {
            app.quit();
        }
        glib::Propagation::Proceed
    });
}

fn connect_table(app: &Rc<App>) {
    let w = &app.w;
    let weak = Rc::downgrade(app);
    let run: Rc<dyn Fn(CommandId)> = Rc::new(move |id| {
        if let Some(app) = weak.upgrade() {
            commands::run(&app, id);
        }
    });
    let keys = menus::table_shortcuts(Program::Send, run);
    let menu = on(app, |app| popup_at_focus(app));
    let menu = Rc::new(menu);
    for trigger in menus::CONTEXT_KEYS {
        let open = Rc::clone(&menu);
        keys.add_shortcut(gtk4::Shortcut::new(
            gtk4::ShortcutTrigger::parse_string(trigger),
            Some(gtk4::CallbackAction::new(move |_, _| {
                open();
                glib::Propagation::Stop
            })),
        ));
    }
    w.table.add_controller(keys);

    // Right click opens the menu at the pointer; the cell under it has
    // selected its row first (`widgets::text_column`).
    let click = gtk4::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    let weak = Rc::downgrade(app);
    click.connect_pressed(move |_, _, x, y| {
        if let Some(app) = weak.upgrade() {
            popup(&app, x, y);
        }
    });
    w.table.add_controller(click);
}

fn connect_drops(app: &Rc<App>) {
    let w = &app.w;
    let target = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let weak = Rc::downgrade(app);
    target.connect_drop(move |_, value, _, _| {
        let (Some(app), Ok(list)) = (weak.upgrade(), value.get::<gdk::FileList>()) else {
            return false;
        };
        let dropped = paths(&list);
        app.shell.with("drop-files", |c| c.add_paths(dropped, None));
        true
    });
    w.table_scroll.add_controller(target);

    let key = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let weak = Rc::downgrade(app);
    key.connect_drop(move |_, value, _, _| {
        let (Some(app), Ok(list)) = (weak.upgrade(), value.get::<gdk::FileList>()) else {
            return false;
        };
        let Some(path) = paths(&list).into_iter().next() else {
            return false;
        };
        app.shell.with("drop-key", |c| c.set_key_file(Some(path)));
        true
    });
    w.key.add_controller(key);
}
