//! Lifecycle stress: the receiver and the sender stopped at random moments
//! of a transfer, a resume or a landing, then restarted until every file has
//! landed exactly once. The seed is printed first; set `QCONVOY_STRESS_SEED`
//! to replay it and `QCONVOY_STRESS_ITERATIONS` to change the count (3 in the
//! gate, 40 in `scripts/slow-tests.sh`).

// Helper functions and closures outside #[test] bodies, and test threads.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::*;
use qconvoy_core::receiver::ReceiverSettings;
use qconvoy_core::sender::{Item, ItemOutcome, SenderSettings, send};
use qconvoy_core::workers::Workers;

/// xorshift64*; enough to pick sizes and moments reproducibly.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

fn seed() -> u64 {
    let seed = env_u64("QCONVOY_STRESS_SEED").unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos() as u64
            | 1
    });
    eprintln!("stress seed {seed} (replay with QCONVOY_STRESS_SEED={seed})");
    seed
}

fn receiver_settings(root: &Path) -> ReceiverSettings {
    let mut s = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), root.join("in"));
    s.staging_dir = root.join("in.staging");
    s
}

fn sender(rx: &Rx, outbox: &Path) -> SenderSettings {
    SenderSettings {
        peer: rx.addr.to_string(),
        sessions: 2,
        retry_for: Duration::from_secs(30),
        outbox_dir: Some(outbox.to_path_buf()),
        remove_landed: false,
    }
}

/// Closes `workers` and asserts nothing is left running, busy or panicked.
fn closed(workers: &Workers, what: &str) {
    workers
        .close(Duration::from_secs(10))
        .unwrap_or_else(|e| panic!("{what}: still running {e:?}"));
    assert!(workers.running().is_empty(), "{what}");
    assert_eq!(workers.busy_count(), 0, "{what}");
    assert!(workers.take_panicked().is_empty(), "{what}");
}

/// Serializes the tests here, so one test's descriptors do not show in the
/// other's count.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Open file descriptors of this process, where the platform lists them.
fn open_fds() -> Option<usize> {
    std::fs::read_dir("/proc/self/fd").ok().map(|d| d.count())
}

/// One round: start both sides, stop them in a random order after a random
/// delay, then restart and finish. Every file lands exactly once.
fn round(rng: &mut Rng) {
    let dir = TempDir::new("stress");
    let files: Vec<PathBuf> = (0..3)
        .map(|i| {
            let p = dir.path().join(format!("f{i}.bin"));
            generate(&p, rng.below(6 * MIB), rng.next());
            p
        })
        .collect();
    let items: Vec<Item> = files
        .iter()
        .map(|p| {
            Item::new(
                p.clone(),
                p.file_name().unwrap().to_string_lossy().into_owned(),
            )
            .unwrap()
        })
        .collect();
    let outbox = dir.path().join("outbox");

    let rx = start_with(receiver_settings(dir.path()), psk());
    let tx = Workers::new();
    let run = {
        let (settings, items, tx) = (sender(&rx, &outbox), items.clone(), tx.clone());
        std::thread::spawn(move || send(settings, psk(), items, &tx, Arc::new(|_| {})))
    };
    std::thread::sleep(Duration::from_millis(rng.below(300)));
    match rng.below(3) {
        0 => {
            closed(&tx, "sender first");
            closed(&rx.workers, "receiver second");
        }
        1 => {
            closed(&rx.workers, "receiver first");
            closed(&tx, "sender second");
        }
        _ => {
            let w = rx.workers.clone();
            let both = std::thread::spawn(move || closed(&w, "receiver together"));
            closed(&tx, "sender together");
            both.join().unwrap();
        }
    }
    // A close before `send` spawned its threads makes it return the spawn error.
    // A file that landed in the first run is finished: sending it again is a
    // deliberate resend under a new id, so the rerun takes only the rest.
    let first = run.join().unwrap().unwrap_or_default();
    let rest: Vec<Item> = items
        .iter()
        .enumerate()
        .filter(|(i, _)| !matches!(first.get(*i), Some(ItemOutcome::Landed { .. })))
        .map(|(_, item)| item.clone())
        .collect();
    drop(rx);

    let rx = start_with(receiver_settings(dir.path()), psk());
    let tx = Workers::new();
    let outcomes = send(sender(&rx, &outbox), psk(), rest, &tx, Arc::new(|_| {})).unwrap();
    for o in &outcomes {
        assert!(matches!(o, ItemOutcome::Landed { .. }), "{o:?}");
    }
    closed(&tx, "final sender");
    closed(&rx.workers, "final receiver");
    let landed = std::fs::read_dir(&rx.landing).unwrap().count();
    assert_eq!(landed, files.len(), "each file lands once");
    for f in &files {
        let name = f.file_name().unwrap();
        let got = rx.landing.join(name);
        assert_eq!(
            hash_of(&got),
            hash_of(f),
            "{name:?}: landed {} bytes, source {} bytes; outcomes {outcomes:?}",
            std::fs::metadata(&got).unwrap().len(),
            std::fs::metadata(f).unwrap().len()
        );
    }
}

#[test]
fn random_stops_leave_nothing_running_and_every_file_lands_once() {
    let _watchdog = watchdog("random_stops_leave_nothing_running_and_every_file_lands_once");
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut rng = Rng(seed());
    let before = open_fds();
    for _ in 0..env_u64("QCONVOY_STRESS_ITERATIONS").unwrap_or(3) {
        round(&mut rng);
    }
    assert_eq!(open_fds(), before, "file descriptors left open");
}

#[test]
fn a_stop_right_after_starting_leaves_nothing_running() {
    let _watchdog = watchdog("a_stop_right_after_starting_leaves_nothing_running");
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = TempDir::new("stress-start");
    let src = dir.path().join("a.bin");
    generate(&src, MIB, 5);
    // Receiver closed right after start: accept and landing threads just spawned.
    let rx = start_with(receiver_settings(dir.path()), psk());
    closed(&rx.workers, "receiver at start");
    drop(rx);
    // Sender closed right after `send` spawned its session threads.
    let rx = start_with(receiver_settings(dir.path()), psk());
    let tx = Workers::new();
    let run = {
        let (settings, tx) = (sender(&rx, &dir.path().join("outbox")), tx.clone());
        let items = vec![Item::new(src.clone(), "a.bin".into()).unwrap()];
        std::thread::spawn(move || send(settings, psk(), items, &tx, Arc::new(|_| {})))
    };
    closed(&tx, "sender at start");
    if let Ok(outcomes) = run.join().unwrap() {
        assert!(
            !matches!(outcomes[0], ItemOutcome::Failed(_)),
            "{outcomes:?}"
        );
    }
    closed(&rx.workers, "receiver");
}
