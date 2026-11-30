//! The Send window's input: field edits, buttons, the table's selection,
//! keys, context menu and drops.

use std::path::PathBuf;
use std::rc::{Rc, Weak};

use gtk4::prelude::*;
use gtk4::{gdk, gio};
use qconvoy_app::keymap::{CommandId, Program};

use super::{App, run_command};
use crate::fieldmenu;

fn on(app: &Rc<App>, f: impl Fn(&Rc<App>) + 'static) -> impl Fn() + 'static {
    let weak: Weak<App> = Rc::downgrade(app);
    move || {
        if let Some(app) = weak.upgrade() {
            f(&app);
        }
    }
}

fn button(app: &Rc<App>, b: &gtk4::Button, id: CommandId) {
    let run = on(app, move |app| run_command(app, id));
    b.connect_clicked(move |_| run());
}

/// Connects every input of the window to the controller.
pub fn connect(app: &Rc<App>) {
    let w = &app.w;
    let f = &app.frame;
    let weak = Rc::downgrade(app);
    w.host.connect_changed(move |e| {
        if let Some(app) = weak.upgrade() {
            let text = e.text();
            app.frame.shell.with("host-changed", |c| c.set_host(&text));
        }
    });
    let weak = Rc::downgrade(app);
    w.port.connect_changed(move |e| {
        if let Some(app) = weak.upgrade() {
            let text = e.text();
            app.frame.shell.with("port-changed", |c| c.set_port(&text));
        }
    });
    let weak = Rc::downgrade(app);
    w.sessions.connect_selected_notify(move |s| {
        if let Some(app) = weak.upgrade() {
            let n = u8::try_from(s.selected().saturating_add(1)).unwrap_or(1);
            app.frame
                .shell
                .with("sessions-changed", |c| c.set_sessions(n));
        }
    });
    let weak = Rc::downgrade(app);
    f.profiles.connect_selected_notify(move |d| {
        let i = d.selected();
        if let (Some(app), Ok(i)) = (weak.upgrade(), usize::try_from(i))
            && i != gtk4::INVALID_LIST_POSITION as usize
        {
            app.frame
                .shell
                .with("switch-profile", |c| c.switch_profile(i));
        }
    });
    let browse = on(app, |app| {
        app.frame.shell.with("browse-key", |c| c.browse_key());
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
    let show_log = on(app, |app| app.frame.show_log());
    f.warning.connect_clicked(move |_| show_log());

    let weak = Rc::downgrade(app);
    w.text.buffer().connect_changed(move |buf| {
        if let Some(app) = weak.upgrade() {
            let len = buf.text(&buf.start_iter(), &buf.end_iter(), false).len();
            app.frame
                .shell
                .with("text-changed", |c| c.set_text_length(len));
        }
    });

    let weak = Rc::downgrade(app);
    w.selection.connect_selection_changed(move |_, _, _| {
        if let Some(app) = weak.upgrade() {
            let rows = app.w.selected();
            app.frame.shell.with("select-rows", |c| c.select(&rows));
        }
    });
    crate::table::connect_context(
        Program::Send,
        &f.window,
        &w.table,
        &w.context,
        Rc::clone(&f.run),
    );
    super::drag::connect(app);
    connect_key_drop(app);
    for field in [
        w.host.upcast_ref::<gtk4::Widget>(),
        w.port.upcast_ref(),
        w.key.upcast_ref(),
        app.frame.fingerprint.upcast_ref(),
        w.text.upcast_ref(),
    ] {
        fieldmenu::bind(field);
    }
}

/// A key file dropped on the key field is read as the key file.
fn connect_key_drop(app: &Rc<App>) {
    let key = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let weak = Rc::downgrade(app);
    key.connect_drop(move |_, value, _, _| {
        let (Some(app), Ok(list)) = (weak.upgrade(), value.get::<gdk::FileList>()) else {
            return false;
        };
        let paths: Vec<PathBuf> = list.files().iter().filter_map(gio::File::path).collect();
        let Some(path) = paths.into_iter().next() else {
            return false;
        };
        app.frame
            .shell
            .with("drop-key", |c| c.set_key_file(Some(path)));
        true
    });
    app.w.key.add_controller(key);
}
