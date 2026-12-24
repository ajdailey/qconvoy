//! The stall record sees a stall the log ring no longer shows: one evicted
//! by later lines, and one logged while the ring is full.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use qconvoy_app::keymap::Program;
use qconvoy_app::logs::{self, RING_LINES};
use qconvoy_app::watchdog::record::{self, Kind, Mark};
use qconvoy_app::watchdog::{Breadcrumb, Ran, Runner};

/// Runs a task under `label` that blocks past the budget.
fn stall(runner: &mut Runner, label: &'static str) {
    let ran = runner.run(label, || std::thread::sleep(Duration::from_millis(150)));
    assert!(matches!(ran, Ran::Stalled(_)), "{ran:?}");
}

fn ring_names(label: &str) -> bool {
    logs::get()
        .unwrap()
        .lines()
        .iter()
        .any(|l| l.contains(&format!("UI task {label} took")))
}

#[test]
fn the_record_keeps_stalls_the_log_ring_lost() {
    // The debug file stays off, so nothing is written under the directory.
    let unused = std::env::temp_dir().join(format!("qconvoy-stall-{}", std::process::id()));
    let logs = logs::install(Program::Send, &unused).unwrap();
    let mut runner = Runner::new(Arc::new(Breadcrumb::default()));

    stall(&mut runner, "early-stall");
    for i in 0..RING_LINES {
        log::info!("filler {i}");
    }
    assert!(!ring_names("early-stall"), "the ring evicted the stall");
    let all = record::since(&Mark::default(), Kind::Task);
    assert!(
        all.iter().any(|l| l.contains("UI task early-stall took")),
        "{all:#?}"
    );

    let mark = Mark::now();
    let len = logs.lines().len();
    assert_eq!(len, RING_LINES, "the ring is full");
    stall(&mut runner, "full-ring-stall");
    assert!(
        logs.lines().get(len).is_none(),
        "a ring length taken before the stall shows nothing after it"
    );
    let s = record::since(&mark, Kind::Task);
    assert_eq!(s.len(), 1, "{s:#?}");
    assert!(s[0].starts_with("UI task full-ring-stall took "), "{s:#?}");
}
