use std::path::PathBuf;
use std::sync::mpsc;

use super::*;
use crate::placement::tests::on_place;
use crate::records::ResumeEntry;
use crate::testutil::TempDir;

type Seen = Arc<Mutex<Vec<(String, Option<SocketAddr>)>>>;

/// A change made to a staging file between verification and placement.
type Change = dyn Fn(&Path);

const MODES: [Placement; 2] = [Placement::Rename, Placement::Link];

fn lander(dir: &TempDir, placement: Placement) -> (Lander, Seen) {
    let landing_dir = dir.path().join("in");
    std::fs::create_dir_all(&landing_dir).unwrap();
    let records = Records::open(&dir.path().join("in.staging"), 1000).unwrap();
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
        stuck: Mutex::default(),
    };
    (lander, seen)
}

fn id(n: u8) -> MessageId {
    MessageId::new_v7(1_000, [n; 10])
}

fn peer() -> SocketAddr {
    "192.0.2.1:50000".parse().unwrap()
}

/// Writes the staging file of `id` with `bytes` and returns it as verified.
fn stage(l: &Lander, id: MessageId, bytes: &[u8]) -> StagedFile {
    let path = l.records.staging_file(id);
    std::fs::write(&path, bytes).unwrap();
    StagedFile::at(&path).unwrap()
}

/// Lands `bytes` staged under `id` as `base`.
fn land(l: &Lander, id: MessageId, base: &str, bytes: &[u8]) -> Result<String, LandingFailure> {
    let staged = stage(l, id, bytes);
    let hash = *blake3::hash(bytes).as_bytes();
    l.land(id, staged.len, base, hash, staged, Some(peer()))
}

/// Replaces the record directory `kind` with a file, so writes into it fail.
fn break_records(dir: &TempDir, kind: &str) -> PathBuf {
    let path = dir.path().join("in.staging/records").join(kind);
    std::fs::remove_dir_all(&path).unwrap();
    std::fs::write(&path, b"not a directory").unwrap();
    path
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_name_equal_to_a_staging_directory_inside_the_landing_directory_lands_beside_it() {
    for placement in MODES {
        let dir = TempDir::new("land-inside");
        let landing_dir = dir.path().join("in");
        let staging = landing_dir.join(".qconvoy-staging");
        let records = Records::open(&staging, 1000).unwrap();
        assert_eq!(
            probe(&staging, &landing_dir, &records.dirs()).unwrap(),
            Placement::Rename
        );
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
            stuck: Mutex::default(),
        };
        let base = qconvoy_proto::names::landed_name(b".qconvoy-staging").unwrap();
        assert_eq!(
            land(&l, id(9), &base, b"abc"),
            Ok(".qconvoy-staging (1)".into())
        );
        assert_eq!(
            *seen.lock().unwrap(),
            [(".qconvoy-staging (1)".to_string(), None)]
        );
        stage(&l, id(10), b"def");
        let placed = placement.place(&l.records.staging_file(id(10)), &staging);
        assert!(placed.is_err(), "{placement:?}");
        assert!(staging.join("records").is_dir());
    }
}

#[test]
fn a_placement_lands_under_a_free_name_and_records_the_hash() {
    for placement in MODES {
        let dir = TempDir::new("land-free");
        let (l, seen) = lander(&dir, placement);
        std::fs::write(l.landing_dir.join("a.txt"), b"other").unwrap();
        assert_eq!(land(&l, id(1), "a.txt", b"abc"), Ok("a (1).txt".into()));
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
        let (landed, hash) = l.records.landed_with_hash(id(1)).unwrap().unwrap();
        assert_eq!(landed.landed_name, "a (1).txt");
        assert_eq!(hash, *blake3::hash(b"abc").as_bytes());
        assert_eq!(
            *seen.lock().unwrap(),
            [("a (1).txt".to_string(), Some(peer()))]
        );
    }
}

// A file another process creates under the chosen name between the name
// check and the placement is never replaced; the staged file lands under the
// next name.
#[test]
fn a_name_taken_between_the_check_and_the_placement_is_not_replaced() {
    for placement in MODES {
        let dir = TempDir::new("land-race");
        let (l, _) = lander(&dir, placement);
        let _hook = on_place(Box::new(|target: &Path| {
            if target.ends_with("b.txt") {
                std::fs::write(target, b"theirs").unwrap();
            }
        }));
        assert_eq!(
            land(&l, id(2), "b.txt", b"ours"),
            Ok("b (1).txt".into()),
            "{placement:?}"
        );
        assert_eq!(
            std::fs::read(l.landing_dir.join("b.txt")).unwrap(),
            b"theirs"
        );
        assert_eq!(
            std::fs::read(l.landing_dir.join("b (1).txt")).unwrap(),
            b"ours"
        );
    }
}

#[test]
fn a_missing_staging_file_fails_and_removes_the_landing_record() {
    for placement in MODES {
        let dir = TempDir::new("land-missing");
        let (l, seen) = lander(&dir, placement);
        let staged = stage(&l, id(3), b"abc");
        std::fs::remove_file(l.records.staging_file(id(3))).unwrap();
        assert_eq!(
            l.land(id(3), 3, "c.txt", [0; 32], staged, Some(peer())),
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
    let (l, _) = lander(&dir, Placement::Rename);
    break_records(&dir, "landing");
    assert_eq!(
        land(&l, id(4), "d.txt", b"abc"),
        Err(LandingFailure::LandingFailed)
    );
    assert!(!l.landing_dir.join("d.txt").exists());
    assert!(l.records.staging_file(id(4)).exists());
}

// The placed file stays placed; the landing record stays, so an offer of the
// id is answered IN_PROGRESS, and the landing thread records the id once the
// landed records can be written.
#[test]
fn an_unwritable_landed_record_keeps_the_landing_record_and_is_retried() {
    let dir = TempDir::new("land-record");
    let (l, seen) = lander(&dir, Placement::Rename);
    let broken = break_records(&dir, "landed");
    assert_eq!(
        land(&l, id(5), "e.txt", b"abc"),
        Err(LandingFailure::LandingFailed)
    );
    assert_eq!(std::fs::read(l.landing_dir.join("e.txt")).unwrap(), b"abc");
    assert!(l.records.has_intent(id(5)));
    assert!(seen.lock().unwrap().is_empty());
    assert_eq!(l.stuck.lock().unwrap().len(), 1);
    l.retry_stuck();
    assert_eq!(l.stuck.lock().unwrap().len(), 1, "still broken");
    std::fs::remove_file(&broken).unwrap();
    std::fs::create_dir(&broken).unwrap();
    l.retry_stuck();
    assert!(l.stuck.lock().unwrap().is_empty());
    assert!(!l.records.has_intent(id(5)));
    assert_eq!(
        l.records.landed(id(5)).unwrap().unwrap().landed_name,
        "e.txt"
    );
    assert_eq!(names(&l.landing_dir), ["e.txt"]);
    assert_eq!(*seen.lock().unwrap(), [("e.txt".to_string(), None)]);
}

/// Records the intent of `id` landing `bytes` as `name`, hard-links the
/// staging file to `name` and returns the landed path: a Link placement
/// interrupted before the staging removal.
fn linked_pair(l: &Lander, id: MessageId, name: &str, bytes: &[u8]) -> PathBuf {
    let staged = stage(l, id, bytes);
    let intent = IntentEntry {
        id,
        size: staged.len,
        landed_name: name.into(),
        base_name: name.into(),
        hash: *blake3::hash(bytes).as_bytes(),
        staged,
    };
    l.records.put_intent(&intent).unwrap();
    let target = l.landing_dir.join(name);
    std::fs::hard_link(l.records.staging_file(id), &target).unwrap();
    target
}

// Under Link a crash between the hard link and the staging removal, followed
// by the consumer deleting the landed file, leaves the same files as a crash
// before the link: recovery lands the staged file again. Under Rename the
// staging name and the landed name never exist together.
#[test]
fn a_linked_pair_whose_landed_file_was_deleted_is_landed_again_under_link() {
    let dir = TempDir::new("land-linked");
    let (l, _) = lander(&dir, Placement::Link);
    let target = linked_pair(&l, id(11), "k.txt", b"abc");
    std::fs::remove_file(&target).unwrap();
    l.recover();
    assert_eq!(names(&l.landing_dir), ["k.txt"]);
    assert!(l.records.landed(id(11)).unwrap().is_some());
}

// A consumer that renamed the landed file leaves the staging file with a
// second link: the landing is completed, not placed again.
#[test]
fn a_linked_pair_whose_landed_file_was_renamed_is_completed_under_link() {
    let dir = TempDir::new("land-linked-moved");
    let (l, seen) = lander(&dir, Placement::Link);
    let target = linked_pair(&l, id(12), "m.txt", b"abc");
    std::fs::rename(&target, l.landing_dir.join("taken.txt")).unwrap();
    l.recover();
    assert_eq!(names(&l.landing_dir), ["taken.txt"]);
    assert_eq!(
        l.records.landed(id(12)).unwrap().unwrap().landed_name,
        "m.txt"
    );
    assert!(!l.records.has_intent(id(12)));
    assert!(!l.records.staging_file(id(12)).exists());
    assert_eq!(*seen.lock().unwrap(), [("m.txt".to_string(), None)]);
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
        hash: [0; 32],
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
    let (l, _) = lander(&dir, Placement::Rename);
    let staged = stage(&l, id(6), b"abc");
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
    for placement in MODES {
        for (what, change) in changes {
            let case = format!("{placement:?} {what}");
            let dir = TempDir::new("land-changed");
            let (l, seen) = lander(&dir, placement);
            let path = l.records.staging_file(id(7));
            let staged = stage(&l, id(7), b"abc");
            let resume = ResumeEntry {
                id: id(7),
                size: 3,
                offered_name: "g.txt".into(),
                confirmed: 1,
                touched_ms: 1_000,
            };
            l.records.put_resume(&resume).unwrap();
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
