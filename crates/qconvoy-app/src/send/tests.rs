use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::dispatch::ManualDispatcher;
use crate::enablement::{Enabled, Reason};
use crate::keymap::CommandId;
use crate::testkit::{FakeEngine, FakeSend, TempDir, key_file, pump, startup};
use crate::view::{Answer, Ask, Request};

pub(super) struct Rig {
    pub(super) d: Arc<ManualDispatcher<SendMsg>>,
    pub(super) c: SendController<FakeSend>,
    pub(super) engine: Arc<FakeEngine>,
    pub(super) dir: TempDir,
}

pub(super) fn bare(hold: bool) -> Rig {
    bare_with(FakeEngine::new(hold), |_| {})
}

/// A controller over `engine` and the test startup as `edit` leaves it.
pub(super) fn bare_with(
    engine: Arc<FakeEngine>,
    edit: impl FnOnce(&mut crate::Startup<crate::fields::SendFields>),
) -> Rig {
    let dir = TempDir::new("send");
    let mut s = startup(dir.path());
    edit(&mut s);
    let d = Arc::new(ManualDispatcher::default());
    let post: Arc<dyn Dispatcher<SendMsg>> = d.clone();
    let e: Arc<dyn SendEngine> = engine.clone();
    let c = SendController::new(FakeSend::new(), s, post, e);
    Rig { d, c, engine, dir }
}

pub(super) fn rig(hold: bool) -> Rig {
    let mut r = bare(hold);
    let (key, _) = key_file(r.dir.path());
    r.c.set_host("receiver.example.test");
    r.c.set_key_file(Some(key));
    r.settle();
    assert!(r.c.view().rec.fingerprint.is_some());
    r
}

// Joins the workers before the temp directory goes.
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.c.base.tasks.close(std::time::Duration::from_secs(10));
    }
}

impl Rig {
    pub(super) fn settle(&mut self) {
        pump(&self.d, &mut self.c, SendController::handle, |c| {
            !c.base.busy() && !c.base.saving()
        });
        self.d.drain(|m| self.c.handle(m)).unwrap();
    }

    pub(super) fn until(&mut self, done: impl Fn(&SendController<FakeSend>) -> bool) {
        pump(&self.d, &mut self.c, SendController::handle, done);
    }

    pub(super) fn add(&mut self, names: &[&str]) {
        let src = self.dir.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        let paths: Vec<PathBuf> = names
            .iter()
            .map(|n| {
                let p = src.join(n);
                std::fs::write(&p, n.as_bytes()).unwrap();
                p
            })
            .collect();
        let before = self.c.table.rows().len();
        self.c.add_paths(paths, None);
        self.until(|c| c.table.rows().len() == before + names.len());
        self.settle();
    }

    pub(super) fn state(&self, control: SendControl) -> Enabled {
        self.c.view().controls[&control]
    }
}

#[test]
fn a_chosen_or_dropped_key_file_shows_in_its_field() {
    let r = rig(false);
    let shown = r.c.view().fields.key_file.clone();
    assert_eq!(shown, Some(r.dir.path().join("peer.key")));
}

#[test]
fn send_is_enabled_by_peer_key_and_queued_rows() {
    let mut r = bare(false);
    assert_eq!(r.state(SendControl::Send), Err(Reason::NoHost));
    r.c.set_host("receiver.example.test");
    r.c.set_port("x");
    assert_eq!(r.state(SendControl::Send), Err(Reason::NoPort));
    r.c.set_port("7400");
    assert_eq!(r.state(SendControl::Send), Err(Reason::NoKey));
    let (key, _) = key_file(r.dir.path());
    r.c.set_key_file(Some(key));
    r.settle();
    assert_eq!(r.state(SendControl::Send), Err(Reason::NothingToSend));
    r.add(&["a"]);
    assert_eq!(r.state(SendControl::Send), Ok(()));
    assert_eq!(r.state(SendControl::Cancel), Err(Reason::NothingToCancel));
    assert_eq!(r.c.view().rec.commands[&CommandId::Send].0, Ok(()));
    assert_eq!(
        r.c.view().rec.commands[&CommandId::CheckForUpdates].0,
        Ok(())
    );
}

#[test]
fn row_controls_follow_the_selection() {
    let mut r = rig(false);
    r.add(&["a", "b", "c"]);
    assert_eq!(r.state(SendControl::MoveUp), Err(Reason::NoSelection));
    r.c.select(&[0]);
    assert_eq!(r.state(SendControl::MoveUp), Err(Reason::AtTop));
    assert_eq!(r.state(SendControl::MoveToTop), Err(Reason::AtTop));
    assert_eq!(r.state(SendControl::MoveDown), Ok(()));
    assert_eq!(r.state(SendControl::ShowInFolder), Ok(()));
    assert!(r.c.view().details.starts_with('a'));
    r.c.select(&[1, 2]);
    assert_eq!(r.state(SendControl::MoveDown), Err(Reason::AtBottom));
    assert_eq!(r.state(SendControl::CopyDetails), Err(Reason::NotOneRow));
    assert_eq!(r.state(SendControl::RemoveSelected), Ok(()));
    r.c.set_text_length(0);
    assert_eq!(r.state(SendControl::QueueText), Err(Reason::NoText));
    r.c.set_text_length(MAX_TEXT + 1);
    assert_eq!(r.state(SendControl::QueueText), Err(Reason::TextTooLong));
}

#[test]
fn a_move_reorders_the_view_and_is_announced() {
    let mut r = rig(false);
    r.add(&["a", "b", "c"]);
    r.c.select(&[2]);
    r.c.command(CommandId::MoveToTop);
    assert_eq!(r.c.view().names(), ["c", "a", "b"]);
    assert_eq!(r.c.view().selection, [0]);
    let announced =
        r.c.view()
            .rec
            .requests
            .iter()
            .any(|q| matches!(q, Request::Announce(t) if t == "Moved to 1 of 3"));
    assert!(announced);
    r.c.drag(&[0], 3);
    assert_eq!(r.c.view().names(), ["a", "b", "c"]);
}

#[test]
fn busy_is_raised_while_work_runs_and_lowered_on_error() {
    let mut r = rig(true);
    r.c.command(CommandId::TestConnection);
    assert!(r.c.view().rec.busy);
    assert_eq!(r.state(SendControl::HostField), Err(Reason::Busy));
    assert_eq!(r.state(SendControl::Cancel), Ok(()));
    r.engine.release();
    r.settle();
    assert!(!r.c.view().rec.busy);
    r.c.set_key_file(Some(r.dir.path().join("missing.key")));
    r.settle();
    assert!(!r.c.view().rec.busy);
    assert!(r.c.view().rec.status.contains("missing.key"));
    assert_eq!(r.state(SendControl::Send), Err(Reason::NoKey));
}

#[test]
fn a_successful_key_load_clears_the_key_error_it_supersedes() {
    let mut r = bare(false);
    let (key, _) = key_file(r.dir.path());
    r.c.set_key_file(Some(r.dir.path().join("missing.key")));
    r.settle();
    assert!(r.c.view().rec.status.contains("missing.key"));
    // A dropped or chosen key file.
    r.c.set_key_file(Some(key.clone()));
    r.settle();
    assert_eq!(r.c.view().rec.status, "Ready");
    // A typed key, after a failed read.
    r.c.set_key_file(Some(r.dir.path().join("missing.key")));
    r.settle();
    let text = qconvoy_proto::key::Psk::from_bytes([7; 32]).to_key_text();
    r.c.command(CommandId::EnterKey);
    let id = r.c.view().rec.last_ask();
    r.c.answer(id, Answer::Secret(crate::view::Secret(text)));
    let id = r.c.view().rec.last_ask();
    r.c.answer(id, Answer::Path(r.dir.path().join("typed.key")));
    r.settle();
    assert!(r.c.view().rec.fingerprint.is_some());
    assert_eq!(r.c.view().rec.status, "Ready");
    // A status set after the error stays.
    r.c.set_key_file(Some(r.dir.path().join("missing.key")));
    r.settle();
    r.c.base.set_status(&mut r.c.view, "Added 1 file".into());
    r.c.set_key_file(Some(key));
    r.settle();
    assert!(r.c.view().rec.fingerprint.is_some());
    assert_eq!(r.c.view().rec.status, "Added 1 file");
}

#[test]
fn cancel_ends_a_test_connection_and_drops_its_result() {
    let mut r = rig(true);
    r.c.command(CommandId::TestConnection);
    assert!(r.c.view().rec.busy);
    r.c.command(CommandId::Cancel);
    r.settle();
    assert!(!r.c.view().rec.busy);
    assert_eq!(r.c.view().rec.status, "Canceled");
    r.engine.release();
    r.c.command(CommandId::TestConnection);
    r.settle();
    assert_eq!(
        r.c.view().rec.status,
        "Connected to 127.0.0.1:7655; the key matches"
    );
}

#[test]
fn the_status_counts_each_claimed_row() {
    let mut r = rig(true);
    r.c.set_sessions(2);
    r.add(&["a", "b", "c"]);
    r.c.command(CommandId::Send);
    r.until(|c| {
        c.table
            .rows()
            .iter()
            .filter(|w| w.state.in_transfer())
            .count()
            == 2
    });
    assert_eq!(r.c.view().rec.status, "Sending 2 of 3 - 0 landed, 0 failed");
    r.engine.release();
    r.until(|c| c.batch.is_none());
}

#[test]
fn sessions_take_the_topmost_queued_row() {
    let mut r = rig(true);
    r.c.set_sessions(1);
    r.add(&["a", "b", "c"]);
    r.c.command(CommandId::Send);
    assert_eq!(r.state(SendControl::Send), Err(Reason::Sending));
    assert_eq!(r.state(SendControl::HostField), Err(Reason::Sending));
    r.until(|c| c.table.rows()[0].state.in_transfer());
    r.c.select(&[2]);
    r.c.command(CommandId::MoveToTop);
    assert_eq!(r.c.view().names(), ["c", "a", "b"]);
    assert!(
        r.c.table.rows()[1].state.in_transfer(),
        "the moved row keeps its transfer"
    );
    r.engine.release();
    r.until(|c| c.batch.is_none());
    assert_eq!(*r.engine.delivered.lock().unwrap(), ["a", "c", "b"]);
    assert_eq!(r.c.view().statuses(), ["Landed", "Landed", "Landed"]);
    assert!(r.c.view().rec.status.starts_with("Done - 3 landed"));
}

#[test]
fn delete_cancels_a_sending_row_and_remove_skips_it() {
    let mut r = rig(true);
    r.c.set_sessions(1);
    r.add(&["a", "b"]);
    r.c.command(CommandId::Send);
    r.until(|c| c.table.rows()[0].state.in_transfer());
    r.c.select(&[0]);
    assert_eq!(
        r.state(SendControl::RemoveSelected),
        Err(Reason::AllInTransfer)
    );
    r.c.command(CommandId::DeleteRows);
    assert_eq!(r.c.view().names(), ["b"]);
    r.until(|c| c.table.rows()[0].state.in_transfer());
    r.engine.release();
    r.until(|c| c.batch.is_none());
    assert_eq!(*r.engine.delivered.lock().unwrap(), ["a", "b"]);
    assert_eq!(r.c.view().statuses(), ["Landed"]);
}

#[test]
fn cancel_stops_the_batch_and_leaves_unclaimed_rows_queued() {
    let mut r = rig(true);
    r.c.set_sessions(1);
    r.add(&["a", "b"]);
    r.c.command(CommandId::Send);
    r.until(|c| c.table.rows()[0].state.in_transfer());
    r.c.command(CommandId::Cancel);
    r.until(|c| c.batch.is_none());
    assert_eq!(r.c.view().statuses(), ["Canceled", "Queued"]);
    assert_eq!(r.state(SendControl::Send), Ok(()));
}

#[test]
fn send_resends_a_canceled_row_and_nothing_once_it_lands() {
    let mut r = rig(true);
    r.c.set_sessions(1);
    r.add(&["a"]);
    r.c.command(CommandId::Send);
    r.until(|c| c.table.rows()[0].state.in_transfer());
    r.c.command(CommandId::Cancel);
    r.until(|c| c.batch.is_none());
    assert_eq!(r.c.view().statuses(), ["Canceled"]);
    assert_eq!(r.state(SendControl::Send), Ok(()));
    r.engine.release();
    r.c.command(CommandId::Send);
    r.until(|c| c.batch.is_none());
    assert_eq!(*r.engine.delivered.lock().unwrap(), ["a", "a"]);
    assert_eq!(r.c.view().statuses(), ["Landed"]);
    assert_eq!(r.state(SendControl::Send), Err(Reason::NothingToSend));
}

#[test]
fn a_failed_row_does_not_enable_send() {
    let mut engine = Arc::try_unwrap(FakeEngine::new(false))
        .ok()
        .expect("one owner");
    engine.outcome = |_| qconvoy_core::sender::ItemOutcome::Failed("refused".into());
    let mut r = bare_with(Arc::new(engine), |_| {});
    let (key, _) = key_file(r.dir.path());
    r.c.set_host("receiver.example.test");
    r.c.set_key_file(Some(key));
    r.settle();
    r.add(&["a"]);
    r.c.command(CommandId::Send);
    r.until(|c| c.batch.is_none());
    assert!(r.c.view().statuses()[0].starts_with("Failed"));
    assert_eq!(r.state(SendControl::Send), Err(Reason::NothingToSend));
}

#[test]
fn a_text_row_is_a_private_file_removed_with_its_row() {
    let mut r = rig(false);
    r.c.set_text_length(5);
    r.c.queue_text("hello".into());
    r.until(|c| c.table.rows().len() == 1);
    let Source::Text(path) = r.c.table.rows()[0].source.clone() else {
        panic!("a text row");
    };
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    assert!(r.c.view().names()[0].starts_with("text-"));
    r.c.select(&[0]);
    assert_eq!(r.state(SendControl::ShowInFolder), Err(Reason::TextRow));
    r.c.command(CommandId::RemoveSelected);
    let start = std::time::Instant::now();
    while path.exists() {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn profiles_save_switch_and_ask_for_a_missing_key() {
    let mut r = rig(false);
    r.c.command(CommandId::SaveProfileAs);
    let ask = r.c.view().rec.last_ask();
    r.c.answer(ask, Answer::Text("Office".into()));
    assert_eq!(
        r.c.view().rec.profiles,
        (vec!["Office".to_string()], Some(0))
    );
    assert_eq!(
        r.state(SendControl::ProfileSwitcher),
        Ok(()),
        "a coalesced save shows no busy state"
    );
    r.settle();
    r.c.set_key_file(None);
    r.c.command(CommandId::SaveProfileAs);
    let older = r.c.view().rec.last_ask();
    r.c.command(CommandId::SaveProfileAs);
    r.c.answer(older, Answer::Text("Stale".into()));
    let ask = r.c.view().rec.last_ask();
    r.c.answer(ask, Answer::Text("Keyless".into()));
    assert_eq!(r.c.view().rec.profiles.0, ["Office", "Keyless"]);
    r.settle();
    let file = crate::profiles::path(&r.c.base.settings, crate::keymap::Program::Send);
    assert!(std::fs::read_to_string(&file).unwrap().contains("Keyless"));
    r.c.switch_profile(0);
    r.settle();
    assert!(r.c.view().rec.fingerprint.is_some());
    r.c.switch_profile(1);
    assert!(matches!(
        r.c.view().rec.asks.last(),
        Some((_, Ask::KeyText))
    ));
    let ask = r.c.view().rec.last_ask();
    let text = qconvoy_proto::key::Psk::from_bytes([7; 32]).to_key_text();
    r.c.answer(ask, Answer::Secret(crate::view::Secret(text)));
    assert!(r.c.view().rec.fingerprint.is_some());
    assert_eq!(r.c.view().fields.key_file, None);
}

#[test]
fn theme_is_stored_and_zoom_is_not() {
    let mut r = rig(false);
    r.c.command(CommandId::ThemeDark);
    r.c.command(CommandId::ZoomIn);
    assert_eq!(r.c.view().rec.zoom, 110);
    assert_eq!(r.c.view().rec.commands[&CommandId::ThemeDark].1, Some(true));
    r.settle();
    let path = crate::prefs::path(&r.c.base.settings, crate::keymap::Program::Send);
    let text = std::fs::read_to_string(path).unwrap();
    assert!(
        text.contains("theme = \"dark\"") && !text.contains("zoom"),
        "{text}"
    );
}

#[test]
#[should_panic(expected = "view call after dispose")]
fn a_view_call_after_dispose_fails() {
    let mut r = rig(false);
    r.c.view_mut().rec.dispose();
    r.c.select(&[]);
}

#[test]
fn an_add_starts_small_and_doubles_to_the_chunk() {
    let mut done = 0;
    let sizes: Vec<usize> = (0..8)
        .map(|_| {
            let n = actions::chunk_len(done);
            done += n;
            n
        })
        .collect();
    assert_eq!(sizes, [100, 100, 200, 400, 800, 1_600, 2_000, 2_000]);
}

#[test]
fn an_add_past_one_chunk_inserts_over_several_tasks() {
    let mut r = rig(false);
    r.add(&["a", "b"]);
    let rows: Vec<_> = (0..ADD_CHUNK * 2 + 3)
        .map(|i| (crate::testkit::item(&format!("n{i}")), 1, Source::File))
        .collect();
    r.c.handle(SendMsg::Added(Add {
        seq: None,
        at: Some(1),
        rows,
        errors: vec!["bad: gone".into()],
        done: 0,
    }));
    assert_eq!(r.c.table.rows().len(), ADD_FIRST + 2, "one chunk per task");
    assert_eq!(r.c.view().rows.len(), ADD_FIRST + 2);
    r.until(|c| c.table.rows().len() == ADD_CHUNK * 2 + 5);
    let names = r.c.view().names();
    assert_eq!(names.first().map(String::as_str), Some("a"));
    assert_eq!(names.get(1).map(String::as_str), Some("n0"));
    assert_eq!(names.get(ADD_CHUNK + 1), Some(&format!("n{ADD_CHUNK}")));
    assert_eq!(names.last().map(String::as_str), Some("b"));
    assert_eq!(
        r.c.view().rec.status,
        catalog::added_with_errors(ADD_CHUNK * 2 + 3, 1, "bad: gone")
    );
}

#[test]
fn a_refresh_passes_only_the_states_that_changed() {
    let mut r = rig(false);
    r.add(&["a", "b"]);
    let before = r.c.view().passed;
    r.c.select(&[]);
    r.c.command(CommandId::ZoomReset);
    assert_eq!(r.c.view().passed, before, "nothing changed");
    r.c.select(&[1]);
    let row_controls = r.c.view().passed - before;
    assert!(
        (1..SendControl::ALL.len()).contains(&row_controls),
        "{row_controls}"
    );
    assert_eq!(r.state(SendControl::MoveUp), Ok(()));
    assert_eq!(r.state(SendControl::MoveDown), Err(Reason::AtBottom));
}
