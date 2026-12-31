//! A sender driven frame by frame, and raw admission first flights.

use std::io::{self, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

use qconvoy_core::wire::{Conn, Input};
use qconvoy_proto::admission::{AdmissionKey, FirstFlight};
use qconvoy_proto::frame::{Disposition, Offer};
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;
use qconvoy_proto::preamble::{Preamble, SUPPORTED};
use qconvoy_proto::sender::{SenderAction, SenderOutput, SenderSession, SessionEnd};

/// The first flight a sender holding `psk` writes for `pre`, timed now.
pub fn first_flight(psk: &Psk, pre: &Preamble) -> FirstFlight {
    let nonce = qconvoy_core::clock::nonce().unwrap();
    AdmissionKey::new(psk).first_flight(pre, qconvoy_core::clock::now_ms(), &nonce)
}

/// A connection that has sent a valid first flight for `psk` and so holds
/// a handshake slot until it is dropped or its deadline passes.
pub fn admitted_connection(addr: SocketAddr, psk: &Psk) -> TcpStream {
    let mut s = TcpStream::connect(addr).unwrap();
    s.write_all(&first_flight(
        psk,
        &qconvoy_proto::preamble::sender_preamble(SUPPORTED),
    ))
    .unwrap();
    s
}

/// A sender driven frame by frame, for displacement and staging tests.
pub struct Raw {
    conn: Conn,
    /// This end's address, the peer address the receiver logs.
    pub local: SocketAddr,
    pub s: SenderSession,
    pub accepted: Option<u64>,
    pub ended: Option<SessionEnd>,
    pub outcome: Option<qconvoy_proto::sender::Outcome>,
}

impl Raw {
    pub fn connect(addr: SocketAddr, key: Psk) -> Raw {
        let stream = TcpStream::connect(addr).unwrap();
        let local = stream.local_addr().unwrap();
        let conn = Conn::new(stream).unwrap();
        let key_copy = key.clone();
        let (s, pre) = SenderSession::new(key, SUPPORTED);
        let mut raw = Raw {
            conn,
            local,
            s,
            accepted: None,
            ended: None,
            outcome: None,
        };
        raw.conn.write(&first_flight(&key_copy, &pre)).unwrap();
        let pre = loop {
            if let Some(p) = raw.conn.poll_preamble().unwrap() {
                break p;
            }
        };
        let out = raw.s.on_preamble(&pre);
        raw.apply(out);
        let end = Instant::now() + Duration::from_secs(10);
        while raw
            .s
            .machine()
            .is_none_or(|m| m.state() != qconvoy_proto::sender::SenderState::Idle)
        {
            assert!(Instant::now() < end, "no WELCOME");
            raw.poll();
        }
        raw
    }

    fn apply(&mut self, out: Vec<SenderOutput>) {
        for o in out {
            match o {
                SenderOutput::Wire(w) => {
                    let _ = self.conn.write(&w);
                }
                SenderOutput::Act(SenderAction::Accepted { first_chunk }) => {
                    self.accepted = Some(first_chunk)
                }
                SenderOutput::Act(SenderAction::Ended(e)) => self.ended = Some(e),
                SenderOutput::Act(SenderAction::Outcome(o)) => self.outcome = Some(o),
                SenderOutput::Act(_) => {}
            }
        }
    }

    pub fn poll(&mut self) {
        let out = match self.conn.poll_input() {
            Ok(None) => return,
            Ok(Some(Input::Message(m))) => self.s.on_message(m),
            Ok(Some(Input::Refusal(r))) => self.s.on_refusal(r),
            Err(_) => self.s.connection_lost(),
        };
        self.apply(out);
    }

    /// Offers and waits for `ACCEPT`; returns the first chunk.
    pub fn offer(&mut self, id: MessageId, size: u64, name: &str) -> u64 {
        self.try_offer(id, size, name).unwrap()
    }

    /// Offers and waits for the reply: the first chunk, or the outcome of a
    /// refusal.
    pub fn try_offer(
        &mut self,
        id: MessageId,
        size: u64,
        name: &str,
    ) -> Result<u64, qconvoy_proto::sender::Outcome> {
        self.send_offer(id, size, name);
        let end = Instant::now() + Duration::from_secs(10);
        while self.accepted.is_none() && self.outcome.is_none() {
            assert!(Instant::now() < end && self.ended.is_none(), "no reply");
            self.poll();
        }
        self.accepted
            .take()
            .ok_or_else(|| self.outcome.take().unwrap())
    }

    /// Sends `OFFER` without waiting for the reply.
    pub fn send_offer(&mut self, id: MessageId, size: u64, name: &str) {
        let wire = self
            .s
            .offer(Offer {
                id,
                size,
                name: name.as_bytes().to_vec(),
                extras: Vec::new(),
            })
            .unwrap();
        self.conn.write(&wire).unwrap();
    }

    /// Sends `ABORT`.
    pub fn abort(&mut self, disposition: Disposition) {
        let wire = self.s.abort(disposition).unwrap();
        self.conn.write(&wire).unwrap();
    }

    /// Sends chunk bytes read from `file` for chunks `from..to`. Stops at the
    /// first write that fails, as it does once the receiver closed the session,
    /// and returns its error; `DIGEST` is then not due.
    pub fn send_chunks(&mut self, file: &Path, from: u64, to: u64) -> io::Result<()> {
        let bytes = std::fs::read(file).unwrap();
        let size = bytes.len() as u64;
        let mut wire = Vec::new();
        for i in from..to {
            let len = qconvoy_proto::limits::chunk_len(size, i).unwrap();
            let start = (i * qconvoy_proto::limits::CHUNK_SIZE) as usize;
            self.s.data(&bytes[start..start + len], &mut wire).unwrap();
            self.conn.write(&wire)?;
        }
        Ok(())
    }

    /// Sends `DIGEST` and waits up to `limit` for the outcome: `None` when the
    /// session ended without one or `limit` passed, an error when the write
    /// failed.
    pub fn digest(
        &mut self,
        hash: [u8; 32],
        limit: Duration,
    ) -> io::Result<Option<qconvoy_proto::sender::Outcome>> {
        let wire = self.s.digest(hash).unwrap();
        self.conn.write(&wire)?;
        let end = Instant::now() + limit;
        while self.outcome.is_none() && self.ended.is_none() && Instant::now() < end {
            self.poll();
        }
        Ok(self.outcome.take())
    }

    /// Reads until the session ends, for up to `limit`.
    pub fn wait_end(&mut self, limit: Duration) -> Option<SessionEnd> {
        let end = Instant::now() + limit;
        while self.ended.is_none() && Instant::now() < end {
            self.poll();
        }
        self.ended
    }
}
