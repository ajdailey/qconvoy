//! Shared helpers for the end-to-end tests: temp directories, generated
//! files, a receiver on an ephemeral port, a cutting proxy and a raw sender.

// Test helpers outside #[test] functions, and test threads; a failure here
// fails the test.
#![allow(dead_code, clippy::unwrap_used, clippy::disallowed_methods)]

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use qconvoy_core::receiver::{Received, Receiver, ReceiverSettings};
use qconvoy_core::sender::{Item, ItemOutcome, SendEvent, SenderSettings};
use qconvoy_core::wire::{Conn, Input};
use qconvoy_core::workers::Workers;
use qconvoy_proto::frame::Offer;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;
use qconvoy_proto::preamble::SUPPORTED;
use qconvoy_proto::sender::{SenderAction, SenderOutput, SenderSession, SessionEnd};

static NEXT: AtomicU64 = AtomicU64::new(0);

pub const MIB: u64 = 1024 * 1024;

/// How long an integration test may run before [`Watchdog`] aborts the process.
pub const HANG_LIMIT: Duration = Duration::from_secs(120);

/// Aborts the test process with the test's name after [`HANG_LIMIT`] unless
/// dropped first, so CI reports the hung test rather than a job timeout.
pub struct Watchdog(Option<std::sync::mpsc::Sender<()>>);

pub fn watchdog(test: &'static str) -> Watchdog {
    watchdog_for(test, HANG_LIMIT)
}

pub fn watchdog_for(test: &'static str, limit: Duration) -> Watchdog {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(limit) {
            eprintln!("watchdog: {test} still running after {limit:?}; aborting");
            std::process::abort();
        }
    });
    Watchdog(Some(tx))
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

/// A fresh directory, removed by `Drop`; removal fails the test when a
/// handle inside it is still open on Windows.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("qconvoy-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let removed = std::fs::remove_dir_all(&self.0);
        if !std::thread::panicking() {
            removed.unwrap();
        }
    }
}

/// An item for the regular file at `path`, offered as `name`.
pub fn item(path: &Path, name: &str) -> Item {
    Item::new(path.to_path_buf(), name.to_string()).unwrap()
}

pub fn psk() -> Psk {
    Psk::from_bytes([0x5a; 32])
}

/// Writes `size` bytes of seeded pseudo-random content.
pub fn generate(path: &Path, size: u64, seed: u64) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut x = seed | 1;
    let mut left = size;
    let mut block = vec![0u8; MIB as usize];
    while left > 0 {
        for w in block.chunks_exact_mut(8) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            w.copy_from_slice(&x.to_le_bytes());
        }
        let n = left.min(block.len() as u64) as usize;
        f.write_all(&block[..n]).unwrap();
        left -= n as u64;
    }
    f.flush().unwrap();
}

pub fn hash_of(path: &Path) -> blake3::Hash {
    let mut h = blake3::Hasher::new();
    h.update_reader(std::fs::File::open(path).unwrap()).unwrap();
    h.finalize()
}

/// A running receiver and the files it reported.
pub struct Rx {
    pub workers: Workers,
    pub addr: SocketAddr,
    pub received: Arc<Mutex<Vec<Received>>>,
    pub landing: PathBuf,
    pub staging: PathBuf,
}

pub fn start_receiver(root: &Path, key: Psk) -> Rx {
    let landing = root.join("in");
    let mut settings = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), landing.clone());
    settings.staging_dir = root.join("in.staging");
    start_with(settings, key)
}

pub fn start_with(settings: ReceiverSettings, key: Psk) -> Rx {
    let received = Arc::new(Mutex::new(Vec::new()));
    let r = Arc::clone(&received);
    let receiver = Receiver::bind(
        &settings,
        key,
        Arc::new(move |got| r.lock().unwrap().push(got)),
    )
    .unwrap();
    let addr = receiver.local_addr().unwrap();
    let workers = Workers::new();
    receiver.start(&workers).unwrap();
    Rx {
        workers,
        addr,
        received,
        landing: settings.landing_dir,
        staging: settings.staging_dir,
    }
}

impl Rx {
    /// Ordered shutdown; every thread must end inside the bound.
    pub fn stop(&self) {
        self.workers.close(Duration::from_secs(10)).unwrap();
        assert!(self.workers.running().is_empty());
        assert!(self.workers.take_panicked().is_empty());
    }
}

pub fn sender_settings(peer: SocketAddr) -> SenderSettings {
    SenderSettings {
        peer: peer.to_string(),
        sessions: 1,
        retry_for: Duration::from_secs(60),
        outbox_dir: None,
    }
}

/// Collects send events.
#[derive(Default, Clone)]
pub struct Events(pub Arc<Mutex<Vec<SendEvent>>>);

impl Events {
    pub fn resumed(&self) -> Vec<u64> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                SendEvent::Progress { resumed, .. } if *resumed > 0 => Some(*resumed),
                _ => None,
            })
            .collect()
    }
}

pub fn landed_name(o: &ItemOutcome) -> &str {
    match o {
        ItemOutcome::Landed { name, .. } => name,
        other => panic!("not landed: {other:?}"),
    }
}

/// Polls `cond` every 10 ms for up to `limit`.
pub fn wait_until(limit: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cond()
}

/// A TCP proxy to `target` that closes the first connection after
/// forwarding `cut_after` bytes from client to server.
pub struct Proxy {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Proxy {
    pub fn new(target: SocketAddr, cut_after: u64) -> Proxy {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let addr = socket.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let s = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let mut first = true;
            let mut pumps = Vec::new();
            while !s.load(Ordering::SeqCst) {
                match socket.accept() {
                    Ok((client, _)) => {
                        client.set_nonblocking(false).unwrap();
                        let server = TcpStream::connect(target).unwrap();
                        let limit = if first { cut_after } else { u64::MAX };
                        first = false;
                        let (c2, s2) = (client.try_clone().unwrap(), server.try_clone().unwrap());
                        pumps.push(std::thread::spawn(move || pump(client, server, limit)));
                        pumps.push(std::thread::spawn(move || pump(s2, c2, u64::MAX)));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
            for p in pumps {
                let _ = p.join();
            }
        });
        Proxy {
            addr,
            stop,
            thread: Some(thread),
        }
    }
}

fn pump(mut from: TcpStream, mut to: TcpStream, limit: u64) {
    let mut buf = vec![0u8; 64 * 1024];
    let mut moved = 0u64;
    loop {
        let want = buf
            .len()
            .min((limit - moved).min(buf.len() as u64) as usize);
        if want == 0 {
            break;
        }
        match from.read(&mut buf[..want]) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if to.write_all(&buf[..n]).is_err() {
                    break;
                }
                moved += n as u64;
            }
        }
    }
    let _ = from.shutdown(Shutdown::Both);
    let _ = to.shutdown(Shutdown::Both);
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A sender driven frame by frame, for displacement and staging tests.
pub struct Raw {
    conn: Conn,
    pub s: SenderSession,
    pub accepted: Option<u64>,
    pub ended: Option<SessionEnd>,
    pub outcome: Option<qconvoy_proto::sender::Outcome>,
}

impl Raw {
    pub fn connect(addr: SocketAddr, key: Psk) -> Raw {
        let conn = Conn::new(TcpStream::connect(addr).unwrap()).unwrap();
        let (s, pre) = SenderSession::new(key, SUPPORTED);
        let mut raw = Raw {
            conn,
            s,
            accepted: None,
            ended: None,
            outcome: None,
        };
        raw.conn.write(&pre).unwrap();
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
            Ok(Some(Input::Message(m))) => self.s.on_message(&m),
            Ok(Some(Input::Refusal(r))) => self.s.on_refusal(r),
            Err(_) => self.s.connection_lost(),
        };
        self.apply(out);
    }

    /// Offers and waits for `ACCEPT`; returns the first chunk.
    pub fn offer(&mut self, id: MessageId, size: u64, name: &str) -> u64 {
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
        let end = Instant::now() + Duration::from_secs(10);
        while self.accepted.is_none() {
            assert!(Instant::now() < end && self.ended.is_none(), "no ACCEPT");
            self.poll();
        }
        self.accepted.take().unwrap()
    }

    /// Sends chunk bytes read from `file` for chunks `from..to`.
    pub fn send_chunks(&mut self, file: &Path, from: u64, to: u64) {
        let bytes = std::fs::read(file).unwrap();
        let size = bytes.len() as u64;
        for i in from..to {
            let len = qconvoy_proto::limits::chunk_len(size, i).unwrap();
            let start = (i * qconvoy_proto::limits::CHUNK_SIZE) as usize;
            let wire = self.s.data(&bytes[start..start + len]).unwrap();
            if self.conn.write(&wire).is_err() {
                return;
            }
        }
    }

    /// Sends `DIGEST` and waits up to `limit` for the outcome.
    pub fn digest(
        &mut self,
        hash: [u8; 32],
        limit: Duration,
    ) -> Option<qconvoy_proto::sender::Outcome> {
        let wire = self.s.digest(hash).unwrap();
        self.conn.write(&wire).unwrap();
        let end = Instant::now() + limit;
        while self.outcome.is_none() && self.ended.is_none() && Instant::now() < end {
            self.poll();
        }
        self.outcome.take()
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
