//! The Linux host under a temporary root, with a recording service manager.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::sync::{Arc, Mutex};

use qconvoy_sys::service::{Change, Linux, Ops, Owner};
use rustix::fs::{CWD, Mode, mkfifoat};

use super::*;

/// A service manager that starts the unit only when `qconvoy.toml` is
/// there, and fails the command or ownership change number `fail_at`, or
/// panics at number `crash_at`, which leaves what a crash would.
#[derive(Clone, Default)]
pub(super) struct Manager(pub Arc<Mutex<Managed>>);

/// What a start of the unit runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Start {
    pub allow: String,
    pub key: String,
    pub program: Vec<u8>,
    pub unit: String,
}

#[derive(Default)]
pub(super) struct Managed {
    root: PathBuf,
    pub running: bool,
    pub calls: usize,
    pub fail_at: Option<usize>,
    pub crash_at: Option<usize>,
    /// The paths that were made the service account's.
    pub given: BTreeSet<PathBuf>,
    pub starts: Vec<Start>,
}

impl Manager {
    fn call(&self) -> io::Result<()> {
        let mut m = self.0.lock().unwrap();
        m.calls += 1;
        if m.fail_at == Some(m.calls) {
            return Err(io::Error::other("mock failure"));
        }
        if m.crash_at == Some(m.calls) {
            drop(m);
            panic!("mock crash");
        }
        Ok(())
    }
}

impl Ops for Manager {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<()> {
        self.call()?;
        let mut m = self.0.lock().unwrap();
        if program != "systemctl" {
            return Ok(());
        }
        match args[0] {
            "stop" | "disable" => m.running = false,
            "start" | "enable" => {
                let etc = m.root.join("etc/qconvoy");
                let config = config::load_for_receiver(&etc.join("qconvoy.toml")).unwrap();
                m.running = config.receive.landing_dir.is_some();
                if m.running {
                    let (key, _) = keyfile::read_key_file(&etc.join("receive.key")).unwrap();
                    let key = key.fingerprint().to_string();
                    let unit = m.root.join("etc/systemd/system/qconvoy-receive.service");
                    let unit = std::fs::read_to_string(unit).unwrap();
                    let program = started(&unit);
                    let program = std::fs::read(m.root.join(program)).unwrap();
                    m.starts.push(Start {
                        allow: config.receive.allow.to_string(),
                        key,
                        program,
                        unit,
                    });
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn output(&self, program: &str, _args: &[&str]) -> io::Result<String> {
        if program.starts_with('/') {
            // A mock program holds what it prints for --version.
            return std::fs::read_to_string(program);
        }
        Ok(if self.0.lock().unwrap().running {
            "ActiveState=active\nSubState=running\nMainPID=7\nResult=success\n".into()
        } else {
            "ActiveState=inactive\nSubState=dead\nMainPID=0\nResult=success\n".into()
        })
    }

    /// Files under the root count as root's.
    fn owner(&self, path: &Path) -> io::Result<u32> {
        if path.starts_with(&self.0.lock().unwrap().root) {
            return Ok(0);
        }
        Ok(std::fs::metadata(path)?.uid())
    }

    fn open_exe(&self, exe: &Path) -> io::Result<File> {
        File::open(exe)
    }

    fn chown(&self, file: &File, owner: Owner) -> io::Result<()> {
        self.call()?;
        if owner == Owner::Service {
            let path = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
            self.0.lock().unwrap().given.insert(path);
        }
        Ok(())
    }

    fn euid(&self) -> u32 {
        0
    }
}

/// The path, relative to the root, of the program `unit` starts.
fn started(unit: &str) -> &str {
    let exec = unit.lines().find_map(|l| l.strip_prefix("ExecStart=/"));
    exec.unwrap().split(' ').next().unwrap()
}

/// Every path under `dir` with its mode and content.
pub(super) fn tree(dir: &Path) -> BTreeMap<PathBuf, (u32, Vec<u8>)> {
    let mut found = BTreeMap::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(at) = open.pop() {
        for entry in std::fs::read_dir(&at).unwrap() {
            let path = entry.unwrap().path();
            let meta = path.symlink_metadata().unwrap();
            let bytes = if meta.is_dir() {
                open.push(path.clone());
                Vec::new()
            } else {
                std::fs::read(&path).unwrap()
            };
            found.insert(path, (meta.permissions().mode(), bytes));
        }
    }
    found
}

pub(super) struct Rig {
    pub dir: TempDir,
    pub exe: PathBuf,
    pub manager: Manager,
    pub host: Linux,
}

pub(super) fn rig(name: &str) -> Rig {
    let dir = TempDir::new(name);
    let exe = dir.path().join("mock-qconvoy");
    std::fs::write(&exe, b"qconvoy 0.0.1\n").unwrap();
    let root = dir.path().join("root");
    std::fs::create_dir(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
    let manager = Manager::default();
    manager.0.lock().unwrap().root = root.clone();
    let host = Linux::new(root, Box::new(manager.clone()));
    let mut a = args(true, true);
    a.allow = Some(AllowList::parse("192.0.2.1").unwrap());
    command(&a, None, &exe, &host, FAST).unwrap();
    Rig {
        dir,
        exe,
        manager,
        host,
    }
}

pub(super) fn every_change() -> ServiceArgs {
    ServiceArgs {
        port: Some(7800),
        landing: Some(PathBuf::from("/srv/deep/new")),
        allow: Some(AllowList::parse("::/0").unwrap()),
        new_key: true,
        ..plain()
    }
}

#[test]
fn a_change_replaces_the_files_and_leaves_no_saved_folder() {
    let r = rig("chg-linux");
    let root = r.dir.path().join("root");
    let before = tree(&root);
    let lines = command(&every_change(), None, &r.exe, &r.host, FAST).unwrap();
    assert_eq!(lines.last().unwrap(), "restarted the receive service");
    let after = tree(&root);
    assert!(!root.join("etc/qconvoy/service-change").exists());
    for name in ["qconvoy.toml", "receive.key", "sender.key"] {
        let file = root.join("etc/qconvoy").join(name);
        assert_eq!(before[&file].0, after[&file].0, "{name}");
        assert_ne!(before[&file].1, after[&file].1, "{name}");
    }
    let drop_in = "etc/systemd/system/qconvoy-receive.service.d/landing.conf";
    assert!(root.join(drop_in).exists());
    let record = root.join("etc/qconvoy/service-files");
    let listed = std::fs::read_to_string(&record).unwrap();
    assert!(listed.contains(&format!("/{drop_in}\n")), "{listed}");
    // Back inside /var/lib/qconvoy: the drop-in goes.
    let back = ServiceArgs {
        landing: Some(PathBuf::from("/var/lib/qconvoy/landing")),
        ..plain()
    };
    command(&back, None, &r.exe, &r.host, FAST).unwrap();
    assert!(!root.join(drop_in).parent().unwrap().exists());
    assert_eq!(
        std::fs::read(&record).unwrap(),
        before[&record].1,
        "the record of a new install"
    );
}

#[test]
fn a_failed_command_at_any_point_leaves_the_old_files_and_a_running_service() {
    for n in 1..100 {
        let r = rig("chg-linux-fail");
        let root = r.dir.path().join("root");
        let before = tree(&root);
        {
            let mut m = r.manager.0.lock().unwrap();
            m.fail_at = Some(m.calls + n);
        }
        let result = command(&every_change(), None, &r.exe, &r.host, FAST);
        let m = r.manager.0.lock().unwrap();
        assert!(m.running, "call {n}");
        for start in &m.starts {
            let old = *start == m.starts[0];
            let new = start.allow == "::/0" && start.key != m.starts[0].key;
            assert!(old || new, "call {n}: a start mixed old and new settings");
        }
        if result.is_ok() {
            assert!(n > 8, "{n} calls");
            return;
        }
        assert_eq!(tree(&root), before, "call {n}");
    }
    panic!("every call failed");
}

/// The service account can put anything in the place of its log.
#[test]
#[allow(clippy::disallowed_methods, reason = "a test thread")]
fn a_log_that_is_no_regular_file_does_not_hold_up_the_undo() {
    let r = rig("chg-linux-log");
    let root = r.dir.path().join("root");
    let log = root.join("var/log/qconvoy/qconvoy.log");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    // Not with a process: between fork and exec it holds the lock files of the
    // tests that run beside this one.
    mkfifoat(CWD, &log, Mode::RUSR | Mode::WUSR).unwrap();
    {
        let mut m = r.manager.0.lock().unwrap();
        m.fail_at = Some(m.calls + 6);
    }
    let toml = root.join("etc/qconvoy/qconvoy.toml");
    let (done, undone) = std::sync::mpsc::channel();
    let change = std::thread::spawn(move || {
        let failed = command(&every_change(), None, &r.exe, &r.host, FAST).is_err();
        done.send((failed, toml.exists())).unwrap();
        r
    });
    let result = undone.recv_timeout(Duration::from_secs(30));
    if result.is_err() {
        // Ends the open of the FIFO, so the thread ends.
        drop(std::fs::OpenOptions::new().write(true).open(&log));
    }
    let r = change.join().unwrap();
    assert_eq!(
        result,
        Ok((true, true)),
        "failed, and the old settings back"
    );
    assert!(r.manager.0.lock().unwrap().running);
}

#[test]
fn a_key_that_a_crash_kept_from_its_place_is_deleted_by_the_next_run() {
    let r = rig("chg-linux-new-key");
    let root = r.dir.path().join("root");
    let etc = root.join("etc/qconvoy");
    let config = std::fs::read(etc.join("qconvoy.toml")).unwrap();
    let before = tree(&root);
    let remove = ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    };
    // Without a change, before its settings are back, and after its end.
    for (steps, a) in [(0, plain()), (2, plain()), (1, plain()), (2, remove)] {
        for name in ["receive.key.new", "sender.key.new"] {
            std::fs::write(etc.join(name), "mock\n").unwrap();
        }
        if steps > 0 {
            r.host.begin(true).unwrap();
        }
        if steps > 1 {
            r.host.hold(&config).unwrap();
        }
        command(&a, None, &r.exe, &r.host, FAST).unwrap();
        for name in ["receive.key.new", "sender.key.new"] {
            assert!(!etc.join(name).exists(), "{steps} {name}");
        }
        if a.action == Some(ServiceAction::Install) {
            assert_eq!(tree(&root), before);
        }
    }

    // An installation that ended before it registered the service.
    std::fs::write(etc.join("receive.key.new"), "mock\n").unwrap();
    command(&plain(), None, &r.exe, &r.host, FAST).unwrap_err();
    assert!(!etc.join("receive.key.new").exists());
}

#[test]
fn a_damaged_record_stops_the_undo_and_the_service_can_still_be_removed() {
    for (name, damage) in [
        ("service-files", ""),
        ("service-files", "/etc/sys"),
        ("program", "ke"),
    ] {
        let r = rig("chg-linux-mark");
        let etc = r.dir.path().join("root/etc/qconvoy");
        r.host.begin(true).unwrap();
        r.host
            .hold(&std::fs::read(etc.join("qconvoy.toml")).unwrap())
            .unwrap();
        std::fs::write(etc.join("service-change").join(name), damage).unwrap();
        let before = tree(&r.dir.path().join("root"));
        let Failure(exit, text, ..) = command(&plain(), None, &r.exe, &r.host, FAST).unwrap_err();
        assert_eq!(exit, Exit::Failed);
        assert!(text.contains(&format!("{name} is damaged; run")), "{text}");
        assert_eq!(tree(&r.dir.path().join("root")), before, "{name}");

        let remove = ServiceArgs {
            action: Some(ServiceAction::Remove),
            ..ServiceArgs::default()
        };
        let lines = command(&remove, None, &r.exe, &r.host, FAST).unwrap();
        assert!(lines[0].contains("is damaged"), "{lines:?}");
        let unit = "root/etc/systemd/system/qconvoy-receive.service";
        assert!(!r.dir.path().join(unit).exists(), "{lines:?}");

        // What the message says to do.
        std::fs::rename(etc.join("service-change"), r.dir.path().join("kept")).unwrap();
        command(&args(true, true), None, &r.exe, &r.host, FAST).unwrap();
        assert!(r.manager.0.lock().unwrap().running);
    }
}

/// The process ends after a step, without the undo.
#[test]
fn a_crash_after_any_step_is_undone_by_the_next_run() {
    let (landing, staging) = (
        Path::new("/srv/new"),
        Path::new("/srv/new/.qconvoy-staging"),
    );
    let config = "[receive]\nlanding_dir = \"/srv/new\"\n";
    for steps in 1..=6 {
        let r = rig("chg-linux-crash");
        let root = r.dir.path().join("root");
        let before = tree(&root);
        let toml = root.join("etc/qconvoy/qconvoy.toml");
        let old = std::fs::read(&toml).unwrap();
        let run: [&dyn Fn(); 6] = [
            &|| r.host.begin(true).unwrap(),
            &|| drop(r.host.folders(landing, staging).unwrap()),
            &|| r.host.hold(&old).unwrap(),
            &|| r.host.stop().unwrap(),
            &|| {
                let key = Psk::from_bytes([3; 32]).to_key_line();
                r.host.write_key(key.as_bytes()).unwrap();
            },
            &|| drop(r.host.register(&r.exe, None, Some(landing)).unwrap()),
        ];
        for step in &run[..steps] {
            step();
        }
        assert_eq!(toml.exists(), steps < 3, "no start between the settings");
        command(&plain(), None, &r.exe, &r.host, FAST).unwrap();
        let mut after = tree(&root);
        if steps < 3 {
            // Folders made before the change took hold stay, empty.
            after.retain(|path, _| !path.starts_with(root.join("srv")));
        }
        assert_eq!(after, before, "after step {steps}");
        assert!(r.manager.0.lock().unwrap().running, "after step {steps}");

        // A crash after the commit leaves the new service.
        if steps == 6 {
            for step in &run {
                step();
            }
            r.host.commit(config.as_bytes()).unwrap();
            command(&plain(), None, &r.exe, &r.host, FAST).unwrap();
            assert_eq!(std::fs::read_to_string(&toml).unwrap(), config);
            assert!(r.manager.0.lock().unwrap().running);
        }
    }
}

#[test]
fn an_edited_file_and_a_second_command_are_refused() {
    let r = rig("chg-linux-race");
    let toml = r.dir.path().join("root/etc/qconvoy/qconvoy.toml");
    let old = std::fs::read(&toml).unwrap();
    r.host.begin(true).unwrap();
    std::fs::write(&toml, "[receive]\n").unwrap();
    let e = r.host.hold(&old).unwrap_err();
    assert!(e.to_string().contains("changed while"), "{e}");
    r.host.restore().unwrap();
    r.host.finish(None).unwrap();
    assert_eq!(std::fs::read(&toml).unwrap(), b"[receive]\n");

    // A handle to the settings folder, which the service account can open,
    // does not count.
    let folder = File::open(toml.parent().unwrap()).unwrap();
    folder.lock().unwrap();
    let lock = r.host.lock().unwrap();
    assert_eq!(lock.folder, Ok(true));
    let file = r.dir.path().join("root/run/qconvoy-service.lock");
    let mode = file.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "root only");
    let Failure(exit, text, ..) = command(&plain(), None, &r.exe, &r.host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    assert!(text.contains("another qconvoy service command"), "{text}");
    drop(lock);
    std::fs::write(&toml, &old).unwrap();
    command(&plain(), None, &r.exe, &r.host, FAST).unwrap();
}
