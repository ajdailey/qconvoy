//! The folders that `service install` creates, when it ends at any command or
//! ownership change without another step.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::linux::{Manager, Rig, rig};
use super::*;
use qconvoy_sys::service::{Host, Linux};

const FIRST: &str = "/srv/deep/first";
const OTHER: &str = "/srv/deep/other";

fn landing(dir: &str) -> ServiceArgs {
    ServiceArgs {
        landing: Some(PathBuf::from(dir)),
        ..plain()
    }
}

/// Every folder under `root`/srv is the service's or holds one that is.
fn all_given(root: &Path, manager: &Manager) -> bool {
    let given = &manager.0.lock().unwrap().given;
    let mut open = vec![root.join("srv")];
    while let Some(dir) = open.pop() {
        if !given.iter().any(|g| g.starts_with(&dir)) {
            return false;
        }
        let entries = std::fs::read_dir(&dir).into_iter().flatten();
        open.extend(entries.map(|e| e.unwrap().path()).filter(|p| p.is_dir()));
    }
    true
}

fn remove() -> ServiceArgs {
    ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    }
}

/// [`crashes_then`] with nothing between the crash and `next`.
fn crashes(new: bool, next: &ServiceArgs, check: impl Fn(&str, &Path, &Manager, bool)) {
    crashes_then(new, |_| {}, |_, _| next.clone(), check);
}

/// Crashes at each call of an install into [`FIRST`] in turn, runs `between`
/// and the command from `next`, which gets the root and whether that install was
/// complete, and calls `check`.
fn crashes_then(
    new: bool,
    between: impl Fn(&Rig),
    next: impl Fn(&Path, bool) -> ServiceArgs,
    check: impl Fn(&str, &Path, &Manager, bool),
) {
    for n in 1..100 {
        let mut r = rig("svc-crash");
        let root = r.dir.path().join("root");
        if new {
            command(&remove(), None, &r.exe, &r.host, FAST).unwrap();
            std::fs::remove_dir_all(root.join("etc/qconvoy")).unwrap();
        }
        // An empty folder that is there before the command stays.
        std::fs::create_dir(root.join("srv")).unwrap();
        let first = ServiceArgs {
            generate_key: new,
            port: Some(7801),
            ..landing(FIRST)
        };
        {
            let mut m = r.manager.0.lock().unwrap();
            m.crash_at = Some(m.calls + n);
        }
        let run = || command(&first, None, &r.exe, &r.host, FAST);
        let crashed = catch_unwind(AssertUnwindSafe(run)).is_err();
        r.manager.0.lock().unwrap().crash_at = None;
        r.host = Linux::new(root.clone(), Box::new(r.manager.clone()));
        let toml = std::fs::read_to_string(root.join("etc/qconvoy/qconvoy.toml"));
        let complete = root.join("etc/qconvoy/service-files").exists()
            && toml.is_ok_and(|t| t.contains(FIRST));
        let what = format!("new {new}, call {n}");
        between(&r);
        let next = next(&root, complete);
        let text = format!("{:?}", command(&next, None, &r.exe, &r.host, FAST));
        assert!(text.starts_with("Ok("), "{what}: {text}");
        assert!(!root.join("etc/qconvoy/service-change").exists(), "{what}");
        assert!(root.join("srv").exists(), "{what}");
        check(&what, &root, &r.manager, complete);
        if !crashed {
            assert!(n > 8, "{what}");
            return;
        }
    }
    panic!("no run ended");
}

#[test]
fn the_same_install_after_a_crash_gives_its_folders_to_the_service() {
    for new in [false, true] {
        let again = ServiceArgs {
            generate_key: true,
            ..landing(FIRST)
        };
        crashes(new, &again, |what, root, manager, _| {
            assert!(
                root.join("srv/deep/first/.qconvoy-staging").is_dir(),
                "{what}"
            );
            assert!(all_given(root, manager), "{what}");
        });
    }
}

#[test]
fn an_install_with_another_folder_after_a_crash_leaves_none_of_the_first() {
    for new in [false, true] {
        let other = ServiceArgs {
            generate_key: true,
            ..landing(OTHER)
        };
        crashes(new, &other, |what, root, manager, complete| {
            // A complete install's folder stays, as after any change.
            assert_eq!(root.join("srv/deep/first").exists(), complete, "{what}");
            assert!(
                root.join("srv/deep/other/.qconvoy-staging").is_dir(),
                "{what}"
            );
            assert!(all_given(root, manager), "{what}");
        });
    }
}

#[test]
fn a_removal_after_a_crash_leaves_no_folder_of_an_unfinished_install() {
    for new in [false, true] {
        crashes(new, &remove(), |what, root, manager, complete| {
            assert_eq!(root.join("srv/deep").exists(), complete, "{what}");
            assert!(!complete || all_given(root, manager), "{what}");
        });
    }
}

/// Without a key option, once the first install wrote its settings and key.
#[test]
fn an_install_without_options_after_a_crash_uses_the_settings_and_key_that_are_there() {
    let key = |root: &Path| std::fs::read(root.join("etc/qconvoy/receive.key")).ok();
    let keys = std::cell::RefCell::new(None);
    let next = |root: &Path, _: bool| {
        *keys.borrow_mut() = key(root);
        ServiceArgs {
            generate_key: key(root).is_none(),
            ..plain()
        }
    };
    crashes_then(
        true,
        |_| {},
        next,
        |what, root, manager, _| {
            let Some(before) = keys.take() else {
                return;
            };
            assert_eq!(key(root), Some(before), "{what}");
            let toml = std::fs::read_to_string(root.join("etc/qconvoy/qconvoy.toml")).unwrap();
            assert!(toml.contains(":7801") && toml.contains(FIRST), "{what}");
            assert!(root.join("srv/deep/first").is_dir(), "{what}");
            assert!(all_given(root, manager), "{what}");
        },
    );
}

/// `remove` alone, as an older version runs it, knows no record of a change.
#[test]
fn an_install_after_a_crash_and_a_removal_that_leaves_the_record_works() {
    let removed = |r: &Rig| {
        if r.host.installed().unwrap() {
            r.host.remove(&r.exe).unwrap();
        }
    };
    for new in [false, true] {
        let again = |_: &Path, _| ServiceArgs {
            generate_key: true,
            start: true,
            ..landing(OTHER)
        };
        crashes_then(new, removed, again, |what, root, manager, _| {
            assert!(manager.0.lock().unwrap().running, "{what}");
            assert!(all_given(root, manager), "{what}");
            let toml = std::fs::read_to_string(root.join("etc/qconvoy/qconvoy.toml")).unwrap();
            assert!(toml.contains(OTHER), "{what}");
            assert!(new || toml.contains("192.0.2.1"), "{what}: allow list");
            let bin = std::fs::read_dir(root.join("usr/local/bin")).unwrap();
            assert_eq!(bin.count(), 1, "{what}");
        });
    }
}

/// An older version that removes the service and installs it into [`FIRST`]
/// leaves the record of the crash, which names the folders it uses now.
#[test]
fn the_folders_of_a_service_that_an_older_version_installed_after_a_crash_stay() {
    let reinstalled = |r: &Rig| {
        let root = r.dir.path().join("root");
        let record = root.join("etc/qconvoy/service-change");
        let aside = r.dir.path().join("record");
        let recorded = std::fs::rename(&record, &aside).is_ok();
        if r.host.installed().unwrap() {
            r.host.remove(&r.exe).unwrap();
        }
        // It refuses a program that an unfinished installation left, and
        // says to delete it.
        let _ = std::fs::remove_file(root.join("usr/local/bin/qconvoy"));
        let older = ServiceArgs {
            generate_key: true,
            start: true,
            port: Some(7802),
            allow: Some(AllowList::parse("192.0.2.2").unwrap()),
            ..landing(FIRST)
        };
        command(&older, None, &r.exe, &r.host, FAST).unwrap();
        if recorded {
            std::fs::rename(&aside, &record).unwrap();
        }
    };
    for new in [false, true] {
        crashes_then(
            new,
            reinstalled,
            |_, _| plain(),
            |what, root, _, _| {
                for dir in ["srv/deep/first", "srv/deep/first/.qconvoy-staging"] {
                    assert!(root.join(dir).is_dir(), "{what}: {dir}");
                }
                let toml = std::fs::read_to_string(root.join("etc/qconvoy/qconvoy.toml"));
                assert!(toml.unwrap().contains(":7802"), "{what}");
            },
        );
    }
}
