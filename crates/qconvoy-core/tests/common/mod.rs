//! Shared helpers for the end-to-end tests. Each group has its own module,
//! re-exported here; this module keeps the small helpers every suite uses.

// Test helpers outside #[test] functions, and test threads; a failure here
// fails the test.
#![allow(dead_code, clippy::unwrap_used, clippy::disallowed_methods)]

mod events;
mod files;
mod logs;
mod proxy;
mod raw;
mod rx;
mod silent;
mod watchdog;

#[allow(unused_imports, reason = "each test binary uses a different subset")]
pub use {
    events::Events,
    files::{TempDir, assert_same_file, generate, hash_of, item},
    logs::{capture_logs, log_to_stderr},
    proxy::Proxy,
    raw::{Raw, admitted_connection, first_flight},
    rx::{Probe, Rx, start_receiver, start_with, wait_confirmed},
    silent::{Silent, StopAt},
    watchdog::{HANG_LIMIT, Watchdog, watchdog, watchdog_for},
};

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use qconvoy_core::records::{IntentEntry, Records};
use qconvoy_core::sender::{Attempt, ItemOutcome, SenderSettings};
use qconvoy_core::staging::StagedFile;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;
use qconvoy_proto::limits::{CHUNK_SIZE, SYNC_INTERVAL_CHUNKS};
use qconvoy_proto::sender::Outcome;

pub const MIB: u64 = 1024 * 1024;
/// Bytes the receiver stages between two staging-file syncs.
pub const SYNC_BYTES: u64 = SYNC_INTERVAL_CHUNKS * CHUNK_SIZE;

pub fn psk() -> Psk {
    Psk::from_bytes([0x5a; 32])
}

/// The attempt result for `content` landed as `name`.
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

pub fn sender_settings(peer: SocketAddr) -> SenderSettings {
    SenderSettings {
        peer: peer.to_string(),
        sessions: 1,
        retry_for: Duration::from_secs(60),
        outbox_dir: None,
        remove_landed: false,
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
