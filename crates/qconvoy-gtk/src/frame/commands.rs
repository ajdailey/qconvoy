//! The commands a frame runs on the window itself, and the handler table
//! of every command.

use std::rc::Rc;

use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::keymap::{CommandId, KeyForm, display};
use qconvoy_app::logs;
use qconvoy_app::palette::{Entry, Target};

use super::{Frame, FrameController};
use crate::{dialogs, help};

/// How a frame runs a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handler {
    /// The focused widget's own action.
    Field(&'static str),
    /// View > Command Palette.
    Palette,
    /// Help > Keyboard Shortcuts.
    Shortcuts,
    /// Help > Show Log.
    ShowLog,
    /// Help > User Guide.
    Guide,
    /// Help > Command Line Options.
    CommandLine,
    /// The program's own window code (Queue Text reads the Text tab).
    Program,
    /// The controller's `command`.
    Controller,
}

/// The handler of `id`. The match names every command, so a new one does
/// not build until it has a handler.
pub fn handler(id: CommandId) -> Handler {
    use CommandId as C;
    match id {
        C::Cut => Handler::Field("clipboard.cut"),
        C::Copy => Handler::Field("clipboard.copy"),
        C::Paste => Handler::Field("clipboard.paste"),
        C::SelectAll => Handler::Field("selection.select-all"),
        C::CommandPalette => Handler::Palette,
        C::KeyboardShortcuts => Handler::Shortcuts,
        C::ShowLog => Handler::ShowLog,
        C::UserGuide => Handler::Guide,
        C::CommandLineOptions => Handler::CommandLine,
        C::QueueText => Handler::Program,
        C::AddFiles
        | C::AddFolder
        | C::Send
        | C::TestConnection
        | C::Cancel
        | C::ShowKey
        | C::EnterKey
        | C::Receive
        | C::Stop
        | C::GenerateKey
        | C::ExportKey
        | C::ReceiveAtStartup
        | C::SaveProfile
        | C::SaveProfileAs
        | C::RenameProfile
        | C::DeleteProfile
        | C::ManageProfiles
        | C::ImportProfile
        | C::ExportProfile
        | C::ExportCliConfig
        | C::Quit
        | C::RemoveSelected
        | C::DeleteRows
        | C::MoveUp
        | C::MoveDown
        | C::MoveToTop
        | C::MoveToBottom
        | C::CopyDetails
        | C::ShowInFolder
        | C::CopyPath
        | C::RemoveFromLog
        | C::ThemeLight
        | C::ThemeDark
        | C::ThemeSystem
        | C::ZoomIn
        | C::ZoomOut
        | C::ZoomReset
        | C::DebugLogFile
        | C::OpenLogFolder
        | C::OpenSettingsFolder
        | C::ReportIssue
        | C::CheckForUpdates
        | C::About => Handler::Controller,
    }
}

impl<C: FrameController> Frame<C> {
    /// Activates `action` on the focused widget or its ancestors; false
    /// when none has it.
    fn focused(&self, action: &str) -> bool {
        GtkWindowExt::focus(&self.window).is_some_and(|w| w.activate_action(action, None).is_ok())
    }

    /// Runs `id` through its [`handler`]; [`Handler::Program`] commands are
    /// the program's to run first.
    pub fn run_command(self: &Rc<Self>, id: CommandId) {
        if self.quitting() {
            return;
        }
        let label = catalog::command(id);
        match handler(id) {
            Handler::Field(action) => {
                if !self.focused(action) && id == CommandId::SelectAll {
                    self.focused("list.select-all");
                }
            }
            Handler::Palette => self.palette(),
            Handler::Shortcuts => {
                let window: gtk4::Window = self.window.clone().upcast();
                let program = self.program;
                self.shell.run(label, || help::shortcuts(&window, program));
            }
            Handler::ShowLog => self.show_log(),
            Handler::Guide => self.open_guide(),
            Handler::CommandLine => {
                let text = catalog::command_line_help(logs::program_name(self.program));
                dialogs::text_window(&self.window, &display(label), &text);
            }
            Handler::Program | Handler::Controller => {
                self.shell.with(label, |c| c.command(id));
            }
        }
    }

    fn palette(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let entries: Rc<dyn Fn() -> Vec<Entry>> = Rc::new(move || {
            let mut out = Vec::new();
            if let Some(f) = weak.upgrade() {
                f.shell
                    .with("palette-entries", |c| out = c.palette(KeyForm::Gtk));
            }
            out
        });
        let weak = Rc::downgrade(self);
        let chosen: Rc<dyn Fn(Target)> = Rc::new(move |target| {
            let Some(f) = weak.upgrade() else { return };
            match target {
                Target::Command(id) => (f.run)(id),
                Target::Profile(_) => {
                    f.shell.with("palette-profile", |c| c.run_entry(target));
                }
            }
        });
        let window: gtk4::Window = self.window.clone().upcast();
        crate::palette::command_palette(&window, entries, chosen);
    }
}
