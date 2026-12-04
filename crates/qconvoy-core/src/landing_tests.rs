use std::sync::{Mutex, mpsc};

use super::*;
use crate::records::ResumeEntry;
use crate::testutil::TempDir;

type Seen = Arc<Mutex<Vec<(String, Option<SocketAddr>)>>>;

/// A change made to a staging file between verification and placement.
type Change = dyn Fn(&Path);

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
fn a_name_equal_to_a_staging_directory_inside_the_landing_directory_lands_beside_it() {
    for placement in [Placement::Link, Placement::Rename] {
        let dir = TempDir::new("land-inside");
        let landing_dir = dir.path().join("in");
        let staging = landing_dir.join(".qconvoy-staging");
        let records = Records::open(&staging).unwrap();
        assert_eq!(probe(&staging, &landing_dir).unwrap(), Placement::Link);
        let seen: Seen = Arc::default();
        let s = Arc::clone(&seen);
        let l = Lander {
            landing_dir,
            records,
            registry: Arc::default(),
            placement,
            on_landed: Arc::new(move |e: &LandedEntry, _| {
                s.lock().unwrap().push((e.landed_name.clone(), None));
            }),
        };
        let base = qconvoy_proto::names::landed_name(b".qconvoy-staging").unwrap();
        stage(&l, id(9), b"abc");
        assert_eq!(
            l.land(id(9), 3, &base, None, None),
            Ok(".qconvoy-staging (1)".into())
        );
        assert_eq!(
            *seen.lock().unwrap(),
            [(".qconvoy-staging (1)".to_string(), None)]
        );
        stage(&l, id(10), b"def");
        assert!(l.place(&l.records.staging_file(id(10)), &staging).is_err());
        assert!(staging.join("records").is_dir());
    }
}

#[test]
fn a_rename_placement_lands_under_a_free_name() {
    let dir = TempDir::new("land-rename");
    let (l, seen) = lander(&dir, Placement::Rename);
    std::fs::write(l.landing_dir.join("a.txt"), b"other").unwrap();
    stage(&l, id(1), b"abc");
    assert_eq!(
        l.land(id(1), 3, "a.txt", None, Some(peer())),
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
            l.land(id(3), 3, "c.txt", None, Some(peer())),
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
        l.land(id(4), 3, "d.txt", None, Some(peer())),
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
        l.land(id(5), 3, "e.txt", None, Some(peer())),
        Err(LandingFailure::LandingFailed)
    );
    assert_eq!(std::fs::read(l.landing_dir.join("e.txt")).unwrap(), b"abc");
    let intents = l.records.intents();
    assert_eq!(intents.len(), 1);
    assert_eq!(intents[0].as_ref().unwrap().landed_name, "e.txt");
    assert!(seen.lock().unwrap().is_empty());
}

/// Lands one job through [`Lander::run`] and returns its outcome.
fn run_one(
    l: &Lander,
    id: MessageId,
    base: &str,
    staged: StagedFile,
) -> Result<String, LandingFailure> {
    let (tx, jobs) = mpsc::channel();
    let (reply, outcome) = mpsc::channel();
    let job = LandJob {
        id,
        size: staged.len,
        base_name: base.into(),
        staged,
        peer: peer(),
        reply,
    };
    tx.send(job).unwrap();
    drop(tx);
    l.run(jobs);
    outcome.recv().unwrap()
}

#[test]
fn an_unchanged_staging_file_lands() {
    let dir = TempDir::new("land-same");
    let (l, _) = lander(&dir, Placement::Link);
    stage(&l, id(6), b"abc");
    let staged = StagedFile::at(&l.records.staging_file(id(6))).unwrap();
    assert_eq!(run_one(&l, id(6), "f.txt", staged), Ok("f.txt".into()));
    assert_eq!(std::fs::read(l.landing_dir.join("f.txt")).unwrap(), b"abc");
}

#[test]
fn a_staging_file_changed_after_verification_is_not_placed_and_stays_resumable() {
    let replace = |path: &Path| {
        let other = path.with_extension("other");
        std::fs::write(&other, b"xyz").unwrap();
        std::fs::rename(&other, path).unwrap();
    };
    let extend = |path: &Path| {
        let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        std::io::Write::write_all(&mut f, b"def").unwrap();
    };
    let changes: [(&str, &Change); 2] = [("replace", &replace), ("extend", &extend)];
    for placement in [Placement::Link, Placement::Rename] {
        for (what, change) in changes {
            let case = format!("{placement:?} {what}");
            let dir = TempDir::new("land-changed");
            let (l, seen) = lander(&dir, placement);
            let path = l.records.staging_file(id(7));
            stage(&l, id(7), b"abc");
            let resume = ResumeEntry {
                id: id(7),
                size: 3,
                offered_name: "g.txt".into(),
                confirmed: 1,
                touched_ms: 1_000,
            };
            l.records.put_resume(&resume).unwrap();
            let staged = StagedFile::at(&path).unwrap();
            change(&path);
            assert_eq!(
                run_one(&l, id(7), "g.txt", staged),
                Err(LandingFailure::LandingFailed),
                "{case}"
            );
            let landed = std::fs::read_dir(&l.landing_dir).unwrap().count();
            assert_eq!(landed, 0, "{case}");
            assert!(seen.lock().unwrap().is_empty(), "{case}");
            assert!(l.records.intents().is_empty(), "{case}");
            assert!(l.records.landed(id(7)).unwrap().is_none(), "{case}");
            assert!(l.records.resume(id(7)).is_some(), "{case}");
            assert!(path.exists(), "{case}");
            // A later verification takes the new identity and lands.
            let restaged = StagedFile::at(&path).unwrap();
            assert_eq!(
                run_one(&l, id(7), "g.txt", restaged),
                Ok("g.txt".into()),
                "{case}"
            );
        }
    }
}
