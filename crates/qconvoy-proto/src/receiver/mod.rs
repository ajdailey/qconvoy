//! The receiver's message state machine.
//!
//! [`ReceiverMachine`] runs the sealed part of a session, from `WELCOME` to
//! close, on plaintext frames. It performs no I/O and reads no clock. The caller
//! performs lookups, staging, landing and timers, supplies records and results
//! through the methods below, and carries out the returned [`Action`]s in order. [`ReceiverSession`] adds the preamble, the handshake
//! and the transport encryption.

use crate::deadline::{Deadline, DeadlineKind};
use crate::frame::{Disposition, Frame, FrameType, Landed, Offer};
use crate::id::MessageId;
use crate::limits::{CHUNK_SIZE, chunk_count, chunk_len};
use crate::offer;
use crate::reason::Reason;

mod session;
mod staging;
#[cfg(test)]
mod tests;

pub use session::{ReceiverOutput, ReceiverSession};

/// Receiver session states from the specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiverState {
    /// Waiting for the sender preamble.
    Preamble,
    /// Handshake in progress, or authenticated and waiting for [`ReceiverSession::admit`].
    Handshake,
    /// No message in flight, including an `OFFER` waiting for its records.
    Idle,
    /// Receiving chunks.
    Receiving,
    /// Every chunk staged; waiting for `DIGEST`.
    AwaitingDigest,
    /// Verifying and landing; waiting for [`ReceiverMachine::landing_finished`].
    Landing,
    /// The session has ended.
    Closed,
}

/// Receiver settings advertised in `WELCOME`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceiverConfig {
    /// Maximum file size in bytes, 0 for no limit.
    pub max_file_size: u64,
    /// Resume retention in seconds.
    pub resume_retention_secs: u32,
}

/// The landed record of an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandedRecord {
    /// File size.
    pub size: u64,
    /// Name in the landing directory.
    pub landed_name: String,
    /// BLAKE3 hash of the landed file.
    pub hash: [u8; 32],
}

/// The resume record of a staged id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StagedRecord {
    /// File size offered when staging began.
    pub size: u64,
    /// Chunks durably staged and recorded.
    pub confirmed_chunks: u64,
}

/// What another session of this receiver is doing with the same id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elsewhere {
    /// No other session holds the id.
    None,
    /// Another session is in `RECEIVING` or `AWAITING_DIGEST` for it.
    Transferring,
    /// Another session is in `LANDING` for it.
    Landing,
}

/// The records the caller supplies for an `OFFER`, read for its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferRecords {
    /// Receiver clock, milliseconds since the Unix epoch.
    pub now_unix_ms: u64,
    /// Landed record, if the id is landed.
    pub landed: Option<LandedRecord>,
    /// Resume record, if the id is staged.
    pub staged: Option<StagedRecord>,
    /// Other sessions holding the id.
    pub elsewhere: Elsewhere,
    /// Bytes free for the remaining data on the staging and landing file systems.
    pub free_bytes: u64,
    /// True when the receiver holds as many landed records as it keeps; an id
    /// not landed is then refused `LANDED_RECORDS_FULL`.
    pub landed_full: bool,
}

/// A transfer the caller stages after `ACCEPT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    /// Message id.
    pub id: MessageId,
    /// File size.
    pub size: u64,
    /// Offered name as received.
    pub offered_name: Vec<u8>,
    /// Landed name before collision handling ([`crate::names::candidate`]).
    pub landed_name: String,
    /// First chunk the sender sends.
    pub first_chunk: u64,
}

/// Why a landing did not produce `ACK`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandingFailure {
    /// The staged bytes do not hash to the `DIGEST` hash.
    HashMismatch,
    /// A staging write or sync failed after `DIGEST`, including the final sync.
    StagingFailed,
    /// Placing the file in the landing directory failed.
    LandingFailed,
}

/// Work for the caller, carried out in the order returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Send this frame.
    Send(Frame),
    /// Look up the records of `id` and call [`ReceiverMachine::resolve_offer`].
    LookUp {
        /// Message id.
        id: MessageId,
        /// Offered size.
        size: u64,
    },
    /// Discard the staged data and resume record of the id.
    Discard(MessageId),
    /// End the other session transferring the id with
    /// [`ReceiverMachine::displaced`]; it stops writing before the next action.
    Displace(MessageId),
    /// Create or reopen the staging file and resume record.
    Begin(Transfer),
    /// Stage chunk `index`.
    Stage {
        /// Message id.
        id: MessageId,
        /// Chunk index.
        index: u64,
        /// Chunk bytes.
        data: Vec<u8>,
    },
    /// Verify the staged bytes against `hash` and land the file, then call
    /// [`ReceiverMachine::landing_finished`]. The landing completes even if
    /// the session ends first.
    Land {
        /// Message id.
        id: MessageId,
        /// BLAKE3 hash from `DIGEST`.
        hash: [u8; 32],
    },
    /// The session left the transfer; retain the staged data for resume.
    Release(MessageId),
    /// Close the connection.
    Close,
}

#[derive(Debug)]
struct Active {
    transfer: Transfer,
    next: u64,
    count: u64,
}

#[derive(Debug)]
enum St {
    Idle,
    Offered(Offer),
    Receiving(Active),
    AwaitingDigest(Active),
    Landing(MessageId, [u8; 32]),
    Closed,
}

/// The sealed-phase receiver state machine.
#[derive(Debug)]
pub struct ReceiverMachine {
    config: ReceiverConfig,
    st: St,
    deadline: Option<Deadline>,
}

impl ReceiverMachine {
    /// Starts in `IDLE` and returns the `WELCOME` to send.
    pub fn start(config: ReceiverConfig) -> (ReceiverMachine, Vec<Action>) {
        let welcome = Frame::Welcome {
            max_file_size: config.max_file_size,
            resume_retention_secs: config.resume_retention_secs,
        };
        let machine = ReceiverMachine {
            config,
            st: St::Idle,
            deadline: Some(Deadline::new(DeadlineKind::Idle, 0)),
        };
        (machine, vec![Action::Send(welcome)])
    }

    /// The current state.
    pub fn state(&self) -> ReceiverState {
        match self.st {
            St::Idle | St::Offered(_) => ReceiverState::Idle,
            St::Receiving(_) => ReceiverState::Receiving,
            St::AwaitingDigest(_) => ReceiverState::AwaitingDigest,
            St::Landing(..) => ReceiverState::Landing,
            St::Closed => ReceiverState::Closed,
        }
    }

    /// The deadline running since the most recent input, if any.
    pub fn deadline(&self) -> Option<Deadline> {
        self.deadline
    }

    /// Handles one decrypted frame from the sender.
    pub fn on_plaintext(&mut self, plaintext: &[u8]) -> Vec<Action> {
        let frame_type = match FrameType::of(plaintext) {
            Ok(t) => t,
            Err(e) => return self.fail(e.reason()),
        };
        if !self.accepts(frame_type) {
            return self.fail(Reason::UnexpectedFrame);
        }
        match Frame::decode(plaintext) {
            Ok(frame) => self.on_frame(frame),
            Err(e) => self.fail(e.reason()),
        }
    }

    fn accepts(&self, t: FrameType) -> bool {
        match self.st {
            St::Idle => matches!(t, FrameType::Offer | FrameType::Close | FrameType::Error),
            St::Receiving(_) => matches!(
                t,
                FrameType::Data | FrameType::Abort | FrameType::Error | FrameType::Digest
            ),
            St::AwaitingDigest(_) => matches!(
                t,
                FrameType::Digest | FrameType::Abort | FrameType::Error | FrameType::Data
            ),
            St::Offered(_) | St::Landing(..) => t == FrameType::Error,
            St::Closed => false,
        }
    }

    fn on_frame(&mut self, frame: Frame) -> Vec<Action> {
        let st = std::mem::replace(&mut self.st, St::Closed);
        match (st, frame) {
            (St::Idle, Frame::Offer(offer)) => {
                let lookup = Action::LookUp {
                    id: offer.id,
                    size: offer.size,
                };
                self.st = St::Offered(offer);
                self.deadline = None;
                vec![lookup]
            }
            (St::Idle, Frame::Close) => self.closed(Vec::new()),
            (st @ (St::Receiving(_) | St::AwaitingDigest(_)), Frame::Abort { id, disposition }) => {
                self.st = st;
                if self.active_id() != Some(id) {
                    return self.fail(Reason::UnexpectedFrame);
                }
                self.st = St::Idle;
                self.deadline = Some(Deadline::new(DeadlineKind::Idle, 0));
                vec![match disposition {
                    Disposition::Discard => Action::Discard(id),
                    Disposition::Retain => Action::Release(id),
                }]
            }
            (St::Receiving(a), Frame::Data(data)) => self.data(a, data),
            (St::AwaitingDigest(a), Frame::Digest(hash)) => {
                let id = a.transfer.id;
                self.st = St::Landing(id, hash);
                self.deadline = None;
                vec![Action::Land { id, hash }]
            }
            (st, Frame::Error { .. }) => {
                self.st = st;
                let release = self.release();
                self.closed(release)
            }
            (st, _) => {
                self.st = st;
                self.fail(Reason::UnexpectedFrame)
            }
        }
    }

    fn data(&mut self, mut a: Active, data: Vec<u8>) -> Vec<Action> {
        if chunk_len(a.transfer.size, a.next) != Some(data.len()) {
            self.st = St::Receiving(a);
            return self.fail(Reason::MalformedFrame);
        }
        let stage = Action::Stage {
            id: a.transfer.id,
            index: a.next,
            data,
        };
        a.next = a.next.saturating_add(1);
        self.enter_transfer(a);
        vec![stage]
    }

    fn enter_transfer(&mut self, a: Active) {
        if a.next == a.count {
            self.deadline = Some(Deadline::new(DeadlineKind::Digest, a.transfer.first_chunk));
            self.st = St::AwaitingDigest(a);
        } else {
            let kind = if a.next == a.transfer.first_chunk {
                DeadlineKind::FirstData
            } else {
                DeadlineKind::DataGap
            };
            self.deadline = Some(Deadline::new(kind, 0));
            self.st = St::Receiving(a);
        }
    }

    /// Answers the pending `OFFER` from the records of its id.
    ///
    /// Returns nothing unless the machine is waiting for records.
    pub fn resolve_offer(&mut self, records: &OfferRecords) -> Vec<Action> {
        if !matches!(self.st, St::Offered(_)) {
            return Vec::new();
        }
        let St::Offered(offer) = std::mem::replace(&mut self.st, St::Idle) else {
            return Vec::new();
        };
        self.deadline = Some(Deadline::new(DeadlineKind::Idle, 0));
        let id = offer.id;
        let nak = |reason: Reason| {
            vec![Action::Send(Frame::Nak {
                id,
                reason: reason.into(),
                text: Vec::new(),
            })]
        };
        let landed_name = match offer::check(&offer, records.now_unix_ms, self.config.max_file_size)
        {
            Ok(name) => name,
            Err(reason) => return nak(reason),
        };
        if let Some(landed) = &records.landed {
            if landed.size != offer.size {
                return nak(Reason::IdConflict);
            }
            return vec![Action::Send(Frame::Ack {
                id,
                landed: Landed::Earlier,
                hash: landed.hash,
                name: landed.landed_name.clone().into_bytes(),
            })];
        }
        if records.elsewhere == Elsewhere::Landing {
            return nak(Reason::InProgress);
        }
        let count = chunk_count(offer.size);
        let resume = records
            .staged
            .filter(|s| s.size == offer.size && s.confirmed_chunks <= count);
        let first_chunk = resume.map_or(0, |s| s.confirmed_chunks);
        let remaining = offer
            .size
            .saturating_sub(first_chunk.saturating_mul(CHUNK_SIZE));
        if records.landed_full {
            return nak(Reason::LandedRecordsFull);
        }
        if remaining > records.free_bytes {
            return nak(Reason::InsufficientSpace);
        }
        let mut actions = Vec::new();
        if records.elsewhere == Elsewhere::Transferring {
            actions.push(Action::Displace(id));
        }
        if records.staged.is_some() && resume.is_none() {
            actions.push(Action::Discard(id));
        }
        let transfer = Transfer {
            id,
            size: offer.size,
            offered_name: offer.name,
            landed_name,
            first_chunk,
        };
        actions.push(Action::Begin(transfer.clone()));
        actions.push(Action::Send(Frame::Accept { id, first_chunk }));
        self.enter_transfer(Active {
            transfer,
            next: first_chunk,
            count,
        });
        actions
    }

    /// Reports the outcome of [`Action::Land`]: the final landed name, or the failure.
    ///
    /// After the session has ended the outcome is recorded by the caller and
    /// nothing is sent.
    pub fn landing_finished(&mut self, outcome: Result<String, LandingFailure>) -> Vec<Action> {
        let St::Landing(id, hash) = self.st else {
            return Vec::new();
        };
        self.st = St::Idle;
        self.deadline = Some(Deadline::new(DeadlineKind::Idle, 0));
        match outcome {
            Ok(name) => vec![Action::Send(Frame::Ack {
                id,
                landed: Landed::ThisSession,
                hash,
                name: name.into_bytes(),
            })],
            Err(failure) => {
                let reason = match failure {
                    LandingFailure::HashMismatch => Reason::HashMismatch,
                    LandingFailure::StagingFailed => Reason::StagingFailed,
                    LandingFailure::LandingFailed => Reason::LandingFailed,
                };
                let nak = Action::Send(Frame::Nak {
                    id,
                    reason: reason.into(),
                    text: Vec::new(),
                });
                if failure == LandingFailure::HashMismatch {
                    vec![Action::Discard(id), nak]
                } else {
                    vec![nak]
                }
            }
        }
    }

    /// Another session offered the id in flight: ends this one with `DISPLACED`.
    /// Does nothing outside `RECEIVING` and `AWAITING_DIGEST`.
    pub fn displaced(&mut self) -> Vec<Action> {
        match self.st {
            St::Receiving(_) | St::AwaitingDigest(_) => self.fail(Reason::Displaced),
            _ => Vec::new(),
        }
    }

    /// The receiver is stopping: ends the session with `SHUTTING_DOWN`.
    pub fn shutting_down(&mut self) -> Vec<Action> {
        self.fail(Reason::ShuttingDown)
    }

    /// The deadline from [`Self::deadline`] expired: ends the session with `TIMEOUT`.
    pub fn deadline_expired(&mut self) -> Vec<Action> {
        if self.deadline.is_none() {
            return Vec::new();
        }
        self.fail(Reason::Timeout)
    }

    /// The connection closed, or a frame failed to decrypt: ends the session with no reply.
    pub fn connection_lost(&mut self) -> Vec<Action> {
        if matches!(self.st, St::Closed) {
            return Vec::new();
        }
        let release = self.release();
        self.closed(release)
    }

    fn active_id(&self) -> Option<MessageId> {
        match &self.st {
            St::Receiving(a) | St::AwaitingDigest(a) => Some(a.transfer.id),
            _ => None,
        }
    }

    fn release(&self) -> Vec<Action> {
        self.active_id().map(Action::Release).into_iter().collect()
    }

    fn fail(&mut self, reason: Reason) -> Vec<Action> {
        if matches!(self.st, St::Closed) {
            return Vec::new();
        }
        let mut actions = vec![Action::Send(Frame::Error {
            reason: reason.into(),
            text: Vec::new(),
        })];
        actions.extend(self.release());
        self.closed(actions)
    }

    fn closed(&mut self, mut actions: Vec<Action>) -> Vec<Action> {
        actions.push(Action::Close);
        self.st = St::Closed;
        self.deadline = None;
        actions
    }
}
