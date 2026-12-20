//! Admission at accept: the pending list of connections whose first flight
//! has not arrived, the admission block check and the replay cache. Owned by
//! the accept thread; no thread starts for a connection until it is admitted.

use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use qconvoy_proto::admission::{
    AdmissionKey, FIRST_FLIGHT_LEN, FirstFlight, NotAdmitted, Tag, WINDOW_MS,
};
use qconvoy_proto::deadline::FIRST_FLIGHT;
use qconvoy_proto::key::Psk;
use qconvoy_proto::preamble::{Preamble, SUPPORTED};

use super::describe;

/// Connections waiting for their first flight; a new one past this evicts
/// the oldest.
pub const MAX_PENDING: usize = 256;

/// Time between reads of the pending connections while any is waiting.
pub(crate) const PENDING_POLL: Duration = Duration::from_millis(10);

/// Admitted tags kept for the replay check. Past it, with every entry still
/// in its window, a connection is closed with no reply.
pub const MAX_REPLAY: usize = 65_536;

/// A connection whose block verified, for a session thread.
pub(crate) struct Admitted {
    pub stream: TcpStream,
    pub peer: SocketAddr,
    pub preamble: Preamble,
    pub accepted: Instant,
}

/// The result of one connection's admission.
pub(crate) enum Event {
    Admitted(Admitted),
    /// Closed, after a refusing receiver preamble when the cause has one.
    Closed {
        peer: SocketAddr,
        cause: String,
    },
}

struct Pending {
    stream: TcpStream,
    peer: SocketAddr,
    accepted: Instant,
    flight: FirstFlight,
    read: usize,
}

enum Fill {
    Complete,
    Waiting,
    Closed,
}

impl Pending {
    /// Reads what has arrived of the first flight, without blocking.
    fn fill(&mut self) -> Fill {
        loop {
            let Some(rest) = self.flight.get_mut(self.read..) else {
                return Fill::Complete;
            };
            if rest.is_empty() {
                return Fill::Complete;
            }
            match (&self.stream).read(rest) {
                Ok(0) => return Fill::Closed,
                Ok(n) => self.read = self.read.saturating_add(n),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Fill::Waiting,
                Err(_) => return Fill::Closed,
            }
        }
    }
}

/// Admitted tags with the receiver time at which each leaves the window.
struct ReplayCache {
    until: HashMap<Tag, u64>,
    max: usize,
}

enum Replay {
    Fresh,
    Seen,
    Full,
}

impl ReplayCache {
    /// Records `tag` of a block timed `time_ms`, checked at `now_ms`.
    fn insert(&mut self, tag: Tag, time_ms: u64, now_ms: u64) -> Replay {
        if self.until.get(&tag).is_some_and(|&u| u >= now_ms) {
            return Replay::Seen;
        }
        if self.until.len() >= self.max {
            self.until.retain(|_, u| *u >= now_ms);
        }
        if self.until.len() >= self.max {
            return Replay::Full;
        }
        self.until.insert(tag, time_ms.saturating_add(WINDOW_MS));
        Replay::Fresh
    }
}

/// The accept thread's admission state.
pub(crate) struct Gate {
    key: AdmissionKey,
    pending: VecDeque<Pending>,
    replay: ReplayCache,
    max_pending: usize,
}

impl Gate {
    pub fn new(psk: &Psk) -> Gate {
        Gate::with_limits(psk, MAX_PENDING, MAX_REPLAY)
    }

    pub fn with_limits(psk: &Psk, max_pending: usize, max_replay: usize) -> Gate {
        Gate {
            key: AdmissionKey::new(psk),
            pending: VecDeque::new(),
            replay: ReplayCache {
                until: HashMap::new(),
                max: max_replay,
            },
            max_pending,
        }
    }

    /// True while a connection waits for its first flight.
    pub fn waiting(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Takes a connection just accepted at `now`, with the receiver clock at
    /// `now_ms`. Its event is pushed to `out` once known.
    pub fn accept(
        &mut self,
        stream: TcpStream,
        peer: SocketAddr,
        now: Instant,
        now_ms: u64,
        out: &mut Vec<Event>,
    ) {
        // Linux does not pass the listener's mode to an accepted socket.
        if stream.set_nonblocking(true).is_err() {
            out.push(Event::Closed {
                peer,
                cause: "socket setup failed".into(),
            });
            return;
        }
        let pending = Pending {
            stream,
            peer,
            accepted: now,
            flight: [0; FIRST_FLIGHT_LEN],
            read: 0,
        };
        self.step(pending, now, now_ms, out);
        if self.pending.len() > self.max_pending
            && let Some(old) = self.pending.pop_front()
        {
            out.push(Event::Closed {
                peer: old.peer,
                cause: describe::pending_full(self.max_pending),
            });
        }
    }

    /// Reads every waiting connection once; closes those past [`FIRST_FLIGHT`].
    pub fn poll(&mut self, now: Instant, now_ms: u64, out: &mut Vec<Event>) {
        for p in std::mem::take(&mut self.pending) {
            self.step(p, now, now_ms, out);
        }
    }

    fn step(&mut self, mut p: Pending, now: Instant, now_ms: u64, out: &mut Vec<Event>) {
        match p.fill() {
            Fill::Complete => out.push(self.judge(p, now_ms)),
            Fill::Closed => out.push(Event::Closed {
                peer: p.peer,
                cause: "connection closed".into(),
            }),
            Fill::Waiting if now.saturating_duration_since(p.accepted) >= FIRST_FLIGHT => {
                out.push(Event::Closed {
                    peer: p.peer,
                    cause: describe::first_flight_late(),
                });
            }
            Fill::Waiting => self.pending.push_back(p),
        }
    }

    fn judge(&mut self, p: Pending, now_ms: u64) -> Event {
        let refused = match self.key.check(&p.flight, now_ms, SUPPORTED) {
            Ok(a) => match self.replay.insert(a.tag, a.time_ms, now_ms) {
                Replay::Fresh => {
                    return Event::Admitted(Admitted {
                        stream: p.stream,
                        peer: p.peer,
                        preamble: a.preamble,
                        accepted: p.accepted,
                    });
                }
                Replay::Seen => (NotAdmitted::WrongKey, describe::replayed()),
                Replay::Full => {
                    return Event::Closed {
                        peer: p.peer,
                        cause: describe::replay_full(self.replay.max),
                    };
                }
            },
            Err(e) => (e, describe::not_admitted(e)),
        };
        let (not, cause) = refused;
        if let Some(reply) = not.reply(SUPPORTED) {
            // Eight bytes fit a fresh socket's send buffer; nothing more is sent.
            let _ = (&p.stream).write(&reply);
            let _ = p.stream.shutdown(Shutdown::Write);
        }
        Event::Closed {
            peer: p.peer,
            cause,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use qconvoy_proto::preamble::sender_preamble;

    use super::*;

    const NOW: u64 = 1_795_824_000_000;

    fn psk() -> Psk {
        Psk::from_bytes([3; 32])
    }

    fn flight(psk: &Psk, time: u64, nonce: u8) -> FirstFlight {
        AdmissionKey::new(psk).first_flight(&sender_preamble(SUPPORTED), time, &[nonce; 8])
    }

    struct Rig {
        listener: TcpListener,
        gate: Gate,
        out: Vec<Event>,
    }

    impl Rig {
        fn new(max_pending: usize, max_replay: usize) -> Rig {
            Rig {
                listener: TcpListener::bind("127.0.0.1:0").unwrap(),
                gate: Gate::with_limits(&psk(), max_pending, max_replay),
                out: Vec::new(),
            }
        }

        /// A client that has written `bytes`, accepted at `now`.
        fn connect(&mut self, bytes: &[u8], now: Instant) -> TcpStream {
            let mut client = TcpStream::connect(self.listener.local_addr().unwrap()).unwrap();
            client.write_all(bytes).unwrap();
            let (server, peer) = self.listener.accept().unwrap();
            if !bytes.is_empty() {
                // The bytes reach the server before the gate reads.
                std::thread::sleep(Duration::from_millis(20));
            }
            self.gate.accept(server, peer, now, NOW, &mut self.out);
            client
        }

        fn causes(&mut self) -> Vec<String> {
            self.out
                .drain(..)
                .map(|e| match e {
                    Event::Admitted(_) => "admitted".into(),
                    Event::Closed { cause, .. } => cause,
                })
                .collect()
        }
    }

    fn reply(client: &mut TcpStream) -> Vec<u8> {
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut got = Vec::new();
        let _ = client.read_to_end(&mut got);
        got
    }

    #[test]
    fn a_valid_flight_is_admitted_and_its_replay_refused_auth_failed() {
        let mut r = Rig::new(4, 4);
        let now = Instant::now();
        let f = flight(&psk(), NOW, 1);
        let _a = r.connect(&f, now);
        assert_eq!(r.causes(), ["admitted"]);
        let mut again = r.connect(&f, now);
        assert_eq!(
            r.causes(),
            ["a copy of an earlier connection's first message (AUTH_FAILED)"]
        );
        assert_eq!(reply(&mut again), b"QCVY\x00\x02\x01\x01");
    }

    #[test]
    fn a_wrong_key_and_a_skewed_clock_get_their_reasons() {
        let mut r = Rig::new(4, 4);
        let now = Instant::now();
        let mut wrong = r.connect(&flight(&Psk::from_bytes([9; 32]), NOW, 1), now);
        let mut ahead = r.connect(&flight(&psk(), NOW + WINDOW_MS + 1, 2), now);
        let mut behind = r.connect(&flight(&psk(), NOW - WINDOW_MS - 1, 3), now);
        let skew = "this computer's clock and the sender's differ by more than 10 minutes \
                    (CLOCK_SKEW)";
        assert_eq!(
            r.causes(),
            ["the sender holds a different key (AUTH_FAILED)", skew, skew]
        );
        assert_eq!(reply(&mut wrong), b"QCVY\x00\x02\x01\x01");
        assert_eq!(reply(&mut ahead), b"QCVY\x00\x03\x01\x01");
        assert_eq!(reply(&mut behind), b"QCVY\x00\x03\x01\x01");
    }

    #[test]
    fn a_silent_connection_waits_and_is_closed_at_the_deadline_without_a_reply() {
        let mut r = Rig::new(4, 4);
        let t0 = Instant::now();
        let mut silent = r.connect(b"", t0);
        assert!(r.causes().is_empty() && r.gate.waiting());
        r.gate.poll(t0 + FIRST_FLIGHT / 2, NOW, &mut r.out);
        assert!(r.causes().is_empty() && r.gate.waiting());
        r.gate.poll(t0 + FIRST_FLIGHT, NOW, &mut r.out);
        assert_eq!(r.causes(), [describe::first_flight_late()]);
        assert!(!r.gate.waiting());
        drop(r);
        assert_eq!(reply(&mut silent), b"");
    }

    #[test]
    fn a_flight_in_two_parts_is_admitted_from_the_pending_list() {
        let mut r = Rig::new(4, 4);
        let t0 = Instant::now();
        let f = flight(&psk(), NOW, 1);
        let mut client = r.connect(&f[..20], t0);
        assert!(r.causes().is_empty());
        client.write_all(&f[20..]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        r.gate.poll(t0, NOW, &mut r.out);
        assert_eq!(r.causes(), ["admitted"]);
    }

    #[test]
    fn the_full_pending_list_evicts_its_oldest() {
        let mut r = Rig::new(MAX_PENDING, 4);
        let t0 = Instant::now();
        let held: Vec<TcpStream> = (0..=MAX_PENDING).map(|_| r.connect(b"QCVY", t0)).collect();
        let out = std::mem::take(&mut r.out);
        assert_eq!(out.len(), 1, "one eviction");
        let Event::Closed { peer, cause } = &out[0] else {
            panic!("evicted")
        };
        assert_eq!(*cause, describe::pending_full(MAX_PENDING));
        assert_eq!(*peer, held[0].local_addr().unwrap(), "the oldest");
        assert_eq!(r.gate.pending.len(), MAX_PENDING);
    }

    #[test]
    fn a_full_replay_cache_closes_until_an_entry_leaves_the_window() {
        let mut r = Rig::new(4, 1);
        let now = Instant::now();
        let _a = r.connect(&flight(&psk(), NOW, 1), now);
        let _b = r.connect(&flight(&psk(), NOW, 2), now);
        assert_eq!(
            r.causes(),
            ["admitted".to_string(), describe::replay_full(1)]
        );
        let mut cache = ReplayCache {
            until: HashMap::new(),
            max: 1,
        };
        assert!(matches!(cache.insert([1; 16], NOW, NOW), Replay::Fresh));
        assert!(matches!(
            cache.insert([1; 16], NOW, NOW + WINDOW_MS),
            Replay::Seen
        ));
        assert!(matches!(
            cache.insert([2; 16], NOW, NOW + WINDOW_MS),
            Replay::Full
        ));
        let later = NOW + WINDOW_MS + 1;
        assert!(matches!(cache.insert([2; 16], later, later), Replay::Fresh));
        assert!(matches!(cache.insert([1; 16], NOW, later), Replay::Full));
    }
}
