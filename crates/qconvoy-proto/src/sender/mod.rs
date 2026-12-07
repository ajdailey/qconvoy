//! The sender's message state machine.
//!
//! [`SenderMachine`] runs the sealed part of a session on plaintext frames:
//! it builds the frames the caller sends and classifies each reply into an
//! [`Outcome`] for the message in flight. File reads, hashing and timers belong
//! to the caller. [`SenderSession`] adds the preamble, the handshake and the
//! transport encryption.

use std::fmt;

use crate::deadline::{Deadline, DeadlineKind};
use crate::frame::{Disposition, Frame, FrameType, Landed, Offer};
use crate::id::MessageId;
use crate::limits::{chunk_count, chunk_len};
use crate::preamble::VersionRange;
use crate::reason::{Reason, ReasonCode, Retry};

mod session;
#[cfg(test)]
mod tests;

pub use session::{SenderOutput, SenderSession};

/// Sender session states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderState {
    /// Waiting for the receiver preamble.
    Preamble,
    /// Handshake in progress.
    Handshake,
    /// Handshake sent; waiting for `WELCOME`.
    AwaitingWelcome,
    /// No message in flight.
    Idle,
    /// `OFFER` sent; waiting for `ACCEPT`, `ACK` or `NAK`.
    AwaitingReply,
    /// Sending chunks, then `DIGEST`.
    Sending,
    /// `DIGEST` sent; waiting for `ACK` or `NAK`.
    AwaitingOutcome,
    /// The session has ended.
    Closed,
}

/// The receiver settings from `WELCOME`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Welcome {
    /// Maximum file size in bytes, 0 for no limit.
    pub max_file_size: u64,
    /// How long the receiver keeps staged data for resume, in seconds.
    pub resume_retention_secs: u32,
}

/// What happened to the message in flight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Landed under `name`; the message is finished.
    Landed {
        /// Name in the landing directory, as received.
        name: Vec<u8>,
        /// True when an earlier session landed it.
        earlier: bool,
        /// The receiver's BLAKE3 hash of the landed file. The caller compares
        /// it with its own hash of the file before it reports the file landed.
        hash: [u8; 32],
    },
    /// Failed; the message is finished.
    Failed(Failure),
    /// Offer the same id again later, on this session or a new one. `None`
    /// for a lost connection or an expired deadline.
    Retry(Option<ReasonCode>),
    /// `DIGEST` was sent and no outcome arrived; a re-offer of the same id
    /// resolves it.
    Unknown(Option<ReasonCode>),
}

/// Why a message failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The receiver refused it with this reason.
    Refused(ReasonCode),
    /// The receiver broke the protocol; this sender sent `ERROR` with this reason.
    Protocol(Reason),
}

/// Why the session ended. The caller closes the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEnd {
    /// `CLOSE` sent or received.
    Closed,
    /// `ERROR` or a cleartext refusal received with this reason.
    Refused(ReasonCode),
    /// No common version; the receiver's range is reported.
    VersionRefused {
        /// The receiver's range.
        receiver: VersionRange,
        /// This sender's range.
        sender: VersionRange,
    },
    /// This sender sent `ERROR` with this reason.
    Sent(Reason),
    /// The peer is not a QConvoy receiver, or broke the handshake.
    BadPeer,
    /// `WELCOME` failed to decrypt: the two ends hold different keys.
    AuthFailed,
    /// The connection closed, or a frame failed to decrypt.
    Lost,
    /// This deadline expired.
    TimedOut(DeadlineKind),
}

impl SessionEnd {
    /// True when a new connection can succeed without operator action.
    pub fn retry(&self) -> bool {
        match self {
            SessionEnd::Refused(code) => code.retry() == Retry::Yes,
            SessionEnd::Lost | SessionEnd::TimedOut(_) => true,
            _ => false,
        }
    }
}

/// Work for the caller, carried out in the order returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SenderAction {
    /// Send this frame.
    Send(Frame),
    /// `WELCOME` arrived; offers can be sent.
    Welcomed(Welcome),
    /// Send chunks from `first_chunk`, then `DIGEST` hashing the whole file.
    Accepted {
        /// First chunk to send.
        first_chunk: u64,
    },
    /// The message in flight has an outcome.
    Outcome(Outcome),
    /// The session ended; close the connection.
    Ended(SessionEnd),
}

/// A call made in a state that does not allow it, or with a chunk of the wrong length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageError(pub &'static str);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sender: {}", self.0)
    }
}

impl std::error::Error for UsageError {}

#[derive(Debug, Clone, Copy)]
struct Msg {
    id: MessageId,
    size: u64,
    first_chunk: u64,
    next: u64,
}

#[derive(Debug, Clone, Copy)]
enum St {
    AwaitingWelcome,
    Idle,
    AwaitingReply(Msg),
    Sending(Msg),
    AwaitingOutcome(Msg),
    Closed,
}

/// The sealed-phase sender state machine.
#[derive(Debug)]
pub struct SenderMachine {
    st: St,
}

impl Default for SenderMachine {
    fn default() -> Self {
        SenderMachine::new()
    }
}

impl SenderMachine {
    /// Starts waiting for `WELCOME`.
    pub fn new() -> SenderMachine {
        SenderMachine {
            st: St::AwaitingWelcome,
        }
    }

    /// The current state.
    pub fn state(&self) -> SenderState {
        match self.st {
            St::AwaitingWelcome => SenderState::AwaitingWelcome,
            St::Idle => SenderState::Idle,
            St::AwaitingReply(_) => SenderState::AwaitingReply,
            St::Sending(_) => SenderState::Sending,
            St::AwaitingOutcome(_) => SenderState::AwaitingOutcome,
            St::Closed => SenderState::Closed,
        }
    }

    /// The deadline running since the most recent input; `Welcome` is measured from connect.
    pub fn deadline(&self) -> Option<Deadline> {
        let kind = match self.st {
            St::AwaitingWelcome => DeadlineKind::Welcome,
            St::AwaitingReply(_) => DeadlineKind::OfferReply,
            St::AwaitingOutcome(_) => DeadlineKind::Outcome,
            _ => return None,
        };
        Some(Deadline::new(kind, 0))
    }

    /// Builds `OFFER` for a message; valid in `IDLE`.
    pub fn offer(&mut self, offer: Offer) -> Result<Frame, UsageError> {
        if !matches!(self.st, St::Idle) {
            return Err(UsageError("offer outside IDLE"));
        }
        let msg = Msg {
            id: offer.id,
            size: offer.size,
            first_chunk: 0,
            next: 0,
        };
        let frame = Frame::Offer(offer);
        frame.encode().map_err(|e| UsageError(e.0))?;
        self.st = St::AwaitingReply(msg);
        Ok(frame)
    }

    /// Builds `DATA` for the next chunk, which must have that chunk's length.
    pub fn data(&mut self, chunk: &[u8]) -> Result<Frame, UsageError> {
        self.next_data(chunk.len())?;
        Ok(Frame::Data(chunk.to_vec()))
    }

    /// Checks that `len` is the length of the next chunk and moves past it.
    pub(crate) fn next_data(&mut self, len: usize) -> Result<(), UsageError> {
        let St::Sending(msg) = &mut self.st else {
            return Err(UsageError("data outside SENDING"));
        };
        match chunk_len(msg.size, msg.next) {
            Some(expected) if expected == len => {
                msg.next = msg.next.saturating_add(1);
                Ok(())
            }
            Some(_) => Err(UsageError("chunk length differs from the expected length")),
            None => Err(UsageError("every chunk is sent")),
        }
    }

    /// The next chunk to send, or `None` once only `DIGEST` remains.
    pub fn next_chunk(&self) -> Option<u64> {
        match self.st {
            St::Sending(msg) if msg.next < chunk_count(msg.size) => Some(msg.next),
            _ => None,
        }
    }

    /// Builds `DIGEST` after the last chunk.
    pub fn digest(&mut self, hash: [u8; 32]) -> Result<Frame, UsageError> {
        match self.st {
            St::Sending(msg) if msg.next == chunk_count(msg.size) => {
                self.st = St::AwaitingOutcome(msg);
                Ok(Frame::Digest(hash))
            }
            St::Sending(_) => Err(UsageError("digest before the last chunk")),
            _ => Err(UsageError("digest outside SENDING")),
        }
    }

    /// Builds `ABORT`; valid between `ACCEPT` and `DIGEST`.
    pub fn abort(&mut self, disposition: Disposition) -> Result<Frame, UsageError> {
        let St::Sending(msg) = self.st else {
            return Err(UsageError("abort outside SENDING"));
        };
        self.st = St::Idle;
        Ok(Frame::Abort {
            id: msg.id,
            disposition,
        })
    }

    /// Builds `CLOSE`; valid in `IDLE`. The session then ends.
    pub fn close(&mut self) -> Result<Frame, UsageError> {
        if !matches!(self.st, St::Idle) {
            return Err(UsageError("close outside IDLE"));
        }
        self.st = St::Closed;
        Ok(Frame::Close)
    }

    /// Handles one decrypted frame from the receiver.
    pub fn on_plaintext(&mut self, plaintext: &[u8]) -> Vec<SenderAction> {
        if matches!(self.st, St::Closed) {
            return Vec::new();
        }
        match FrameType::of(plaintext) {
            Ok(t) if self.accepts(t) => {}
            Ok(_) => return self.fail(Reason::UnexpectedFrame),
            Err(e) => return self.fail(e.reason()),
        }
        let frame = match Frame::decode(plaintext) {
            Ok(frame) => frame,
            Err(e) => return self.fail(e.reason()),
        };
        match (self.st, frame) {
            (
                St::AwaitingWelcome,
                Frame::Welcome {
                    max_file_size,
                    resume_retention_secs,
                },
            ) => {
                self.st = St::Idle;
                vec![SenderAction::Welcomed(Welcome {
                    max_file_size,
                    resume_retention_secs,
                })]
            }
            (St::AwaitingReply(msg), Frame::Accept { id, first_chunk }) if id == msg.id => {
                if first_chunk > chunk_count(msg.size) {
                    return self.fail(Reason::MalformedFrame);
                }
                self.st = St::Sending(Msg {
                    first_chunk,
                    next: first_chunk,
                    ..msg
                });
                vec![SenderAction::Accepted { first_chunk }]
            }
            (
                St::AwaitingReply(msg) | St::AwaitingOutcome(msg),
                Frame::Ack {
                    id,
                    landed,
                    hash,
                    name,
                },
            ) if id == msg.id => {
                self.st = St::Idle;
                vec![SenderAction::Outcome(Outcome::Landed {
                    name,
                    earlier: landed == Landed::Earlier,
                    hash,
                })]
            }
            (St::AwaitingReply(msg) | St::AwaitingOutcome(msg), Frame::Nak { id, reason, .. })
                if id == msg.id =>
            {
                self.st = St::Idle;
                let retry = match reason.retry() {
                    Retry::Yes => true,
                    Retry::AfterResume => msg.first_chunk > 0,
                    Retry::No => false,
                };
                vec![SenderAction::Outcome(if retry {
                    Outcome::Retry(Some(reason))
                } else {
                    Outcome::Failed(Failure::Refused(reason))
                })]
            }
            (St::Idle, Frame::Close) => self.end(None, SessionEnd::Closed),
            (_, Frame::Error { reason, .. }) => {
                let outcome = match reason.retry() {
                    Retry::Yes => Outcome::Retry(Some(reason)),
                    _ => Outcome::Failed(Failure::Refused(reason)),
                };
                self.end(Some(outcome), SessionEnd::Refused(reason))
            }
            _ => self.fail(Reason::UnexpectedFrame),
        }
    }

    /// Whether a frame of type `t` is valid in the current state; checked before the layout.
    fn accepts(&self, t: FrameType) -> bool {
        use FrameType::{Accept, Ack, Close, Error, Nak, Welcome};
        match self.st {
            St::AwaitingWelcome => matches!(t, Welcome | Error),
            St::Idle => matches!(t, Close | Error),
            St::AwaitingReply(_) => matches!(t, Accept | Ack | Nak | Error),
            St::Sending(_) => t == Error,
            St::AwaitingOutcome(_) => matches!(t, Ack | Nak | Error),
            St::Closed => false,
        }
    }

    /// The deadline from [`Self::deadline`] expired.
    pub fn deadline_expired(&mut self) -> Vec<SenderAction> {
        match self.deadline() {
            Some(d) => self.end(Some(Outcome::Retry(None)), SessionEnd::TimedOut(d.kind)),
            None => Vec::new(),
        }
    }

    /// The connection closed or a frame failed to decrypt.
    pub fn connection_lost(&mut self) -> Vec<SenderAction> {
        self.end(Some(Outcome::Retry(None)), SessionEnd::Lost)
    }

    fn fail(&mut self, reason: Reason) -> Vec<SenderAction> {
        let mut actions = vec![SenderAction::Send(Frame::Error {
            reason: reason.into(),
            text: Vec::new(),
        })];
        actions.extend(self.end(
            Some(Outcome::Failed(Failure::Protocol(reason))),
            SessionEnd::Sent(reason),
        ));
        actions
    }

    /// Ends the session. `before_digest` is the outcome of a message in flight
    /// that has not sent `DIGEST`; after `DIGEST` the outcome is unknown.
    fn end(&mut self, before_digest: Option<Outcome>, end: SessionEnd) -> Vec<SenderAction> {
        let outcome = match self.st {
            St::AwaitingReply(_) | St::Sending(_) => before_digest,
            St::AwaitingOutcome(_) => Some(Outcome::Unknown(match end {
                SessionEnd::Refused(code) => Some(code),
                _ => None,
            })),
            St::Closed => return Vec::new(),
            _ => None,
        };
        self.st = St::Closed;
        outcome
            .map(SenderAction::Outcome)
            .into_iter()
            .chain([SenderAction::Ended(end)])
            .collect()
    }
}
