//! The sender side of a connection: preamble, handshake and transport
//! encryption around [`SenderMachine`].

use super::{SenderAction, SenderMachine, SenderState, SessionEnd, UsageError};
use crate::deadline::{Deadline, DeadlineKind};
use crate::frame::{Disposition, Frame, FrameType, Offer};
use crate::key::Psk;
use crate::noise::{Handshake, Role, Transport};
use crate::preamble::{
    Preamble, ReceiverPreambleError, VersionRange, parse_receiver_preamble, prologue,
    sender_preamble,
};
use crate::reason::{Reason, ReasonCode};

/// Work for the caller, carried out in the order returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SenderOutput {
    /// Write these bytes to the connection.
    Wire(Vec<u8>),
    /// A state machine action other than [`SenderAction::Send`].
    Act(SenderAction),
}

enum Phase {
    Preamble(Psk, Preamble),
    Handshake(Box<Handshake>),
    Sealed(Box<Transport>, SenderMachine),
    Closed,
}

/// One sender connection from connect to close.
pub struct SenderSession {
    versions: VersionRange,
    phase: Phase,
    /// The plaintext of the `DATA` frame being sealed, reused across chunks.
    plain: Vec<u8>,
}

impl SenderSession {
    /// A session for a connection just opened, and the sender preamble to write.
    pub fn new(psk: Psk, versions: VersionRange) -> (SenderSession, Preamble) {
        let preamble = sender_preamble(versions);
        let session = SenderSession {
            versions,
            phase: Phase::Preamble(psk, preamble),
            plain: Vec::new(),
        };
        (session, preamble)
    }

    /// The current state.
    pub fn state(&self) -> SenderState {
        match &self.phase {
            Phase::Preamble(..) => SenderState::Preamble,
            Phase::Handshake(_) => SenderState::Handshake,
            Phase::Sealed(_, machine) => machine.state(),
            Phase::Closed => SenderState::Closed,
        }
    }

    /// The deadline running. Until `WELCOME` it is measured from connect.
    pub fn deadline(&self) -> Option<Deadline> {
        match &self.phase {
            Phase::Preamble(..) | Phase::Handshake(_) => {
                Some(Deadline::new(DeadlineKind::Welcome, 0))
            }
            Phase::Sealed(_, machine) => machine.deadline(),
            Phase::Closed => None,
        }
    }

    /// The machine, for [`SenderMachine::next_chunk`] and state queries.
    pub fn machine(&self) -> Option<&SenderMachine> {
        match &self.phase {
            Phase::Sealed(_, machine) => Some(machine),
            _ => None,
        }
    }

    /// Handles the 8-byte receiver preamble; returns handshake message 1. A
    /// refusal other than `VERSION_UNSUPPORTED` ends the session as
    /// [`SessionEnd::Refused`].
    pub fn on_preamble(&mut self, bytes: &Preamble) -> Vec<SenderOutput> {
        let Phase::Preamble(psk, sent) = std::mem::replace(&mut self.phase, Phase::Closed) else {
            return Vec::new();
        };
        match parse_receiver_preamble(bytes, self.versions) {
            Ok(_) => {}
            Err(ReceiverPreambleError::Refused {
                reason,
                receiver,
                sender,
            }) => {
                return ended(if reason == Reason::VersionUnsupported.into() {
                    SessionEnd::VersionRefused { receiver, sender }
                } else {
                    SessionEnd::Refused(reason)
                });
            }
            Err(_) => return ended(SessionEnd::BadPeer),
        }
        let started = Handshake::new(Role::Sender, &psk, &prologue(&sent, bytes))
            .and_then(|mut hs| hs.write_message().map(|wire| (hs, wire)));
        match started {
            Ok((hs, wire)) => {
                self.phase = Phase::Handshake(Box::new(hs));
                vec![SenderOutput::Wire(wire)]
            }
            Err(_) => ended(SessionEnd::BadPeer),
        }
    }

    /// Handles a cleartext refusal: reported as the receiver's stated reason.
    pub fn on_refusal(&mut self, reason: u8) -> Vec<SenderOutput> {
        let end = SessionEnd::Refused(ReasonCode(reason));
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Sealed(t, mut machine) => {
                let actions = machine.end(None, end);
                self.sealed(t, machine, actions)
            }
            Phase::Closed => Vec::new(),
            _ => ended(end),
        }
    }

    /// Handles one Noise message: the bytes after a non-zero 2-byte length.
    pub fn on_message(&mut self, message: &[u8]) -> Vec<SenderOutput> {
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Handshake(mut hs) => {
                if hs.read_message(message).is_err() {
                    return ended(SessionEnd::BadPeer);
                }
                let finished = hs
                    .write_message()
                    .and_then(|wire| hs.into_transport().map(|t| (t, wire)));
                match finished {
                    Ok((t, wire)) => {
                        self.phase = Phase::Sealed(Box::new(t), SenderMachine::new());
                        vec![SenderOutput::Wire(wire)]
                    }
                    Err(_) => ended(SessionEnd::BadPeer),
                }
            }
            Phase::Sealed(mut t, mut machine) => {
                let actions = match t.open(message) {
                    Ok(plaintext) => machine.on_plaintext(&plaintext),
                    Err(_) if machine.state() == SenderState::AwaitingWelcome => {
                        machine.end(None, SessionEnd::AuthFailed)
                    }
                    Err(_) => machine.connection_lost(),
                };
                self.sealed(t, machine, actions)
            }
            Phase::Closed => Vec::new(),
            Phase::Preamble(..) => ended(SessionEnd::BadPeer),
        }
    }

    /// Seals `OFFER`; see [`SenderMachine::offer`].
    pub fn offer(&mut self, offer: Offer) -> Result<Vec<u8>, UsageError> {
        self.send(|m| m.offer(offer))
    }

    /// Seals the next `DATA` into `wire`, replacing its content; see
    /// [`SenderMachine::data`]. Reusing `wire` and the session's plaintext
    /// buffer keeps the chunk loop free of per-chunk allocations.
    pub fn data(&mut self, chunk: &[u8], wire: &mut Vec<u8>) -> Result<(), UsageError> {
        let Phase::Sealed(t, machine) = &mut self.phase else {
            return Err(UsageError("session not established"));
        };
        machine.next_data(chunk.len())?;
        self.plain.clear();
        self.plain.push(FrameType::Data.byte());
        self.plain.extend_from_slice(chunk);
        t.seal_into(&self.plain, wire).map_err(|e| UsageError(e.0))
    }

    /// Seals `DIGEST`; see [`SenderMachine::digest`].
    pub fn digest(&mut self, hash: [u8; 32]) -> Result<Vec<u8>, UsageError> {
        self.send(|m| m.digest(hash))
    }

    /// Seals `ABORT`; see [`SenderMachine::abort`].
    pub fn abort(&mut self, disposition: Disposition) -> Result<Vec<u8>, UsageError> {
        self.send(|m| m.abort(disposition))
    }

    /// Seals `CLOSE`; see [`SenderMachine::close`].
    pub fn close(&mut self) -> Result<Vec<u8>, UsageError> {
        self.send(SenderMachine::close)
    }

    /// The deadline from [`Self::deadline`] expired.
    pub fn deadline_expired(&mut self) -> Vec<SenderOutput> {
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Sealed(t, mut machine) => {
                let actions = machine.deadline_expired();
                self.sealed(t, machine, actions)
            }
            Phase::Closed => Vec::new(),
            _ => ended(SessionEnd::TimedOut(DeadlineKind::Welcome)),
        }
    }

    /// The connection closed.
    pub fn connection_lost(&mut self) -> Vec<SenderOutput> {
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Sealed(t, mut machine) => {
                let actions = machine.connection_lost();
                self.sealed(t, machine, actions)
            }
            Phase::Closed => Vec::new(),
            _ => ended(SessionEnd::Lost),
        }
    }

    fn send(
        &mut self,
        build: impl FnOnce(&mut SenderMachine) -> Result<Frame, UsageError>,
    ) -> Result<Vec<u8>, UsageError> {
        let Phase::Sealed(t, machine) = &mut self.phase else {
            return Err(UsageError("session not established"));
        };
        let frame = build(machine)?;
        let plaintext = frame.encode().map_err(|e| UsageError(e.0))?;
        t.seal(&plaintext).map_err(|e| UsageError(e.0))
    }

    fn sealed(
        &mut self,
        mut t: Box<Transport>,
        machine: SenderMachine,
        actions: Vec<SenderAction>,
    ) -> Vec<SenderOutput> {
        let mut out = Vec::with_capacity(actions.len());
        for action in actions {
            match action {
                SenderAction::Send(frame) => {
                    let wire = frame.encode().ok().and_then(|p| t.seal(&p).ok());
                    if let Some(wire) = wire {
                        out.push(SenderOutput::Wire(wire));
                    }
                }
                other => out.push(SenderOutput::Act(other)),
            }
        }
        self.phase = Phase::Sealed(t, machine);
        out
    }
}

fn ended(end: SessionEnd) -> Vec<SenderOutput> {
    vec![SenderOutput::Act(SenderAction::Ended(end))]
}
