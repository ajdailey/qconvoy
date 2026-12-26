//! A receiver on an ephemeral port, its probe, and waits on its staging.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use qconvoy_core::receiver::{Received, Receiver, ReceiverSettings, Transfers};
use qconvoy_core::workers::Workers;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;

use super::wait_until;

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
