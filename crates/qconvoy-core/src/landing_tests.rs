use std::sync::Mutex;

use super::*;
use crate::testutil::TempDir;

type Seen = Arc<Mutex<Vec<(String, Option<SocketAddr>)>>>;

fn lander(dir: &TempDir, placement: Placement) -> (Lander, Seen) {
    let landing_dir = dir.path().join("in");
    std::fs::create_dir_all(&landing_dir).unwrap();
    let records = Records::open(&dir.path().join("in.staging")).unwrap();
    let seen: Seen = Arc::default();
    let s = Arc::clone(&seen);
    let lander = Lander {
        landing_dir,
        records,
        registry: Arc::default(),
        placement,
        on_landed: Arc::new(move |e: &LandedEntry, peer: Option<SocketAddr>| {
            s.lock().unwrap().push((e.landed_name.clone(), peer));
        }),
    };
    (lander, seen)
}

fn id(n: u8) -> MessageId {
    MessageId::new_v7(1_000, [n; 10])
}

fn peer() -> SocketAddr {
    "192.0.2.1:50000".parse().unwrap()
}

/// Writes the staging file of `id` with `bytes`.
fn stage(l: &Lander, id: MessageId, bytes: &[u8]) {
    std::fs::write(l.records.staging_file(id), bytes).unwrap();
}

/// Replaces the record directory `kind` with a file, so writes into it fail.
fn break_records(dir: &TempDir, kind: &str) {
    let path = dir.path().join("in.staging/records").join(kind);
    std::fs::remove_dir_all(&path).unwrap();
    std::fs::write(&path, b"not a directory").unwrap();
}

#[test]
fn a_rename_placement_lands_under_a_free_name() {
    let dir = TempDir::new("land-rename");
    let (l, seen) = lander(&dir, Placement::Rename);
    std::fs::write(l.landing_dir.join("a.txt"), b"other").unwrap();
    stage(&l, id(1), b"abc");
    assert_eq!(
        l.land(id(1), 3, "a.txt", Some(peer())),
        Ok("a (1).txt".into())
    );
    assert_eq!(
        std::fs::read(l.landing_dir.join("a (1).txt")).unwrap(),
        b"abc"
    );
    assert_eq!(
        std::fs::read(l.landing_dir.join("a.txt")).unwrap(),
        b"other"
    );
    assert!(!l.records.staging_file(id(1)).exists());
    assert!(l.records.intents().is_empty());
    let landed = l.records.landed(id(1)).unwrap().unwrap();
    assert_eq!(landed.landed_name, "a (1).txt");
    assert_eq!(
        *seen.lock().unwrap(),
        [("a (1).txt".to_string(), Some(peer()))]
    );
}

#[test]
fn a_rename_placement_refuses_a_name_taken_after_the_check() {
    let dir = TempDir::new("land-taken");
    let (l, _) = lander(&dir, Placement::Rename);
    let target = l.landing_dir.join("b.txt");
    std::fs::write(&target, b"other").unwrap();
    stage(&l, id(2), b"abc");
    let placed = l.place(&l.records.staging_file(id(2)), &target);
    assert_eq!(placed.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&target).unwrap(), b"other");
    assert!(l.records.staging_file(id(2)).exists());
}

#[test]
fn a_missing_staging_file_fails_and_removes_the_landing_record() {
    for placement in [Placement::Link, Placement::Rename] {
        let dir = TempDir::new("land-missing");
        let (l, seen) = lander(&dir, placement);
        assert_eq!(
            l.land(id(3), 3, "c.txt", Some(peer())),
            Err(LandingFailure::LandingFailed),
            "{placement:?}"
        );
        assert!(l.records.intents().is_empty(), "{placement:?}");
        assert!(!l.landing_dir.join("c.txt").exists(), "{placement:?}");
        assert!(seen.lock().unwrap().is_empty(), "{placement:?}");
    }
}

#[test]
fn an_unwritable_landing_record_fails_before_placement() {
    let dir = TempDir::new("land-intent");
    let (l, _) = lander(&dir, Placement::Link);
    stage(&l, id(4), b"abc");
    break_records(&dir, "landing");
    assert_eq!(
        l.land(id(4), 3, "d.txt", Some(peer())),
        Err(LandingFailure::LandingFailed)
    );
    assert!(!l.landing_dir.join("d.txt").exists());
    assert!(l.records.staging_file(id(4)).exists());
}

#[test]
fn an_unwritable_landed_record_keeps_the_landing_record_for_recovery() {
    let dir = TempDir::new("land-record");
    let (l, seen) = lander(&dir, Placement::Link);
    stage(&l, id(5), b"abc");
    break_records(&dir, "landed");
    assert_eq!(
        l.land(id(5), 3, "e.txt", Some(peer())),
        Err(LandingFailure::LandingFailed)
    );
    assert_eq!(std::fs::read(l.landing_dir.join("e.txt")).unwrap(), b"abc");
    let intents = l.records.intents();
    assert_eq!(intents.len(), 1);
    assert_eq!(intents[0].as_ref().unwrap().landed_name, "e.txt");
    assert!(seen.lock().unwrap().is_empty());
}
