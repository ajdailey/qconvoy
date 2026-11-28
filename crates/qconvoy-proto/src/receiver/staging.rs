//! Staging failures reported by the caller while chunks arrive.

use super::{Action, ReceiverMachine, St};
use crate::reason::Reason;

impl ReceiverMachine {
    /// Writing or syncing the staging file failed in `RECEIVING` or
    /// `AWAITING_DIGEST`: ends the session with `ERROR` `STAGING_FAILED` and
    /// releases the transfer. The caller retains the confirmed prefix if it
    /// is intact.
    ///
    /// Does nothing in any other state. A failure detected after `DIGEST` is
    /// reported through [`ReceiverMachine::landing_finished`] as
    /// [`super::LandingFailure::StagingFailed`].
    pub fn staging_failed(&mut self) -> Vec<Action> {
        match self.st {
            St::Receiving(_) | St::AwaitingDigest(_) => self.fail(Reason::StagingFailed),
            _ => Vec::new(),
        }
    }
}
