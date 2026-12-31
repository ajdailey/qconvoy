//! Multi-GB transfer and the deadline measurements. Too slow for the gate:
//! run in release mode with
//! `cargo test --release -p qconvoy-core --test slow -- --ignored --nocapture`.

// Helper functions and closures outside #[test] bodies, and test threads.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

mod common;

use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::clock::new_id;
use qconvoy_core::sender::{Item, ItemOutcome, hash_file, send};
use qconvoy_core::workers::Workers;
use qconvoy_proto::limits::chunk_count;
use qconvoy_proto::sender::Outcome;

const GIB: u64 = 1024 * MIB;

#[test]
#[ignore = "multi-GB; release-mode CI step"]
fn a_multi_gb_file_survives_a_cut_and_lands_intact() {
    let _watchdog = watchdog_for(
        "a_multi_gb_file_survives_a_cut_and_lands_intact",
        Duration::from_secs(3600),
    );
    log_to_stderr();
    let dir = TempDir::new("multigb");
    let rx = start_receiver(dir.path(), psk());
    let src = dir.path().join("big.bin");
    let size = 3 * GIB + 12_345;
    generate(&src, size, 11);
    let proxy = Proxy::new(rx.addr, 3 * GIB / 2);
    let probe = rx.probe(Duration::from_secs(2));
    let events = Events::default();
    let ev = events.clone();
    let workers = Workers::new();
    let start = Instant::now();
    let outcomes = send(
        sender_settings(proxy.addr),
        psk(),
        vec![Item::new(src.clone(), "big.bin".into()).unwrap()],
        &workers,
        Arc::new(move |e| ev.0.lock().unwrap().push(e)),
    )
    .unwrap();
    let took = start.elapsed();
    workers.close(Duration::from_secs(10)).unwrap();
    drop(probe);
    assert!(
        matches!(outcomes[0], ItemOutcome::Landed { .. }),
        "{outcomes:?}; proxy error: {:?}",
        proxy.error()
    );
    let resumed = events.resumed();
    assert!(
        resumed.first().is_some_and(|r| r % SYNC_BYTES == 0),
        "no resume at a sync boundary after the cut: {resumed:?}; proxy error: {:?}",
        proxy.error()
    );
    events.assert_resumed_cleanly();
    assert_eq!(hash_of(&src), hash_of(&rx.landing.join("big.bin")));
    println!(
        "multi-GB: {} bytes in {:.1} s, resumed at {:?}",
        size,
        took.as_secs_f64(),
        resumed.first()
    );
    rx.stop();
}

/// DIGEST-to-outcome time with `n` sessions sending `DIGEST` at once, each
/// for a file of `size` bytes.
fn landing_queue(n: usize, size: u64) -> Vec<Duration> {
    let dir = TempDir::new("queue");
    let mut rx_settings = qconvoy_core::receiver::ReceiverSettings::new(
        "127.0.0.1:0".parse().unwrap(),
        dir.path().join("in"),
    );
    rx_settings.staging_dir = dir.path().join("in.staging");
    rx_settings.sessions = n;
    let rx = start_with(rx_settings, psk());
    let src = dir.path().join("q.bin");
    generate(&src, size, 12);
    let hash = *hash_of(&src).as_bytes();
    let barrier = Arc::new(Barrier::new(n));
    let threads: Vec<_> = (0..n)
        .map(|_| {
            let (addr, src, barrier) = (rx.addr, src.clone(), Arc::clone(&barrier));
            std::thread::spawn(move || {
                let mut raw = Raw::connect(addr, psk());
                raw.offer(new_id().unwrap(), size, "q.bin");
                raw.send_chunks(&src, 0, chunk_count(size)).unwrap();
                barrier.wait();
                let start = Instant::now();
                let outcome = raw.digest(hash, Duration::from_secs(300)).unwrap();
                assert!(
                    matches!(outcome, Some(Outcome::Landed { .. })),
                    "{outcome:?}"
                );
                start.elapsed()
            })
        })
        .collect();
    let times = threads.into_iter().map(|t| t.join().unwrap()).collect();
    rx.stop();
    times
}

#[test]
#[ignore = "measurement"]
fn measure_the_landing_queue() {
    let _watchdog = watchdog_for("measure_the_landing_queue", Duration::from_secs(3600));
    for (n, size) in [(1, 256 * MIB), (16, 64 * MIB), (16, 256 * MIB)] {
        let mut times = landing_queue(n, size);
        times.sort();
        println!(
            "landing queue: {n} sessions x {} MiB: min {:?} median {:?} max {:?}",
            size / MIB,
            times[0],
            times[times.len() / 2],
            times[times.len() - 1]
        );
    }
}

#[test]
#[ignore = "measurement"]
fn measure_the_second_read_hash_rate() {
    let _watchdog = watchdog_for(
        "measure_the_second_read_hash_rate",
        Duration::from_secs(3600),
    );
    let dir = TempDir::new("hashrate");
    let src = dir.path().join("h.bin");
    let size = 2 * GIB;
    generate(&src, size, 13);
    let token = CancelToken::new();
    for _ in 0..2 {
        let start = Instant::now();
        hash_file(&src, &token).unwrap();
        let secs = start.elapsed().as_secs_f64();
        println!(
            "second-read hash: {} MiB in {secs:.2} s = {:.0} MiB/s",
            size / MIB,
            (size / MIB) as f64 / secs
        );
    }
}
