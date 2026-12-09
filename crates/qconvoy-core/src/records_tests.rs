use qconvoy_proto::id::MessageId;

use super::*;
use crate::testutil::TempDir;

fn id(ms: u64) -> MessageId {
    MessageId::new_v7(ms, [3; 10])
}

#[test]
fn records_round_trip_and_a_flipped_byte_is_corrupt() {
    let dir = TempDir::new("rec");
    let records = Records::open(dir.path(), 1000).unwrap();
    let e = LandedEntry {
        id: id(1_000),
        size: 42,
        landed_name: "a b (1).txt".into(),
        landed_ms: 2_000,
    };
    records.put_landed(&e, &[5; 32]).unwrap();
    assert_eq!(records.landed(e.id).unwrap(), Some(e.clone()));
    let path = dir.path().join("records/landed/0.0.log");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[30] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    assert!(records.landed(e.id).is_err());
}

// An upgraded receiver starts with no landed records: one-file records of
// the earlier layout are not read, and pruning removes them.
#[test]
fn landed_records_of_the_one_file_layout_are_ignored_and_pruned() {
    let dir = TempDir::new("rec");
    let landed = dir.path().join("records/landed");
    std::fs::create_dir_all(&landed).unwrap();
    let old = landed.join(id(1_000).to_string());
    std::fs::write(&old, b"qconvoy-record-v2 landed\n").unwrap();
    let records = Records::open(dir.path(), 1000).unwrap();
    assert_eq!(records.landed_count(), 0);
    assert_eq!(records.landed(id(1_000)).unwrap(), None);
    records.prune(2_000, u64::MAX, u64::MAX, &|_| false, &|| false);
    assert!(!old.exists());
}

// Each store has its own index file, removed when the store drops; pruning
// removes the index files other stores left behind and keeps its own.
#[test]
fn index_files_belong_to_one_store() {
    let dir = TempDir::new("rec");
    let index_files = || -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir.path().join("records"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.ends_with(".index"))
            .collect();
        names.sort();
        names
    };
    let a = Records::open(dir.path(), 1000).unwrap();
    let left = dir.path().join("records/landed-0000000000000000.index");
    std::fs::write(&left, b"").unwrap();
    assert_eq!(index_files().len(), 2);
    a.prune(0, u64::MAX, u64::MAX, &|_| false, &|| false);
    assert_eq!(index_files(), std::slice::from_ref(&a.index_name));
    drop(a);
    assert!(index_files().is_empty());
}

#[test]
fn a_corrupt_resume_record_reads_as_absent_and_is_removed() {
    let dir = TempDir::new("rec");
    let records = Records::open(dir.path(), 1000).unwrap();
    let e = ResumeEntry {
        id: id(1_000),
        size: 100_000,
        offered_name: b"line\nbreak".to_vec(),
        confirmed: 2,
        touched_ms: 5,
    };
    records.put_resume(&e).unwrap();
    std::fs::write(records.staging_file(e.id), b"x").unwrap();
    assert_eq!(records.resume(e.id), Some(e.clone()));
    let path = dir.path().join("records/resume").join(e.id.to_string());
    std::fs::write(&path, b"qconvoy-record-v2 resume\nid=").unwrap();
    assert_eq!(records.resume(e.id), None);
    assert!(!path.exists());
    assert!(!records.staging_file(e.id).exists());
}

#[test]
fn prune_keeps_a_landed_record_until_both_times_are_old() {
    let dir = TempDir::new("rec");
    let records = Records::open(dir.path(), 1000).unwrap();
    let day = 86_400_000;
    let fresh_id = LandedEntry {
        id: id(10 * day),
        size: 1,
        landed_name: "a".into(),
        landed_ms: day,
    };
    let old = LandedEntry {
        id: id(day),
        size: 1,
        landed_name: "b".into(),
        landed_ms: day,
    };
    records.put_landed(&fresh_id, &[5; 32]).unwrap();
    records.put_landed(&old, &[5; 32]).unwrap();
    std::fs::write(dir.path().join("stray.part.tmp"), b"").unwrap();
    let removed = records.prune(12 * day, 7 * day, day, &|_| false, &|| false);
    assert_eq!(removed, 1);
    assert!(records.landed(fresh_id.id).unwrap().is_some());
    assert!(records.landed(old.id).unwrap().is_none());
    assert!(!dir.path().join("stray.part.tmp").exists());
}

#[test]
fn ids_parse_only_in_their_display_form() {
    let i = id(77);
    assert_eq!(parse_id(&i.to_string()), Some(i));
    assert_eq!(parse_id(&i.to_string().to_uppercase()), None);
    assert_eq!(parse_id("not-an-id"), None);
}

#[test]
fn the_landed_count_follows_writes_prunes_and_reopens() {
    let dir = TempDir::new("rec");
    let records = Records::open(dir.path(), 1000).unwrap();
    for ms in [1_000, 2_000] {
        let e = LandedEntry {
            id: id(ms),
            size: 1,
            landed_name: "a".into(),
            landed_ms: ms,
        };
        records.put_landed(&e, &[5; 32]).unwrap();
        records.put_landed(&e, &[5; 32]).unwrap();
    }
    assert_eq!(records.landed_count(), 2);
    assert_eq!(Records::open(dir.path(), 1000).unwrap().landed_count(), 2);
    // Pruning deletes whole hours: nothing until hour 0 is a retention old.
    let hour = 3_600_000;
    let removed = records.prune(hour + 10_000, hour, u64::MAX, &|_| false, &|| false);
    assert_eq!(removed, 0);
    let removed = records.prune(2 * hour + 10_000, hour, u64::MAX, &|_| false, &|| false);
    assert_eq!(removed, 2);
    assert_eq!(records.landed_count(), 0);
}

fn resume(n: u64, touched_ms: u64) -> ResumeEntry {
    ResumeEntry {
        id: id(n),
        size: 10,
        offered_name: b"r".to_vec(),
        confirmed: 1,
        touched_ms,
    }
}

#[test]
fn prune_removes_stale_resumes_and_strays_and_skips_active_ids() {
    let dir = TempDir::new("rec");
    let records = Records::open(dir.path(), 1000).unwrap();
    let (stale, fresh, active) = (resume(1, 10), resume(2, 9_000), resume(3, 10));
    for e in [&stale, &fresh, &active] {
        records.put_resume(e).unwrap();
        std::fs::write(records.staging_file(e.id), b"x").unwrap();
    }
    let stray = records.staging_file(id(4));
    let stray_active = records.staging_file(id(5));
    let tmp = dir.path().join("records/landed/x.tmp");
    for p in [&stray, &stray_active, &tmp] {
        std::fs::write(p, b"x").unwrap();
    }
    let busy = |i: MessageId| i == active.id || i == id(5);
    let removed = records.prune(10_000, u64::MAX, 5_000, &busy, &|| false);
    assert_eq!(removed, 1, "one resume record past its retention");
    assert_eq!(records.resume(stale.id), None);
    assert!(!records.staging_file(stale.id).exists());
    assert_eq!(records.resume(fresh.id), Some(fresh.clone()));
    assert_eq!(records.resume(active.id), Some(active.clone()));
    assert!(!stray.exists() && !tmp.exists());
    assert!(stray_active.exists(), "a staging file in use stays");
}

#[test]
fn a_canceled_prune_removes_nothing() {
    let dir = TempDir::new("rec");
    let records = Records::open(dir.path(), 1000).unwrap();
    let old = resume(1, 0);
    records.put_resume(&old).unwrap();
    let stray = records.staging_file(id(4));
    std::fs::write(&stray, b"x").unwrap();
    let removed = records.prune(u64::MAX, 0, 0, &|_| false, &|| true);
    assert_eq!(removed, 0);
    assert_eq!(records.resume(old.id), Some(old));
    assert!(stray.exists());
}

#[test]
fn a_resume_record_filed_under_another_id_is_discarded() {
    let dir = TempDir::new("rec");
    let records = Records::open(dir.path(), 1000).unwrap();
    let e = ResumeEntry {
        id: id(1_000),
        size: 10,
        offered_name: b"a".to_vec(),
        confirmed: 0,
        touched_ms: 5,
    };
    records.put_resume(&e).unwrap();
    let resume = dir.path().join("records/resume");
    let other = id(2_000);
    std::fs::copy(
        resume.join(e.id.to_string()),
        resume.join(other.to_string()),
    )
    .unwrap();
    assert_eq!(records.resume(other), None);
    assert!(!resume.join(other.to_string()).exists());
    assert_eq!(records.resume(e.id), Some(e));
}

// Staging and record directories another local user can read expose staged
// content and landed names.
#[cfg(unix)]
#[test]
fn created_staging_and_record_directories_are_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("rec-mode");
    let staging = dir.path().join("in.staging");
    let records = Records::open(&staging, 1000).unwrap();
    for d in std::iter::once(staging.clone()).chain(records.dirs()) {
        let mode = std::fs::metadata(&d).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{}: {mode:o}", d.display());
    }
}
