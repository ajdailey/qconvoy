//! Enabled state of every Send control and command.

use crate::enablement::{Enabled, Reason, first};
use crate::keymap::{CommandId, Program, commands};
use crate::prefs::Theme;
use crate::send::table::RowState;
use crate::send::{MAX_TEXT, SendController};
use crate::view::SendView;

/// Every Send control a view renders enabled or disabled.
#[allow(missing_docs, reason = "each variant is its control")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SendControl {
    HostField,
    PortField,
    SessionsField,
    KeyField,
    BrowseKey,
    ShowKey,
    EnterKey,
    ProfileSwitcher,
    AddFiles,
    AddFolder,
    QueueText,
    RemoveSelected,
    DeleteRows,
    MoveUp,
    MoveDown,
    MoveToTop,
    MoveToBottom,
    CopyDetails,
    ShowInFolder,
    TestConnection,
    Send,
    Cancel,
}

impl SendControl {
    /// Every control.
    pub const ALL: [SendControl; 22] = [
        SendControl::HostField,
        SendControl::PortField,
        SendControl::SessionsField,
        SendControl::KeyField,
        SendControl::BrowseKey,
        SendControl::ShowKey,
        SendControl::EnterKey,
        SendControl::ProfileSwitcher,
        SendControl::AddFiles,
        SendControl::AddFolder,
        SendControl::QueueText,
        SendControl::RemoveSelected,
        SendControl::DeleteRows,
        SendControl::MoveUp,
        SendControl::MoveDown,
        SendControl::MoveToTop,
        SendControl::MoveToBottom,
        SendControl::CopyDetails,
        SendControl::ShowInFolder,
        SendControl::TestConnection,
        SendControl::Send,
        SendControl::Cancel,
    ];
}

/// What the table's enabled states depend on, from one pass over the rows:
/// a render asks for every control and command, and a pass per state at
/// the row cap (100,000) took 243 ms in a release build.
pub(super) struct Facts {
    some_free: bool,
    at_top: bool,
    at_bottom: bool,
    queued: bool,
}

impl<V: SendView> SendController<V> {
    pub(super) fn facts(&self) -> Facts {
        let selected = self.table.selected();
        let mut f = Facts {
            some_free: false,
            at_top: true,
            at_bottom: true,
            queued: false,
        };
        let (mut seen_selected, mut seen_unselected) = (false, false);
        for r in self.table.rows() {
            let on = selected.contains(&r.id);
            if on {
                f.some_free |= !r.state.in_transfer();
                f.at_top &= !seen_unselected;
                seen_selected = true;
            } else {
                f.at_bottom &= !seen_selected;
                seen_unselected = true;
            }
            f.queued |= r.state == RowState::Queued;
        }
        f
    }

    /// The enabled state of `control`.
    pub fn control_state(&self, control: SendControl) -> Enabled {
        self.state_with(control, &self.facts())
    }

    fn state_with(&self, control: SendControl, facts: &Facts) -> Enabled {
        let busy = self.base.busy();
        let running = self.batch.is_some();
        let f = &self.base.fields;
        let not_busy = (!busy, Reason::Busy);
        let idle = (!running, Reason::Sending);
        let host = (!f.host.is_empty(), Reason::NoHost);
        let port = (f.port.is_some(), Reason::NoPort);
        let key = (self.base.key.is_some(), Reason::NoKey);
        let selected = self.table.selected();
        let any = (!selected.is_empty(), Reason::NoSelection);
        let one = (selected.len() == 1, Reason::NotOneRow);
        let some_free = facts.some_free;
        let text_row = self
            .single()
            .is_some_and(|r| matches!(r.source, crate::send::table::Source::Text(_)));
        match control {
            SendControl::HostField
            | SendControl::PortField
            | SendControl::SessionsField
            | SendControl::KeyField
            | SendControl::BrowseKey
            | SendControl::EnterKey
            | SendControl::ProfileSwitcher => first(&[not_busy, idle]),
            SendControl::ShowKey => first(&[not_busy, key]),
            // A key read or a save does not hold up an add; another add or a
            // test does.
            SendControl::AddFiles | SendControl::AddFolder => {
                first(&[(self.op.is_none(), Reason::Busy)])
            }
            SendControl::QueueText => first(&[
                not_busy,
                (self.text_len > 0, Reason::NoText),
                (self.text_len <= MAX_TEXT, Reason::TextTooLong),
            ]),
            SendControl::RemoveSelected => first(&[any, (some_free, Reason::AllInTransfer)]),
            SendControl::DeleteRows => first(&[any]),
            SendControl::MoveUp | SendControl::MoveToTop => {
                first(&[any, (!facts.at_top, Reason::AtTop)])
            }
            SendControl::MoveDown | SendControl::MoveToBottom => {
                first(&[any, (!facts.at_bottom, Reason::AtBottom)])
            }
            SendControl::CopyDetails => first(&[one]),
            SendControl::ShowInFolder => first(&[one, (!text_row, Reason::TextRow)]),
            SendControl::TestConnection => first(&[not_busy, idle, host, port, key]),
            SendControl::Send => first(&[
                not_busy,
                idle,
                host,
                port,
                key,
                (facts.queued, Reason::NothingQueued),
            ]),
            // `checking` outlasts the busy count: the worker lowers the count
            // after it posts the result, before the controller handles it.
            SendControl::Cancel => first(&[(
                busy || running || self.base.checking,
                Reason::NothingToCancel,
            )]),
        }
    }

    /// Every control's enabled state, as the view renders it.
    pub fn controls(&self) -> Vec<(SendControl, Enabled)> {
        let facts = self.facts();
        SendControl::ALL
            .iter()
            .map(|c| (*c, self.state_with(*c, &facts)))
            .collect()
    }

    /// The enabled state of the command `id`.
    pub fn command_state(&self, id: CommandId) -> Enabled {
        self.command_with(id, &self.facts())
    }

    pub(super) fn command_with(&self, id: CommandId, facts: &Facts) -> Enabled {
        let control = match id {
            CommandId::AddFiles => SendControl::AddFiles,
            CommandId::AddFolder => SendControl::AddFolder,
            CommandId::QueueText => SendControl::QueueText,
            CommandId::Send => SendControl::Send,
            CommandId::TestConnection => SendControl::TestConnection,
            CommandId::Cancel => SendControl::Cancel,
            CommandId::ShowKey => SendControl::ShowKey,
            CommandId::EnterKey => SendControl::EnterKey,
            CommandId::RemoveSelected => SendControl::RemoveSelected,
            CommandId::DeleteRows => SendControl::DeleteRows,
            CommandId::MoveUp => SendControl::MoveUp,
            CommandId::MoveDown => SendControl::MoveDown,
            CommandId::MoveToTop => SendControl::MoveToTop,
            CommandId::MoveToBottom => SendControl::MoveToBottom,
            CommandId::CopyDetails => SendControl::CopyDetails,
            CommandId::ShowInFolder => SendControl::ShowInFolder,
            CommandId::ExportCliConfig => {
                let f = &self.base.fields;
                return first(&[
                    (!self.base.busy(), Reason::Busy),
                    (!f.host.is_empty(), Reason::NoHost),
                    (f.port.is_some(), Reason::NoPort),
                ]);
            }
            _ => return self.base.shared_state(id),
        };
        self.state_with(control, facts)
    }

    pub(super) fn commands(&self) -> Vec<(CommandId, Enabled, Option<bool>)> {
        let theme = self.base.prefs.theme;
        let facts = self.facts();
        commands(Program::Send)
            .iter()
            .map(|c| {
                let check = match c.id {
                    CommandId::ThemeLight => Some(theme == Theme::Light),
                    CommandId::ThemeDark => Some(theme == Theme::Dark),
                    CommandId::ThemeSystem => Some(theme == Theme::System),
                    CommandId::DebugLogFile => Some(self.base.prefs.debug_log_file),
                    _ => None,
                };
                (c.id, self.command_with(c.id, &facts), check)
            })
            .collect()
    }
}
