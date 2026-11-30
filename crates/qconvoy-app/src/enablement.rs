//! Enabled state of controls and commands, with the reason a disabled one
//! is disabled. The controller computes it; a view renders it and shows the
//! reason's catalog text as the tooltip.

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
    NoLanding,
    NoKey,
    NoKeyFile,
    NothingQueued,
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
    pub const ALL: [Reason; 25] = [
        Reason::Busy,
        Reason::Sending,
        Reason::Receiving,
        Reason::Starting,
        Reason::Stopping,
        Reason::NotReceiving,
        Reason::NoHost,
        Reason::NoPort,
        Reason::NoAddress,
        Reason::NoLanding,
        Reason::NoKey,
        Reason::NoKeyFile,
        Reason::NothingQueued,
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
