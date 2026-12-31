use std::cell::RefCell;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use qconvoy_proto::frame::{Frame, Landed, Offer};
use qconvoy_proto::limits::CHUNK_SIZE;
use qconvoy_proto::reason::Reason;
use qconvoy_proto::receiver::{Action, LandingFailure, ReceiverConfig, ReceiverMachine, Transfer};

use super::*;
use crate::clock::now_ms;
use crate::landing::{LandJob, Lander, probe};
use crate::receiver::registry::{Slot, lock};
use crate::staging::{StagedFile, Staging};
use crate::testutil::TempDir;
use crate::workers::Workers;

const SIZE: u64 = CHUNK_SIZE + 1000;
const A: SessionNo = 1;
const B: SessionNo = 2;

/// A receiver's records, registry and landing thread, with session A
/// transferring one id.
struct Rig {
    _dir: TempDir,
    landing: PathBuf,
    records: Records,
    registry: Arc<Registry>,
    workers: Workers,
    jobs: Option<Sender<LandJob>>,
    lander: Option<JoinHandle<()>>,
    id: MessageId,
    data: Vec<u8>,
    slot: Slot,
    /// Chunks A staged before the offer.
    staged: usize,
}

impl Rig {
    /// Session A owns the id and has staged its first `staged` chunks; with
    /// every chunk staged, they are confirmed.
    #[allow(clippy::disallowed_methods, reason = "a test thread")]
    fn transferring(staged: usize) -> Rig {
        let dir = TempDir::new("claim");
        let staging_dir = dir.path().join("in.staging");
        let landing = dir.path().join("in");
        std::fs::create_dir_all(&landing).unwrap();
        let records = Records::open(&staging_dir, 1000).unwrap();
        let registry = Arc::new(Registry::default());
        let lander = Lander {
            landing_dir: landing.clone(),
            records: records.clone(),
            registry: Arc::clone(&registry),
            placement: probe(&staging_dir, &landing, &records.dirs()).unwrap(),
            on_landed: Arc::new(|_, _| {}),
            stuck: Mutex::default(),
        };
        let (jobs, rx) = mpsc::channel();
        let lander = std::thread::spawn(move || lander.run(rx));
        let workers = Workers::new();
        let id = MessageId::new_v7(now_ms(), [7; 10]);
        let data: Vec<u8> = (0..SIZE).map(|i| (i % 251) as u8).collect();
        let t = Transfer {
            id,
            size: SIZE,
            offered_name: b"a.txt".to_vec(),
            landed_name: "a.txt".into(),
            first_chunk: 0,
        };
        let slot = registry.claim(id, A).unwrap();
        let mut staging = Staging::begin(&records, &t, &workers).unwrap();
        let rig = Rig {
            _dir: dir,
            landing,
            records,
            registry,
            workers,
            jobs: Some(jobs),
            lander: Some(lander),
            id,
            data,
            slot,
            staged,
        };
        for index in 0..staged {
            staging.stage(index as u64, rig.chunk(index)).unwrap();
        }
        if staged == 2 {
            staging.sync_all().unwrap();
        }
        lock(&rig.slot).staging = Some(staging);
        rig
    }

    fn chunk(&self, index: usize) -> &[u8] {
        let start = index * CHUNK_SIZE as usize;
        let end = (start + CHUNK_SIZE as usize).min(self.data.len());
        &self.data[start..end]
    }

    /// Session A takes `DIGEST`: stages what remains, marks the slot landing
    /// and verifies, as the session's land path does. Returns the file the
    /// landing thread places.
    fn digest(&self) -> StagedFile {
        let mut staging = {
            let mut state = lock(&self.slot);
            state.landing = true;
            state.staging.take().unwrap()
        };
        for index in self.staged..2 {
            staging.stage(index as u64, self.chunk(index)).unwrap();
        }
        staging.catch_up(u64::MAX).unwrap();
        assert_eq!(staging.hash(), Some(*blake3::hash(&self.data).as_bytes()));
        staging.sync_all().unwrap()
    }

    /// The landing thread lands A's file.
    fn land(&self, staged: StagedFile) -> Result<String, LandingFailure> {
        let (reply, done) = mpsc::channel();
        let job = LandJob {
            id: self.id,
            size: SIZE,
            base_name: "a.txt".into(),
            hash: *blake3::hash(&self.data).as_bytes(),
            staged,
            peer: "192.0.2.1:50000".parse().unwrap(),
            reply,
        };
        self.jobs.as_ref().unwrap().send(job).unwrap();
        done.recv().unwrap()
    }

    /// Session B's machine with an `OFFER` of the id at `size` pending.
    fn offered(&self, size: u64) -> ReceiverMachine {
        let config = ReceiverConfig {
            max_file_size: 0,
            resume_retention_secs: 86_400,
        };
        let (mut m, _) = ReceiverMachine::start(config);
        let offer = Frame::Offer(Offer {
            id: self.id,
            size,
            name: b"a.txt".to_vec(),
            extras: Vec::new(),
        });
        let looked = m.on_plaintext(&offer.encode().unwrap());
        assert_eq!(looked, [Action::LookUp { id: self.id, size }]);
        m
    }

    /// Stops the landing thread and lists the landing directory.
    fn landed(mut self) -> Vec<OsString> {
        drop(self.jobs.take());
        self.lander.take().unwrap().join().unwrap();
        self.workers.close(Duration::from_secs(30)).unwrap();
        let mut names: Vec<OsString> = std::fs::read_dir(&self.landing)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    }
}

/// Session B's read for `m`, with `between` run after the first read. Keeps
/// every set of records `begins` was asked about.
fn read_b(
    rig: &Rig,
    m: &ReceiverMachine,
    size: u64,
    seen: &RefCell<Vec<OfferRecords>>,
    between: &dyn Fn(),
) -> OfferRecords {
    let space = Space::with(Box::new(|| Ok(u64::MAX)));
    let remaining = |r: &OfferRecords| {
        seen.borrow_mut().push(r.clone());
        m.offer_remaining(r)
    };
    read(
        &rig.records,
        &rig.registry,
        B,
        rig.id,
        size,
        &space,
        &remaining,
        &|| false,
        between,
    )
    .0
}

// A re-offer whose lookup sees the id transferring on session A, while A's
// landing runs to the end before B claims it. Resolved from the lookup alone,
// B accepted, staged and landed the id a second time as `a (1).txt` with no
// confirmed chunks, or answered HASH_MISMATCH after a zero-filled prefix with
// confirmed chunks. B must answer ACK landed earlier.
#[test]
fn a_landing_that_ends_after_the_lookup_is_acked_as_landed_earlier() {
    for (staged, first_chunk) in [(1, 0), (2, 2)] {
        let rig = Rig::transferring(staged);
        let m = rig.offered(SIZE);
        let seen = RefCell::new(Vec::new());
        let landed = RefCell::new(None);
        let between = || *landed.borrow_mut() = Some(rig.land(rig.digest()));
        let found = read_b(&rig, &m, SIZE, &seen, &between);
        let mut m = m;
        assert_eq!(landed.take(), Some(Ok("a.txt".to_string())));
        let first = seen.borrow()[0].clone();
        assert_eq!(first.elsewhere, Elsewhere::Transferring);
        assert!(first.landed.is_none());
        assert_eq!(first.staged.map(|s| s.confirmed_chunks), Some(first_chunk));
        assert_eq!(
            m.resolve_offer(&found),
            [Action::Send(Frame::Ack {
                id: rig.id,
                landed: Landed::Earlier,
                hash: *blake3::hash(&rig.data).as_bytes(),
                name: b"a.txt".to_vec(),
            })],
            "{staged} chunks staged"
        );
        assert!(!rig.registry.holds(rig.id));
        assert_eq!(rig.landed(), ["a.txt"], "{staged} chunks staged");
    }
}

// A re-offer whose lookup sees the id transferring on session A, while A
// takes DIGEST and starts landing before B claims it. B overwrote the owner
// of the landing slot, answered STAGING_FAILED, and with a size other than
// the resume record's, removed the staging file A was landing. B must answer
// NAK IN_PROGRESS and leave A's landing intact.
#[test]
fn a_landing_that_starts_after_the_lookup_is_answered_in_progress() {
    let rig = Rig::transferring(2);
    let m = rig.offered(SIZE + 1);
    let seen = RefCell::new(Vec::new());
    let staged = RefCell::new(None);
    let between = || *staged.borrow_mut() = Some(rig.digest());
    let found = read_b(&rig, &m, SIZE + 1, &seen, &between);
    let mut m = m;
    assert!(seen.borrow()[0].staged.is_some_and(|s| s.size == SIZE));
    assert_eq!(
        m.resolve_offer(&found),
        [Action::Send(Frame::Nak {
            id: rig.id,
            reason: Reason::InProgress.into(),
            text: Vec::new(),
        })]
    );
    assert_eq!(lock(&rig.slot).owner, A);
    let staged = staged.take().unwrap();
    assert_eq!(rig.land(staged), Ok("a.txt".to_string()));
    assert_eq!(rig.landed(), ["a.txt"]);
}

#[test]
fn a_landing_slot_is_never_claimed_displaced_or_discarded() {
    let rig = Rig::transferring(2);
    let staged = rig.digest();
    assert!(rig.registry.claim(rig.id, B).is_none());
    rig.registry.displace(rig.id, B);
    let ran = RefCell::new(false);
    assert!(!rig.registry.discard(rig.id, B, || *ran.borrow_mut() = true));
    assert!(!*ran.borrow());
    assert_eq!(lock(&rig.slot).owner, A);
    assert!(rig.records.staging_file(rig.id).exists());
    assert_eq!(rig.land(staged), Ok("a.txt".to_string()));
    assert_eq!(rig.landed(), ["a.txt"]);
}

// A late discard from a displaced session, after the id's slot is gone,
// leaves the id's staging file and resume record in place.
#[test]
fn a_discard_with_no_slot_for_the_id_removes_nothing() {
    let rig = Rig::transferring(2);
    lock(&rig.slot).staging = None;
    assert!(rig.registry.release(rig.id, A));
    assert!(rig.records.resume(rig.id).is_some());
    assert!(
        !rig.registry
            .discard(rig.id, B, || rig.records.discard(rig.id))
    );
    assert!(!rig.registry.holds(rig.id));
    assert!(rig.records.staging_file(rig.id).exists());
    assert!(rig.records.resume(rig.id).is_some());
    assert!(rig.landed().is_empty());
}

// A claim with no landing in the way takes the id from a transferring
// session and keeps the slot for `Begin`.
#[test]
fn an_offer_that_begins_claims_the_id_from_a_transferring_session() {
    let rig = Rig::transferring(1);
    let m = rig.offered(SIZE);
    let seen = RefCell::new(Vec::new());
    let found = read_b(&rig, &m, SIZE, &seen, &|| {});
    let held = rig.registry.get(rig.id).unwrap();
    assert!(Arc::ptr_eq(&held, &rig.slot));
    assert_eq!(lock(&held).owner, B);
    assert!(lock(&held).staging.is_none(), "A's staging file closed");
    assert_eq!(found.elsewhere, Elsewhere::None);
    assert_eq!(m.offer_remaining(&found), Some(SIZE));
    drop(held);
    rig.landed();
}

// The unconfirmed tail is cut only by the slot's owner, with no transfer
// open and no landing: another session's bytes stay.
#[test]
fn a_tail_is_cut_only_by_an_owner_with_no_open_transfer() {
    let rig = Rig::transferring(2);
    let len = || {
        std::fs::metadata(rig.records.staging_file(rig.id))
            .unwrap()
            .len()
    };
    cut_tail(&rig.records, &rig.slot, B, rig.id, 0);
    cut_tail(&rig.records, &rig.slot, A, rig.id, 0);
    assert_eq!(len(), SIZE, "A's transfer is open");
    lock(&rig.slot).staging = None;
    cut_tail(&rig.records, &rig.slot, B, rig.id, 0);
    lock(&rig.slot).landing = true;
    cut_tail(&rig.records, &rig.slot, A, rig.id, 0);
    assert_eq!(len(), SIZE, "not the owner, or landing");
    lock(&rig.slot).landing = false;
    cut_tail(&rig.records, &rig.slot, A, rig.id, CHUNK_SIZE);
    assert_eq!(len(), CHUNK_SIZE);
    cut_tail(&rig.records, &rig.slot, A, rig.id, SIZE);
    assert_eq!(len(), CHUNK_SIZE, "a cut never extends the file");
    rig.landed();
}

// Another id reserves space between the cut of the tail and this offer's
// reservation: the offer counts it and is refused.
#[test]
fn space_another_id_takes_after_the_cut_is_counted() {
    let rig = Rig::transferring(1);
    lock(&rig.slot).staging = None;
    assert!(rig.registry.release(rig.id, A));
    let m = rig.offered(SIZE);
    let (queries, own) = (AtomicUsize::new(0), Arc::new(OnceLock::<Arc<Space>>::new()));
    let (o, file) = (Arc::clone(&own), rig.records.staging_file(rig.id));
    let taken = Arc::new(Mutex::new(None));
    let t = Arc::clone(&taken);
    let space = Arc::new(Space::files_only(Box::new(move || {
        if queries.fetch_add(1, Ordering::SeqCst) == 1 {
            assert_eq!(std::fs::metadata(&file)?.len(), 0, "cut before the query");
            let space = o.get().unwrap();
            *t.lock().unwrap() = space.reserve(&space.measure(), 1).ok();
        }
        Ok(SIZE)
    })));
    assert!(own.set(Arc::clone(&space)).is_ok());
    let (found, reserved) = offer_records(
        &rig.records,
        &rig.registry,
        B,
        rig.id,
        SIZE,
        &space,
        &|r| m.offer_remaining(r),
        &|| false,
    );
    assert!(taken.lock().unwrap().is_some());
    assert!(reserved.is_none());
    assert_eq!(found.free_bytes, SIZE - 1);
    assert_eq!(m.offer_remaining(&found), None);
    assert_eq!(space.promised(), 1);
    assert!(!rig.registry.holds(rig.id));
    assert!(rig.records.resume(rig.id).is_some());
    rig.landed();
}
