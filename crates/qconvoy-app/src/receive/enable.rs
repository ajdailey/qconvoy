//! Enabled state of every Receive control and command.

use crate::enablement::{Enabled, Reason, first};
use crate::keymap::{CommandId, Program, commands};
use crate::prefs::Theme;
use crate::receive::{ReceiveController, State};
use crate::view::ReceiveView;

/// Every Receive control a view renders enabled or disabled.
#[allow(missing_docs, reason = "each variant is its control")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReceiveControl {
    BindField,
    PortField,
    AllowField,
    LandingField,
    BrowseLanding,
    StagingField,
    BrowseStaging,
    KeyField,
    BrowseKey,
    GenerateKey,
    ExportKey,
    ReceiveAtStartup,
    ProfileSwitcher,
    Receive,
    Stop,
    ShowInFolder,
    CopyPath,
    RemoveFromLog,
}

impl ReceiveControl {
    /// Every control.
    pub const ALL: [ReceiveControl; 18] = [
        ReceiveControl::BindField,
        ReceiveControl::PortField,
        ReceiveControl::AllowField,
        ReceiveControl::LandingField,
        ReceiveControl::BrowseLanding,
        ReceiveControl::StagingField,
        ReceiveControl::BrowseStaging,
        ReceiveControl::KeyField,
        ReceiveControl::BrowseKey,
        ReceiveControl::GenerateKey,
        ReceiveControl::ExportKey,
        ReceiveControl::ReceiveAtStartup,
        ReceiveControl::ProfileSwitcher,
        ReceiveControl::Receive,
        ReceiveControl::Stop,
        ReceiveControl::ShowInFolder,
        ReceiveControl::CopyPath,
        ReceiveControl::RemoveFromLog,
    ];
}

impl<V: ReceiveView> ReceiveController<V> {
    /// The enabled state of `control`.
    pub fn control_state(&self, control: ReceiveControl) -> Enabled {
        let not_busy = (!self.base.busy(), Reason::Busy);
        let stopped = match self.state {
            State::Stopped => (true, Reason::Receiving),
            State::Starting { .. } => (false, Reason::Starting),
            State::Running { .. } => (false, Reason::Receiving),
            State::Stopping { .. } => (false, Reason::Stopping),
        };
        let f = &self.base.fields;
        let one = (self.log.single().is_some(), Reason::NotOneRow);
        match control {
            ReceiveControl::BindField
            | ReceiveControl::PortField
            | ReceiveControl::AllowField
            | ReceiveControl::LandingField
            | ReceiveControl::BrowseLanding
            | ReceiveControl::StagingField
            | ReceiveControl::BrowseStaging
            | ReceiveControl::KeyField
            | ReceiveControl::BrowseKey
            | ReceiveControl::GenerateKey => first(&[not_busy, stopped]),
            ReceiveControl::ExportKey => first(&[
                not_busy,
                (f.key_file.is_some(), Reason::NoKeyFile),
                (self.base.key.is_some(), Reason::KeyNotLoaded),
            ]),
            ReceiveControl::ReceiveAtStartup => Ok(()),
            ReceiveControl::ProfileSwitcher => first(&[not_busy]),
            ReceiveControl::Receive => first(&[
                not_busy,
                stopped,
                (f.bind.is_some(), Reason::NoAddress),
                (f.port.is_some(), Reason::NoPort),
                (f.allow_list().is_ok(), Reason::AllowInvalid),
                (f.landing_dir.is_some(), Reason::NoLanding),
                (self.base.key.is_some(), Reason::NoKey),
            ]),
            ReceiveControl::Stop => first(&[(
                matches!(self.state, State::Starting { .. } | State::Running { .. }),
                Reason::NotReceiving,
            )]),
            ReceiveControl::ShowInFolder | ReceiveControl::CopyPath => first(&[one]),
            ReceiveControl::RemoveFromLog => {
                first(&[(!self.log.selected().is_empty(), Reason::NoSelection)])
            }
        }
    }

    /// Every control's enabled state, as the view renders it.
    pub fn controls(&self) -> Vec<(ReceiveControl, Enabled)> {
        ReceiveControl::ALL
            .iter()
            .map(|c| (*c, self.control_state(*c)))
            .collect()
    }

    /// The enabled state of the command `id`.
    pub fn command_state(&self, id: CommandId) -> Enabled {
        let control = match id {
            CommandId::Receive => ReceiveControl::Receive,
            CommandId::Stop => ReceiveControl::Stop,
            CommandId::GenerateKey => ReceiveControl::GenerateKey,
            CommandId::ExportKey => ReceiveControl::ExportKey,
            CommandId::ShowInFolder => ReceiveControl::ShowInFolder,
            CommandId::CopyPath => ReceiveControl::CopyPath,
            CommandId::RemoveFromLog => ReceiveControl::RemoveFromLog,
            _ => return self.base.shared_state(id),
        };
        self.control_state(control)
    }

    /// Renders the Allow from error when it changed.
    pub(super) fn render_allow_error(&mut self) {
        let error = self
            .base
            .fields
            .allow_list()
            .err()
            .map(|e| crate::catalog::allow_error(&e));
        if self.shown_allow.as_ref() != Some(&error) {
            self.view.set_allow_error(error.as_deref());
            self.shown_allow = Some(error);
        }
    }

    pub(super) fn commands(&self) -> Vec<(CommandId, Enabled, Option<bool>)> {
        let theme = self.base.prefs.theme;
        commands(Program::Receive)
            .iter()
            .map(|c| {
                let check = match c.id {
                    CommandId::ThemeLight => Some(theme == Theme::Light),
                    CommandId::ThemeDark => Some(theme == Theme::Dark),
                    CommandId::ThemeSystem => Some(theme == Theme::System),
                    CommandId::DebugLogFile => Some(self.base.prefs.debug_log_file),
                    CommandId::ReceiveAtStartup => Some(self.base.prefs.receive_at_startup),
                    _ => None,
                };
                (c.id, self.command_state(c.id), check)
            })
            .collect()
    }
}
