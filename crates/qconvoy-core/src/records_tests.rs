use qconvoy_proto::id::MessageId;

use super::*;
use crate::testutil::TempDir;

fn id(ms: u64) -> MessageId {
    MessageId::new_v7(ms, [3; 10])
}

#[test]
fn records_round_trip_and_a_flipped_byte_is_corrupt() {
    let dir = TempDir::new("rec");
    let records = Records::open(dir.path()).unwrap();
    let e = LandedEntry {
        id: id(1_000),
        size: 42,
        landed_name: "a b (1).txt".into(),
        landed_ms: 2_000,
    };
    records.put_landed(&e, &[5; 32]).unwrap();
    assert_eq!(records.landed(e.id).unwrap(), Some(e.clone()));
    let path = dir.path().join("records/landed").join(e.id.to_string());
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[30] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    assert!(records.landed(e.id).is_err());
}

#[test]
fn a_corrupt_resume_record_reads_as_absent_and_is_removed() {
    let dir = TempDir::new("rec");
    let records = Records::open(dir.path()).unwrap();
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
    let records = Records::open(dir.path()).unwrap();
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
    let records = Records::open(dir.path()).unwrap();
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
    assert_eq!(Records::open(dir.path()).unwrap().landed_count(), 2);
    let removed = records.prune(10_000, 5_000, u64::MAX, &|_| false, &|| false);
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
    let records = Records::open(dir.path()).unwrap();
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
    let records = Records::open(dir.path()).unwrap();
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
    let records = Records::open(dir.path()).unwrap();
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
    let records = Records::open(&staging).unwrap();
    for d in std::iter::once(staging.clone()).chain(records.dirs()) {
        let mode = std::fs::metadata(&d).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{}: {mode:o}", d.display());
    }
}
