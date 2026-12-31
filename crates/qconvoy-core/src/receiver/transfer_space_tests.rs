//! Reserved space over whole sessions: refusals, and the release on each
//! path that ends a transfer. The free space is injected.

use std::path::PathBuf;
use std::sync::Barrier;
use std::time::Duration;

use qconvoy_proto::frame::Disposition;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::limits::CHUNK_SIZE;
use qconvoy_proto::reason::{Reason, ReasonCode};
use qconvoy_proto::receiver::Transfer;
use qconvoy_proto::sender::{Outcome, SessionEnd};

use super::registry::{Held, lock};
use super::*;
use crate::clock::new_id;
use crate::records::ResumeEntry;
use crate::staging::Staging;
use crate::testutil::TempDir;
use raw::Raw;

#[path = "../../tests/common/raw.rs"]
#[allow(dead_code, reason = "shared with the integration tests")]
mod raw;

const LIMIT: Duration = Duration::from_secs(60);
const SIZE: u64 = 3 * CHUNK_SIZE;

struct Rig {
    dir: TempDir,
    ctx: Arc<Ctx>,
    addr: SocketAddr,
    workers: Workers,
    /// `SIZE` bytes.
    file: PathBuf,
}

fn psk() -> Psk {
    Psk::from_bytes([0x5a; 32])
}

impl Rig {
    /// A running receiver whose free space is what `free` returns.
    fn new(free: impl Fn() -> io::Result<u64> + Send + Sync + 'static) -> Rig {
        Rig::on(move |_| free())
    }

    /// A receiver on a disk of `size` bytes that holds only staging files.
    fn disk(size: u64) -> Rig {
        Rig::on(move |staging| {
            let used: u64 = fs::read_dir(staging)?
                .filter_map(|e| fs::metadata(e.ok()?.path()).ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum();
            Ok(size.saturating_sub(used))
        })
    }

    /// `free` gets the staging directory.
    fn on(free: impl Fn(&std::path::Path) -> io::Result<u64> + Send + Sync + 'static) -> Rig {
        let dir = TempDir::new("space");
        let landing = dir.path().join("in");
        let settings = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), landing);
        let mut rx = Receiver::bind(&settings, psk(), Arc::new(|_| {})).unwrap();
        let staging = settings.staging_dir.clone();
        Arc::get_mut(&mut rx.ctx).unwrap().space =
            Space::files_only(Box::new(move || free(&staging)));
        let (ctx, addr) = (Arc::clone(&rx.ctx), rx.local_addr().unwrap());
        let workers = Workers::new();
        rx.start(&workers).unwrap();
        let file = dir.path().join("a.bin");
        fs::write(&file, data()).unwrap();
        Rig {
            dir,
            ctx,
            addr,
            workers,
            file,
        }
    }

    fn connect(&self) -> Raw {
        Raw::connect(self.addr, psk())
    }

    /// Waits until running transfers have `bytes` left to write.
    fn wait_promised(&self, bytes: u64, after: &str) {
        let end = Instant::now() + LIMIT;
        while self.ctx.space.promised() != u128::from(bytes) {
            assert!(
                Instant::now() < end,
                "{} bytes promised after {after}, not {bytes}",
                self.ctx.space.promised()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn staging(&self) -> PathBuf {
        default_staging_dir(&self.dir.path().join("in"))
    }

    fn staged_len(&self, id: MessageId) -> u64 {
        fs::metadata(self.ctx.records.staging_file(id))
            .unwrap()
            .len()
    }

    /// Offers a new id, sends two chunks, which stay unconfirmed, and drops
    /// the connection.
    fn cut_transfer(&self) -> MessageId {
        let id = new_id().unwrap();
        let mut p = self.connect();
        assert_eq!(p.try_offer(id, SIZE, "a"), Ok(0));
        p.send_chunks(&self.file, 0, 2).unwrap();
        self.wait_promised(CHUNK_SIZE, "two chunks");
        drop(p);
        self.wait_promised(0, "a lost connection");
        assert_eq!(self.staged_len(id), 2 * CHUNK_SIZE);
        assert_eq!(self.ctx.records.resume(id).unwrap().confirmed, 0);
        id
    }

    /// Sends the rest of an accepted transfer from chunk `first`.
    /// Sends the chunks from `first` on and the digest. Returns the outcome, or
    /// how the session ended without one, with the write error that showed it.
    fn finish(&self, p: &mut Raw, first: u64) -> Result<Outcome, (SessionEnd, Option<io::Error>)> {
        let hash = *blake3::hash(&data()).as_bytes();
        let sent = p
            .send_chunks(&self.file, first, 3)
            .and_then(|()| p.digest(hash, LIMIT));
        let failed = match sent {
            // The session ended after `DIGEST` with no reply to it.
            Ok(None | Some(Outcome::Unknown(_))) => None,
            Ok(Some(outcome)) => return Ok(outcome),
            Err(e) => Some(e),
        };
        match p.wait_end(LIMIT) {
            Some(end) => Err((end, failed)),
            None => panic!("no outcome and no end, write error {failed:?}"),
        }
    }

    fn stop(self) {
        self.workers.close(LIMIT).unwrap();
        assert!(self.workers.take_panicked().is_empty());
    }
}

fn data() -> Vec<u8> {
    (0..SIZE).map(|i| (i % 251) as u8).collect()
}

fn displaced() -> SessionEnd {
    SessionEnd::Refused(ReasonCode::from(Reason::Displaced))
}

fn no_space() -> Result<u64, Outcome> {
    Err(Outcome::Retry(Some(ReasonCode::from(
        Reason::InsufficientSpace,
    ))))
}

#[test]
fn an_offer_is_refused_while_another_transfer_needs_the_space_then_accepted() {
    let rig = Rig::new(|| Ok(SIZE + CHUNK_SIZE));
    let (mut a, mut b) = (rig.connect(), rig.connect());
    let id = new_id().unwrap();
    assert_eq!(a.try_offer(new_id().unwrap(), SIZE, "a"), Ok(0));
    assert_eq!(rig.ctx.space.promised(), u128::from(SIZE));
    assert_eq!(b.try_offer(id, SIZE, "b"), no_space());
    assert!(!rig.ctx.registry.holds(id), "the claim is released");
    a.send_chunks(&rig.file, 0, 1).unwrap();
    rig.wait_promised(SIZE - CHUNK_SIZE, "one chunk");
    a.abort(Disposition::Discard);
    rig.wait_promised(0, "ABORT");
    // The same session and id, as a retrying sender offers it.
    assert_eq!(b.try_offer(id, SIZE, "b"), Ok(0));
    b.send_chunks(&rig.file, 0, 3).unwrap();
    let landed = b.digest(*blake3::hash(&data()).as_bytes(), LIMIT).unwrap();
    assert!(matches!(landed, Some(Outcome::Landed { .. })), "{landed:?}");
    assert_eq!(rig.ctx.space.promised(), 0);
    rig.stop();
}

// The barrier holds each session's free-space query until the other session
// queries too, so both read the same free space before either reserves.
#[test]
fn of_two_offers_at_once_for_the_last_space_one_is_accepted() {
    let both = Barrier::new(2);
    let rig = Rig::new(move || {
        both.wait();
        Ok(SIZE)
    });
    let mut peers = [rig.connect(), rig.connect()];
    for p in &mut peers {
        p.send_offer(new_id().unwrap(), SIZE, "a");
    }
    let end = Instant::now() + LIMIT;
    while peers
        .iter()
        .any(|p| p.accepted.is_none() && p.outcome.is_none())
    {
        assert!(Instant::now() < end, "no reply");
        peers.iter_mut().for_each(Raw::poll);
    }
    let accepted = peers.iter().filter(|p| p.accepted == Some(0)).count();
    let refused = peers
        .iter()
        .filter(|p| p.outcome == no_space().err())
        .count();
    assert_eq!((accepted, refused), (1, 1));
    assert_eq!(rig.ctx.space.promised(), u128::from(SIZE));
    rig.stop();
}

#[test]
fn each_end_of_a_transfer_releases_its_space() {
    let rig = Rig::new(|| Ok(SIZE));
    let offer = || {
        let mut p = rig.connect();
        assert_eq!(p.try_offer(new_id().unwrap(), SIZE, "a"), Ok(0));
        p.send_chunks(&rig.file, 0, 1).unwrap();
        rig.wait_promised(SIZE - CHUNK_SIZE, "one chunk");
        p
    };
    let mut p = offer();
    p.abort(Disposition::Retain);
    rig.wait_promised(0, "ABORT with retain");

    drop(offer());
    rig.wait_promised(0, "a lost connection");

    let mut p = offer();
    p.send_chunks(&rig.file, 1, 3).unwrap();
    let refused = p.digest([0; 32], LIMIT).unwrap();
    assert!(!matches!(refused, Some(Outcome::Landed { .. })));
    rig.wait_promised(0, "a hash mismatch");

    // A directory in the staging file's place fails `Staging::begin`.
    let id = new_id().unwrap();
    fs::create_dir(rig.staging().join(format!("{id}.part"))).unwrap();
    let mut p = rig.connect();
    p.send_offer(id, SIZE, "a");
    let failed = SessionEnd::Refused(ReasonCode::from(Reason::StagingFailed));
    assert_eq!(p.wait_end(LIMIT), Some(failed));
    rig.wait_promised(0, "a staging failure");

    let _open = offer();
    let ctx = Arc::clone(&rig.ctx);
    rig.stop();
    assert_eq!(ctx.space.promised(), 0, "after a stop");
}

#[test]
fn an_offer_of_the_same_id_takes_over_the_space_of_its_transfer() {
    let rig = Rig::new(|| Ok(SIZE));
    let id = new_id().unwrap();
    let (mut a, mut b) = (rig.connect(), rig.connect());
    assert_eq!(a.try_offer(id, SIZE, "a"), Ok(0));
    assert_eq!(b.try_offer(id, SIZE, "a"), Ok(0));
    assert_eq!(a.wait_end(LIMIT), Some(displaced()));
    assert_eq!(rig.ctx.space.promised(), u128::from(SIZE));
    drop(b);
    rig.wait_promised(0, "a lost connection");
    rig.stop();
}

#[test]
fn a_resume_reserves_only_the_bytes_not_staged() {
    let rig = Rig::new(|| Ok(CHUNK_SIZE));
    let id = plant(&rig.ctx.records, 2);
    let mut p = rig.connect();
    assert_eq!(p.try_offer(new_id().unwrap(), SIZE, "b"), no_space());
    assert_eq!(rig.ctx.space.promised(), 0, "a staged file holds no space");
    assert_eq!(p.try_offer(id, SIZE, "a"), Ok(2));
    assert_eq!(rig.ctx.space.promised(), u128::from(CHUNK_SIZE));
    rig.stop();
}

/// The first `chunks` chunks staged and confirmed under a new id.
fn plant(records: &Records, chunks: u64) -> MessageId {
    let id = new_id().unwrap();
    let staged = &data()[..(chunks * CHUNK_SIZE) as usize];
    fs::write(records.staging_file(id), staged).unwrap();
    records
        .put_resume(&ResumeEntry {
            id,
            size: SIZE,
            offered_name: b"a".to_vec(),
            confirmed: chunks,
            touched_ms: now_ms(),
        })
        .unwrap();
    id
}

#[test]
fn an_offer_near_the_u64_limit_is_refused_and_blocks_no_other() {
    let rig = Rig::new(|| Ok(SIZE));
    let mut p = rig.connect();
    for size in [u64::MAX, u64::MAX - 1, SIZE + 1] {
        assert_eq!(p.try_offer(new_id().unwrap(), size, "a"), no_space());
        assert_eq!(rig.ctx.space.promised(), 0);
    }
    assert_eq!(p.try_offer(new_id().unwrap(), SIZE, "a"), Ok(0));
    rig.stop();
}

#[test]
fn an_unknown_free_space_accepts_every_offer() {
    let rig = Rig::new(|| Err(io::Error::other("no answer")));
    let mut peers = [rig.connect(), rig.connect()];
    for p in &mut peers {
        assert_eq!(p.try_offer(new_id().unwrap(), u64::MAX, "a"), Ok(0));
    }
    assert_eq!(rig.ctx.space.promised(), 2 * u128::from(u64::MAX));
    drop(peers);
    rig.wait_promised(0, "lost connections");
    rig.stop();
}

#[test]
#[allow(clippy::disallowed_methods, reason = "a test thread")]
fn a_panic_on_the_session_thread_releases_its_space() {
    let dir = TempDir::new("space-panic");
    let records = Records::open(dir.path(), 10).unwrap();
    let (registry, space, workers) = (
        Arc::new(Registry::default()),
        Arc::new(Space::files_only(Box::new(|| Ok(SIZE)))),
        Workers::new(),
    );
    let id = new_id().unwrap();
    let (r, s, w) = (Arc::clone(&registry), Arc::clone(&space), workers.clone());
    let session = std::thread::spawn(move || {
        let t = transfer(id);
        let slot = r.claim(id, 1).unwrap();
        let space = s.reserve(&s.measure(), SIZE).ok();
        let staging = Staging::begin(&records, &t, &w).unwrap().reserving(space);
        lock(&slot).staging = Some(staging);
        let _held = Held::new(slot, 1);
        assert_eq!((r.unwritten(id), s.promised()), (SIZE, SIZE.into()));
        std::panic::panic_any("planned");
    });
    let panic = session.join().unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"planned"));
    assert!(registry.holds(id));
    assert_eq!(space.promised(), 0);
    workers.close(LIMIT).unwrap();
}

fn transfer(id: MessageId) -> Transfer {
    Transfer {
        id,
        size: SIZE,
        offered_name: b"a".to_vec(),
        landed_name: "a".into(),
        first_chunk: 0,
    }
}

#[test]
fn a_cut_transfer_that_fills_the_disk_resumes() {
    let rig = Rig::disk(SIZE);
    let id = rig.cut_transfer();
    let mut p = rig.connect();
    assert_eq!(p.try_offer(id, SIZE, "a"), Ok(0));
    assert_eq!(rig.ctx.space.promised(), u128::from(SIZE));
    let landed = rig.finish(&mut p, 0);
    assert!(matches!(landed, Ok(Outcome::Landed { .. })), "{landed:?}");
    rig.stop();
}

// The free space does not change with the cut, as for a tail that occupies
// no blocks. The refusal keeps the confirmed prefix, and a later offer
// resumes from it.
#[test]
fn a_sparse_tail_gives_no_space_and_a_refusal_keeps_the_prefix() {
    let free = Arc::new(std::sync::atomic::AtomicU64::new(CHUNK_SIZE - 1));
    let f = Arc::clone(&free);
    let rig = Rig::new(move || Ok(f.load(Ordering::SeqCst)));
    let id = plant(&rig.ctx.records, 2);
    let file = fs::OpenOptions::new()
        .write(true)
        .open(rig.ctx.records.staging_file(id))
        .unwrap();
    file.set_len(100 * SIZE).unwrap();
    drop(file);
    let mut p = rig.connect();
    assert_eq!(p.try_offer(id, SIZE, "a"), no_space());
    assert_eq!(rig.ctx.space.promised(), 0);
    assert!(!rig.ctx.registry.holds(id));
    assert_eq!(rig.staged_len(id), 2 * CHUNK_SIZE);
    free.store(CHUNK_SIZE, Ordering::SeqCst);
    assert_eq!(p.try_offer(id, SIZE, "a"), Ok(2));
    let landed = rig.finish(&mut p, 2);
    assert!(matches!(landed, Ok(Outcome::Landed { .. })), "{landed:?}");
    rig.stop();
}

#[test]
fn another_id_gets_no_space_from_a_tail_and_its_own_space_is_counted() {
    let rig = Rig::disk(SIZE);
    let id = rig.cut_transfer();
    let (mut p, mut other) = (rig.connect(), rig.connect());
    let small = new_id().unwrap();
    assert_eq!(other.try_offer(small, SIZE, "b"), no_space());
    assert_eq!(rig.staged_len(id), 2 * CHUNK_SIZE, "another id's tail");
    assert_eq!(other.try_offer(small, CHUNK_SIZE, "b"), Ok(0));
    assert_eq!(p.try_offer(id, SIZE, "a"), no_space());
    assert_eq!(rig.ctx.space.promised(), u128::from(CHUNK_SIZE));
    other.abort(Disposition::Discard);
    rig.wait_promised(0, "ABORT");
    assert_eq!(p.try_offer(id, SIZE, "a"), Ok(0));
    rig.stop();
}

// The session replaced on its id sends on without having read its end, before
// and after the receiver closed it: it ends without landing, and the other one
// lands the file.
#[test]
fn a_replaced_session_that_has_not_read_its_end_lands_nothing() {
    let rig = Rig::disk(SIZE);
    for closed in [false, true] {
        let id = rig.cut_transfer();
        let (mut a, mut b) = (rig.connect(), rig.connect());
        assert_eq!(a.try_offer(id, SIZE, "a"), Ok(0));
        let both = rig.workers.running().len();
        assert_eq!(b.try_offer(id, SIZE, "a"), Ok(0));
        assert_eq!(a.ended, None);
        if closed {
            let end = Instant::now() + LIMIT;
            while rig.workers.running().len() >= both {
                assert!(Instant::now() < end, "the replaced session runs on");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let (end, failed) = rig.finish(&mut a, 0).unwrap_err();
        // A reset can drop the ERROR DISPLACED it had received.
        assert!(
            end == displaced() || end == SessionEnd::Lost,
            "{end:?}, {failed:?}"
        );
        assert!(failed.is_some() || !closed, "each write was accepted");
        let got = rig.finish(&mut b, 0);
        assert!(matches!(got, Ok(Outcome::Landed { .. })), "{got:?}");
        rig.wait_promised(0, "the landing");
        assert!(!rig.ctx.records.staging_file(id).exists());
    }
    rig.stop();
}

// Two sessions offer the id of a cut transfer at once on a disk with room
// for one copy: whichever keeps the id lands it once, with its bytes intact.
#[test]
fn two_offers_at_once_of_a_cut_id_count_its_tail_once() {
    let rig = Rig::disk(SIZE);
    for _ in 0..20 {
        let id = rig.cut_transfer();
        let mut peers = [rig.connect(), rig.connect()];
        for p in &mut peers {
            p.send_offer(id, SIZE, "a");
        }
        let end = Instant::now() + LIMIT;
        while peers
            .iter()
            .any(|p| p.accepted.is_none() && p.outcome.is_none() && p.ended.is_none())
        {
            assert!(Instant::now() < end, "no reply");
            peers.iter_mut().for_each(Raw::poll);
            assert!(rig.ctx.space.promised() <= u128::from(SIZE));
        }
        // The second claim of the id replaced the first session, whose end can
        // follow its ACCEPT: it lands nothing, so only the other one goes on.
        if peers.iter().all(|p| p.accepted.is_some()) {
            while peers.iter().all(|p| p.ended.is_none()) {
                assert!(Instant::now() < end, "both sessions go on");
                peers.iter_mut().for_each(Raw::poll);
            }
        }
        let mut landed = 0;
        for p in &mut peers {
            if let Some(end) = p.ended {
                assert_eq!(end, displaced());
            } else if p.accepted.is_some() {
                let got = rig.finish(p, 0);
                assert!(matches!(got, Ok(Outcome::Landed { .. })), "{got:?}");
                landed += 1;
            }
        }
        assert_eq!(landed, 1);
        rig.wait_promised(0, "the landing");
        assert!(!rig.ctx.records.staging_file(id).exists());
    }
    rig.stop();
}
