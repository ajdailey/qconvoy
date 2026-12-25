//! Controller tests of the shared Help commands, the update check, the
//! command palette, Export CLI Configuration and the close-time settings
//! write with the last-used fields.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::about::ISSUES_URL;
use crate::dispatch::{Dispatcher, ManualDispatcher};
use crate::enablement::Reason;
use crate::fields::SendFields;
use crate::keymap::{CommandId, KeyForm, Program};
use crate::palette::Target;
use crate::prefs::{self, Channel, WindowSize};
use crate::send::engine::SendEngine;
use crate::send::{SendController, SendMsg};
use crate::testkit::{FakeEngine, FakeFetch, FakeSend, TempDir, key_file, pump, startup};
use crate::update::{self, Fetch, Found, PACKAGE_MARKER};
use crate::view::{Answer, Ask, Request, UpdateAsk};

struct Rig {
    d: Arc<ManualDispatcher<SendMsg>>,
    c: Option<SendController<FakeSend>>,
    dir: TempDir,
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(c) = self.c.take() {
            c.close(Duration::from_secs(10));
        }
    }
}

impl Rig {
    fn new(edit: impl FnOnce(&mut crate::Startup<SendFields>)) -> Rig {
        let dir = TempDir::new("help");
        let mut s = startup(dir.path());
        edit(&mut s);
        let d = Arc::new(ManualDispatcher::default());
        let post: Arc<dyn Dispatcher<SendMsg>> = d.clone();
        let e: Arc<dyn SendEngine> = FakeEngine::new(false);
        let c = SendController::new(FakeSend::new(), s, post, e);
        let mut r = Rig { d, c: Some(c), dir };
        r.settle();
        r
    }

    fn c(&mut self) -> &mut SendController<FakeSend> {
        self.c.as_mut().unwrap()
    }

    fn settle(&mut self) {
        let c = self.c.as_mut().unwrap();
        pump(&self.d, c, SendController::handle, |c| {
            !c.base.busy() && !c.view().rec.busy && !c.base.saving() && !c.base.checking
        });
        self.d.drain(|m| c.handle(m)).unwrap();
    }

    fn update_ask(&mut self) -> Option<UpdateAsk> {
        self.c()
            .view()
            .rec
            .asks
            .iter()
            .rev()
            .find_map(|(_, a)| match a {
                Ask::Update(u) => Some(u.clone()),
                _ => None,
            })
    }
}

const NEWER: &str = r#"{"tag_name": "v99.0.0", "body": "notes\u202e"}"#;

#[test]
fn check_for_updates_shows_a_newer_release_and_opens_its_page() {
    let mut r = Rig::new(|s| s.fetch = FakeFetch::new(Ok(NEWER)));
    assert!(
        r.update_ask().is_none(),
        "the check at startup is off by default"
    );
    r.c().command(CommandId::CheckForUpdates);
    assert_eq!(
        r.c().command_state(CommandId::CheckForUpdates),
        Err(Reason::Checking)
    );
    r.settle();
    let ask = r.update_ask().unwrap();
    assert!(ask.offers_release_page());
    assert_eq!(ask.message(), "QConvoy 99.0.0 is available.");
    assert_eq!(ask.notes(), "notes\\u{202e}");
    let id = r.c().view().rec.last_ask();
    r.c().answer(id, Answer::Yes);
    let url = "https://github.com/ajdailey/qconvoy/releases/tag/v99.0.0";
    assert!(
        r.c()
            .view()
            .rec
            .requests
            .iter()
            .any(|q| matches!(q, Request::OpenUrl(u) if u == url))
    );
    r.c().set_update_options(true, Channel::Testing);
    r.settle();
    let path = prefs::path(&r.c().base.settings, Program::Send);
    let (stored, _) = prefs::load(&path);
    assert!(stored.check_updates_at_startup);
    assert_eq!(stored.update_channel, Channel::Testing);
}

#[test]
fn a_managed_install_is_told_to_use_its_package_manager() {
    let mut r = Rig::new(|s| {
        s.fetch = FakeFetch::new(Ok(NEWER));
        let dir = &s.settings.install_dir;
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(PACKAGE_MARKER), "apt\n").unwrap();
    });
    r.c().command(CommandId::CheckForUpdates);
    r.settle();
    let ask = r.update_ask().unwrap();
    assert!(!ask.offers_release_page());
    assert!(
        ask.message().ends_with("update it with apt."),
        "{}",
        ask.message()
    );
    let id = r.c().view().rec.last_ask();
    r.c().answer(id, Answer::Yes);
    assert!(
        !r.c()
            .view()
            .rec
            .requests
            .iter()
            .any(|q| matches!(q, Request::OpenUrl(_)))
    );
}

#[test]
fn startup_prunes_old_debug_logs_with_the_debug_file_off() {
    let mut logs = std::path::PathBuf::new();
    let mut r = Rig::new(|s| {
        assert!(!s.prefs.debug_log_file);
        logs = s.settings.log_dir();
        std::fs::create_dir_all(&logs).unwrap();
        let old = std::fs::File::create(logs.join("qconvoy-send-1.log")).unwrap();
        let age = qconvoy_core::logfile::RETENTION + Duration::from_secs(3600);
        old.set_modified(std::time::SystemTime::now() - age)
            .unwrap();
        std::fs::write(logs.join("qconvoy-send-2.log"), b"").unwrap();
    });
    let start = std::time::Instant::now();
    while logs.join("qconvoy-send-1.log").exists() {
        assert!(start.elapsed() < Duration::from_secs(10), "old log kept");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(logs.join("qconvoy-send-2.log").exists());
    assert!(!r.c().view().rec.busy);
}

#[test]
fn the_startup_check_is_silent_unless_a_release_is_newer() {
    let current = r#"{"tag_name": "v0.0.1"}"#;
    for (body, dialog) in [
        (Ok(current), false),
        (Err("offline"), false),
        (Ok(NEWER), true),
    ] {
        let mut r = Rig::new(|s| {
            s.prefs.check_updates_at_startup = true;
            s.fetch = FakeFetch::new(body);
        });
        r.settle();
        assert_eq!(r.update_ask().is_some(), dialog, "{body:?}");
        assert!(!r.c().view().rec.busy);
    }
    // A manual check reports a failure in its dialog.
    let mut r = Rig::new(|_| {});
    r.c().command(CommandId::CheckForUpdates);
    r.settle();
    let ask = r.update_ask().unwrap();
    assert!(ask.found.is_err());
    assert!(ask.message().starts_with("The update check failed"));
    // Cancel drops a running check's result.
    let mut r = Rig::new(|s| s.fetch = FakeFetch::new(Ok(NEWER)));
    r.c().command(CommandId::CheckForUpdates);
    // The worker lowers the busy count before its result is handled; Cancel
    // stays enabled through that gap.
    let start = std::time::Instant::now();
    while r.c().base.busy() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(r.c().command_state(CommandId::Cancel), Ok(()));
    r.c().command(CommandId::Cancel);
    r.settle();
    assert!(r.update_ask().is_none());
    assert_eq!(r.c().command_state(CommandId::CheckForUpdates), Ok(()));
}

/// A releases API that records each URL and holds the answer for `held`
/// until released. Stable answers a newer release, Testing the current one.
struct Gated {
    held: &'static str,
    urls: Mutex<Vec<String>>,
    open: Mutex<bool>,
    opened: Condvar,
}

impl Gated {
    fn new(held: &'static str) -> Arc<Gated> {
        Arc::new(Gated {
            held,
            urls: Mutex::new(Vec::new()),
            open: Mutex::new(false),
            opened: Condvar::new(),
        })
    }

    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }

    fn urls(&self) -> Vec<String> {
        self.urls.lock().unwrap().clone()
    }
}

impl Fetch for Gated {
    fn get(&self, url: &str, _limit: u64) -> Result<Vec<u8>, String> {
        self.urls.lock().unwrap().push(url.to_string());
        if url == self.held {
            let open = self.open.lock().unwrap();
            drop(self.opened.wait_while(open, |o| !*o).unwrap());
        }
        if url == update::STABLE_URL {
            return Ok(NEWER.as_bytes().to_vec());
        }
        Ok(br#"[{"tag_name": "v0.0.1"}]"#.to_vec())
    }
}

fn update_asks(r: &mut Rig) -> Vec<UpdateAsk> {
    r.c()
        .view()
        .rec
        .asks
        .iter()
        .filter_map(|(_, a)| match a {
            Ask::Update(u) => Some(u.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn each_check_for_updates_and_channel_change_makes_a_fresh_request() {
    let fetch = Gated::new(update::TESTING_URL);
    let f = Arc::clone(&fetch);
    let mut r = Rig::new(move |s| s.fetch = f);
    r.c().command(CommandId::CheckForUpdates);
    r.settle();
    r.c().command(CommandId::CheckForUpdates);
    r.settle();
    assert_eq!(fetch.urls(), vec![update::STABLE_URL; 2]);
    assert_eq!(update_asks(&mut r).len(), 2);
    // The startup option alone makes no request.
    r.c().set_update_options(true, Channel::Stable);
    r.settle();
    assert_eq!(fetch.urls().len(), 2);
    // A channel change closes the dialog and checks the new channel.
    r.c().set_update_options(true, Channel::Testing);
    assert!(matches!(
        r.c().view().rec.requests.last(),
        Some(Request::CloseUpdate)
    ));
    // The held answer keeps the worker, and so the busy count, up.
    assert!(r.c().view().rec.busy);
    fetch.release();
    r.settle();
    assert_eq!(fetch.urls().last().unwrap(), update::TESTING_URL);
    let asks = update_asks(&mut r);
    assert_eq!(asks.len(), 3);
    assert_eq!(asks[2].channel, Channel::Testing);
    assert!(matches!(asks[2].found, Ok(Found::Current(_))));
}

#[test]
fn a_superseded_check_result_is_dropped() {
    let fetch = Gated::new(update::STABLE_URL);
    let f = Arc::clone(&fetch);
    let mut r = Rig::new(move |s| s.fetch = f);
    // A Stable check is held; a change to Testing supersedes it.
    r.c().command(CommandId::CheckForUpdates);
    r.c().set_update_options(false, Channel::Testing);
    let d = Arc::clone(&r.d);
    pump(&d, r.c(), SendController::handle, |c| !c.base.checking);
    fetch.release();
    r.settle();
    let asks = update_asks(&mut r);
    assert_eq!(asks.len(), 1, "{asks:?}");
    assert_eq!(asks[0].channel, Channel::Testing);
    assert!(matches!(asks[0].found, Ok(Found::Current(_))));
}

#[test]
fn help_commands_issue_their_requests() {
    let mut r = Rig::new(|s| s.runtime.toolkit = "GTK 4.14.2".into());
    r.c().command(CommandId::ReportIssue);
    r.c().command(CommandId::About);
    let reqs = &r.c().view().rec.requests;
    assert!(
        reqs.iter()
            .any(|q| matches!(q, Request::OpenUrl(u) if u == ISSUES_URL))
    );
    let about = reqs.iter().find_map(|q| match q {
        Request::About(a) => Some(a.clone()),
        _ => None,
    });
    assert_eq!(about.unwrap().toolkit, "GTK 4.14.2");
}

#[test]
fn open_log_folder_creates_the_folder_before_it_opens() {
    let mut r = Rig::new(|_| {});
    let logs = r.dir.path().join("logs");
    assert!(!logs.exists());
    r.c().command(CommandId::OpenLogFolder);
    let d = Arc::clone(&r.d);
    pump(&d, r.c(), SendController::handle, |c| {
        c.view()
            .rec
            .requests
            .iter()
            .any(|q| matches!(q, Request::OpenFolder(p) if *p == logs))
    });
    assert!(logs.is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&logs).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
    // A file in the folder's place: the status line names the failure.
    let mut r = Rig::new(|_| {});
    std::fs::write(r.dir.path().join("logs"), b"in the way").unwrap();
    r.c().command(CommandId::OpenLogFolder);
    let d = Arc::clone(&r.d);
    pump(&d, r.c(), SendController::handle, |c| {
        c.view().rec.status.starts_with("Could not open")
    });
    assert!(
        !r.c()
            .view()
            .rec
            .requests
            .iter()
            .any(|q| matches!(q, Request::OpenFolder(_)))
    );
}

#[test]
fn the_palette_lists_controller_state_and_runs_only_enabled_entries() {
    let mut r = Rig::new(|_| {});
    let entries = r.c().palette(KeyForm::Windows);
    let send = entries
        .iter()
        .find(|e| e.target == Target::Command(CommandId::Send))
        .unwrap();
    assert_eq!(send.enabled, r.c().command_state(CommandId::Send));
    assert!(send.enabled.is_err());
    let asks = r.c().view().rec.asks.len();
    r.c().run_entry(Target::Command(CommandId::ExportCliConfig));
    assert_eq!(r.c().view().rec.asks.len(), asks, "disabled: no host");
    r.c().run_entry(Target::Command(CommandId::AddFiles));
    assert!(matches!(
        r.c().view().rec.asks.last(),
        Some((_, Ask::OpenFiles(_)))
    ));
}

#[test]
fn export_cli_configuration_writes_a_file_the_cli_loads_without_the_key() {
    let mut r = Rig::new(|_| {});
    let (key, psk) = key_file(r.dir.path());
    r.c().set_host("receiver.example.test");
    r.c().set_sessions(3);
    r.c().set_key_file(Some(key.clone()));
    r.settle();
    r.c().command(CommandId::ExportCliConfig);
    let id = r.c().view().rec.last_ask();
    let out = r.dir.path().join("exported").join("qconvoy.toml");
    r.c().answer(id, Answer::Path(out.clone()));
    r.settle();
    assert!(
        r.c()
            .view()
            .rec
            .status
            .starts_with("CLI configuration written to")
    );
    let loaded = qconvoy_core::config::load(&out);
    assert_eq!(loaded.warning, None);
    let send = loaded.config.send;
    assert_eq!(send.peer.as_deref(), Some("receiver.example.test:7655"));
    assert_eq!(send.sessions, Some(3));
    assert_eq!(send.key_file.as_deref(), Some(key.as_path()));
    assert!(send.key_file.unwrap().is_absolute());
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(!text.contains(psk.to_key_text().as_str()));
    assert!(!text.contains("qconvoy-key-v1"));
}

#[test]
fn close_writes_the_window_size_inside_the_bound() {
    let mut r = Rig::new(|_| {});
    let size = WindowSize {
        width: 900,
        height: 600,
    };
    r.c().resized(size);
    r.c().command(CommandId::ThemeDark);
    let c = r.c.take().unwrap();
    let report = c.close(Duration::from_secs(10));
    assert!(report.is_clean(), "{report:?}");
    let path = prefs::path(&crate::testkit::settings(r.dir.path()), Program::Send);
    let (stored, warning) = prefs::load(&path);
    assert_eq!(warning, None);
    assert_eq!(stored.window, Some(size));
}

#[test]
fn close_saves_the_last_used_fields_and_the_next_launch_restores_them() {
    let mut r = Rig::new(|_| {});
    let (key, psk) = key_file(r.dir.path());
    r.c().set_host("receiver.example.test");
    r.c().set_port("7400");
    r.c().set_sessions(3);
    r.c().set_key_file(Some(key.clone()));
    r.settle();
    let c = r.c.take().unwrap();
    assert!(c.close(Duration::from_secs(10)).is_clean());
    let settings = crate::testkit::settings(r.dir.path());
    let text = std::fs::read_to_string(prefs::path(&settings, Program::Send)).unwrap();
    assert!(!text.contains(psk.to_key_text().as_str()), "{text}");
    let want = SendFields {
        host: "receiver.example.test".into(),
        port: Some(7400),
        sessions: 3,
        key_file: Some(key),
    };
    // The last-used fields win over the selected profile's; the switcher
    // keeps the profile selected only when its fields match them.
    let other = SendFields {
        host: "profile.example.test".into(),
        ..SendFields::default()
    };
    for (profile, selected) in [(other, None), (want.clone(), Some(0))] {
        let loaded = crate::load::<SendFields>(Program::Send, settings.clone());
        let mut again = Rig::new(|s| {
            s.settings = loaded.settings;
            s.prefs = loaded.prefs;
            let id = crate::profiles::ProfileId::fresh().unwrap();
            s.profiles.add(id, "Office", profile).unwrap();
        });
        assert_eq!(again.c().base.fields, want);
        assert_eq!(again.c().view().rec.profiles.1, selected);
        assert_eq!(
            again.c().base.profiles.selected().is_some(),
            selected.is_some()
        );
    }
}
