#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use qconvoy_proto::id::MessageId;
use qconvoy_proto::limits::{CHUNK_SIZE, SYNC_INTERVAL_CHUNKS};
use qconvoy_proto::receiver::Transfer;

use super::*;
use crate::testutil::TempDir;

const CHUNK: usize = 32_768;

fn transfer(chunks: u64) -> Transfer {
    Transfer {
        id: MessageId::new_v7(now_ms(), [7; 10]),
        size: chunks * CHUNK_SIZE,
        offered_name: b"s.bin".to_vec(),
        landed_name: "s.bin".into(),
        first_chunk: 0,
    }
}

fn chunk(i: u64) -> Vec<u8> {
    vec![(i % 251) as u8; CHUNK]
}

fn confirmed(records: &Records, id: MessageId) -> u64 {
    records.resume(id).unwrap().confirmed
}

fn stage_range(s: &mut Staging, from: u64, to: u64) {
    for i in from..to {
        s.stage(i, &chunk(i)).unwrap();
    }
}

#[test]
fn syncs_record_each_interval_and_the_last_chunk() {
    let dir = TempDir::new("stage-sync");
    let records = Records::open(dir.path(), 1000).unwrap();
    let workers = Workers::new();
    let t = transfer(SYNC_INTERVAL_CHUNKS + 3);
    let mut s = Staging::begin(&records, &t, &workers).unwrap();
    assert_eq!(confirmed(&records, t.id), 0);
    stage_range(&mut s, 0, SYNC_INTERVAL_CHUNKS);
    let start = Instant::now();
    while confirmed(&records, t.id) != SYNC_INTERVAL_CHUNKS {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "sync not recorded"
        );
        s.check_sync().unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    stage_range(&mut s, SYNC_INTERVAL_CHUNKS, SYNC_INTERVAL_CHUNKS + 3);
    s.sync_all().unwrap();
    assert_eq!(confirmed(&records, t.id), SYNC_INTERVAL_CHUNKS + 3);
    let mut h = blake3::Hasher::new();
    (0..SYNC_INTERVAL_CHUNKS + 3).for_each(|i| {
        h.update(&chunk(i));
    });
    assert_eq!(s.hash(), Some(*h.finalize().as_bytes()));
    drop(s);
    workers.close(Duration::from_secs(5)).unwrap();
}

// Displacement drops the old staging file and then begins the new one: a
// record write of the old sync landing after that begin would claim chunks
// the new session truncated.
#[test]
fn dropping_a_staging_file_waits_for_its_sync() {
    let dir = TempDir::new("stage-drop");
    let records = Records::open(dir.path(), 1000).unwrap();
    let workers = Workers::new();
    let t = transfer(SYNC_INTERVAL_CHUNKS + 1);
    let mut s = Staging::begin(&records, &t, &workers).unwrap();
    stage_range(&mut s, 0, SYNC_INTERVAL_CHUNKS);
    drop(s);
    assert_eq!(confirmed(&records, t.id), SYNC_INTERVAL_CHUNKS);
    // The thread's handle is closed: the file can be removed on Windows too.
    records.discard(t.id);
    assert!(!records.staging_file(t.id).exists());
    workers.close(Duration::from_secs(5)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_failed_sync_fails_a_later_call_and_keeps_the_recorded_prefix() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("stage-fail");
    let records = Records::open(dir.path(), 1000).unwrap();
    let workers = Workers::new();
    let t = transfer(2 * SYNC_INTERVAL_CHUNKS);
    let mut s = Staging::begin(&records, &t, &workers).unwrap();
    let resume_dir = dir.path().join("records").join("resume");
    std::fs::set_permissions(&resume_dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::write(resume_dir.join("probe"), b"").is_ok() {
        // Running as root: permissions do not fail the write.
        std::fs::set_permissions(&resume_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    stage_range(&mut s, 0, SYNC_INTERVAL_CHUNKS);
    let start = Instant::now();
    let mut next = SYNC_INTERVAL_CHUNKS;
    let failed = loop {
        assert!(start.elapsed() < Duration::from_secs(10), "no failure");
        if let Err(e) = s.check_sync() {
            break e;
        }
        if let Err(e) = s.stage(next, &chunk(next)) {
            break e;
        }
        next += 1;
    };
    assert!(s.sync_all().is_err(), "after {failed}");
    std::fs::set_permissions(&resume_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    drop(s);
    assert_eq!(confirmed(&records, t.id), 0);
    assert!(prefix_intact(&records, t.id));
    workers.close(Duration::from_secs(5)).unwrap();
}
