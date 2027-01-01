//! A settings or key file that `Change::open_file` refuses is not used.

use super::*;

/// Settings with another landing folder and port.
const OTHER: &str = "\
[receive]
address = \"0.0.0.0:7999\"
landing_dir = \"/srv/other\"
staging_dir = \"/srv/other.staging\"
";

fn allow() -> Option<AllowList> {
    Some(AllowList::parse("192.0.2.5").unwrap())
}

/// After an interrupted command, an install uses the port, landing folder and
/// key that are there.
#[test]
fn a_new_install_takes_nothing_from_a_refused_file() {
    let (dir, mut host) = installed("chk-new", vec![running(4)]);
    host.installed = false;
    host.pending = Some(Pending {
        held: false,
        active: false,
    });
    std::fs::write(dir.path().join("qconvoy.toml"), OTHER).unwrap();
    command(&plain(), None, exe(), &host, FAST).unwrap();
    let got = host.got.lock().unwrap().take().unwrap();
    assert!(got.config.contains("/srv/other"), "{}", got.config);

    host.planted = Some("qconvoy.toml");
    let Failure(exit, text, ..) = command(&plain(), None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Usage);
    assert!(
        text.contains("mock qconvoy.toml; check what it holds")
            && text.contains("nothing was installed"),
        "{text}"
    );
    assert!(host.got.lock().unwrap().is_none());
    let replace = ServiceArgs {
        allow: allow(),
        ..plain()
    };
    command(&replace, None, exe(), &host, FAST).unwrap();
    let got = host.got.lock().unwrap().take().unwrap();
    assert!(!got.config.contains("other"), "{}", got.config);
    assert!(got.config.contains(":7655") && got.config.contains("192.0.2.5"));
}

#[test]
fn a_refused_key_is_replaced_by_generate_key_and_not_used_without_an_option() {
    let (_dir, mut host) = installed("chk-key", vec![running(4)]);
    host.planted = Some("receive.key");
    let lines = command(&args(true, false), None, exe(), &host, FAST).unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("replaced an unusable key (mock receive.key)")),
        "{lines:?}"
    );

    host.installed = false;
    host.pending = Some(Pending {
        held: false,
        active: false,
    });
    let Failure(exit, text, ..) = command(&plain(), None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Usage);
    assert!(text.contains("takes one of --key-file"), "{text}");
    command(&args(true, false), None, exe(), &host, FAST).unwrap();
    let got = host.got.lock().unwrap().take().unwrap();
    assert_ne!(got.key, *old_psk().to_key_line());
}

#[test]
fn a_change_refuses_settings_that_others_can_change() {
    let (_dir, mut host) = installed("chk-change", vec![running(4)]);
    host.planted = Some("qconvoy.toml");
    for a in [
        plain(),
        ServiceArgs {
            port: Some(7800),
            ..plain()
        },
    ] {
        let Failure(exit, text, ..) = command(&a, None, exe(), &host, FAST).unwrap_err();
        assert_eq!(exit, Exit::Usage);
        assert_eq!(
            text,
            "service install: mock qconvoy.toml; check what it holds, then let only Administrators own and change it; nothing was changed"
        );
        assert_eq!(steps(&host), Vec::<String>::new());
    }
}

/// A file put in place after the check is not read, for a change and a new
/// installation.
#[test]
fn a_file_that_replaces_the_checked_one_is_not_used() {
    let change = ServiceArgs {
        port: Some(7800),
        ..plain()
    };
    let (_dir, mut host) = installed("chk-after", vec![running(4)]);
    host.replaced = Some(("qconvoy.toml", OTHER.into()));
    command(&change, None, exe(), &host, FAST).unwrap();
    let kept = host.committed.lock().unwrap().clone();
    assert!(kept.contains(":7800") && !kept.contains("other"), "{kept}");

    // No file when it was checked.
    let (dir, mut host) = installed("chk-appears", vec![running(4)]);
    std::fs::remove_file(dir.path().join("qconvoy.toml")).unwrap();
    host.replaced = Some(("qconvoy.toml", OTHER.into()));
    host.installed = false;
    host.pending = Some(Pending {
        held: false,
        active: false,
    });
    command(&args(true, false), None, exe(), &host, FAST).unwrap();
    let got = host.got.lock().unwrap().take().unwrap();
    assert!(!got.config.contains("other"), "{}", got.config);

    // The key file.
    let (_dir, mut host) = installed("chk-key-after", vec![running(4)]);
    host.replaced = Some(("receive.key", "mock".into()));
    let lines = command(&args(true, false), None, exe(), &host, FAST).unwrap();
    assert!(!lines.iter().any(|l| l.contains("unusable")), "{lines:?}");
}

/// The text of another account in a message does not add a line or hide.
#[test]
fn a_report_escapes_what_other_accounts_named() {
    let lines = vec!["left C:\\mock\u{3164}".to_string()];
    let message = "service install: C:\\mock is a link or junction; without it, the path of the folder is C:\\in\u{fe0f}\nsecond line\u{1b}[2J";
    let report = crate::service::report(Err(Failure(Exit::Usage, message.into(), lines, None)));
    assert_eq!(
        report.stderr,
        "left C:\\mock\\u{3164}\nqconvoy: service install: C:\\mock is a link or junction; without it, the path of the folder is C:\\in\\u{fe0f}\\u{a}second line\\u{1b}[2J\n"
    );

    let (dir, host) = installed("chk-address", vec![running(4)]);
    let text = OTHER.replace("0.0.0.0:7999", "0.0.0.0:x\\n\\u3164");
    std::fs::write(dir.path().join("qconvoy.toml"), text).unwrap();
    let Failure(_, text, ..) = command(&plain(), None, exe(), &host, FAST).unwrap_err();
    assert!(
        text.contains("address 0.0.0.0:x\\u{a}\\u{3164} has no usable port"),
        "{text}"
    );
}
