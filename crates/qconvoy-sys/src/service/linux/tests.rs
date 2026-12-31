use std::os::unix::fs::MetadataExt;
use std::sync::{Arc, Mutex};

use super::system::lookup;
use super::*;

/// A temporary root, removed on drop.
struct Root(PathBuf);

impl Root {
    fn new(name: &str) -> Root {
        let dir = std::env::temp_dir().join(format!("qconvoy-svc-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Root(dir)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Records commands and ownership changes; systemd is absent, and `output`
/// returns `out`.
#[derive(Clone, Default)]
struct Fake {
    log: Arc<Mutex<Vec<String>>>,
    root: PathBuf,
    out: String,
}

impl Ops for Fake {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<()> {
        self.log
            .lock()
            .unwrap()
            .push(format!("{program} {}", args.join(" ")));
        Ok(())
    }

    fn output(&self, program: &str, args: &[&str]) -> io::Result<String> {
        self.run(program, args)?;
        Ok(self.out.clone())
    }

    fn chown(&self, path: &Path, owner: Owner) -> io::Result<()> {
        let rel = path.strip_prefix(&self.root).unwrap();
        self.log
            .lock()
            .unwrap()
            .push(format!("chown /{} {owner:?}", rel.display()));
        Ok(())
    }

    /// Files under the root count as root's.
    fn owner(&self, path: &Path) -> io::Result<u32> {
        if path.starts_with(&self.root) {
            return Ok(0);
        }
        Ok(fs::metadata(path)?.uid())
    }

    fn open_exe(&self, exe: &Path) -> io::Result<File> {
        File::open(exe)
    }

    fn euid(&self) -> u32 {
        0
    }
}

fn host(root: &Root) -> (Linux, Fake) {
    let fake = Fake {
        root: root.0.clone(),
        ..Fake::default()
    };
    (Linux::new(root.0.clone(), Box::new(fake.clone())), fake)
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn spec<'a>(exe: &'a Path, landing: &'a Path, staging: &'a Path) -> Spec<'a> {
    Spec {
        exe,
        port: 7655,
        landing,
        staging,
        config: b"[receive]\n",
        key: b"mock-key\n",
    }
}

#[test]
fn a_tarball_install_writes_the_unit_and_copies_a_user_owned_binary() {
    let root = Root::new("tarball");
    let exe = root.0.join("home-qconvoy");
    fs::write(&exe, b"mock binary").unwrap();
    let (linux, fake) = host(&root);
    let landing = Path::new("/var/lib/qconvoy/landing");
    let staging = &linux.staging(landing).unwrap();
    assert_eq!(staging, Path::new("/var/lib/qconvoy/landing.staging"));
    assert!(!linux.installed().unwrap());
    linux.install(&spec(&exe, landing, staging)).unwrap();
    assert!(linux.installed().unwrap());

    let unit =
        fs::read_to_string(root.0.join("etc/systemd/system/qconvoy-receive.service")).unwrap();
    assert!(unit.contains("ExecStart=/usr/local/bin/qconvoy receive --settings /etc/qconvoy\n"));
    assert!(unit.contains("User=qconvoy\n"));
    let copy = root.0.join("usr/local/bin/qconvoy");
    assert_eq!(fs::read(&copy).unwrap(), b"mock binary");
    assert_eq!(mode(&copy), 0o755);
    assert_eq!(
        fs::read_to_string(root.0.join("etc/sysusers.d/qconvoy.conf")).unwrap(),
        SYSUSERS
    );
    assert_eq!(
        fs::read_to_string(root.0.join("etc/tmpfiles.d/qconvoy.conf")).unwrap(),
        TMPFILES
    );
    assert_eq!(mode(&root.0.join("etc/qconvoy")), 0o750);
    assert_eq!(mode(&root.0.join("etc/qconvoy/qconvoy.toml")), 0o640);
    assert_eq!(mode(&root.0.join("etc/qconvoy/receive.key")), 0o600);
    assert_eq!(mode(&root.0.join("etc/qconvoy/sender.key")), 0o600);
    assert_eq!(mode(&root.0.join("var/lib/qconvoy/landing")), 0o750);
    assert!(
        !root
            .0
            .join("etc/systemd/system/qconvoy-receive.service.d")
            .exists()
    );

    let log = fake.log.lock().unwrap().clone();
    for line in [
        "systemd-sysusers /etc/sysusers.d/qconvoy.conf",
        "systemd-tmpfiles --create /etc/tmpfiles.d/qconvoy.conf",
        "chown /etc/qconvoy RootGroup",
        "chown /etc/qconvoy/receive.key.new Service",
        "chown /etc/qconvoy/sender.key.new Root",
        "chown /var/lib/qconvoy/landing Service",
        "chown /var/lib/qconvoy/landing.staging Service",
        "systemctl daemon-reload",
    ] {
        assert!(log.iter().any(|l| l == line), "{line} not in {log:?}");
    }
    let sysusers = log
        .iter()
        .position(|l| l.starts_with("systemd-sysusers"))
        .unwrap();
    let key = log.iter().position(|l| l.contains("receive.key")).unwrap();
    assert!(
        sysusers < key,
        "the account exists before the key is given to it: {log:?}"
    );

    fake.log.lock().unwrap().clear();
    linux.remove(&exe).unwrap();
    for gone in [
        "etc/systemd/system/qconvoy-receive.service",
        "etc/sysusers.d/qconvoy.conf",
        "etc/tmpfiles.d/qconvoy.conf",
        "usr/local/bin/qconvoy",
        "etc/qconvoy/service-files",
    ] {
        assert!(!root.0.join(gone).exists(), "{gone}");
    }
    for kept in [
        "etc/qconvoy/qconvoy.toml",
        "etc/qconvoy/receive.key",
        "var/lib/qconvoy/landing",
    ] {
        assert!(root.0.join(kept).exists(), "{kept}");
    }
    assert_eq!(
        *fake.log.lock().unwrap(),
        vec![
            format!("systemctl disable --now {UNIT_NAME}"),
            "systemctl daemon-reload".to_string()
        ]
    );
    assert!(!linux.installed().unwrap());
}

#[test]
fn a_package_install_uses_its_unit_and_a_drop_in_opens_another_landing_with_staging_inside() {
    let root = Root::new("package");
    for (path, text) in [
        ("usr/lib/systemd/system/qconvoy-receive.service", UNIT),
        ("usr/lib/sysusers.d/qconvoy.conf", SYSUSERS),
        ("usr/lib/tmpfiles.d/qconvoy.conf", TMPFILES),
    ] {
        let at = root.0.join(path);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
    }
    let exe = root.0.join("qconvoy");
    fs::write(&exe, b"mock binary").unwrap();
    let (linux, fake) = host(&root);
    let landing = Path::new("/srv/in");
    let staging = &linux.staging(landing).unwrap();
    assert_eq!(staging, Path::new("/srv/in/.qconvoy-staging"));
    linux.install(&spec(&exe, landing, staging)).unwrap();
    assert!(
        !root
            .0
            .join("etc/systemd/system/qconvoy-receive.service")
            .exists()
    );
    assert!(!root.0.join("usr/local/bin/qconvoy").exists());
    let drop_in = "etc/systemd/system/qconvoy-receive.service.d/landing.conf";
    assert_eq!(
        fs::read_to_string(root.0.join(drop_in)).unwrap(),
        "[Service]\nReadWritePaths=/srv/in\n"
    );
    assert_eq!(mode(&root.0.join("srv/in/.qconvoy-staging")), 0o750);
    let log = fake.log.lock().unwrap().clone();
    for line in [
        "chown /srv/in Service",
        "chown /srv/in/.qconvoy-staging Service",
    ] {
        assert!(log.iter().any(|l| l == line), "{line} not in {log:?}");
    }
    assert_eq!(
        fs::read_to_string(root.0.join("etc/qconvoy/service-files")).unwrap(),
        format!("/{drop_in}\n")
    );
    assert!(log.contains(&"systemd-sysusers /usr/lib/sysusers.d/qconvoy.conf".to_string()));
    linux.remove(&exe).unwrap();
    assert!(!root.0.join(drop_in).exists());
    assert!(
        root.0
            .join("usr/lib/systemd/system/qconvoy-receive.service")
            .exists()
    );
}

#[test]
fn a_landing_the_unit_cannot_name_or_reach_is_refused_and_nothing_stays() {
    let root = Root::new("refused");
    let exe = root.0.join("qconvoy");
    fs::write(&exe, b"mock binary").unwrap();
    let (linux, _fake) = host(&root);
    for landing in [
        "/srv/in box",
        "/home/a/in",
        "/srv/%h",
        "/var/lib/qconvoy/../../srv/in",
    ] {
        let landing = Path::new(landing);
        let staging = linux.staging(landing).unwrap();
        let e = linux.install(&spec(&exe, landing, &staging)).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{e}");
    }
    // A staging directory the landing directory's mount does not cover.
    for (landing, staging) in [
        ("/srv/in", "/srv/in.staging"),
        ("/srv/in", "/srv/in"),
        ("/srv/in", "/var/lib/qconvoy/staging"),
        ("/var/lib/qconvoy/landing", "/srv/staging"),
    ] {
        let e = linux
            .install(&spec(&exe, Path::new(landing), Path::new(staging)))
            .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{e}");
        assert!(e.to_string().contains("must be inside landing"), "{e}");
    }
    assert!(!root.0.join("etc").exists());
    assert!(!linux.installed().unwrap());
}

#[test]
fn start_enables_the_unit_and_root_is_elevated() {
    let root = Root::new("start");
    let (linux, fake) = host(&root);
    linux.start(true).unwrap();
    linux.start(false).unwrap();
    assert_eq!(
        *fake.log.lock().unwrap(),
        [
            format!("systemctl enable --now {UNIT_NAME}"),
            format!("systemctl start {UNIT_NAME}"),
        ]
    );
    assert!(linux.elevated().unwrap());
    assert_eq!(
        linux.dispatch(Box::new(|_| 0)).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
}

#[test]
fn the_state_reads_systemctl_show_and_the_manager_log_reads_the_journal() {
    let root = Root::new("state");
    let fake = Fake {
        root: root.0.clone(),
        out: "ActiveState=activating\nSubState=auto-restart\nMainPID=0\nResult=exit-code\n".into(),
        ..Fake::default()
    };
    let linux = Linux::new(root.0.clone(), Box::new(fake.clone()));
    assert_eq!(
        linux.state().unwrap(),
        State {
            running: false,
            active: true,
            pid: 0,
            text: "activating (auto-restart), result exit-code".into(),
        }
    );
    assert_eq!(
        parse_show("MainPID=812\nActiveState=active\nSubState=running\nResult=success\n"),
        State {
            running: true,
            active: true,
            pid: 812,
            text: "active (running), result success".into(),
        }
    );
    let since = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    assert_eq!(linux.manager_log(since).unwrap().len(), 4);
    let log = fake.log.lock().unwrap().clone();
    assert_eq!(
        log,
        [
            format!("systemctl show {UNIT_NAME} -p ActiveState -p SubState -p MainPID -p Result"),
            format!("journalctl -u {UNIT_NAME} --since=@1700000000 -o cat -n 50 --no-pager -q"),
        ]
    );
}

#[test]
fn the_passwd_lookup_reads_the_named_line() {
    let root = Root::new("passwd");
    let db = root.0.join("passwd");
    fs::write(
        &db,
        "root:x:0:0::/root:/bin/sh\nqconvoy:x:991:987::/var/lib/qconvoy:/usr/sbin/nologin\n",
    )
    .unwrap();
    assert_eq!(lookup(&db, "qconvoy", 2).unwrap(), 991);
    assert_eq!(lookup(&db, "qconvoy", 3).unwrap(), 987);
    assert!(lookup(&db, "nobody", 2).is_err());
}

#[test]
fn a_directory_is_opened_and_a_link_in_its_place_is_refused() {
    let root = Root::new("open-dir");
    let (dir, link) = (root.0.join("dir"), root.0.join("link"));
    fs::create_dir(&dir).unwrap();
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    let shown = Path::new("/mock/landing");
    assert!(open_dir(&dir, shown).unwrap().metadata().unwrap().is_dir());
    let e = open_dir(&link, shown).unwrap_err();
    assert_eq!(e.to_string(), "/mock/landing is a symbolic link");
    fs::write(root.0.join("file"), b"mock").unwrap();
    assert!(open_dir(&root.0.join("file"), shown).is_err());

    // The service directories: neither the link nor its target changes.
    let (linux, _) = host(&root);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let e = linux.dir(Path::new("/link"), 0o750, Owner::Service);
    assert!(e.unwrap_err().to_string().ends_with("is a symbolic link"));
    assert_eq!(mode(&dir), 0o700);
}
