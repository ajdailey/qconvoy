//! The listener side of a connection: preamble, handshake and transport
//! encryption around [`ListenerMachine`].

use super::{Action, LandingFailure, ListenerConfig, ListenerMachine, ListenerState, OfferRecords};
use crate::deadline::{Deadline, DeadlineKind};
use crate::frame::Frame;
use crate::framing::refusal;
use crate::key::Psk;
use crate::noise::{Handshake, Role, Transport};
use crate::preamble::{Preamble, VersionRange, listener_preamble, parse_sender_preamble, prologue};
use crate::reason::Reason;

/// Work for the caller, carried out in the order returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListenerOutput {
    /// Write these bytes to the connection.
    Wire(Vec<u8>),
    /// Message 3 verified; call [`ListenerSession::admit`].
    Authenticated,
    /// A state machine action other than [`Action::Send`].
    Act(Action),
}

enum Phase {
    Preamble(Psk),
    Handshake(Box<Handshake>),
    Authenticated(Box<Transport>),
    Sealed(Box<Transport>, ListenerMachine),
    Closed,
}

/// One listener connection from accept to close.
pub struct ListenerSession {
    versions: VersionRange,
    config: ListenerConfig,
    phase: Phase,
}

impl ListenerSession {
    /// A session for a connection just accepted.
    pub fn new(psk: Psk, versions: VersionRange, config: ListenerConfig) -> ListenerSession {
        ListenerSession {
            versions,
            config,
            phase: Phase::Preamble(psk),
        }
    }

    /// The current state.
    pub fn state(&self) -> ListenerState {
        match &self.phase {
            Phase::Preamble(_) => ListenerState::Preamble,
            Phase::Handshake(_) | Phase::Authenticated(_) => ListenerState::Handshake,
            Phase::Sealed(_, machine) => machine.state(),
            Phase::Closed => ListenerState::Closed,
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
    pub fn on_preamble(&mut self, bytes: &Preamble) -> Vec<ListenerOutput> {
        let Phase::Preamble(psk) = std::mem::replace(&mut self.phase, Phase::Closed) else {
            return self.close_silently();
        };
        let Ok(sender) = parse_sender_preamble(bytes) else {
            return self.close_silently();
        };
        let (reply, selected) = listener_preamble(sender, self.versions);
        if selected.is_none() {
            return vec![ListenerOutput::Wire(reply.to_vec()), close()];
        }
        match Handshake::new(Role::Listener, &psk, &prologue(bytes, &reply)) {
            Ok(hs) => {
                self.phase = Phase::Handshake(Box::new(hs));
                vec![ListenerOutput::Wire(reply.to_vec())]
            }
            Err(_) => self.close_silently(),
        }
    }

    /// Handles a cleartext refusal from the sender, which only a listener may send.
    pub fn on_refusal(&mut self, _reason: u8) -> Vec<ListenerOutput> {
        self.fail(Reason::MalformedFrame)
    }

    /// Handles one Noise message: the bytes after a non-zero 2-byte length.
    pub fn on_message(&mut self, message: &[u8]) -> Vec<ListenerOutput> {
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Handshake(mut hs) => {
                if let Err(reason) = hs.read_message(message) {
                    return refuse(reason);
                }
                if hs.is_finished() {
                    return match hs.into_transport() {
                        Ok(t) => {
                            self.phase = Phase::Authenticated(Box::new(t));
                            vec![ListenerOutput::Authenticated]
                        }
                        Err(_) => self.close_silently(),
                    };
                }
                match hs.write_message() {
                    Ok(wire) => {
                        self.phase = Phase::Handshake(hs);
                        vec![ListenerOutput::Wire(wire)]
                    }
                    Err(_) => self.close_silently(),
                }
            }
            Phase::Sealed(mut t, mut machine) => {
                let actions = match t.open(message) {
                    Ok(plaintext) => machine.on_plaintext(&plaintext),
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
    pub fn admit(&mut self, slot_free: bool) -> Vec<ListenerOutput> {
        let Phase::Authenticated(t) = std::mem::replace(&mut self.phase, Phase::Closed) else {
            return Vec::new();
        };
        if !slot_free {
            self.phase = Phase::Authenticated(t);
            return self.fail(Reason::TooManySessions);
        }
        let (machine, actions) = ListenerMachine::start(self.config);
        self.sealed(t, machine, actions)
    }

    /// See [`ListenerMachine::resolve_offer`].
    pub fn resolve_offer(&mut self, records: &OfferRecords) -> Vec<ListenerOutput> {
        self.with_machine(|m| m.resolve_offer(records))
    }

    /// See [`ListenerMachine::landing_finished`].
    pub fn landing_finished(
        &mut self,
        outcome: Result<String, LandingFailure>,
    ) -> Vec<ListenerOutput> {
        self.with_machine(|m| m.landing_finished(outcome))
    }

    /// See [`ListenerMachine::staging_failed`].
    pub fn staging_failed(&mut self) -> Vec<ListenerOutput> {
        self.with_machine(ListenerMachine::staging_failed)
    }

    /// See [`ListenerMachine::displaced`].
    pub fn displaced(&mut self) -> Vec<ListenerOutput> {
        self.with_machine(ListenerMachine::displaced)
    }

    /// The listener is stopping: `SHUTTING_DOWN`, as a cleartext refusal
    /// during the handshake.
    pub fn shutting_down(&mut self) -> Vec<ListenerOutput> {
        self.fail(Reason::ShuttingDown)
    }

    /// The deadline from [`Self::deadline`] expired.
    pub fn deadline_expired(&mut self) -> Vec<ListenerOutput> {
        match self.phase {
            Phase::Sealed(..) => self.with_machine(ListenerMachine::deadline_expired),
            Phase::Authenticated(_) => Vec::new(),
            _ => self.fail(Reason::Timeout),
        }
    }

    /// The connection closed.
    pub fn connection_lost(&mut self) -> Vec<ListenerOutput> {
        match self.phase {
            Phase::Sealed(..) => self.with_machine(ListenerMachine::connection_lost),
            Phase::Closed => Vec::new(),
            _ => self.close_silently(),
        }
    }

    fn with_machine(
        &mut self,
        f: impl FnOnce(&mut ListenerMachine) -> Vec<Action>,
    ) -> Vec<ListenerOutput> {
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

    /// Ends the session with `reason`: no reply before the listener preamble,
    /// a cleartext refusal during the handshake, `ERROR` once sealed.
    fn fail(&mut self, reason: Reason) -> Vec<ListenerOutput> {
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Preamble(_) | Phase::Closed => self.close_silently(),
            Phase::Handshake(_) => refuse(reason),
            Phase::Authenticated(mut t) => {
                let error = Frame::Error {
                    reason: reason.into(),
                    text: Vec::new(),
                };
                let mut out: Vec<ListenerOutput> = seal(&mut t, &error).into_iter().collect();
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
        machine: ListenerMachine,
        actions: Vec<Action>,
    ) -> Vec<ListenerOutput> {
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
                other => out.push(ListenerOutput::Act(other)),
            }
        }
        self.phase = Phase::Sealed(t, machine);
        out
    }

    fn close_silently(&mut self) -> Vec<ListenerOutput> {
        self.phase = Phase::Closed;
        vec![close()]
    }
}

fn close() -> ListenerOutput {
    ListenerOutput::Act(Action::Close)
}

fn refuse(reason: Reason) -> Vec<ListenerOutput> {
    vec![ListenerOutput::Wire(refusal(reason).to_vec()), close()]
}

fn seal(t: &mut Transport, frame: &Frame) -> Option<ListenerOutput> {
    let plaintext = frame.encode().ok()?;
    t.seal(&plaintext).ok().map(ListenerOutput::Wire)
}
