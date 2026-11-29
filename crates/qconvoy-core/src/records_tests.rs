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
    records.put_landed(&e).unwrap();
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
    std::fs::write(&path, b"qconvoy-record-v1 resume\nid=").unwrap();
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
    records.put_landed(&fresh_id).unwrap();
    records.put_landed(&old).unwrap();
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
        records.put_landed(&e).unwrap();
        records.put_landed(&e).unwrap();
    }
    assert_eq!(records.landed_count(), 2);
    assert_eq!(Records::open(dir.path()).unwrap().landed_count(), 2);
    let removed = records.prune(10_000, 5_000, u64::MAX, &|_| false, &|| false);
    assert_eq!(removed, 2);
    assert_eq!(records.landed_count(), 0);
}
