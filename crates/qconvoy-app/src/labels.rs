//! Tooltips and accessible names: one source for every control, from the
//! catalog. A frontend sets a control's accessible name, description and
//! tooltip from [`label`] and [`tooltip`] and never from its own text.
//!
//! A disabled control's tooltip is its [`Reason`] text; an enabled one's is
//! its hint followed by its keys in the platform's form, from the keymap,
//! so a keymap change reaches every tooltip. Tooltip text is plain: a
//! frontend keeps a `&` literal (Win32 `TTS_NOPREFIX`).

use crate::catalog;
use crate::enablement::{Enabled, Reason};
use crate::keymap::{self, CommandId, KeyForm, Program};
use crate::receive::ReceiveControl;
use crate::send::SendControl;

/// Window parts that are not in a program's control list.
#[allow(missing_docs, reason = "each variant is its catalog text")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    SendTable,
    /// The Files and Text tabs of Send.
    SendTabs,
    TextField,
    Details,
    ReceivedLog,
    Status,
    Fingerprint,
    /// The masked key text field of the Enter Key and key prompt dialogs.
    KeyText,
}

impl Part {
    /// Every part.
    pub const ALL: [Part; 8] = [
        Part::SendTable,
        Part::SendTabs,
        Part::TextField,
        Part::Details,
        Part::ReceivedLog,
        Part::Status,
        Part::Fingerprint,
        Part::KeyText,
    ];
}

/// Any control or part a frontend names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// A Send control.
    Send(SendControl),
    /// A Receive control.
    Receive(ReceiveControl),
    /// A window part.
    Part(Part),
}

/// A control's accessible name and its enabled tooltip text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label {
    /// The accessible name, also the visible label of a field.
    pub name: &'static str,
    /// The accessible description and the enabled tooltip, without keys.
    pub hint: &'static str,
}

/// The name and hint of `control`.
pub fn label(control: Control) -> Label {
    let (name, hint) = match control {
        Control::Send(c) => catalog::send_control(c),
        Control::Receive(c) => catalog::receive_control(c),
        Control::Part(p) => catalog::part(p),
    };
    Label { name, hint }
}

/// The accessible name of a Send table row: file, state and, while
/// sending, the progress `fraction` from 0 to 1 ("report.pdf, Sending, 45%").
pub fn send_row(name: &str, status: &str, fraction: Option<f64>) -> String {
    let progress = fraction.map(catalog::fraction_text);
    catalog::row_name(name, status, progress.as_deref())
}

/// The command a control runs, whose keys its tooltip shows.
pub fn command(control: Control) -> Option<CommandId> {
    use CommandId as C;
    let id = match control {
        Control::Send(c) => match c {
            SendControl::ShowKey => C::ShowKey,
            SendControl::EnterKey => C::EnterKey,
            SendControl::AddFiles => C::AddFiles,
            SendControl::AddFolder => C::AddFolder,
            SendControl::QueueText => C::QueueText,
            SendControl::RemoveSelected => C::RemoveSelected,
            SendControl::DeleteRows => C::DeleteRows,
            SendControl::MoveUp => C::MoveUp,
            SendControl::MoveDown => C::MoveDown,
            SendControl::MoveToTop => C::MoveToTop,
            SendControl::MoveToBottom => C::MoveToBottom,
            SendControl::CopyDetails => C::CopyDetails,
            SendControl::ShowInFolder => C::ShowInFolder,
            SendControl::TestConnection => C::TestConnection,
            SendControl::Send => C::Send,
            SendControl::Cancel => C::Cancel,
            SendControl::HostField
            | SendControl::PortField
            | SendControl::SessionsField
            | SendControl::KeyField
            | SendControl::BrowseKey
            | SendControl::ProfileSwitcher => return None,
        },
        Control::Receive(c) => match c {
            ReceiveControl::GenerateKey => C::GenerateKey,
            ReceiveControl::ExportKey => C::ExportKey,
            ReceiveControl::ReceiveAtStartup => C::ReceiveAtStartup,
            ReceiveControl::Receive => C::Receive,
            ReceiveControl::Stop => C::Stop,
            ReceiveControl::ShowInFolder => C::ShowInFolder,
            ReceiveControl::CopyPath => C::CopyPath,
            ReceiveControl::RemoveFromLog => C::RemoveFromLog,
            ReceiveControl::BindField
            | ReceiveControl::PortField
            | ReceiveControl::AllowField
            | ReceiveControl::LandingField
            | ReceiveControl::BrowseLanding
            | ReceiveControl::StagingField
            | ReceiveControl::BrowseStaging
            | ReceiveControl::KeyField
            | ReceiveControl::BrowseKey
            | ReceiveControl::ProfileSwitcher => return None,
        },
        Control::Part(_) => return None,
    };
    Some(id)
}

/// The tooltip of `control` in `program` while it is `enabled`: the
/// disabled reason, or the hint and the command's keys in `form`.
pub fn tooltip(program: Program, control: Control, form: KeyForm, enabled: Enabled) -> String {
    if let Err(reason) = enabled {
        return reason_text(reason);
    }
    let hint = label(control).hint;
    let keys = command(control)
        .and_then(|id| keymap::command(program, id))
        .and_then(|c| c.keys_for(form))
        .map(|k| k.text(form));
    match keys {
        Some(keys) => format!("{hint} ({keys})"),
        None => hint.to_string(),
    }
}

fn reason_text(reason: Reason) -> String {
    catalog::reason(reason).to_string()
}

/// Every control and part of `program`.
pub fn controls(program: Program) -> Vec<Control> {
    let own: Vec<Control> = match program {
        Program::Send => SendControl::ALL.iter().map(|c| Control::Send(*c)).collect(),
        Program::Receive => ReceiveControl::ALL
            .iter()
            .map(|c| Control::Receive(*c))
            .collect(),
    };
    let parts = Part::ALL.iter().copied().filter(|p| match program {
        Program::Send => *p != Part::ReceivedLog,
        Program::Receive => !matches!(
            p,
            Part::SendTable | Part::SendTabs | Part::TextField | Part::Details
        ),
    });
    own.into_iter().chain(parts.map(Control::Part)).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_control_has_a_name_a_hint_and_a_tooltip() {
        for program in [Program::Send, Program::Receive] {
            let mut names = BTreeSet::new();
            for c in controls(program) {
                let l = label(c);
                assert!(!l.name.is_empty() && !l.hint.is_empty(), "{c:?}");
                assert!(!l.name.contains('&') && !l.hint.contains('&'), "{c:?}");
                assert!(names.insert(l.name), "{c:?} repeats a name");
                for form in [KeyForm::Windows, KeyForm::Gtk, KeyForm::Mac] {
                    assert!(!tooltip(program, c, form, Ok(())).is_empty(), "{c:?}");
                }
                if let Some(id) = command(c) {
                    assert!(keymap::command(program, id).is_some(), "{c:?} runs {id:?}");
                }
            }
        }
        for r in Reason::ALL {
            let t = tooltip(
                Program::Send,
                Control::Part(Part::Status),
                KeyForm::Gtk,
                Err(r),
            );
            assert_eq!(t, catalog::reason(r));
        }
    }

    #[test]
    fn tooltips_carry_the_platform_keys() {
        let add = Control::Send(SendControl::AddFiles);
        assert_eq!(
            tooltip(Program::Send, add, KeyForm::Windows, Ok(())),
            "Add files to send (Ctrl+O)"
        );
        assert_eq!(
            tooltip(Program::Send, add, KeyForm::Mac, Ok(())),
            "Add files to send (Cmd+O)"
        );
        let up = Control::Send(SendControl::MoveUp);
        assert!(tooltip(Program::Send, up, KeyForm::Mac, Ok(())).ends_with("(Cmd+Option+Up)"));
        let key = label(Control::Part(Part::KeyText));
        assert!(key.hint.contains("never shown"));
        assert_eq!(
            tooltip(
                Program::Send,
                Control::Send(SendControl::Send),
                KeyForm::Gtk,
                Err(Reason::NoKey)
            ),
            "Add a key to send"
        );
    }

    #[test]
    fn a_send_row_reads_as_file_state_and_progress() {
        assert_eq!(
            send_row("report.pdf", "Sending", Some(0.45)),
            "report.pdf, Sending, 45%"
        );
        assert_eq!(send_row("report.pdf", "Queued", None), "report.pdf, Queued");
    }
}
