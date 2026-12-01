//! The commands a frame runs on the window itself, and the handler table
//! of every command.

use std::rc::Rc;

use qconvoy_app::catalog;
use qconvoy_app::keymap::{CommandId, KeyForm, display};
use qconvoy_app::logs;
use qconvoy_app::palette::{Entry, Target};

use super::{Frame, FrameController};
use crate::{dialogs, help, palette, sys};

/// How a frame runs a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handler {
    /// AppKit's standard action, sent to the first responder.
    Responder(&'static str),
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
        C::Cut => Handler::Responder("cut:"),
        C::Copy => Handler::Responder("copy:"),
        C::Paste => Handler::Responder("paste:"),
        C::SelectAll => Handler::Responder("selectAll:"),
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
    /// Runs `id` through its [`handler`]; [`Handler::Program`] commands are
    /// the program's to run first.
    pub fn run_command(self: &Rc<Self>, id: CommandId) {
        if self.quitting() {
            return;
        }
        let label = catalog::command(id);
        match handler(id) {
            Handler::Responder(action) => {
                sys::send_action(&self.owner(), action);
            }
            Handler::Palette => self.palette(),
            Handler::Shortcuts => help::shortcuts(self),
            Handler::ShowLog => self.show_log(),
            Handler::Guide => self.open_guide(),
            Handler::CommandLine => {
                let text = catalog::command_line_help(logs::program_name(self.program));
                dialogs::text_window(&self.owner(), &display(label), &text);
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
                    .with("palette-entries", |c| out = c.palette(KeyForm::Mac));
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
        palette::command_palette(&self.owner(), entries, chosen);
    }
}
