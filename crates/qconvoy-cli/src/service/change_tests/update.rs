//! `service install` with another `qconvoy` than the service runs.

use qconvoy_sys::service::Program;

use super::*;

pub(super) fn program(old: &str, old_version: Option<&str>, new: &str) -> Update {
    Update {
        program: Some(Program {
            old: PathBuf::from(old),
            old_version: old_version.map(str::to_string),
            new: PathBuf::from(new),
            content: None,
        }),
        files: Vec::new(),
    }
}

#[test]
fn an_update_alone_takes_every_step_and_keeps_the_file_byte_for_byte() {
    let (dir, mut host) = installed("upd-alone", vec![running(4)]);
    let text = format!("# a mock comment\n{TOML}");
    std::fs::write(dir.path().join("qconvoy.toml"), &text).unwrap();
    let mut update = program("/mock/qconvoy", Some("0.0.1"), "/mock/qconvoy");
    update.files = vec![(PathBuf::from("/mock/unit"), String::new())];
    host.update = Some(update);
    let lines = command(&plain(), None, exe(), &host, FAST).unwrap();
    assert_eq!(
        lines,
        [
            &format!("updated /mock/qconvoy from 0.0.1 to {}", usage::VERSION),
            "updated /mock/unit",
            "restarted the receive service"
        ]
    );
    assert_eq!(
        steps(&host),
        [
            "begin true",
            "hold",
            "stop",
            "write_program",
            "register None None",
            "commit",
            "start false",
            "finish"
        ]
    );
    assert_eq!(*host.committed.lock().unwrap(), text);
    assert_eq!(
        host.compared.lock().unwrap().as_deref(),
        Some("/srv/in"),
        "the landing drop-in is compared"
    );
}

#[test]
fn the_first_line_names_both_versions_or_both_programs() {
    let now = usage::VERSION;
    for (update, line) in [
        (
            program("/mock/qconvoy", Some(now), "/mock/qconvoy"),
            format!("updated /mock/qconvoy to another build of {now}"),
        ),
        (
            program("/mock/qconvoy", None, "/mock/qconvoy"),
            format!("updated /mock/qconvoy from an unknown version to {now}"),
        ),
        (
            program("/mock/old/qconvoy", Some("0.0.1"), "/mock/new/qconvoy"),
            format!(
                "the service now runs /mock/new/qconvoy ({now}) instead of /mock/old/qconvoy (0.0.1)"
            ),
        ),
        (
            program("/mock/old/qconvoy", None, "/mock/new/qconvoy"),
            format!("the service now runs /mock/new/qconvoy ({now}) instead of /mock/old/qconvoy"),
        ),
    ] {
        let (_dir, mut host) = installed("upd-line", vec![running(4)]);
        host.update = Some(update);
        let a = ServiceArgs {
            port: Some(7800),
            landing: Some(PathBuf::from("/srv/new")),
            ..plain()
        };
        let lines = command(&a, None, exe(), &host, FAST).unwrap();
        assert_eq!(lines[0], line);
        assert_eq!(lines[1], "changed the port from 7700 to 7800");
        assert_eq!(
            *host.compared.lock().unwrap(),
            None,
            "the change registers the new landing folder"
        );
    }
}

#[test]
fn a_failed_update_puts_the_old_program_back_and_a_refused_one_changes_nothing() {
    let (_dir, mut host) = installed("upd-fail", vec![running(4), stopped(), running(5)]);
    host.update = Some(program("/mock/qconvoy", Some("0.0.1"), "/mock/qconvoy"));
    host.fail = vec!["write_program"];
    let Failure(exit, text, ..) = command(&plain(), None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    assert_eq!(
        text,
        "service install: update the program: mock write_program failure; the old program and settings are back and the service runs"
    );
    assert!(steps(&host).ends_with(&["restore".into(), "start false".into(), "finish".into()]));

    let (_dir, mut host) = installed("upd-refuse", vec![running(4)]);
    host.update = None;
    let Failure(exit, text, ..) = command(&plain(), None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    assert_eq!(
        text,
        "service install: the service runs a mock package; nothing was changed"
    );
    assert_eq!(steps(&host), Vec::<String>::new());
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeMap;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use qconvoy_sys::service::Change;
    use rustix::fs::{CWD, Mode, mkfifoat};

    use super::super::linux::{Rig, every_change, rig, tree};
    use super::*;

    const COPY: &str = "usr/local/bin/qconvoy";
    const UNIT: &str = "etc/systemd/system/qconvoy-receive.service";
    const OLD: &[u8] = b"qconvoy 0.0.1\n";
    const NEW: &[u8] = b"qconvoy 0.0.2\n";

    type Tree = BTreeMap<PathBuf, (u32, Vec<u8>)>;

    /// A service of another version: its program, and unit files with a line
    /// this version does not write. The new program is in `exe`.
    fn older(name: &str) -> (Rig, PathBuf, Tree) {
        let r = rig(name);
        let root = r.dir.path().join("root");
        for file in [
            UNIT,
            "etc/sysusers.d/qconvoy.conf",
            "etc/tmpfiles.d/qconvoy.conf",
        ] {
            let at = root.join(file);
            let text = std::fs::read_to_string(&at).unwrap();
            std::fs::write(&at, format!("{text}# mock older line\n")).unwrap();
        }
        // An administrator's own drop-in.
        let own = root.join(format!("{UNIT}.d/mock-own.conf"));
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, "[Service]\nNice=5\n").unwrap();
        std::fs::write(&r.exe, NEW).unwrap();
        // The start of the older service, as its files are now.
        let mut m = r.manager.0.lock().unwrap();
        let unit = std::fs::read_to_string(root.join(UNIT)).unwrap();
        m.starts.last_mut().unwrap().unit = unit;
        drop(m);
        let before = tree(&root);
        (r, root, before)
    }

    /// The paths that differ between two trees, without their content, which
    /// holds a key.
    fn differ<'a>(a: &'a Tree, b: &'a Tree) -> Vec<&'a PathBuf> {
        let paths: std::collections::BTreeSet<_> = a.keys().chain(b.keys()).collect();
        paths
            .into_iter()
            .filter(|p| a.get(*p) != b.get(*p))
            .collect()
    }

    fn same(a: &Tree, b: &Tree, context: &str) {
        assert_eq!(differ(a, b), Vec::<&PathBuf>::new(), "{context}");
    }

    /// Every start ran the old program, unit, allow list and key, or the new
    /// program and unit.
    fn no_mixed_start(r: &Rig, context: &str) {
        let m = r.manager.0.lock().unwrap();
        let old = &m.starts[0];
        for start in &m.starts {
            let new = start.program == NEW && !start.unit.contains("mock older line");
            assert!(start == old || new, "{context}: {start:?}");
            if start.allow != old.allow || start.key != old.key {
                assert!(new, "{context}: the old program got new settings");
            }
        }
    }

    #[test]
    fn the_program_and_unit_files_are_replaced_and_the_rest_stays() {
        let (r, root, before) = older("upd-linux");
        let lines = command(&plain(), None, &r.exe, &r.host, FAST).unwrap();
        let version = usage::VERSION;
        assert_eq!(
            lines,
            [
                &format!("updated /{COPY} from 0.0.1 to {version}"),
                &format!("updated /{UNIT}"),
                "updated /etc/sysusers.d/qconvoy.conf",
                "updated /etc/tmpfiles.d/qconvoy.conf",
                "restarted the receive service"
            ]
        );
        let after = tree(&root);
        assert_eq!(after[&root.join(COPY)], (0o100755, NEW.to_vec()));
        let changed = differ(&before, &after);
        assert_eq!(changed.len(), 4, "{changed:?}");
        assert_eq!(after.len(), before.len(), "nothing is left over");
        no_mixed_start(&r, "update");

        // Again, and from the installed copy: nothing to do.
        let starts = r.manager.0.lock().unwrap().starts.len();
        for exe in [r.exe.clone(), root.join(COPY)] {
            let lines = command(&plain(), None, &exe, &r.host, FAST).unwrap();
            assert!(lines[0].ends_with("nothing was changed"), "{lines:?}");
        }
        same(&tree(&root), &after, "again");
        assert_eq!(r.manager.0.lock().unwrap().starts.len(), starts);
    }

    #[test]
    fn a_failed_command_at_any_point_of_an_update_leaves_the_old_program() {
        for n in 1..100 {
            let (r, root, before) = older("upd-linux-fail");
            {
                let mut m = r.manager.0.lock().unwrap();
                m.fail_at = Some(m.calls + n);
            }
            let result = command(&every_change(), None, &r.exe, &r.host, FAST);
            assert!(r.manager.0.lock().unwrap().running, "call {n}");
            no_mixed_start(&r, &format!("call {n}"));
            if result.is_ok() {
                assert!(n > 14, "{n} calls");
                return;
            }
            same(&tree(&root), &before, &format!("call {n}"));
        }
        panic!("every call failed");
    }

    #[test]
    fn a_program_folder_that_cannot_be_written_undoes_the_update() {
        let (r, root, before) = older("upd-linux-folder");
        let bin = root.join("usr/local/bin");
        // A folder in the place of the kept program, which no link replaces.
        std::fs::create_dir(bin.join(".qconvoy.service-old")).unwrap();
        let Failure(_, text, ..) = command(&plain(), None, &r.exe, &r.host, FAST).unwrap_err();
        assert!(text.contains("update the program: "), "{text}");
        assert!(
            text.contains("the old program and settings are back and the service runs"),
            "{text}"
        );
        let mut after = tree(&root);
        after.remove(&bin.join(".qconvoy.service-old"));
        same(&after, &before, "undone");
    }

    /// The process ends after a step, without the undo.
    #[test]
    fn a_crash_after_any_step_of_an_update_is_undone_by_the_next_run() {
        for steps in 3..=6 {
            let (r, root, before) = older("upd-linux-crash");
            let toml = root.join("etc/qconvoy/qconvoy.toml");
            let old = std::fs::read(&toml).unwrap();
            let landing = Path::new("/var/lib/qconvoy/landing");
            let update = r.host.update(&r.exe, Some(landing)).unwrap();
            assert_eq!(update.files.len(), 3);
            let run: [&dyn Fn(); 6] = [
                &|| r.host.begin(true).unwrap(),
                &|| r.host.hold(&old).unwrap(),
                &|| r.host.stop().unwrap(),
                &|| r.host.write_program(&update).unwrap(),
                &|| {
                    let key = Psk::from_bytes([3; 32]).to_key_line();
                    r.host.write_key(key.as_bytes()).unwrap();
                },
                &|| {
                    r.host
                        .commit(b"[receive]\nlanding_dir = \"/srv/new\"\n")
                        .unwrap()
                },
            ];
            for step in &run[..steps] {
                step();
            }
            assert_eq!(toml.exists(), steps == 6, "no start before the last step");
            let copy = root.join(COPY);
            let now = std::fs::read(&copy).unwrap();
            assert_eq!(now == NEW, steps > 3);
            // The next run is the program the service has, old or new.
            assert_eq!(r.host.lock().unwrap().folder, Ok(true));
            let paths = r.host.paths().unwrap();
            super::super::super::change::recover(&r.host, &paths, true).unwrap();
            if steps == 6 {
                assert_eq!(std::fs::read(&copy).unwrap(), NEW);
                let bin = std::fs::read_dir(copy.parent().unwrap()).unwrap();
                assert_eq!(bin.count(), 1, "the old program is deleted");
            } else {
                same(&tree(&root), &before, &format!("after step {steps}"));
            }
            assert!(r.manager.0.lock().unwrap().running, "after step {steps}");
            no_mixed_start(&r, &format!("step {steps}"));
        }
    }

    /// `/usr/local/bin/qconvoy` runs after a crash: the recovery puts the old
    /// program in its place, which must not pass for the running one.
    #[test]
    fn a_recovery_run_from_the_new_copy_updates_the_old_program_again() {
        let (r, root, _) = older("upd-linux-self");
        let toml = root.join("etc/qconvoy/qconvoy.toml");
        let old = std::fs::read(&toml).unwrap();
        let update = r.host.update(&r.exe, None).unwrap();
        r.host.begin(true).unwrap();
        r.host.hold(&old).unwrap();
        r.host.stop().unwrap();
        r.host.write_program(&update).unwrap();
        // The process image, which outlives the file.
        let running = r.dir.path().join("mock-image");
        std::fs::hard_link(root.join(COPY), &running).unwrap();
        let a = ServiceArgs {
            allow: Some(AllowList::parse("192.0.2.77").unwrap()),
            ..plain()
        };
        let lines = command(&a, None, &running, &r.host, FAST).unwrap();
        assert!(lines[0].contains("its old settings are back"), "{lines:?}");
        assert!(lines[1].starts_with("updated /"), "{lines:?}");
        assert_eq!(std::fs::read(root.join(COPY)).unwrap(), NEW);
        no_mixed_start(&r, "recovery");
    }

    #[test]
    fn a_missing_program_is_written_and_a_failure_deletes_it_again() {
        for fail in [false, true] {
            let (r, root, _) = older("upd-linux-missing");
            std::fs::remove_file(root.join(COPY)).unwrap();
            r.manager.0.lock().unwrap().running = false;
            let before = tree(&root);
            let mut a = plain();
            if fail {
                let mut m = r.manager.0.lock().unwrap();
                m.fail_at = Some(m.calls + 6);
            } else {
                a.start = true;
            }
            let result = command(&a, None, &r.exe, &r.host, FAST);
            assert_eq!(result.is_err(), fail, "{result:?}");
            if fail {
                same(&tree(&root), &before, "unchanged");
            } else {
                assert!(result.unwrap()[0].contains("from an unknown version"));
                assert_eq!(std::fs::read(root.join(COPY)).unwrap(), NEW);
            }
        }
    }

    /// The version query runs the installed program as root.
    #[test]
    fn a_program_another_user_can_change_is_replaced_but_not_run() {
        let chmod = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        for (at, mode) in [
            ("", 0o775),
            ("usr", 0o775),
            ("usr/local", 0o2775),
            ("usr/local/bin", 0o2775),
            ("usr/local/bin", 0o757),
            (COPY, 0o775),
            ("a link", 0o775),
            ("a pipe", 0o666),
        ] {
            let (r, root, _) = older("upd-linux-group");
            let copy = root.join(COPY);
            match at {
                "a link" => {
                    let dir = root.join("opt/mock");
                    std::fs::create_dir_all(&dir).unwrap();
                    std::fs::rename(&copy, dir.join("qconvoy")).unwrap();
                    std::os::unix::fs::symlink(dir.join("qconvoy"), &copy).unwrap();
                    chmod(&dir, mode);
                }
                "a pipe" => {
                    std::fs::remove_file(&copy).unwrap();
                    mkfifoat(CWD, &copy, Mode::RUSR).unwrap();
                    chmod(&copy, mode);
                }
                _ => chmod(&root.join(at), mode),
            }
            let lines = command(&plain(), None, &r.exe, &r.host, FAST).unwrap();
            assert_eq!(
                lines[0],
                format!(
                    "updated /{COPY} from an unknown version to {}",
                    usage::VERSION
                ),
                "{at}"
            );
            let meta = copy.symlink_metadata().unwrap();
            assert!(meta.is_file(), "{at}");
            assert_eq!(meta.permissions().mode() & 0o7777, 0o755, "{at}");
            assert_eq!(std::fs::read(&copy).unwrap(), NEW, "{at}");
        }
    }

    #[test]
    fn a_packaged_program_is_never_replaced_and_another_one_changes_nothing() {
        let (r, root, _) = older("upd-linux-package");
        // The files of a package, and a record without them.
        let etc = root.join(UNIT);
        let text = std::fs::read_to_string(&etc).unwrap();
        let packaged = root.join("usr/lib/systemd/system/qconvoy-receive.service");
        std::fs::create_dir_all(packaged.parent().unwrap()).unwrap();
        std::fs::write(&packaged, text).unwrap();
        for gone in [
            UNIT,
            COPY,
            "etc/sysusers.d/qconvoy.conf",
            "etc/tmpfiles.d/qconvoy.conf",
        ] {
            std::fs::remove_file(root.join(gone)).unwrap();
        }
        std::fs::write(root.join("etc/qconvoy/service-files"), "\n").unwrap();
        std::fs::write(root.join("usr/bin/qconvoy"), OLD).unwrap_or_else(|_| {
            std::fs::create_dir_all(root.join("usr/bin")).unwrap();
            std::fs::write(root.join("usr/bin/qconvoy"), OLD).unwrap();
        });
        let before = tree(&root);
        let a = ServiceArgs {
            allow: Some(AllowList::parse("192.0.2.77").unwrap()),
            ..plain()
        };
        let Failure(exit, text, ..) = command(&a, None, &r.exe, &r.host, FAST).unwrap_err();
        assert_eq!(exit, Exit::Failed);
        assert_eq!(
            text,
            "service install: the service runs /usr/bin/qconvoy of the installed package; upgrade the package and use its qconvoy; nothing was changed"
        );
        same(&tree(&root), &before, "unchanged");

        std::fs::write(&r.exe, OLD).unwrap();
        let update = r.host.update(&r.exe, None).unwrap();
        assert!(update.is_empty(), "{update:?}");
    }

    /// A unit that names a program the installer did not copy.
    #[test]
    fn a_program_in_a_root_only_folder_is_named_by_the_unit() {
        let (r, root, _) = older("upd-linux-repoint");
        let unit = root.join(UNIT);
        let text = std::fs::read_to_string(&unit).unwrap();
        let text = text.replace("/usr/local/bin/qconvoy", "/opt/mock/qconvoy");
        std::fs::write(&unit, text).unwrap();
        std::fs::create_dir_all(root.join("opt/mock")).unwrap();
        std::fs::rename(root.join(COPY), root.join("opt/mock/qconvoy")).unwrap();
        let record = root.join("etc/qconvoy/service-files");
        let listed = std::fs::read_to_string(&record).unwrap();
        std::fs::write(&record, listed.replace(&format!("/{COPY}\n"), "")).unwrap();
        let before = tree(&root);

        // A user can change the mock program.
        let Failure(_, text, ..) = command(&plain(), None, &r.exe, &r.host, FAST).unwrap_err();
        assert!(
            text.contains(
                "the service runs /opt/mock/qconvoy, which qconvoy service install did not write"
            ),
            "{text}"
        );
        same(&tree(&root), &before, "unchanged");

        // Only root can change this one.
        let system = &std::fs::canonicalize("/usr/bin/true").unwrap();
        let owned = system.symlink_metadata().unwrap();
        assert_eq!((owned.uid(), owned.permissions().mode() & 0o022), (0, 0));
        let update = r.host.update(system, None).unwrap();
        let program = update.program.unwrap();
        assert_eq!(program.old, Path::new("/opt/mock/qconvoy"));
        assert_eq!(&program.new, system);
        assert_eq!(program.content, None, "no program file is written");
        let (path, text) = &update.files[0];
        assert_eq!(path, &Path::new("/").join(UNIT));
        let line = format!("ExecStart={} receive ", system.display());
        assert!(text.contains(&line), "{text}");
    }
}
