//! The receiver side of a connection: preamble, handshake and transport
//! encryption around [`ReceiverMachine`].

use super::{Action, LandingFailure, OfferRecords, ReceiverConfig, ReceiverMachine, ReceiverState};
use crate::deadline::{Deadline, DeadlineKind};
use crate::frame::Frame;
use crate::framing::refusal;
use crate::key::Psk;
use crate::noise::{Handshake, Role, Transport};
use crate::preamble::{Preamble, VersionRange, parse_sender_preamble, prologue, receiver_preamble};
use crate::reason::Reason;

/// Work for the caller, carried out in the order returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReceiverOutput {
    /// Write these bytes to the connection.
    Wire(Vec<u8>),
    /// Message 3 verified; call [`ReceiverSession::admit`].
    Authenticated,
    /// A state machine action other than [`Action::Send`].
    Act(Action),
}

enum Phase {
    Preamble(Psk),
    Handshake(Box<Handshake>),
    Authenticated(Box<Transport>),
    Sealed(Box<Transport>, ReceiverMachine),
    Closed,
}

/// One receiver connection from accept to close.
pub struct ReceiverSession {
    versions: VersionRange,
    config: ReceiverConfig,
    phase: Phase,
    /// The plaintext of the frame being opened, reused across frames.
    plain: Vec<u8>,
}

impl ReceiverSession {
    /// A session for a connection just accepted.
    pub fn new(psk: Psk, versions: VersionRange, config: ReceiverConfig) -> ReceiverSession {
        ReceiverSession {
            versions,
            config,
            phase: Phase::Preamble(psk),
            plain: Vec::new(),
        }
    }

    /// The current state.
    pub fn state(&self) -> ReceiverState {
        match &self.phase {
            Phase::Preamble(_) => ReceiverState::Preamble,
            Phase::Handshake(_) | Phase::Authenticated(_) => ReceiverState::Handshake,
            Phase::Sealed(_, machine) => machine.state(),
            Phase::Closed => ReceiverState::Closed,
        }
    }

    /// The deadline running. Before the handshake ends it is measured from accept.
    pub fn deadline(&self) -> Option<Deadline> {
        match &self.phase {
            Phase::Preamble(_) | Phase::Handshake(_) => {
                Some(Deadline::new(DeadlineKind::Handshake, 0))
            }
            Phase::Sealed(_, machine) => machine.deadline(),
            Phase::Authenticated(_) | Phase::Closed => None,
        }
    }

    /// Handles the 8-byte sender preamble.
    pub fn on_preamble(&mut self, bytes: &Preamble) -> Vec<ReceiverOutput> {
        let Phase::Preamble(psk) = std::mem::replace(&mut self.phase, Phase::Closed) else {
            return self.close_silently();
        };
        let Ok(sender) = parse_sender_preamble(bytes) else {
            return self.close_silently();
        };
        let (reply, selected) = receiver_preamble(sender, self.versions);
        if selected.is_none() {
            return vec![ReceiverOutput::Wire(reply.to_vec()), close()];
        }
        match Handshake::new(Role::Receiver, &psk, &prologue(bytes, &reply)) {
            Ok(hs) => {
                self.phase = Phase::Handshake(Box::new(hs));
                vec![ReceiverOutput::Wire(reply.to_vec())]
            }
            Err(_) => self.close_silently(),
        }
    }

    /// Handles a cleartext refusal from the sender, which only a receiver may send.
    pub fn on_refusal(&mut self, _reason: u8) -> Vec<ReceiverOutput> {
        self.fail(Reason::MalformedFrame)
    }

    /// Handles one Noise message: the bytes after a non-zero 2-byte length.
    pub fn on_message(&mut self, message: &[u8]) -> Vec<ReceiverOutput> {
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Handshake(mut hs) => {
                if let Err(reason) = hs.read_message(message) {
                    return refuse(reason);
                }
                if hs.is_finished() {
                    return match hs.into_transport() {
                        Ok(t) => {
                            self.phase = Phase::Authenticated(Box::new(t));
                            vec![ReceiverOutput::Authenticated]
                        }
                        Err(_) => self.close_silently(),
                    };
                }
                match hs.write_message() {
                    Ok(wire) => {
                        self.phase = Phase::Handshake(hs);
                        vec![ReceiverOutput::Wire(wire)]
                    }
                    Err(_) => self.close_silently(),
                }
            }
            Phase::Sealed(mut t, mut machine) => {
                let actions = match t.open_into(message, &mut self.plain) {
                    Ok(()) => machine.on_plaintext(&self.plain),
                    Err(_) => machine.connection_lost(),
                };
                self.sealed(t, machine, actions)
            }
            phase => {
                self.phase = phase;
                self.fail(Reason::UnexpectedFrame)
            }
        }
    }

    /// Admits an authenticated session: `WELCOME` when a session slot is free,
    /// otherwise `ERROR` `TOO_MANY_SESSIONS`.
    pub fn admit(&mut self, slot_free: bool) -> Vec<ReceiverOutput> {
        let Phase::Authenticated(t) = std::mem::replace(&mut self.phase, Phase::Closed) else {
            return Vec::new();
        };
        if !slot_free {
            self.phase = Phase::Authenticated(t);
            return self.fail(Reason::TooManySessions);
        }
        let (machine, actions) = ReceiverMachine::start(self.config);
        self.sealed(t, machine, actions)
    }

    /// See [`ReceiverMachine::offer_remaining`]; `None` outside the sealed phase.
    pub fn offer_remaining(&self, records: &OfferRecords) -> Option<u64> {
        match &self.phase {
            Phase::Sealed(_, machine) => machine.offer_remaining(records),
            _ => None,
        }
    }

    /// See [`ReceiverMachine::resolve_offer`].
    pub fn resolve_offer(&mut self, records: &OfferRecords) -> Vec<ReceiverOutput> {
        self.with_machine(|m| m.resolve_offer(records))
    }

    /// See [`ReceiverMachine::landing_finished`].
    pub fn landing_finished(
        &mut self,
        outcome: Result<String, LandingFailure>,
    ) -> Vec<ReceiverOutput> {
        self.with_machine(|m| m.landing_finished(outcome))
    }

    /// See [`ReceiverMachine::staging_failed`].
    pub fn staging_failed(&mut self) -> Vec<ReceiverOutput> {
        self.with_machine(ReceiverMachine::staging_failed)
    }

    /// See [`ReceiverMachine::displaced`].
    pub fn displaced(&mut self) -> Vec<ReceiverOutput> {
        self.with_machine(ReceiverMachine::displaced)
    }

    /// The receiver is stopping: `SHUTTING_DOWN`, as a cleartext refusal
    /// during the handshake.
    pub fn shutting_down(&mut self) -> Vec<ReceiverOutput> {
        self.fail(Reason::ShuttingDown)
    }

    /// The deadline from [`Self::deadline`] expired.
    pub fn deadline_expired(&mut self) -> Vec<ReceiverOutput> {
        match self.phase {
            Phase::Sealed(..) => self.with_machine(ReceiverMachine::deadline_expired),
            Phase::Authenticated(_) => Vec::new(),
            _ => self.fail(Reason::Timeout),
        }
    }

    /// The connection closed.
    pub fn connection_lost(&mut self) -> Vec<ReceiverOutput> {
        match self.phase {
            Phase::Sealed(..) => self.with_machine(ReceiverMachine::connection_lost),
            Phase::Closed => Vec::new(),
            _ => self.close_silently(),
        }
    }

    fn with_machine(
        &mut self,
        f: impl FnOnce(&mut ReceiverMachine) -> Vec<Action>,
    ) -> Vec<ReceiverOutput> {
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Sealed(t, mut machine) => {
                let actions = f(&mut machine);
                self.sealed(t, machine, actions)
            }
            phase => {
                self.phase = phase;
                Vec::new()
            }
        }
    }

    /// Ends the session with `reason`: no reply before the receiver preamble,
    /// a cleartext refusal during the handshake, `ERROR` once sealed.
    fn fail(&mut self, reason: Reason) -> Vec<ReceiverOutput> {
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Preamble(_) | Phase::Closed => self.close_silently(),
            Phase::Handshake(_) => refuse(reason),
            Phase::Authenticated(mut t) => {
                let error = Frame::Error {
                    reason: reason.into(),
                    text: Vec::new(),
                };
                let mut out: Vec<ReceiverOutput> = seal(&mut t, &error).into_iter().collect();
                out.push(close());
                out
            }
            Phase::Sealed(t, mut machine) => {
                let actions = machine.fail(reason);
                self.sealed(t, machine, actions)
            }
        }
    }

    fn sealed(
        &mut self,
        mut t: Box<Transport>,
        machine: ReceiverMachine,
        actions: Vec<Action>,
    ) -> Vec<ReceiverOutput> {
        let mut out = Vec::with_capacity(actions.len());
        for action in actions {
            match action {
                Action::Send(frame) => match seal(&mut t, &frame) {
                    Some(wire) => out.push(wire),
                    None => {
                        out.push(close());
                        return out;
                    }
                },
                other => out.push(ReceiverOutput::Act(other)),
            }
        }
        self.phase = Phase::Sealed(t, machine);
        out
    }

    fn close_silently(&mut self) -> Vec<ReceiverOutput> {
        self.phase = Phase::Closed;
        vec![close()]
    }
}

fn close() -> ReceiverOutput {
    ReceiverOutput::Act(Action::Close)
}

fn refuse(reason: Reason) -> Vec<ReceiverOutput> {
    vec![ReceiverOutput::Wire(refusal(reason).to_vec()), close()]
}

fn seal(t: &mut Transport, frame: &Frame) -> Option<ReceiverOutput> {
    let plaintext = frame.encode().ok()?;
    t.seal(&plaintext).ok().map(ReceiverOutput::Wire)
}
