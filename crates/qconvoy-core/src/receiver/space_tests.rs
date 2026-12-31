use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

fn fixed(free: u64) -> Space {
    Space::files_only(Box::new(move || Ok(free)))
}

#[test]
fn a_reservation_lowers_the_space_left_until_written_or_dropped() {
    let space = fixed(100);
    let mut a = space.reserve(&space.measure(), 60).ok().unwrap();
    assert_eq!(space.measure().left(0), 40);
    assert_eq!(space.measure().left(60), 100, "own transfer not counted");
    a.wrote(25);
    assert_eq!((a.left(), space.measure().left(0)), (35, 65));
    a.wrote(1000);
    assert_eq!((a.left(), space.promised()), (0, 0));
    let b = space.reserve(&space.measure(), 100).ok().unwrap();
    assert_eq!(space.reserve(&space.measure(), 1).err(), Some(0));
    drop(a);
    assert_eq!(space.promised(), 100);
    drop(b);
    assert_eq!(space.promised(), 0);
}

// Both offers read the free space before either reserves; the second must
// count the first, also when the first was written and released since.
#[test]
fn a_grant_after_the_measurement_is_counted() {
    let space = fixed(100);
    let (one, two) = (space.measure(), space.measure());
    let a = space.reserve(&one, 60).ok().unwrap();
    assert_eq!(space.reserve(&two, 60).err(), Some(40));
    drop(a);
    assert_eq!(space.reserve(&two, 60).err(), Some(40));
    assert!(space.reserve(&space.measure(), 60).is_ok());
}

#[test]
fn offers_at_once_never_exceed_the_free_space() {
    const EACH: u64 = 30;
    let space = Arc::new(fixed(100));
    let start = Arc::new(Barrier::new(16));
    #[allow(clippy::disallowed_methods, reason = "test threads")]
    let threads: Vec<_> = (0..16)
        .map(|_| {
            let (space, start) = (Arc::clone(&space), Arc::clone(&start));
            std::thread::spawn(move || {
                start.wait();
                space.reserve(&space.measure(), EACH).ok()
            })
        })
        .collect();
    let held: Vec<_> = threads
        .into_iter()
        .filter_map(|t| t.join().unwrap())
        .collect();
    assert_eq!(held.len(), 3);
    assert_eq!(space.promised(), 90);
    drop(held);
    assert_eq!(space.promised(), 0);
}

#[test]
fn sizes_near_the_u64_limit_do_not_wrap() {
    let space = fixed(u64::MAX);
    let a = space.reserve(&space.measure(), u64::MAX).ok().unwrap();
    assert_eq!(space.reserve(&space.measure(), 1).err(), Some(0));
    assert!(space.reserve(&space.measure(), 0).is_ok());
    drop(a);
    let small = fixed(10);
    assert_eq!(small.reserve(&small.measure(), u64::MAX).err(), Some(10));
    assert_eq!(small.promised(), 0, "a refusal reserves nothing");
}

#[test]
fn an_unknown_free_space_accepts_any_size_and_still_counts_it() {
    let free = Arc::new(AtomicU64::new(0));
    let f = Arc::clone(&free);
    // 0 stands for a failed query.
    let space = Space::files_only(Box::new(move || match f.load(Ordering::SeqCst) {
        0 => Err(io::Error::other("no answer")),
        n => Ok(n),
    }));
    let a = space.reserve(&space.measure(), u64::MAX).ok().unwrap();
    let b = space.reserve(&space.measure(), u64::MAX).ok().unwrap();
    assert_eq!(space.measure().left(0), u64::MAX);
    assert_eq!(space.promised(), 2 * u128::from(u64::MAX));
    free.store(100, Ordering::SeqCst);
    assert_eq!(space.measure().left(0), 0);
    drop((a, b));
    assert_eq!(space.measure().left(0), 100);
}

#[test]
fn an_offer_as_large_as_the_free_space_is_refused_and_a_small_file_fits_a_small_disk() {
    const MIB: u64 = 1024 * 1024;
    for free in [
        0,
        1,
        RECORDS,
        RECORDS + 1,
        64 * 1024,
        MIB,
        24 * MIB,
        1 << 40,
    ] {
        let space = Space::with(Box::new(move || Ok(free)));
        let most = free.saturating_sub(RECORDS);
        assert_eq!(space.measure().left(0), most);
        let over = space.reserve(&space.measure(), free.max(1));
        assert_eq!(over.err(), Some(most), "{free} free");
        assert!(space.reserve(&space.measure(), most).is_ok(), "{free} free");
    }
}

#[test]
fn each_transfer_held_keeps_room_for_its_records() {
    let space = Space::with(Box::new(|| Ok(4 * RECORDS)));
    let at_once = space.measure();
    let mut a = space.reserve(&at_once, RECORDS).ok().unwrap();
    assert_eq!(space.measure().left(0), RECORDS);
    assert_eq!(space.measure().left(RECORDS), 3 * RECORDS, "its own offer");
    assert_eq!(
        space.reserve(&at_once, RECORDS + 1).err(),
        Some(RECORDS),
        "measured before the first"
    );
    a.wrote(RECORDS);
    assert_eq!(space.measure().left(0), 2 * RECORDS, "the records stay");
    drop(a);
    assert_eq!(space.measure().left(0), 3 * RECORDS);
}

// A disk in 4 KiB blocks that also takes the records of each transfer. The
// transfers accepted never find it full.
#[test]
fn accepted_transfers_and_their_records_never_fill_a_model_disk() {
    const BLOCK: u64 = 4096;
    const CHUNK: u64 = 1024 * 1024;
    // The last block of the file is counted with the file.
    const BESIDE: u64 = RECORDS - BLOCK;
    for disk in [CHUNK, 16 * CHUNK, 100 * CHUNK] {
        let used = Arc::new(AtomicU64::new(0));
        let u = Arc::clone(&used);
        let space = Space::with(Box::new(move || Ok(disk - u.load(Ordering::SeqCst))));
        let mut next = 0x9E37_79B9_u64;
        let mut random = |below: u64| {
            next ^= next << 13;
            next ^= next >> 7;
            next ^= next << 17;
            next % below
        };
        let mut running: Vec<(Reservation, u64)> = Vec::new();
        let (mut refused, mut landed) = (0, 0);
        for _ in 0..20_000 {
            if running.len() < 16 && random(2) == 0 {
                // All that is left, or any size up to a quarter of the disk.
                let size = match random(4) {
                    0 => space.measure().left(0).max(1),
                    _ => random(disk / 4) + 1,
                };
                match space.reserve(&space.measure(), size) {
                    Ok(held) => {
                        used.fetch_add(BESIDE, Ordering::SeqCst);
                        running.push((held, 0));
                    }
                    Err(_) => refused += 1,
                }
            } else if !running.is_empty() {
                let at = random(running.len() as u64) as usize;
                let (held, taken) = &mut running[at];
                let chunk = held.left().min(CHUNK);
                held.wrote(chunk);
                let blocks = chunk.div_ceil(BLOCK) * BLOCK;
                *taken += blocks;
                used.fetch_add(blocks, Ordering::SeqCst);
                if held.left() == 0 {
                    let (_, taken) = running.swap_remove(at);
                    let now = used.load(Ordering::SeqCst);
                    assert!(now <= disk, "{now} of {disk} used");
                    used.fetch_sub(taken + BESIDE, Ordering::SeqCst);
                    landed += 1;
                }
            }
            let now = used.load(Ordering::SeqCst);
            assert!(now <= disk, "{now} of {disk} used");
        }
        assert!(refused > 100 && landed > 100, "{refused} {landed}");
    }
}
