//! `service install` over an installed service, on the recording host and on
//! the Linux host under a temporary root.

use std::path::PathBuf;

use qconvoy_core::allow::AllowList;
use qconvoy_sys::service::{Pending, State, Update};

use super::tests::{FAST, Fake, args, exe, running};
use super::*;
use crate::testdir::TempDir;

const TOML: &str = "\
[send]
peer = \"192.0.2.9:7655\"

[receive]
address = \"192.0.2.1:7700\"
landing_dir = \"/srv/in\"
staging_dir = \"/srv/mock-staging\"
key_file = \"/svc/receive.key\"
allow = [\"192.0.2.0/24\", \"2001:db8::7\"]
max_file_size = 4096

[log]
debug = true
";

fn stopped() -> State {
    State {
        running: false,
        active: false,
        pid: 0,
        text: "stopped, exit code 0".into(),
    }
}

/// A host with a service installed from [`TOML`] and the key `[5; 32]`.
fn installed(name: &str, states: Vec<State>) -> (TempDir, Fake) {
    let dir = TempDir::new(name);
    std::fs::write(dir.path().join("qconvoy.toml"), TOML).unwrap();
    keyfile::write_key_file(&dir.path().join("receive.key"), &old_psk()).unwrap();
    let host = Fake {
        elevated: true,
        installed: true,
        root: Some(dir.path().to_path_buf()),
        update: Some(Update::default()),
        states,
        ..Fake::default()
    };
    (dir, host)
}

fn old_psk() -> Psk {
    Psk::from_bytes([5; 32])
}

fn plain() -> ServiceArgs {
    args(false, false)
}

fn steps(host: &Fake) -> Vec<String> {
    std::mem::take(&mut *host.steps.lock().unwrap())
}

fn committed(dir: &TempDir, host: &Fake) -> Config {
    let file = dir.path().join("committed.toml");
    std::fs::write(&file, &*host.committed.lock().unwrap()).unwrap();
    config::load_for_receiver(&file).unwrap()
}

fn loaded(dir: &TempDir) -> Config {
    config::load_for_receiver(&dir.path().join("qconvoy.toml")).unwrap()
}

#[test]
fn a_port_change_keeps_every_other_setting_and_restarts_a_running_service() {
    let (dir, host) = installed("chg-port", vec![running(4)]);
    let a = ServiceArgs {
        port: Some(7800),
        ..plain()
    };
    let lines = command(&a, None, exe(), &host, FAST).unwrap();
    assert_eq!(
        lines,
        [
            "changed the port from 7700 to 7800",
            "restarted the receive service"
        ]
    );
    assert_eq!(
        steps(&host),
        [
            "begin true",
            "hold",
            "stop",
            "register Some((7700, 7800)) None",
            "commit",
            "start false",
            "finish"
        ]
    );
    let mut want = loaded(&dir);
    want.receive.address = Some("192.0.2.1:7800".into());
    assert_eq!(committed(&dir, &host), want);
}

#[test]
fn an_allow_list_change_keeps_the_port_landing_and_key() {
    let (dir, host) = installed("chg-allow", vec![running(4)]);
    let a = ServiceArgs {
        allow: Some(AllowList::parse("192.0.2.8").unwrap()),
        ..plain()
    };
    let lines = command(&a, None, exe(), &host, FAST).unwrap();
    assert_eq!(
        lines[0],
        "changed the allow list from 192.0.2.0/24, 2001:db8::7 to 192.0.2.8"
    );
    let mut want = loaded(&dir);
    want.receive.allow = AllowList::parse("192.0.2.8").unwrap();
    assert_eq!(committed(&dir, &host), want);
    let any = ServiceArgs {
        allow: Some(AllowList::parse("::/0").unwrap()),
        ..plain()
    };
    let lines = command(&any, None, exe(), &host, FAST).unwrap();
    assert!(lines[0].ends_with(" to any address"), "{lines:?}");
}

#[test]
fn a_landing_change_moves_staging_and_says_the_record_starts_over() {
    let (dir, host) = installed("chg-landing", vec![running(4)]);
    let a = ServiceArgs {
        landing: Some(PathBuf::from("/srv/new")),
        ..plain()
    };
    let lines = command(&a, None, exe(), &host, FAST).unwrap();
    assert_eq!(
        lines,
        [
            "changed the landing folder from /srv/in to /srv/new",
            "the record of landed files starts over: a file sent again lands again, also one that is in /srv/in",
            "mock folder note",
            "restarted the receive service"
        ]
    );
    let ran = steps(&host);
    assert_eq!(ran[1], "folders /srv/new", "before the service stops");
    assert_eq!(ran[4], "register None Some(\"/srv/new\")");
    let mut want = loaded(&dir);
    want.receive.landing_dir = Some(PathBuf::from("/srv/new"));
    want.receive.staging_dir = Some(PathBuf::from("/srv/new/.mock-staging"));
    assert_eq!(committed(&dir, &host), want);
}

#[test]
fn the_key_options_replace_or_keep_the_key_and_no_output_holds_one() {
    let (dir, host) = installed("chg-key", vec![running(4)]);
    let old = old_psk().fingerprint().to_string();
    let lines = command(&args(true, false), None, exe(), &host, FAST).unwrap();
    assert_eq!(
        lines[0],
        format!("kept the existing key, fingerprint {old}")
    );
    assert!(lines[1].contains("nothing was changed"), "{lines:?}");
    assert_eq!(steps(&host), Vec::<String>::new());

    let new = Psk::from_bytes([6; 32]);
    let file = dir.path().join("new.key");
    keyfile::write_key_file(&file, &new).unwrap();
    let new_key = ServiceArgs {
        new_key: true,
        ..plain()
    };
    for (a, key) in [(plain(), Some(file.as_path())), (new_key, None)] {
        let lines = command(&a, key, exe(), &host, FAST).unwrap();
        let replaced = lines.iter().find(|l| l.starts_with("replaced")).unwrap();
        assert!(
            replaced.contains(&format!("fingerprint {old};")),
            "{replaced}"
        );
        let ran = steps(&host);
        let write = ran.iter().position(|s| s.starts_with("write_key")).unwrap();
        assert_eq!(&ran[..write], ["begin true", "hold", "stop"]);
        assert_eq!(
            committed(&dir, &host).receive.allow,
            loaded(&dir).receive.allow
        );
        let text = lines.join("\n");
        for psk in [&new, &old_psk()] {
            assert!(!text.contains(psk.to_key_line().trim()));
        }
    }
    // The installed key again: no change.
    let same = dir.path().join("receive.key");
    let lines = command(&plain(), Some(&same), exe(), &host, FAST).unwrap();
    assert!(lines[1].contains("nothing was changed"), "{lines:?}");

    // An unusable key stays until an option replaces it.
    std::fs::write(&same, "not a key\n").unwrap();
    let port = ServiceArgs {
        port: Some(7800),
        ..plain()
    };
    command(&port, None, exe(), &host, FAST).unwrap();
    assert!(!steps(&host).iter().any(|s| s.starts_with("write_key")));
    let lines = command(&args(true, false), None, exe(), &host, FAST).unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("replaced an unusable key")),
        "{lines:?}"
    );
    let Failure(exit, ..) =
        command(&plain(), Some(Path::new("/no/such")), exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Key);
}

#[test]
fn a_firewall_rule_for_another_port_is_named_after_every_change() {
    let (_dir, host) = installed("chg-rule", vec![running(8)]);
    let host = Fake {
        other_port: Some(7700),
        ..host
    };
    let lines = command(&plain(), None, exe(), &host, FAST).unwrap();
    assert_eq!(lines.last().unwrap(), "mock rule note 7700");
    let allow = ServiceArgs {
        allow: Some(AllowList::parse("192.0.2.9").unwrap()),
        ..plain()
    };
    let lines = command(&allow, None, exe(), &host, FAST).unwrap();
    assert_eq!(lines.last().unwrap(), "mock rule note 7700");
    // A change of port sets the rule; the note is for the new port.
    let port = ServiceArgs {
        port: Some(7800),
        ..plain()
    };
    let lines = command(&port, None, exe(), &host, FAST).unwrap();
    assert!(!lines.concat().contains("mock rule note"), "{lines:?}");
}

#[test]
fn the_same_values_change_nothing_and_do_not_restart() {
    let (_dir, host) = installed("chg-same", vec![running(4)]);
    let same = ServiceArgs {
        port: Some(7700),
        landing: Some(PathBuf::from("/srv/in")),
        allow: Some(AllowList::parse("2001:db8::7 192.0.2.0/24").unwrap()),
        ..plain()
    };
    for a in [plain(), same.clone()] {
        let lines = command(&a, None, exe(), &host, FAST).unwrap();
        assert_eq!(
            lines,
            ["the receive service already has these settings; nothing was changed"]
        );
        assert_eq!(steps(&host), Vec::<String>::new());
    }
    let start = ServiceArgs {
        start: true,
        ..same
    };
    command(&start, None, exe(), &host, FAST).unwrap();
    assert_eq!(steps(&host), ["start true"], "enabled, not restarted");
}

#[test]
fn a_stopped_service_stays_stopped_unless_start_is_given() {
    let (_dir, host) = installed("chg-stopped", vec![stopped()]);
    let mut a = ServiceArgs {
        port: Some(7800),
        ..plain()
    };
    let lines = command(&a, None, exe(), &host, FAST).unwrap();
    assert_eq!(
        lines.last().unwrap(),
        "the receive service is stopped, as before; --start starts it"
    );
    let ran = steps(&host);
    assert_eq!(ran[0], "begin false");
    assert!(!ran.iter().any(|s| s.starts_with("start")), "{ran:?}");

    a.start = true;
    let (_dir, host) = installed("chg-start", vec![stopped(), running(9)]);
    let lines = command(&a, None, exe(), &host, FAST).unwrap();
    assert_eq!(lines.last().unwrap(), "started the receive service");
    assert!(steps(&host).contains(&"start true".to_string()));

    // --start alone needs no new configuration.
    let (_dir, host) = installed("chg-only", vec![stopped(), running(9)]);
    command(&args(false, true), None, exe(), &host, FAST).unwrap();
    assert_eq!(steps(&host), ["begin false", "start true", "finish"]);
}

#[test]
fn a_failure_at_each_step_puts_the_old_service_back_and_names_the_step() {
    let a = ServiceArgs {
        port: Some(7800),
        landing: Some(PathBuf::from("/srv/new")),
        new_key: true,
        ..plain()
    };
    for (step, name) in [
        ("folders", "create the landing folder"),
        ("hold", "set aside qconvoy.toml"),
        ("stop", "stop the service"),
        ("write_key", "write the key"),
        ("register", "register the change"),
        ("commit", "write qconvoy.toml"),
    ] {
        let (_dir, mut host) = installed("chg-fail", vec![running(4), stopped(), running(5)]);
        host.fail = vec![step];
        let Failure(exit, text, lines, _) = command(&a, None, exe(), &host, FAST).unwrap_err();
        assert_eq!(exit, Exit::Failed);
        assert_eq!(
            text,
            format!(
                "service install: {name}: mock {step} failure; the old settings are back and the service runs"
            )
        );
        assert_eq!(lines, Vec::<String>::new(), "no undone change is reported");
        let ran = steps(&host);
        assert!(ran[ran.len() - 4].starts_with(step), "{ran:?}");
        assert_eq!(&ran[ran.len() - 3..], ["restore", "start false", "finish"]);
    }

    let (_dir, mut host) = installed("chg-nostart", vec![running(4), stopped()]);
    host.fail = vec!["start"];
    let Failure(_, text, ..) = command(&a, None, exe(), &host, FAST).unwrap_err();
    assert_eq!(
        text,
        "service install: the changed service is not running: mock start failure; the old settings are back, but the service does not run: mock start failure"
    );

    let (_dir, mut host) = installed("chg-begin", vec![running(4)]);
    host.fail = vec!["begin"];
    let Failure(_, text, ..) = command(&a, None, exe(), &host, FAST).unwrap_err();
    assert!(text.contains("save the installed settings"), "{text}");
    assert_eq!(steps(&host), ["begin true"], "nothing to undo");
}

#[test]
fn a_changed_service_that_does_not_run_is_undone() {
    let a = ServiceArgs {
        port: Some(7800),
        ..plain()
    };
    let (_dir, mut host) = installed(
        "chg-run",
        vec![running(4), stopped(), stopped(), running(5)],
    );
    host.manager = vec!["mock ERROR [x] address in use".into()];
    let Failure(exit, text, _, line) = command(&a, None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    assert_eq!(
        text,
        "service install: the changed service is not running: stopped, exit code 0; the old settings are back and the service runs"
    );
    assert_eq!(line.as_deref(), Some("mock ERROR [x] address in use"));
    assert!(steps(&host).ends_with(&["restore".into(), "start false".into(), "finish".into()]));

    // A new landing folder the changed service used stays, and is named.
    let landing = ServiceArgs {
        landing: Some(PathBuf::from("/svc/new")),
        ..plain()
    };
    let (dir, mut host) = installed("chg-stays", vec![running(4), stopped(), running(5)]);
    host.makes = Some(dir.path().join("new"));
    let Failure(_, text, ..) = command(&landing, None, exe(), &host, FAST).unwrap_err();
    let shown = Path::new("/svc/new").display().to_string();
    assert!(text.ends_with(&format!("; {shown} stays")), "{text}");

    // One that was stopped is not started by the undo.
    let start = ServiceArgs { start: true, ..a };
    let (_dir, host) = installed("chg-run-stopped", vec![stopped()]);
    let Failure(_, text, ..) = command(&start, None, exe(), &host, FAST).unwrap_err();
    assert!(
        text.ends_with("the old settings are back and the service is stopped, as before"),
        "{text}"
    );
    assert!(steps(&host).ends_with(&["start true".into(), "restore".into(), "finish".into()]));
}

#[test]
fn a_failed_undo_names_what_is_left() {
    let a = ServiceArgs {
        port: Some(7800),
        ..plain()
    };
    let (_dir, mut host) = installed("chg-undo", vec![running(4), stopped()]);
    host.fail = vec!["register", "restore"];
    let Failure(exit, text, ..) = command(&a, None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    let saved = Path::new("/svc").join("service-change");
    assert!(
        text.contains("the old settings could not be put back: mock restore failure. The service is stopped, exit code 0"),
        "{text}"
    );
    assert!(text.contains(&saved.display().to_string()), "{text}");
    assert_eq!(steps(&host).last().unwrap(), "restore", "nothing deleted");

    let (_dir, mut host) = installed("chg-finish", vec![running(4)]);
    host.fail = vec!["finish"];
    let lines = command(&a, None, exe(), &host, FAST).unwrap();
    assert!(
        lines.last().unwrap().contains("delete the folder"),
        "{lines:?}"
    );
}

#[test]
fn an_unusable_configuration_or_value_exits_2_and_changes_nothing() {
    let port = ServiceArgs {
        port: Some(7800),
        ..plain()
    };
    for content in [
        "[receive\n",
        "[receive]\nlanding_dir = \"/srv/in\"\nalow = []\n",
        "[receive]\naddress = \"192.0.2.1:mock\"\nlanding_dir = \"/srv/in\"\n",
        "[receive]\naddress = \"192.0.2.1:7700\"\n",
    ] {
        let (dir, host) = installed("chg-bad", vec![running(4)]);
        std::fs::write(dir.path().join("qconvoy.toml"), content).unwrap();
        let Failure(exit, text, ..) = command(&port, None, exe(), &host, FAST).unwrap_err();
        assert_eq!(exit, Exit::Usage, "{content}: {text}");
        assert!(text.contains("nothing was changed"), "{text}");
        assert_eq!(steps(&host), Vec::<String>::new());
    }
    let (dir, host) = installed("chg-missing", vec![running(4)]);
    std::fs::remove_file(dir.path().join("qconvoy.toml")).unwrap();
    let Failure(exit, text, ..) = command(&port, None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Usage, "{text}");

    let (_dir, host) = installed("chg-refused", vec![running(4)]);
    let refused = ServiceArgs {
        landing: Some(PathBuf::from("/srv/refused")),
        ..port.clone()
    };
    let Failure(exit, text, ..) = command(&refused, None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Usage);
    assert!(text.contains("mock refusal"), "{text}");
    let other = Path::new("/other/qconvoy");
    let Failure(exit, text, ..) = command(&port, None, other, &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    assert!(text.contains("runs another qconvoy"), "{text}");
    assert_eq!(steps(&host), Vec::<String>::new());
}

#[test]
fn an_interrupted_change_is_undone_before_the_next_command() {
    let pending = |held| Some(Pending { held, active: true });
    let (_dir, mut host) = installed("chg-held", vec![stopped(), running(5)]);
    host.pending = pending(true);
    let lines = command(&plain(), None, exe(), &host, FAST).unwrap();
    assert_eq!(
        lines[0],
        "an earlier service install did not finish; its old settings are back, and the service was started"
    );
    assert_eq!(steps(&host), ["restore", "start false", "finish"]);

    let (_dir, mut host) = installed("chg-done", vec![running(5)]);
    host.pending = pending(false);
    command(&plain(), None, exe(), &host, FAST).unwrap();
    assert_eq!(steps(&host), ["finish"]);

    let (_dir, mut host) = installed("chg-cannot", vec![stopped()]);
    host.pending = pending(true);
    host.fail = vec!["restore"];
    let Failure(exit, text, ..) = command(&plain(), None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    let folder = Path::new("/svc").join("service-change");
    assert!(
        text.ends_with(&format!(
            "could not be put back: mock restore failure; to go on without them, run qconvoy service remove, delete the folder {} and install the service again",
            folder.display()
        )),
        "{text}"
    );
    let remove = ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    };
    let lines = command(&remove, None, exe(), &host, FAST).unwrap();
    assert!(lines[0].contains("could not be put back"), "{lines:?}");
    assert!(*host.removed.lock().unwrap());
}

/// A signal without the listener ends this process.
#[cfg(unix)]
#[test]
fn a_signal_during_any_step_does_not_cut_a_change_short() {
    use qconvoy_sys::stop::{StopEvent, request_stop};

    fn send(event: StopEvent) {
        request_stop(std::process::id(), event).unwrap();
    }
    let signals: [fn(); 3] = [
        || send(StopEvent::Terminate),
        || send(StopEvent::Interrupt),
        || send(StopEvent::Hangup),
    ];
    let a = ServiceArgs {
        port: Some(7800),
        new_key: true,
        ..plain()
    };
    for (n, step) in ["begin", "hold", "stop", "write_key", "register", "commit"]
        .into_iter()
        .enumerate()
    {
        let (_dir, mut host) = installed("chg-signal", vec![running(4)]);
        host.during = Some((step, signals[n % signals.len()]));
        let lines = uninterrupted(&a, None, exe(), &host, FAST).unwrap();
        assert_eq!(lines.last().unwrap(), "restarted the receive service");
        assert!(steps(&host).ends_with(&["commit".into(), "start false".into(), "finish".into()]));

        // Nor its undo.
        let (_dir, mut host) =
            installed("chg-signal-undo", vec![running(4), stopped(), running(5)]);
        host.during = Some(("restore", signals[n % signals.len()]));
        host.fail = vec!["commit"];
        let Failure(_, text, ..) = uninterrupted(&a, None, exe(), &host, FAST).unwrap_err();
        assert!(
            text.ends_with("the old settings are back and the service runs"),
            "{text}"
        );
        assert_eq!(steps(&host).last().unwrap(), "finish");
    }
}

mod check;
#[cfg(target_os = "linux")]
mod crash;
#[cfg(target_os = "linux")]
mod linux;
mod moved;
mod update;
