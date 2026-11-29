//! Running a Send command from a menu, a key, a button or the palette.
//!
//! The commands that act on the window itself run here: Cut, Copy, Paste
//! and Select All on the focused field, Queue Text with the Text tab's
//! text, the palette, Keyboard Shortcuts, Show Log and the User Guide.
//! Every other command goes to `SendController::command`, which ignores a
//! disabled one.

use std::rc::Rc;

use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::keymap::{CommandId, KeyForm, Program, display};
use qconvoy_app::palette::{Entry, Target};

use super::App;
use crate::help;

/// Activates `action` on the focused widget or its ancestors; false when
/// none has it.
fn focused(app: &App, action: &str) -> bool {
    gtk4::prelude::GtkWindowExt::focus(&app.w.window)
        .is_some_and(|w| w.activate_action(action, None).is_ok())
}

/// Runs `id`.
pub fn run(app: &Rc<App>, id: CommandId) {
    if app.quitting() {
        return;
    }
    let label = catalog::command(id);
    match id {
        CommandId::Cut => {
            focused(app, "clipboard.cut");
        }
        CommandId::Copy => {
            focused(app, "clipboard.copy");
        }
        CommandId::Paste => {
            focused(app, "clipboard.paste");
        }
        CommandId::SelectAll => {
            if !focused(app, "selection.select-all") {
                focused(app, "list.select-all");
            }
        }
        CommandId::QueueText => {
            let text = app.w.text();
            app.shell.with(label, |c| c.queue_text(text));
        }
        CommandId::CommandPalette => palette(app),
        CommandId::KeyboardShortcuts => {
            let window: gtk4::Window = app.w.window.clone().upcast();
            app.shell
                .run(label, || help::shortcuts(&window, Program::Send));
        }
        CommandId::ShowLog => app.show_log(),
        CommandId::UserGuide => app.open_guide(),
        CommandId::CommandLineOptions => {
            app.w
                .status
                .set_text(&catalog::not_available(&display(label)));
        }
        other => {
            app.shell.with(label, |c| c.command(other));
        }
    }
}

fn palette(app: &Rc<App>) {
    let weak = Rc::downgrade(app);
    let entries: Rc<dyn Fn() -> Vec<Entry>> = Rc::new(move || {
        let mut out = Vec::new();
        if let Some(app) = weak.upgrade() {
            app.shell
                .with("palette-entries", |c| out = c.palette(KeyForm::Gtk));
        }
        out
    });
    let weak = Rc::downgrade(app);
    let chosen: Rc<dyn Fn(Target)> = Rc::new(move |target| {
        let Some(app) = weak.upgrade() else { return };
        match target {
            Target::Command(id) => run(&app, id),
            Target::Profile(_) => {
                app.shell.with("palette-profile", |c| c.run_entry(target));
            }
        }
    });
    let window: gtk4::Window = app.w.window.clone().upcast();
    help::command_palette(&window, entries, chosen);
}
