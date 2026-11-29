//! Landing recovery at receiver start for each state a crash leaves behind.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use qconvoy_core::clock::new_id;
use qconvoy_core::receiver::ReceiverSettings;
use qconvoy_core::records::{IntentEntry, LandedEntry, Records};

#[test]
fn recovery_finishes_a_linked_landing_and_drops_records_it_cannot_finish() {
    let _watchdog =
        watchdog("recovery_finishes_a_linked_landing_and_drops_records_it_cannot_finish");
    let dir = TempDir::new("recover-states");
    let mut s = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), dir.path().join("in"));
    s.staging_dir = dir.path().join("in.staging");
    std::fs::create_dir_all(&s.landing_dir).unwrap();
    let records = Records::open(&s.staging_dir).unwrap();
    let intent = |id, size, name: &str| {
        records
            .put_intent(&IntentEntry {
                id,
                size,
                landed_name: name.into(),
            })
            .unwrap();
    };
    // Crash after the hard link, before the staging name was removed.
    let linked = new_id().unwrap();
    std::fs::write(records.staging_file(linked), b"linked").unwrap();
    std::fs::hard_link(records.staging_file(linked), s.landing_dir.join("c.txt")).unwrap();
    intent(linked, 6, "c.txt");
    // Crash after the landed record, before the landing record was removed.
    let done = new_id().unwrap();
    records
        .put_landed(&LandedEntry {
            id: done,
            size: 4,
            landed_name: "d.txt".into(),
            landed_ms: 1,
        })
        .unwrap();
    intent(done, 4, "d.txt");
    // Neither file left.
    let lost = new_id().unwrap();
    intent(lost, 6, "e.txt");
    // A staging file shorter than the record.
    let short = new_id().unwrap();
    std::fs::write(records.staging_file(short), b"abc").unwrap();
    intent(short, 6, "f.txt");
    // A landing record that does not parse.
    let corrupt = s
        .staging_dir
        .join("records")
        .join("landing")
        .join(new_id().unwrap().to_string());
    std::fs::write(&corrupt, b"not a record").unwrap();

    let rx = start_with(s, psk());
    assert_eq!(std::fs::read(rx.landing.join("c.txt")).unwrap(), b"linked");
    assert_eq!(
        records.landed(linked).unwrap().unwrap().landed_name,
        "c.txt"
    );
    assert!(!records.staging_file(linked).exists());
    assert_eq!(records.landed(done).unwrap().unwrap().landed_name, "d.txt");
    for (id, name) in [(lost, "e.txt"), (short, "f.txt")] {
        assert!(records.landed(id).unwrap().is_none(), "{name}");
        assert!(!rx.landing.join(name).exists(), "{name}");
    }
    let mut landed: Vec<String> = std::fs::read_dir(&rx.landing)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    landed.sort();
    assert_eq!(landed, ["c.txt"]);
    let left = records.intents();
    assert_eq!(left.len(), 1, "only the corrupt record stays");
    assert!(left[0].is_err());
    assert!(corrupt.exists(), "a corrupt record is left in place");
    let received = rx.received.lock().unwrap().clone();
    assert_eq!(received.len(), 1, "{received:?}");
    rx.stop();
}
