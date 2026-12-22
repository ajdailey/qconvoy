//! A fake receiver that runs the real receiver session up to a chosen point
//! and then stops answering, for senders left without an outcome.

use std::collections::VecDeque;
use std::io::Read;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use qconvoy_core::wire::{Conn, Input};
use qconvoy_proto::admission::FIRST_FLIGHT_LEN;
use qconvoy_proto::key::Psk;
use qconvoy_proto::preamble::SUPPORTED;
use qconvoy_proto::receiver::{
    Action, Elsewhere, OfferRecords, ReceiverConfig, ReceiverOutput, ReceiverSession,
};

/// Where a connection stops answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopAt {
    /// After `DIGEST`: no outcome, the connection stays open and its input
    /// is read and dropped.
    HangAfterDigest,
    /// After `DIGEST`: the connection closes with no outcome.
    CloseAfterDigest,
    /// At `OFFER`: no `ACCEPT`, the connection stays open.
    HangAtOffer,
}

/// Counts of what the fake receiver read, across its connections.
#[derive(Default)]
struct Counts {
    offers: AtomicUsize,
    digests: AtomicUsize,
    /// Connections whose sender closed the socket while the fake waited.
    closed_by_sender: AtomicUsize,
}

/// Accepts connections one at a time; connection `n` follows `plan[n]`, or
/// the last entry once the plan runs out.
pub struct Silent {
    pub addr: SocketAddr,
    counts: Arc<Counts>,
    stop: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl Silent {
    pub fn start(psk: Psk, plan: &[StopAt]) -> Silent {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let addr = socket.local_addr().unwrap();
        let counts = Arc::new(Counts::default());
        let stop = Arc::new(AtomicBool::new(false));
        let error = Arc::new(Mutex::new(None));
        let (c, s, e) = (Arc::clone(&counts), Arc::clone(&stop), Arc::clone(&error));
        let plan = plan.to_vec();
        let thread = std::thread::spawn(move || {
            let mut n = 0usize;
            while !s.load(Ordering::SeqCst) {
                let stream = match socket.accept() {
                    Ok((stream, _)) => stream,
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    Err(err) => {
                        e.lock().unwrap().get_or_insert(format!("accept: {err}"));
                        continue;
                    }
                };
                let at = plan.get(n).or(plan.last()).copied();
                n += 1;
                let Some(at) = at else { continue };
                if let Err(err) = serve(stream, &psk, at, &c, &s) {
                    e.lock()
                        .unwrap()
                        .get_or_insert(format!("connection {n}: {err}"));
                }
            }
        });
        Silent {
            addr,
            counts,
            stop,
            error,
            thread: Some(thread),
        }
    }

    /// `OFFER`s read.
    pub fn offers(&self) -> usize {
        self.counts.offers.load(Ordering::SeqCst)
    }

    /// `DIGEST`s read.
    pub fn digests(&self) -> usize {
        self.counts.digests.load(Ordering::SeqCst)
    }

    /// Connections the sender closed while the fake held them open.
    pub fn closed_by_sender(&self) -> usize {
        self.counts.closed_by_sender.load(Ordering::SeqCst)
    }

    /// The first failure on the fake's thread.
    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }
}

impl Drop for Silent {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

const CONFIG: ReceiverConfig = ReceiverConfig {
    max_file_size: 0,
    resume_retention_secs: 86_400,
};

/// Runs one connection to `at`. Chunks are read and dropped.
fn serve(
    mut stream: TcpStream,
    psk: &Psk,
    at: StopAt,
    counts: &Counts,
    stop: &AtomicBool,
) -> Result<(), String> {
    stream.set_nonblocking(false).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let mut flight = [0u8; FIRST_FLIGHT_LEN];
    stream
        .read_exact(&mut flight)
        .map_err(|e| format!("first flight: {e}"))?;
    let mut conn = Conn::new(stream).map_err(|e| e.to_string())?;
    let mut session = ReceiverSession::new(psk.clone(), SUPPORTED, CONFIG);
    let pre = flight.first_chunk::<8>().copied().unwrap_or_default();
    let mut todo: VecDeque<ReceiverOutput> = session.on_preamble(&pre).into();
    while !stop.load(Ordering::SeqCst) {
        while let Some(out) = todo.pop_front() {
            match out {
                ReceiverOutput::Wire(w) => conn.write(&w).map_err(|e| format!("write: {e}"))?,
                ReceiverOutput::Authenticated => todo.extend(session.admit(true)),
                ReceiverOutput::Act(Action::LookUp { .. }) => {
                    counts.offers.fetch_add(1, Ordering::SeqCst);
                    if at == StopAt::HangAtOffer {
                        return hang(conn, counts, stop);
                    }
                    todo.extend(session.resolve_offer(&OfferRecords {
                        now_unix_ms: qconvoy_core::clock::now_ms(),
                        landed: None,
                        staged: None,
                        elsewhere: Elsewhere::None,
                        free_bytes: u64::MAX,
                        landed_full: false,
                    }));
                }
                ReceiverOutput::Act(Action::Land { .. }) => {
                    counts.digests.fetch_add(1, Ordering::SeqCst);
                    return match at {
                        StopAt::CloseAfterDigest => Ok(()),
                        _ => hang(conn, counts, stop),
                    };
                }
                ReceiverOutput::Act(Action::Close) => {
                    return Err(format!("the session closed before {at:?}"));
                }
                ReceiverOutput::Act(_) => {}
            }
        }
        match conn.poll_input() {
            Ok(None) => {}
            Ok(Some(Input::Message(m))) => todo.extend(session.on_message(m)),
            Ok(Some(Input::Refusal(r))) => todo.extend(session.on_refusal(r)),
            Err(e) => return Err(format!("read before {at:?}: {e}")),
        }
    }
    Ok(())
}

/// Reads and drops input until the sender closes or the fake stops.
fn hang(mut conn: Conn, counts: &Counts, stop: &AtomicBool) -> Result<(), String> {
    while !stop.load(Ordering::SeqCst) {
        if conn.poll_input().is_err() {
            counts.closed_by_sender.fetch_add(1, Ordering::SeqCst);
            return Ok(());
        }
    }
    Ok(())
}
