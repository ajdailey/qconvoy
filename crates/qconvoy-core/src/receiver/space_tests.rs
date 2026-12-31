use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

fn fixed(free: u64) -> Space {
    Space::with(Box::new(move || Ok(free)))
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
    let space = Space::with(Box::new(move || match f.load(Ordering::SeqCst) {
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
