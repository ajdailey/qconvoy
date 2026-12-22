//! Controller tests of the Send connection indicator and announcements:
//! Test Connection, a batch, a retry wait and Cancel, each transition with
//! its announce flag; the announcement of a landed row and of an unknown outcome.

use std::sync::Arc;

use qconvoy_core::sender::ItemOutcome;

use super::tests::{Rig, bare_with, rig};
use crate::connection::Connection::{self, Failed, Idle, Pending, Up};
use crate::keymap::CommandId;
use crate::testkit::{FakeEngine, key_file};
use crate::view::Request;

/// The indicator states shown since `from`, with their announce flags.
fn shown(r: &Rig, from: usize) -> Vec<(Connection, bool)> {
    r.c.view().rec.connection[from..].to_vec()
}

fn rig_with(edit: impl FnOnce(&mut FakeEngine)) -> Rig {
    let mut engine = Arc::try_unwrap(FakeEngine::new(true))
        .ok()
        .expect("one owner");
    edit(&mut engine);
    let mut r = bare_with(Arc::new(engine), |_| {});
    let (key, _) = key_file(r.dir.path());
    r.c.set_host("receiver.example.test");
    r.c.set_key_file(Some(key));
    r.settle();
    r
}

#[test]
fn a_test_that_succeeds_announces_connecting_and_its_end() {
    let mut r = rig(true);
    assert_eq!(shown(&r, 0), [(Idle, false)]);
    r.c.command(CommandId::TestConnection);
    assert_eq!(shown(&r, 1), [(Pending, true)]);
    r.engine.release();
    r.settle();
    assert_eq!(shown(&r, 2), [(Idle, true)]);
}

#[test]
fn a_failed_test_announces_connecting_and_failed() {
    let mut r = rig_with(|e| e.test_result = Err("connection refused".into()));
    r.c.command(CommandId::TestConnection);
    r.engine.release();
    r.settle();
    assert_eq!(shown(&r, 1), [(Pending, true), (Failed, true)]);
}

#[test]
fn cancel_of_a_test_is_idle() {
    let mut r = rig(true);
    r.c.command(CommandId::TestConnection);
    r.c.command(CommandId::Cancel);
    r.settle();
    assert_eq!(shown(&r, 1), [(Pending, true), (Idle, true)]);
}

#[test]
fn a_batch_is_pending_then_up_and_idle_after_it_ends() {
    let mut r = rig(true);
    r.c.set_sessions(1);
    r.add(&["a", "b"]);
    let from = r.c.view().rec.connection.len();
    r.c.command(CommandId::Send);
    assert_eq!(r.c.connection(), Pending);
    r.until(|c| c.connection() == Up);
    r.engine.release();
    r.until(|c| c.batch.is_none());
    r.settle();
    assert_eq!(shown(&r, from), [(Pending, true), (Up, true), (Idle, true)]);
}

#[test]
fn a_batch_that_connects_and_has_failed_rows_ends_idle() {
    let mut r = rig_with(|e| e.outcome = |_| ItemOutcome::Failed("disk full".into()));
    r.add(&["a"]);
    let from = r.c.view().rec.connection.len();
    r.c.command(CommandId::Send);
    r.until(|c| c.connection() == Up);
    r.engine.release();
    r.until(|c| c.batch.is_none());
    assert_eq!(shown(&r, from), [(Pending, true), (Up, true), (Idle, true)]);
}

#[test]
fn a_failure_stays_until_the_next_attempt() {
    let mut r = rig_with(|e| e.test_result = Err("connection refused".into()));
    r.c.command(CommandId::TestConnection);
    r.engine.release();
    r.settle();
    r.c.set_host("other.example.test");
    r.settle();
    assert_eq!(r.c.connection(), Failed);
    r.c.command(CommandId::TestConnection);
    assert_eq!(r.c.connection(), Pending);
}

#[test]
fn a_canceled_batch_is_idle() {
    let mut r = rig(true);
    r.add(&["a"]);
    let from = r.c.view().rec.connection.len();
    r.c.command(CommandId::Send);
    r.until(|c| c.connection() == Up);
    r.c.command(CommandId::Cancel);
    r.until(|c| c.batch.is_none());
    assert_eq!(shown(&r, from), [(Pending, true), (Up, true), (Idle, true)]);
}

#[test]
fn a_cancel_that_leaves_the_outcome_unknown_shows_and_announces_it() {
    let mut r = rig_with(|e| {
        e.canceled = |_| ItemOutcome::Unknown("canceled after the whole file was sent".into());
    });
    r.add(&["a"]);
    let from = r.c.view().rec.connection.len();
    r.c.command(CommandId::Send);
    r.until(|c| c.connection() == Up);
    r.c.command(CommandId::Cancel);
    r.until(|c| c.batch.is_none());
    r.settle();
    assert_eq!(r.c.view().statuses(), ["Outcome unknown"]);
    assert_eq!(
        r.c.view().rec.status,
        "Done - 0 landed, 0 failed, 0 canceled, 1 outcome unknown"
    );
    assert!(r.c.view().rec.requests.iter().any(|q| matches!(
        q,
        Request::Announce(t) if t == "a: Outcome unknown"
    )));
    assert_eq!(shown(&r, from), [(Pending, true), (Up, true), (Idle, true)]);
    r.c.select(&[0]);
    assert!(
        r.c.view()
            .details
            .contains("Outcome unknown: canceled after the whole file was sent"),
        "{}",
        r.c.view().details
    );
}

#[test]
fn a_batch_that_never_connects_and_fails_is_failed() {
    let mut r = rig_with(|e| {
        e.connects = false;
        e.outcome = |_| ItemOutcome::Failed("connection refused".into());
    });
    r.add(&["a"]);
    let from = r.c.view().rec.connection.len();
    r.c.command(CommandId::Send);
    r.engine.release();
    r.until(|c| c.batch.is_none());
    assert_eq!(shown(&r, from), [(Pending, true), (Failed, true)]);
}

#[test]
fn a_retry_on_an_established_session_stays_up() {
    let mut r = rig_with(|e| e.retries_connected = true);
    r.add(&["a"]);
    r.c.command(CommandId::Send);
    r.until(|c| {
        c.connection() == Up
            && c.table
                .rows()
                .first()
                .is_some_and(|row| row.note.as_deref() == Some("the receiver did not reply"))
    });
    r.engine.release();
    r.until(|c| c.batch.is_none());
    assert_eq!(r.c.connection(), Idle);
}

#[test]
fn a_row_that_fails_after_connecting_and_before_sending_ends_idle() {
    let mut r = rig_with(|e| {
        e.sends = false;
        e.outcome = |_| ItemOutcome::Failed("open: not found".into());
    });
    r.add(&["a"]);
    let from = r.c.view().rec.connection.len();
    r.c.command(CommandId::Send);
    r.engine.release();
    r.until(|c| c.batch.is_none());
    assert_eq!(shown(&r, from), [(Pending, true), (Up, true), (Idle, true)]);
}

#[test]
fn a_failed_connect_is_failed_with_its_error_until_the_retry_starts() {
    let mut r = rig_with(|e| {
        e.connects = false;
        e.reconnects = true;
    });
    r.add(&["a"]);
    let from = r.c.view().rec.connection.len();
    r.c.command(CommandId::Send);
    // Fail, then the wait: the engine holds after reporting the retry.
    r.until(|c| c.connection() == Failed);
    r.settle();
    assert_eq!(r.c.connection(), Failed);
    assert_eq!(
        r.c.view().rec.status,
        "Connection failed: connection refused; retry in 1s"
    );
    assert!(r.c.batch.is_some(), "the batch still runs");
    // The retry starts, connects and lands.
    r.engine.release();
    r.until(|c| c.batch.is_none());
    assert_eq!(
        shown(&r, from),
        [
            (Pending, true),
            (Failed, true),
            (Pending, true),
            (Up, true),
            (Idle, true)
        ]
    );
    assert!(
        r.c.view().rec.status.contains("1 landed"),
        "{}",
        r.c.view().rec.status
    );
}

#[test]
fn a_source_retry_names_the_row_and_leaves_the_connection_pending() {
    let mut r = rig_with(|e| e.retries_source = true);
    r.add(&["a"]);
    let from = r.c.view().rec.connection.len();
    r.c.command(CommandId::Send);
    r.until(|c| c.view().rec.status == "a: open: in use; retry in 1s");
    assert_eq!(r.c.connection(), Pending);
    r.engine.release();
    r.until(|c| c.batch.is_none());
    assert_eq!(shown(&r, from), [(Pending, true), (Up, true), (Idle, true)]);
    assert!(
        r.c.view().rec.status.contains("1 landed"),
        "{}",
        r.c.view().rec.status
    );
}

#[test]
fn each_landed_row_is_announced_once() {
    let mut r = rig(true);
    r.add(&["a", "b"]);
    r.c.command(CommandId::Send);
    r.engine.release();
    r.until(|c| c.batch.is_none());
    r.settle();
    let mut said: Vec<&str> =
        r.c.view()
            .rec
            .requests
            .iter()
            .filter_map(|q| match q {
                Request::Announce(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
    said.sort_unstable();
    assert_eq!(said, ["a: Landed", "b: Landed"]);
}

#[test]
fn a_refresh_does_not_show_a_state_again() {
    let mut r = rig_with(|e| e.test_result = Err("connection refused".into()));
    r.c.command(CommandId::TestConnection);
    r.engine.release();
    r.settle();
    let shown_before = r.c.view().rec.connection.len();
    r.c.set_sessions(3);
    r.add(&["a"]);
    r.c.set_host("other.example.test");
    r.settle();
    assert_eq!(r.c.connection(), Failed);
    assert_eq!(shown(&r, shown_before), []);
}
