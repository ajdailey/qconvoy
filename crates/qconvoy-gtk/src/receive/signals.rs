//! The Receive window's input: field edits, Browse, buttons, the Received
//! log's selection, keys and context menu.

use std::rc::{Rc, Weak};

use gtk4::glib;
use gtk4::prelude::*;
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::receive::ReceiveControl;

use super::App;
use crate::fieldmenu;

fn on(app: &Rc<App>, f: impl Fn(&Rc<App>) + 'static) -> impl Fn() + 'static {
    let weak: Weak<App> = Rc::downgrade(app);
    move || {
        if let Some(app) = weak.upgrade() {
            f(&app);
        }
    }
}

/// Clears the staging field back to the default beside the landing folder.
fn reset_staging(app: &App) {
    app.frame
        .shell
        .with("reset-staging", |c| c.set_staging(None));
}

/// Connects every input of the window to the controller.
pub fn connect(app: &Rc<App>) {
    let w = &app.w;
    let f = &app.frame;
    let weak = Rc::downgrade(app);
    w.bind.connect_changed(move |e| {
        if let Some(app) = weak.upgrade() {
            let text = e.text();
            app.frame.shell.with("bind-changed", |c| c.set_bind(&text));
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
    w.allow.connect_changed(move |e| {
        if let Some(app) = weak.upgrade() {
            let text = e.text();
            app.frame
                .shell
                .with("allow-changed", |c| c.set_allow(&text));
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
    for (b, field) in [
        (&w.browse_landing, ReceiveControl::BrowseLanding),
        (&w.browse_staging, ReceiveControl::BrowseStaging),
        (&w.browse_key, ReceiveControl::BrowseKey),
    ] {
        let browse = on(app, move |app| {
            app.frame.shell.with("browse", |c| c.browse(field));
        });
        b.connect_clicked(move |_| browse());
    }
    for (b, id) in [
        (&w.generate_key, CommandId::GenerateKey),
        (&w.export_key, CommandId::ExportKey),
        (&w.show_in_folder, CommandId::ShowInFolder),
        (&w.copy_path, CommandId::CopyPath),
        (&w.remove, CommandId::RemoveFromLog),
        (&w.receive, CommandId::Receive),
        (&w.stop, CommandId::Stop),
    ] {
        let run = on(app, move |app| app.frame.run_command(id));
        b.connect_clicked(move |_| run());
    }
    let show_log = on(app, |app| app.frame.show_log());
    f.warning.connect_clicked(move |_| show_log());

    let weak = Rc::downgrade(app);
    w.staging_reset.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            reset_staging(&app);
        }
    });
    // Capture phase: the entry's text child consumes Delete and Backspace
    // in the bubble phase, read-only or not.
    let keys = gtk4::ShortcutController::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    for trigger in ["Delete", "BackSpace"] {
        let weak = Rc::downgrade(app);
        keys.add_shortcut(gtk4::Shortcut::new(
            gtk4::ShortcutTrigger::parse_string(trigger),
            Some(gtk4::CallbackAction::new(move |_, _| {
                if let Some(app) = weak.upgrade() {
                    reset_staging(&app);
                }
                glib::Propagation::Stop
            })),
        ));
    }
    w.staging.add_controller(keys);

    let weak = Rc::downgrade(app);
    w.selection.connect_selection_changed(move |_, _, _| {
        if let Some(app) = weak.upgrade() {
            let ids = app.w.selected();
            app.frame.shell.with("select-received", |c| c.select(&ids));
        }
    });
    crate::table::connect_context(
        Program::Receive,
        &f.window,
        &w.table,
        &w.context,
        Rc::clone(&f.run),
    );
    crate::keydrop::connect(&app.frame, &w.key);
    for field in [
        &w.bind,
        &w.port,
        &w.allow,
        &w.landing,
        &w.staging,
        &w.key,
        &f.fingerprint,
    ] {
        fieldmenu::bind(field);
    }
}
