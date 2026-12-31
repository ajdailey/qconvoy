//! The folders that `service install` creates, when it ends at any command or
//! ownership change without another step.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::linux::{Manager, rig};
use super::*;
use qconvoy_sys::service::Linux;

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

/// Crashes at each call of an install into [`FIRST`] in turn, runs `next`, and
/// calls `check` with whether that install was complete.
fn crashes(new: bool, next: &ServiceArgs, check: impl Fn(&str, &Path, &Manager, bool)) {
    let remove = ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    };
    for n in 1..100 {
        let mut r = rig("svc-crash");
        let root = r.dir.path().join("root");
        if new {
            command(&remove, None, &r.exe, &r.host, FAST).unwrap();
            std::fs::remove_dir_all(root.join("etc/qconvoy")).unwrap();
        }
        // An empty folder that is there before the command stays.
        std::fs::create_dir(root.join("srv")).unwrap();
        let first = ServiceArgs {
            generate_key: new,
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
        let text = format!("{:?}", command(next, None, &r.exe, &r.host, FAST));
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
    let remove = ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    };
    for new in [false, true] {
        crashes(new, &remove, |what, root, manager, complete| {
            assert_eq!(root.join("srv/deep").exists(), complete, "{what}");
            assert!(!complete || all_given(root, manager), "{what}");
        });
    }
}
