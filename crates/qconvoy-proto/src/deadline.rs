//! Protocol deadlines as values.
//!
//! The state machines expose the deadline that applies from their most recent
//! input; the caller owns the timer and reports expiry back to the machine.

use std::time::Duration;

/// Which deadline applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeadlineKind {
    /// Receiver: accept to handshake message 3.
    Handshake,
    /// Sender: connect to `WELCOME`.
    Welcome,
    /// Receiver: no message in flight.
    Idle,
    /// Receiver: `ACCEPT` to the first `DATA`.
    FirstData,
    /// Receiver: gap between `DATA` frames.
    DataGap,
    /// Receiver: last `DATA`, or `ACCEPT` with no chunk remaining, to `DIGEST`.
    Digest,
    /// Sender: `OFFER` to its reply.
    OfferReply,
    /// Sender: `DIGEST` to `ACK` or `NAK`.
    Outcome,
}

/// A deadline: expiry `after` the input that started it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deadline {
    /// Which deadline.
    pub kind: DeadlineKind,
    /// Time from the starting input to expiry.
    pub after: Duration,
}

/// Receiver: accept to the whole first flight, sender preamble and admission
/// block. Past it the connection closes with no reply.
pub const FIRST_FLIGHT: Duration = Duration::from_secs(2);

/// Time a peer allows for a blocked write before closing.
pub const BLOCKED_WRITE: Duration = Duration::from_secs(60);

impl Deadline {
    /// The fixed deadline of `kind`; `Digest` takes the confirmed chunk count of the transfer.
    pub fn new(kind: DeadlineKind, confirmed_chunks: u64) -> Deadline {
        let secs = match kind {
            DeadlineKind::Handshake => 10,
            DeadlineKind::Welcome => 15,
            DeadlineKind::Idle => 300,
            DeadlineKind::FirstData | DeadlineKind::DataGap | DeadlineKind::OfferReply => 60,
            DeadlineKind::Digest => (confirmed_chunks / 128).saturating_add(60),
            DeadlineKind::Outcome => 120,
        };
        Deadline {
            kind,
            after: Duration::from_secs(secs),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_digest_deadline_grows_one_second_per_128_confirmed_chunks() {
        assert_eq!(Deadline::new(DeadlineKind::Digest, 0).after.as_secs(), 60);
        assert_eq!(Deadline::new(DeadlineKind::Digest, 127).after.as_secs(), 60);
        assert_eq!(Deadline::new(DeadlineKind::Digest, 128).after.as_secs(), 61);
        assert_eq!(
            Deadline::new(DeadlineKind::Digest, 128 * 3600)
                .after
                .as_secs(),
            3660
        );
    }
}
