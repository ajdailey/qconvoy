//! The receiver's count of admitted sessions after a sender ends: a clean
//! end, and a sender process killed mid-transfer.

// Helper functions and closures outside #[test] bodies.
#![allow(clippy::unwrap_used)]

mod common;

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use qconvoy_core::clock::new_id;
use qconvoy_core::receiver::{Receiver, ReceiverSettings, Transfers};
use qconvoy_core::sender::send;
use qconvoy_core::workers::Workers;

/// Set in the child process: the receiver address and the file to offer.
const PEER_VAR: &str = "QCONVOY_TEST_HOLD_PEER";
const FILE_VAR: &str = "QCONVOY_TEST_HOLD_FILE";
const HOLDING: &str = "holding the transfer open";

/// A receiver whose watcher records every count it reports.
struct Watched {
    workers: Workers,
    transfers: Transfers,
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<usize>>>,
}

fn watched(root: &std::path::Path) -> Watched {
    let mut settings = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), root.join("in"));
    settings.staging_dir = root.join("in.staging");
    let receiver = Receiver::bind(&settings, psk(), Arc::new(|_| {})).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = Arc::clone(&seen);
    receiver.watch_transfers(Arc::new(move |n| s.lock().unwrap().push(n)));
    let addr = receiver.local_addr().unwrap();
    let transfers = receiver.transfers();
    let workers = Workers::new();
    receiver.start(&workers).unwrap();
    Watched {
        workers,
        transfers,
        addr,
        seen,
    }
}

impl Watched {
    /// Waits for the count and the watcher's last report to be 0.
    fn back_to_zero(&self) {
        let zero = wait_until(Duration::from_secs(10), || {
            self.transfers.count() == 0 && self.seen.lock().unwrap().last() == Some(&0)
        });
        let seen = self.seen.lock().unwrap().clone();
        assert!(zero, "count {}, reported {seen:?}", self.transfers.count());
        assert!(seen.contains(&1), "{seen:?}");
    }

    fn stop(&self) {
        self.workers.close(Duration::from_secs(10)).unwrap();
    }
}

/// Kills the child on drop, so a failed assertion leaves no process.
struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_session_count_returns_to_zero_after_a_clean_end() {
    let _watchdog = watchdog("the_session_count_returns_to_zero_after_a_clean_end");
    let dir = TempDir::new("count-clean");
    let rx = watched(dir.path());
    let src = dir.path().join("a.bin");
    generate(&src, 3 * MIB, 11);
    let workers = Workers::new();
    let out = send(
        sender_settings(rx.addr),
        psk(),
        vec![item(&src, "a.bin")],
        &workers,
        Arc::new(|_| {}),
    )
    .unwrap();
    workers.close(Duration::from_secs(10)).unwrap();
    assert_eq!(landed_name(&out[0]), "a.bin");
    rx.back_to_zero();
    rx.stop();
}

#[test]
fn the_session_count_returns_to_zero_after_the_sender_process_ends_mid_transfer() {
    let _watchdog =
        watchdog("the_session_count_returns_to_zero_after_the_sender_process_ends_mid_transfer");
    let dir = TempDir::new("count-killed");
    let rx = watched(dir.path());
    let src = dir.path().join("big.bin");
    generate(&src, 2 * SYNC_BYTES, 12);
    let mut child = Killed(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_sender_holding_a_transfer_open", "--ignored"])
            .args(["--nocapture", "--test-threads=1"])
            .env(PEER_VAR, rx.addr.to_string())
            .env(FILE_VAR, &src)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = BufReader::new(child.0.stdout.take().unwrap());
    let held = stdout
        .lines()
        .map_while(Result::ok)
        .any(|l| l.contains(HOLDING));
    assert!(held, "the child sender ended before it held the transfer");
    assert_eq!(rx.transfers.count(), 1);
    drop(child);
    rx.back_to_zero();
    rx.stop();
}

/// The child process of the test above: offers the file, sends its first
/// chunk, says so on stdout and waits to be killed. Does nothing without
/// the variables the parent sets.
#[test]
#[ignore = "run by the_session_count_returns_to_zero_after_the_sender_process_ends_mid_transfer"]
fn a_sender_holding_a_transfer_open() {
    let (Ok(peer), Ok(file)) = (std::env::var(PEER_VAR), std::env::var(FILE_VAR)) else {
        return;
    };
    let file = std::path::PathBuf::from(file);
    let size = std::fs::metadata(&file).unwrap().len();
    let mut raw = Raw::connect(peer.parse().unwrap(), psk());
    let first = raw.offer(new_id().unwrap(), size, "big.bin");
    raw.send_chunks(&file, first, first + 1).unwrap();
    println!("{HOLDING}");
    std::thread::sleep(Duration::from_secs(120));
}
