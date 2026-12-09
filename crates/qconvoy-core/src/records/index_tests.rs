use std::collections::HashMap;

use qconvoy_proto::id::MessageId;

use super::*;
use crate::testutil::TempDir;

/// xorshift64: a fixed sequence, so a failure replays.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn slot(n: u64) -> Slot {
    let mut id = [0u8; 16];
    id[..8].copy_from_slice(&n.to_le_bytes());
    Slot {
        id: MessageId(id),
        hour: (n % 7) as u32,
        generation: (n % 3) as u8,
        offset: n * 104,
        len: 104,
    }
}

#[test]
fn a_slot_encodes_and_decodes_and_zeros_are_empty() {
    let s = Slot {
        offset: u64::MAX,
        len: u16::MAX,
        hour: u32::MAX,
        generation: u8::MAX,
        ..slot(9)
    };
    assert_eq!(decode(&encode(&s)), Some(s));
    assert_eq!(decode(&[0; 32]), None);
}

// Backward-shift deletion must leave every remaining id reachable from its
// home; a wrong shift loses ids silently. Random inserts, replacements and
// deletes through several doublings, checked against a map.
#[test]
fn random_inserts_and_deletes_match_a_map_through_growth() {
    let dir = TempDir::new("index");
    let mut index = Index::create(&dir.path().join("t.index"), 0).unwrap();
    let mut model: HashMap<MessageId, Slot> = HashMap::new();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for step in 0..30_000u64 {
        let n = rng.next() % 12_000;
        let s = Slot {
            offset: step,
            ..slot(n)
        };
        if rng.next().is_multiple_of(3) {
            let removed = index.remove(s.id, s.hour, s.generation).unwrap();
            assert_eq!(removed, model.remove(&s.id).is_some(), "step {step}");
        } else {
            let new = index.insert(s).unwrap();
            assert_eq!(new, model.insert(s.id, s).is_none(), "step {step}");
        }
        assert_eq!(index.len(), model.len() as u64);
    }
    assert!(index.slots() > MIN_SLOTS, "grew past {MIN_SLOTS}");
    assert!(index.len() * 2 <= index.slots());
    for n in 0..12_000 {
        let id = slot(n).id;
        assert_eq!(index.get(id).unwrap(), model.get(&id).copied(), "{n}");
    }
}

// The batched rebuild applies slots in home order with deferred block
// writes; a slot written to the wrong block, a block left unwritten or a
// reordered duplicate loses or corrupts an id silently. Batches with
// repeated ids, through several doublings, checked against a map.
#[test]
fn batched_inserts_match_a_map_through_growth() {
    let dir = TempDir::new("index");
    let mut index = Index::create(&dir.path().join("t.index"), 0).unwrap();
    let mut model: HashMap<MessageId, Slot> = HashMap::new();
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let mut step = 0u64;
    for size in [1usize, 700, 3000, 9000, 20_000] {
        let mut batch = Vec::new();
        for _ in 0..size {
            step += 1;
            let s = Slot {
                offset: step,
                ..slot(rng.next() % 25_000)
            };
            model.insert(s.id, s);
            batch.push(s);
        }
        index.insert_batch(&mut batch).unwrap();
        assert!(batch.is_empty());
        assert_eq!(index.len(), model.len() as u64);
    }
    assert!(index.slots() > MIN_SLOTS, "grew past {MIN_SLOTS}");
    assert!(index.len() * 2 <= index.slots());
    for n in 0..25_000 {
        let id = slot(n).id;
        assert_eq!(index.get(id).unwrap(), model.get(&id).copied(), "{n}");
    }
}

// An index created for a cap takes that many ids without growing, and grows
// on the next.
#[test]
fn an_index_grows_only_past_the_ids_it_was_created_for() {
    let dir = TempDir::new("index");
    let mut index = Index::create(&dir.path().join("t.index"), 4096).unwrap();
    assert_eq!(index.slots(), 8192);
    for n in 0..4096 {
        index.insert(slot(n)).unwrap();
    }
    assert_eq!(index.slots(), 8192);
    index.insert(slot(4096)).unwrap();
    assert_eq!(index.slots(), 16_384);
    assert!(Index::create(&dir.path().join("big.index"), u64::MAX).is_err());
}

#[test]
fn a_removal_names_its_log_and_spares_a_slot_of_another() {
    let dir = TempDir::new("index");
    let mut index = Index::create(&dir.path().join("t.index"), 0).unwrap();
    let s = slot(5);
    index.insert(s).unwrap();
    assert!(
        !index
            .remove(s.id, s.hour, s.generation.wrapping_add(1))
            .unwrap()
    );
    assert!(index.remove(s.id, s.hour, s.generation).unwrap());
    assert_eq!(index.get(s.id).unwrap(), None);
}

#[test]
fn the_index_file_is_removed_on_drop() {
    let dir = TempDir::new("index");
    let path = dir.path().join("t.index");
    let index = Index::create(&path, 0).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), MIN_SLOTS * SLOT);
    drop(index);
    assert!(!path.exists());
    let index = Index::create(&path, 5_000).unwrap();
    assert_eq!(index.slots(), 16_384);
}
