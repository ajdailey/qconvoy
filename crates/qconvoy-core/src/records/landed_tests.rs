use std::path::Path;

use qconvoy_proto::id::MessageId;

use super::*;
use crate::testutil::TempDir;

const HOUR: u64 = HOUR_MS;
const DAY: u64 = 24 * HOUR;

fn id(ms: u64, n: u32) -> MessageId {
    let mut random = [0u8; 10];
    random[3..7].copy_from_slice(&n.to_le_bytes());
    MessageId::new_v7(ms, random)
}

fn entry(id: MessageId, name: &str, landed_ms: u64) -> LandedEntry {
    LandedEntry {
        id,
        size: u64::from(id.0[9]),
        landed_name: name.into(),
        landed_ms,
    }
}

fn hash(e: &LandedEntry) -> [u8; 32] {
    *blake3::hash(&e.id.0).as_bytes()
}

fn open(dir: &Path) -> LandedLog {
    open_capped(dir, 1000)
}

fn open_capped(dir: &Path, cap: u64) -> LandedLog {
    std::fs::create_dir_all(dir.join("landed")).unwrap();
    LandedLog::open(dir, &dir.join("t.index"), cap).unwrap()
}

fn index_len(dir: &Path) -> u64 {
    std::fs::metadata(dir.join("t.index")).unwrap().len()
}

fn log_path(dir: &Path, hour: u64, generation: u8) -> std::path::PathBuf {
    dir.join("landed").join(format!("{hour}.{generation}.log"))
}

fn got(log: &LandedLog, id: MessageId) -> Option<LandedEntry> {
    log.get(id).unwrap().map(|(e, _)| e)
}

#[test]
fn an_entry_round_trips_at_each_name_length_and_a_flipped_byte_fails_its_check() {
    for len in [0, 21, 255] {
        let e = entry(id(5 * HOUR, 1), &"n".repeat(len), 77);
        let bytes = encode(&e, &[7; 32]).unwrap();
        assert_eq!(bytes.len(), 83 + len);
        assert_eq!(decode(&bytes), Some((e.clone(), [7; 32], 83 + len)));
        for at in [0, 2, 40, bytes.len() - 1] {
            let mut bad = bytes.clone();
            bad[at] ^= 1;
            assert_eq!(decode(&bad), None, "byte {at}");
        }
        assert_eq!(decode(&bytes[..bytes.len() - 1]), None);
    }
    assert_eq!(
        encode(&entry(id(0, 1), &"n".repeat(256), 0), &[0; 32]),
        None
    );
}

// A `len` outside 81 to 336 is refused before the entry is read further.
#[test]
fn an_out_of_range_length_is_refused() {
    let mut bytes = encode(&entry(id(0, 1), "a", 0), &[0; 32]).unwrap();
    bytes.resize(400, 0);
    for len in [0u16, 80, 337, u16::MAX] {
        bytes[..2].copy_from_slice(&len.to_le_bytes());
        assert_eq!(decode(&bytes), None, "{len}");
    }
}

#[test]
fn entries_survive_a_reopen_and_the_rebuilt_index_matches_the_logs() {
    let dir = TempDir::new("landed");
    let log = open(dir.path());
    let mut all = Vec::new();
    for n in 0..60u32 {
        let e = entry(
            id(100 * HOUR + u64::from(n % 3) * HOUR, n),
            &format!("f{n}.txt"),
            u64::from(n),
        );
        log.put(&e, &hash(&e)).unwrap();
        all.push(e);
    }
    let again = all[7].clone();
    log.put(&again, &hash(&again)).unwrap();
    assert_eq!(log.count(), 60);
    drop(log);
    let log = open(dir.path());
    assert_eq!(log.count(), 60);
    for e in &all {
        assert_eq!(log.get(e.id).unwrap(), Some((e.clone(), hash(e))));
        assert_eq!(
            read_entry(dir.path(), e.id).unwrap(),
            Some((e.clone(), hash(e)))
        );
    }
    assert_eq!(got(&log, id(100 * HOUR, 999)), None);
    assert_eq!(read_entry(dir.path(), id(100 * HOUR, 999)).unwrap(), None);
}

// IDXSIZE: the index is sized from the cap at start, so landings up to the
// cap never double it under the lookup lock.
#[test]
fn the_index_is_sized_from_the_cap_and_does_not_grow_up_to_it() {
    let dir = TempDir::new("landed-cap");
    let log = open_capped(dir.path(), 1_000_000);
    assert_eq!(index_len(dir.path()), 2_097_152 * 32);
    drop(log);
    write_log(dir.path(), 200, 4000);
    let log = open_capped(dir.path(), 5000);
    assert_eq!(index_len(dir.path()), 16_384 * 32);
    for n in 4000..5000u32 {
        let e = entry(id(200 * HOUR + u64::from(n), n), "c.bin", 1);
        log.put(&e, &hash(&e)).unwrap();
    }
    assert_eq!(log.count(), 5000);
    assert_eq!(index_len(dir.path()), 16_384 * 32);
}

/// Writes log `hour`.0 with `count` entries, without a sync per entry.
fn write_log(dir: &Path, hour: u64, count: u32) -> Vec<LandedEntry> {
    let mut bytes = Vec::new();
    let mut all = Vec::new();
    for n in 0..count {
        let e = entry(id(hour * HOUR + u64::from(n), n), "w.bin", 1);
        bytes.extend(encode(&e, &hash(&e)).unwrap());
        all.push(e);
    }
    std::fs::create_dir_all(dir.join("landed")).unwrap();
    std::fs::write(log_path(dir, hour, 0), bytes).unwrap();
    all
}

// Logs kept from a higher cap hold more ids than a lowered cap sizes the
// index for: the rebuild grows the index and every id stays reachable.
#[test]
fn a_start_with_more_entries_than_a_lowered_cap_serves_every_lookup() {
    let dir = TempDir::new("landed-lowered");
    let all = write_log(dir.path(), 300, 9000);
    let log = open_capped(dir.path(), 10);
    assert_eq!(log.count(), 9000);
    assert!(index_len(dir.path()) >= 2 * 9000 * 32);
    for e in &all {
        assert_eq!(got(&log, e.id).as_ref(), Some(e));
    }
    assert_eq!(got(&log, id(300 * HOUR, 99_999)), None);
}

// A crash during an append leaves part of an entry at the end of a log. The
// entry is absent after the restart (its landing record lands it again), the
// log is not treated as damaged, and the next append is clean.
#[test]
fn an_entry_cut_short_at_the_end_is_ignored_and_the_next_append_is_clean() {
    let src = TempDir::new("landed-src");
    let log = open(src.path());
    let first = entry(id(10 * HOUR, 1), "first.txt", 1);
    let second = entry(id(10 * HOUR, 2), "second.txt", 2);
    log.put(&first, &hash(&first)).unwrap();
    log.put(&second, &hash(&second)).unwrap();
    drop(log);
    let full = std::fs::read(log_path(src.path(), 10, 0)).unwrap();
    let first_len = 83 + 9;
    let mut tails: Vec<Vec<u8>> = (first_len..full.len())
        .map(|cut| full[..cut].to_vec())
        .collect();
    let mut zeros = full[..first_len].to_vec();
    zeros.extend([0; 4096]);
    tails.push(zeros);
    for bytes in tails {
        let dir = TempDir::new("landed-torn");
        std::fs::create_dir_all(dir.path().join("landed")).unwrap();
        std::fs::write(log_path(dir.path(), 10, 0), &bytes).unwrap();
        let log = open(dir.path());
        let cut = bytes.len();
        assert_eq!(got(&log, first.id), Some(first.clone()), "cut {cut}");
        assert_eq!(got(&log, second.id), None, "cut {cut}");
        let third = entry(id(10 * HOUR, 3), "third.txt", 3);
        log.put(&third, &hash(&third)).unwrap();
        drop(log);
        let log = open(dir.path());
        assert_eq!(log.count(), 2, "cut {cut}");
        assert_eq!(got(&log, third.id), Some(third), "cut {cut}");
        assert_eq!(
            std::fs::metadata(log_path(dir.path(), 10, 0))
                .unwrap()
                .len(),
            first_len as u64 + 83 + 9,
            "cut {cut}"
        );
    }
}

// A damaged entry with a valid one after it: the log stays as it is, an id
// of that hour it does not hold is refused, other hours are unaffected, and
// the hour's next entry goes to generation 1.
#[test]
fn a_damaged_log_refuses_unknown_ids_of_its_hour_and_serves_the_rest() {
    let dir = TempDir::new("landed-damaged");
    let log = open(dir.path());
    let entries: Vec<LandedEntry> = (0..3)
        .map(|n| entry(id(20 * HOUR, n), &format!("d{n}"), 5))
        .collect();
    for e in &entries {
        log.put(e, &hash(e)).unwrap();
    }
    let other = entry(id(21 * HOUR, 9), "other", 5);
    log.put(&other, &hash(&other)).unwrap();
    drop(log);
    let path = log_path(dir.path(), 20, 0);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[83 + 2 + 30] ^= 1;
    std::fs::write(&path, &bytes).unwrap();

    let log = open(dir.path());
    assert_eq!(got(&log, entries[0].id), Some(entries[0].clone()));
    assert_eq!(got(&log, entries[2].id), Some(entries[2].clone()));
    assert!(log.get(entries[1].id).is_err());
    assert!(log.get(id(20 * HOUR, 50)).is_err());
    assert!(read_entry(dir.path(), id(20 * HOUR, 50)).is_err());
    assert_eq!(got(&log, other.id), Some(other));
    assert_eq!(got(&log, id(21 * HOUR, 50)), None);

    let late = entry(id(20 * HOUR, 60), "late", 6);
    log.put(&late, &hash(&late)).unwrap();
    assert!(log_path(dir.path(), 20, 1).exists());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        bytes,
        "the damaged log is kept"
    );
    drop(log);
    let log = open(dir.path());
    assert_eq!(got(&log, late.id), Some(late));
    assert!(log.get(id(20 * HOUR, 51)).is_err());
}

#[test]
fn pruning_deletes_whole_hours_once_both_times_are_old() {
    let dir = TempDir::new("landed-prune");
    let log = open(dir.path());
    let now = 30 * DAY;
    let kept = 7 * DAY;
    // Hour long past, landed long ago: deleted.
    let gone: Vec<LandedEntry> = (0..5)
        .map(|n| entry(id(10 * DAY, n), "gone", 10 * DAY))
        .collect();
    // Hour long past, landed within the retention: a late landing, kept.
    let late = entry(id(10 * DAY + 2 * HOUR, 1), "late", now - DAY);
    // Recent hour: kept.
    let fresh = entry(id(now - DAY, 1), "fresh", now - DAY);
    for e in gone.iter().chain([&late, &fresh]) {
        log.put(e, &hash(e)).unwrap();
    }
    assert_eq!(log.prune(now, kept, &|| true), 0, "canceled first");
    assert_eq!(log.count(), 7);
    assert_eq!(log.prune(now, kept, &|| false), 5);
    assert_eq!(log.count(), 2);
    assert!(!log_path(dir.path(), 10 * 24, 0).exists());
    for e in &gone {
        assert_eq!(got(&log, e.id), None);
    }
    assert_eq!(got(&log, late.id), Some(late.clone()));
    assert_eq!(got(&log, fresh.id), Some(fresh));
    drop(log);
    assert_eq!(open(dir.path()).count(), 2);
    // A landing of an expired hour after its log was deleted starts it again.
    let log = open(dir.path());
    let again = entry(id(10 * DAY, 77), "again", now);
    log.put(&again, &hash(&again)).unwrap();
    assert_eq!(log.prune(now, kept, &|| false), 0);
    assert_eq!(got(&log, again.id), Some(again));
}

// MEMGROW: process memory holds one summary per log and per damaged hour,
// not per entry.
#[test]
fn memory_does_not_grow_with_entries() {
    let dir = TempDir::new("landed-mem");
    let log = open(dir.path());
    for n in 0..200u32 {
        let e = entry(id(40 * HOUR + u64::from(n), n), "same-hour.bin", 1);
        log.put(&e, &hash(&e)).unwrap();
        assert_eq!(log.memory_items(), 1);
    }
    assert_eq!(log.count(), 200);
    drop(log);
    assert_eq!(open(dir.path()).memory_items(), 1);
}

#[test]
fn log_names_parse_only_in_their_written_form() {
    assert_eq!(parse_log_name("12.0.log"), Some((12, 0)));
    assert_eq!(parse_log_name("12.255.log"), Some((12, 255)));
    for bad in [
        "12.256.log",
        "+12.0.log",
        "012.0.log",
        "12.0",
        "12.log",
        "a.0.log",
    ] {
        assert_eq!(parse_log_name(bad), None, "{bad}");
    }
}

// A measurement: the index rebuild from 1,000,000 entries with 21-byte names
// over 168 hours, and lookups after it.
// cargo test --release -p qconvoy-core --lib rebuild_from_a_million -- --ignored --nocapture
#[test]
#[ignore]
fn rebuild_from_a_million_entries() {
    use std::io::Write;
    use std::time::Instant;
    let dir = TempDir::new("landed-measure");
    std::fs::create_dir_all(dir.path().join("landed")).unwrap();
    let total = 1_000_000u32;
    let hours = 168u32;
    let mut sample = Vec::new();
    for h in 0..hours {
        let hour = u64::from(1000 + h);
        let file = std::fs::File::create(log_path(dir.path(), hour, 0)).unwrap();
        let mut out = std::io::BufWriter::new(file);
        for n in (h..total).step_by(hours as usize) {
            let i = id(hour * HOUR + u64::from(n), n);
            let e = entry(i, &format!("f-{n:015}.bin"), 1);
            out.write_all(&encode(&e, &hash(&e)).unwrap()).unwrap();
            if n % 100 == 0 {
                sample.push(i);
            }
        }
    }
    let bytes: u64 = std::fs::read_dir(dir.path().join("landed"))
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .sum();
    let start = Instant::now();
    let log = open_capped(dir.path(), 1_000_000);
    let rebuild = start.elapsed();
    assert_eq!(log.count(), total as usize);
    let index = std::fs::metadata(dir.path().join("t.index")).unwrap().len();
    let start = Instant::now();
    for i in &sample {
        assert!(log.get(*i).unwrap().is_some());
    }
    let lookup = start.elapsed() / sample.len() as u32;
    println!(
        "entries {total}, logs {hours}, log bytes {bytes}, index bytes {index}, \
         rebuild {rebuild:?}, lookup {lookup:?}, memory items {}",
        log.memory_items()
    );
}
