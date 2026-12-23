use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use qconvoy_proto::receiver::Elsewhere;

use super::*;
use crate::landing::{LandJob, Lander, probe};
use crate::receiver::registry::lock;
use crate::staging::StagedFile;
use crate::testutil::TempDir;

// A re-offer whose reads straddle the end of a landing on another session:
// the lookup pauses between its reads while the landing thread records the
// id, removes its slot and removes its landing record. The offer must read
// as landed or in progress, never as a new id; reading the landed record
// first (as `3de5cdb` did) reads it as new, and the id lands twice.
#[test]
#[allow(clippy::disallowed_methods, reason = "a test thread")]
fn a_re_offer_straddling_the_end_of_a_landing_is_never_new() {
    let dir = TempDir::new("lookup");
    let staging = dir.path().join("in.staging");
    let landing = dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let records = Records::open(&staging, 1000).unwrap();
    let registry = Arc::new(Registry::default());
    let lander = Lander {
        landing_dir: landing.clone(),
        records: records.clone(),
        registry: Arc::clone(&registry),
        placement: probe(&staging, &landing, &records.dirs()).unwrap(),
        on_landed: Arc::new(|_, _| {}),
        stuck: Mutex::default(),
    };
    let id = MessageId::new_v7(now_ms(), [1; 10]);
    let data = b"payload";
    std::fs::write(records.staging_file(id), data).unwrap();
    let staged = StagedFile::at(&records.staging_file(id)).unwrap();
    // Session 1 holds the id from DIGEST until the landing thread finishes.
    lock(&registry.claim(id, 1).unwrap()).landing = true;
    let (jobs, rx) = mpsc::channel();
    let thread = std::thread::spawn(move || lander.run(rx));
    let land = || {
        let (reply, done) = mpsc::channel();
        jobs.send(LandJob {
            id,
            size: 7,
            base_name: "a.txt".into(),
            hash: *blake3::hash(data).as_bytes(),
            staged,
            peer: "192.0.2.1:50000".parse().unwrap(),
            reply,
        })
        .unwrap();
        assert_eq!(done.recv().unwrap(), Ok("a.txt".to_string()));
    };

    let got = read(&records, &registry, 2, id, 7, &|| false, &land);
    drop(jobs);
    thread.join().unwrap();
    assert!(
        got.landed.is_some() || got.elsewhere == Elsewhere::Landing,
        "the offer reads as a new id: {got:?}"
    );
    assert!(
        !registry.holds(id) && !records.has_intent(id),
        "the landing ended"
    );
}
