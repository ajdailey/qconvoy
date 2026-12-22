//! Shared helpers for the end-to-end tests: temp directories, generated
//! files, a receiver on an ephemeral port, a cutting proxy, a fake receiver
//! that stops answering, and a raw sender.

// Test helpers outside #[test] functions, and test threads; a failure here
// fails the test.
#![allow(dead_code, clippy::unwrap_used, clippy::disallowed_methods)]

mod proxy;
mod silent;

#[allow(unused_imports, reason = "not every test binary uses the proxy")]
pub use proxy::Proxy;
#[allow(
    unused_imports,
    reason = "not every test binary uses the fake receiver"
)]
pub use silent::{Silent, StopAt};

use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use qconvoy_core::receiver::{Received, Receiver, ReceiverSettings, Transfers};
use qconvoy_core::records::{IntentEntry, Records};
use qconvoy_core::sender::{Attempt, Item, ItemOutcome, SendEvent, SenderSettings};
use qconvoy_core::staging::StagedFile;
use qconvoy_core::wire::{Conn, Input};
use qconvoy_core::workers::Workers;
use qconvoy_proto::admission::{AdmissionKey, FirstFlight};
use qconvoy_proto::frame::Offer;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;
use qconvoy_proto::limits::{CHUNK_SIZE, SYNC_INTERVAL_CHUNKS};
use qconvoy_proto::preamble::{Preamble, SUPPORTED};
use qconvoy_proto::sender::{Outcome, SenderAction, SenderOutput, SenderSession, SessionEnd};

static NEXT: AtomicU64 = AtomicU64::new(0);

pub const MIB: u64 = 1024 * 1024;
/// Bytes the receiver stages between two staging-file syncs.
pub const SYNC_BYTES: u64 = SYNC_INTERVAL_CHUNKS * CHUNK_SIZE;

/// Writes log records at DEBUG and above to stderr, each prefixed with the
/// seconds since the first [`log_to_stderr`] call and the thread name.
struct StderrLog(OnceLock<Instant>);

static LOG: StderrLog = StderrLog(OnceLock::new());

/// Installs the stderr logger at DEBUG. Later calls keep the first logger.
pub fn log_to_stderr() {
    LOG.0.get_or_init(Instant::now);
    if log::set_logger(&LOG).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }
}

impl log::Log for StderrLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Debug
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            let t = self.0.get_or_init(Instant::now).elapsed().as_secs_f64();
            let thread = std::thread::current();
            eprintln!(
                "{t:9.3} {:<5} [{}] {}: {}",
                r.level(),
                thread.name().unwrap_or("-"),
                r.target(),
                r.args()
            );
        }
    }

    fn flush(&self) {}
}

/// Keeps every log record at INFO and above as `<LEVEL> <message>`.
struct CaptureLog(Mutex<Vec<String>>);

static CAPTURE: CaptureLog = CaptureLog(Mutex::new(Vec::new()));

/// Installs the capturing logger and returns the records kept. Records of
/// every test in the binary land here; filter by a peer address. Fails when
/// another logger is installed first.
pub fn capture_logs() -> &'static Mutex<Vec<String>> {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    // Tests run in parallel: the level is set inside the `Once`, so no
    // caller reads it between another's `set_logger` and `set_max_level`.
    INSTALL.call_once(|| {
        if log::set_logger(&CAPTURE).is_ok() {
            log::set_max_level(log::LevelFilter::Info);
        }
    });
    assert_eq!(log::max_level(), log::LevelFilter::Info, "another logger");
    &CAPTURE.0
}

impl log::Log for CaptureLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            let line = format!("{} {}", r.level(), r.args());
            self.0.lock().unwrap_or_else(|e| e.into_inner()).push(line);
        }
    }

    fn flush(&self) {}
}

/// How long an integration test may run before [`Watchdog`] aborts the process.
pub const HANG_LIMIT: Duration = Duration::from_secs(300);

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

/// The attempt result for `content` landed as `name`.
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

pub fn landed(name: &str, earlier: bool, content: &[u8]) -> Attempt {
    Attempt::Done(Outcome::Landed {
        name: name.as_bytes().to_vec(),
        earlier,
        hash: *blake3::hash(content).as_bytes(),
    })
}

/// Writes `content` as the staging file of `id` and a landing record naming
/// `name`, as the landing thread leaves them before placement.
pub fn plant_intent(records: &Records, id: MessageId, name: &str, content: &[u8]) -> IntentEntry {
    let staging = records.staging_file(id);
    std::fs::write(&staging, content).unwrap();
    let intent = IntentEntry {
        id,
        size: content.len() as u64,
        landed_name: name.into(),
        base_name: name.into(),
        hash: *blake3::hash(content).as_bytes(),
        staged: StagedFile::at(&staging).unwrap(),
    };
    records.put_intent(&intent).unwrap();
    intent
}

/// Writes `size` bytes of seeded pseudo-random content.
pub fn generate(path: &Path, size: u64, seed: u64) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut x = seed | 1;
    let mut left = size;
    let mut block = vec![0u8; MIB as usize];
    while left > 0 {
        for w in block.as_chunks_mut::<8>().0 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *w = x.to_le_bytes();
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

/// Fails when `landed` differs from `src`, naming both lengths and each run
/// of differing chunks with its first differing byte.
pub fn assert_same_file(src: &Path, landed: &Path) {
    let (a, b) = (std::fs::read(src).unwrap(), std::fs::read(landed).unwrap());
    if a == b {
        return;
    }
    let chunk = CHUNK_SIZE as usize;
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for i in 0..a.len().max(b.len()).div_ceil(chunk) {
        let span = i * chunk..(i + 1) * chunk;
        let (x, y) = (
            a.get(span.start..span.end.min(a.len())).unwrap_or_default(),
            b.get(span.start..span.end.min(b.len())).unwrap_or_default(),
        );
        if x == y {
            continue;
        }
        let at = span.start + x.iter().zip(y).take_while(|(p, q)| p == q).count();
        match runs.last_mut() {
            Some(r) if r.1 + 1 == i => r.1 = i,
            _ => runs.push((i, i, at)),
        }
    }
    let zero = |r: &(usize, usize, usize)| {
        b.get(r.0 * chunk..((r.1 + 1) * chunk).min(b.len()))
            .is_some_and(|s| s.iter().all(|&v| v == 0))
    };
    let text: Vec<String> = runs
        .iter()
        .map(|r| {
            format!(
                "chunks {}..={} from byte {} (landed all zero: {})",
                r.0,
                r.1,
                r.2,
                zero(r)
            )
        })
        .collect();
    panic!(
        "{} differs from {}: lengths {} and {}; {}",
        landed.display(),
        src.display(),
        a.len(),
        b.len(),
        text.join("; ")
    );
}

/// A running receiver and the files it reported.
pub struct Rx {
    pub workers: Workers,
    pub transfers: Transfers,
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
    let transfers = receiver.transfers();
    let workers = Workers::new();
    receiver.start(&workers).unwrap();
    Rx {
        workers,
        transfers,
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

    /// Logs the running tasks, the sessions receiving a file and each file
    /// under the staging directory with its size, every `every` until the
    /// returned [`Probe`] drops.
    pub fn probe(&self, every: Duration) -> Probe {
        let (workers, transfers) = (self.workers.clone(), self.transfers.clone());
        let staging = self.staging.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let s = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let mut next = Instant::now();
            while !s.load(Ordering::SeqCst) {
                if Instant::now() >= next {
                    let mut tasks = workers.running();
                    tasks.sort();
                    let mut files = Vec::new();
                    list_files(&staging, &staging, &mut files);
                    log::debug!(
                        "receiver: tasks {tasks:?}, receiving {}, staging {files:?}",
                        transfers.count()
                    );
                    next += every;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        Probe {
            stop,
            thread: Some(thread),
        }
    }
}

/// Stops and joins the [`Rx::probe`] thread on drop.
pub struct Probe {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Appends `(path under root, size)` for each file below `dir`.
fn list_files(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        match e.metadata() {
            Ok(m) if m.is_dir() => list_files(root, &path, out),
            Ok(m) => {
                let rel = path.strip_prefix(root).unwrap_or(&path);
                out.push((rel.display().to_string(), m.len()));
            }
            Err(_) => {}
        }
    }
}

pub fn sender_settings(peer: SocketAddr) -> SenderSettings {
    SenderSettings {
        peer: peer.to_string(),
        sessions: 1,
        retry_for: Duration::from_secs(60),
        outbox_dir: None,
        remove_landed: false,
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

/// Waits up to 60 s for `id`'s resume record under `staging` to hold
/// `confirmed=<count>`, then polls up to 60 s more and panics with the
/// staging file's length at 60 s, when the count arrived, if it did, and the
/// record's text. The count follows a `sync_data` of every staged byte: on a
/// Windows runner whose disk the parallel transfer tests saturate, that took
/// over 10 s (CI 46798414981).
pub fn wait_confirmed(staging: &Path, id: MessageId, count: u64) {
    let limit = Duration::from_secs(60);
    let record = staging.join("records/resume").join(id.to_string());
    let want = format!("confirmed={count}");
    let held = || std::fs::read_to_string(&record).is_ok_and(|t| t.contains(&want));
    let start = Instant::now();
    if wait_until(limit, held) {
        return;
    }
    let staged = std::fs::metadata(staging.join(format!("{id}.part"))).map(|m| m.len());
    let late = wait_until(Duration::from_secs(60), held).then(|| start.elapsed());
    panic!(
        "{want} not in the resume record after {limit:?}: staging file {staged:?} bytes then; \
         arrived after {late:?}; record {:?}",
        std::fs::read_to_string(&record)
    );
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
        let mut wire = Vec::new();
        for i in from..to {
            let len = qconvoy_proto::limits::chunk_len(size, i).unwrap();
            let start = (i * qconvoy_proto::limits::CHUNK_SIZE) as usize;
            self.s.data(&bytes[start..start + len], &mut wire).unwrap();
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
