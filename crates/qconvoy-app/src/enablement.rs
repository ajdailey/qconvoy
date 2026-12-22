//! Enabled state of controls and commands, with the reason a disabled one
//! is disabled. The controller computes it; a view renders it and shows the
//! reason's catalog text as the tooltip.

use crate::labels::Control;

/// Why a control is disabled.
#[allow(missing_docs, reason = "each variant is its catalog text")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    Busy,
    Sending,
    Receiving,
    Starting,
    Stopping,
    NotReceiving,
    NoHost,
    NoPort,
    NoAddress,
    AllowInvalid,
    NoLanding,
    NoKey,
    NoKeyFile,
    KeyNotLoaded,
    NothingToSend,
    NothingToCancel,
    NoSelection,
    AllInTransfer,
    AtTop,
    AtBottom,
    NotOneRow,
    TextRow,
    NoText,
    TextTooLong,
    NoProfile,
    ProfilesFull,
    Checking,
}

impl Reason {
    /// Every reason.
    pub const ALL: [Reason; 27] = [
        Reason::Busy,
        Reason::Sending,
        Reason::Receiving,
        Reason::Starting,
        Reason::Stopping,
        Reason::NotReceiving,
        Reason::NoHost,
        Reason::NoPort,
        Reason::NoAddress,
        Reason::AllowInvalid,
        Reason::NoLanding,
        Reason::NoKey,
        Reason::NoKeyFile,
        Reason::KeyNotLoaded,
        Reason::NothingToSend,
        Reason::NothingToCancel,
        Reason::NoSelection,
        Reason::AllInTransfer,
        Reason::AtTop,
        Reason::AtBottom,
        Reason::NotOneRow,
        Reason::TextRow,
        Reason::NoText,
        Reason::TextTooLong,
        Reason::NoProfile,
        Reason::ProfilesFull,
        Reason::Checking,
    ];
}

/// Enabled, or disabled with a reason.
pub type Enabled = Result<(), Reason>;

/// The first check that fails, in order; enabled when none does. Each
/// check is `(holds, reason when it does not)`.
pub fn first(checks: &[(bool, Reason)]) -> Enabled {
    checks
        .iter()
        .find(|(holds, _)| !holds)
        .map_or(Ok(()), |(_, reason)| Err(*reason))
}

/// The states a view last rendered, so a refresh passes it only the
/// states that changed. States come in the same order every time.
#[derive(Debug)]
pub(crate) struct Shown<T>(Vec<T>);

impl<T> Default for Shown<T> {
    fn default() -> Self {
        Shown(Vec::new())
    }
}

impl<T: PartialEq + Clone> Shown<T> {
    /// The states in `now` that differ from the last call, all of them on
    /// the first.
    pub(crate) fn changes(&mut self, now: Vec<T>) -> Vec<T> {
        let changed = now
            .iter()
            .enumerate()
            .filter(|(i, s)| self.0.get(*i) != Some(*s))
            .map(|(_, s)| s.clone())
            .collect();
        self.0 = now;
        changed
    }
}

/// The controls that take the keyboard focus when a render disables
/// `control` while it has it, the first enabled one taking it: Receive and
/// Stop, and Send and Cancel, hand it to each other, and Cancel hands it
/// to Test Connection when Send is off (every row landed). With none
/// enabled the focus goes to the next enabled control in Tab order.
pub fn takeovers(control: Control) -> &'static [Control] {
    use crate::receive::ReceiveControl as R;
    use crate::send::SendControl as S;
    match control {
        Control::Receive(R::Receive) => &[Control::Receive(R::Stop)],
        Control::Receive(R::Stop) => &[Control::Receive(R::Receive)],
        Control::Send(S::Send) => &[Control::Send(S::Cancel)],
        Control::Send(S::Cancel) => &[Control::Send(S::Send), Control::Send(S::TestConnection)],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receive::ReceiveControl as R;
    use crate::send::SendControl as S;

    #[test]
    fn start_and_stop_controls_hand_the_focus_to_each_other() {
        let (receive, stop) = (Control::Receive(R::Receive), Control::Receive(R::Stop));
        assert_eq!(takeovers(receive), [stop]);
        assert_eq!(takeovers(stop), [receive]);
        let (send, cancel) = (Control::Send(S::Send), Control::Send(S::Cancel));
        assert_eq!(takeovers(send), [cancel]);
        assert!(takeovers(Control::Send(S::TestConnection)).is_empty());
        assert!(takeovers(Control::Receive(R::BindField)).is_empty());
    }

    #[test]
    fn cancel_hands_the_focus_to_test_connection_when_send_is_off() {
        assert_eq!(
            takeovers(Control::Send(S::Cancel)),
            [Control::Send(S::Send), Control::Send(S::TestConnection)]
        );
    }
}
