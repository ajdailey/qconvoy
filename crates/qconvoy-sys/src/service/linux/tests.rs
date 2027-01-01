use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, symlink};
use std::sync::{Arc, Mutex};

use super::system::lookup;
use super::*;
use crate::service::Change;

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
    /// What `open_exe` opens in place of its argument.
    image: Option<PathBuf>,
    /// After the change of owner of the first path, the second becomes a link
    /// to the third.
    swap: Arc<Mutex<Option<(PathBuf, PathBuf, PathBuf)>>>,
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

    fn chown(&self, file: &File, owner: Owner) -> io::Result<()> {
        let path = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
        let path = Path::new("/").join(path.strip_prefix(&self.root).unwrap());
        self.log
            .lock()
            .unwrap()
            .push(format!("chown {} {owner:?}", path.display()));
        let mut armed = self.swap.lock().unwrap();
        if let Some((_, from, target)) = armed.take_if(|(at, _, _)| *at == path) {
            swap(&from, &target);
        }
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
        File::open(self.image.as_deref().unwrap_or(exe))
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

/// Makes `path` the service account's: the test cannot change the owner, and a
/// directory its group can change is treated the same.
fn service_dir(path: &Path) {
    fs::create_dir_all(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o770)).unwrap();
}

fn swap(from: &Path, target: &Path) {
    fs::rename(from, from.with_extension("moved")).unwrap();
    symlink(target, from).unwrap();
}

/// The names under `dir`, and its mode.
fn listing(dir: &Path) -> (Vec<PathBuf>, u32) {
    let names = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    let mut names: Vec<_> = names.collect();
    names.sort();
    (names, mode(dir))
}

#[test]
fn a_parent_swapped_for_a_link_leads_no_install_or_undo_elsewhere() {
    let root = Root::new("swap");
    let exe = root.0.join("qconvoy");
    fs::write(&exe, b"mock binary").unwrap();
    let (state, other) = (root.0.join("var/lib/qconvoy"), root.0.join("other"));
    service_dir(&state);
    // The names an undo would delete by path.
    for name in ["in", "in.staging"] {
        fs::create_dir_all(other.join(name)).unwrap();
    }
    let before = listing(&other);
    let landing = Path::new("/var/lib/qconvoy/a/in");
    let (linux, fake) = host(&root);
    let staging = linux.staging(landing).unwrap();

    // Swapped after the landing directory is made, before the staging one is.
    let armed = || {
        fs::remove_dir(other.join("in.staging")).unwrap();
        *fake.swap.lock().unwrap() = Some((landing.into(), state.join("a"), other.clone()));
    };
    let reset = || {
        fs::remove_file(state.join("a")).unwrap();
        fs::remove_dir_all(state.join("a.moved")).unwrap();
        assert!(!other.join("in.staging").exists(), "made through the link");
        fs::create_dir(other.join("in.staging")).unwrap();
        assert_eq!(listing(&other), before);
    };
    armed();
    let e = linux.install(&spec(&exe, landing, &staging)).unwrap_err();
    assert!(
        e.to_string()
            .starts_with("/var/lib/qconvoy/a is a symbolic link"),
        "{e}"
    );
    reset();

    let plain = Path::new("/var/lib/qconvoy/landing");
    let beside = linux.staging(plain).unwrap();
    linux.install(&spec(&exe, plain, &beside)).unwrap();
    linux.begin(false).unwrap();
    armed();
    assert!(linux.folders(landing, &staging).is_err());
    fs::create_dir(other.join("in.staging")).unwrap();
    linux.restore().unwrap();
    linux.finish(None).unwrap();
    assert_eq!(listing(&other), before, "after the undo");
    fs::remove_dir(other.join("in.staging")).unwrap();
    reset();

    // Without a swap the undo deletes what the change made.
    linux.begin(false).unwrap();
    linux.folders(landing, &staging).unwrap();
    assert_eq!(mode(&state.join("a/in.staging")), 0o750);
    linux.restore().unwrap();
    linux.finish(None).unwrap();
    assert!(!state.join("a").exists());

    // `remove` deletes nothing under a landing directory.
    linux.dir(landing, 0o750, Owner::Service, true).unwrap();
    swap(&state.join("a"), &other);
    linux.remove(&exe).unwrap();
    assert_eq!(listing(&other), before, "after remove");
}

#[test]
fn a_link_is_followed_only_where_only_root_can_make_one() {
    let root = Root::new("links");
    let (linux, _) = host(&root);
    let make = |path: &str| linux.dir(Path::new(path), 0o750, Owner::Service, true);
    for dir in ["big/disk", "srv"] {
        let dir = root.0.join(dir);
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::set_permissions(root.0.join("big"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("../big/up", root.0.join("srv/data")).unwrap();
    symlink("disk", root.0.join("big/up")).unwrap();
    make("/srv/data/new/in").unwrap();
    assert_eq!(mode(&root.0.join("big/disk/new")) & 0o700, 0o700);
    assert_eq!(mode(&root.0.join("big/disk/new/in")), 0o750);
    linux.remove_empty(Path::new("/srv/data/new/in")).unwrap();
    assert!(!root.0.join("big/disk/new/in").exists());

    // A link that leads nowhere, or in a circle, makes nothing.
    symlink("../big/none", root.0.join("srv/lost")).unwrap();
    symlink("ring", root.0.join("srv/ring")).unwrap();
    assert!(make("/srv/lost/in").is_err());
    assert!(!root.0.join("big/none").exists());
    assert!(make("/srv/ring/in").is_err());

    // The last name is never a link, and a directory that is there stays.
    let e = make("/srv/data").unwrap_err();
    assert_eq!(e.to_string(), "/srv/data is a symbolic link");
    let disk = root.0.join("big/disk");
    fs::set_permissions(&disk, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        make("/big/disk").unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    fs::write(root.0.join("srv/file"), b"mock").unwrap();
    assert!(make("/srv/file/in").is_err());
    assert_eq!(mode(&disk), 0o700);

    fs::set_permissions(root.0.join("srv"), fs::Permissions::from_mode(0o775)).unwrap();
    let e = make("/srv/data/other").unwrap_err().to_string();
    assert!(
        e.starts_with("/srv/data is a symbolic link in a directory"),
        "{e}"
    );
    assert!(!disk.join("other").exists());
}

#[test]
fn the_version_query_runs_the_program_without_a_link_in_its_path() {
    let root = Root::new("version");
    fs::set_permissions(&root.0, fs::Permissions::from_mode(0o755)).unwrap();
    let exe = root.0.join("qconvoy");
    fs::write(&exe, b"mock binary").unwrap();
    let fake = Fake {
        root: root.0.clone(),
        out: "qconvoy 0.0.1\n".into(),
        ..Fake::default()
    };
    let linux = Linux::new(root.0.clone(), Box::new(fake.clone()));
    let landing = Path::new("/var/lib/qconvoy/landing");
    let staging = linux.staging(landing).unwrap();
    linux.install(&spec(&exe, landing, &staging)).unwrap();

    // The unit names the program through two links, and not as the copy.
    for dir in ["opt/pub", "srv/link", "srv/prog"] {
        linux.dir_plain(&Path::new("/").join(dir)).unwrap();
    }
    fs::rename(
        root.0.join("usr/local/bin/qconvoy"),
        root.0.join("srv/prog/q"),
    )
    .unwrap();
    symlink("../../srv/link/mid", root.0.join("opt/pub/bin")).unwrap();
    symlink("../prog", root.0.join("srv/link/mid")).unwrap();
    let unit = root.0.join("etc/systemd/system/qconvoy-receive.service");
    fs::write(&unit, unit_text("/opt/pub/bin/q")).unwrap();
    let record = root.0.join("etc/qconvoy/service-files");
    let listed = fs::read_to_string(&record).unwrap();
    fs::write(&record, listed.replace(&format!("{COPY}\n"), "")).unwrap();

    fake.log.lock().unwrap().clear();
    let system = fs::canonicalize("/usr/bin/true").unwrap();
    let program = linux.update(&system, None).unwrap().program.unwrap();
    assert_eq!(program.old, Path::new("/opt/pub/bin/q"));
    assert_eq!(program.old_version.as_deref(), Some("0.0.1"));
    let real = fs::canonicalize(&root.0).unwrap().join("srv/prog/q");
    assert_eq!(
        *fake.log.lock().unwrap(),
        [format!("{} --version", real.display())]
    );

    // A folder that another user can change, behind the links.
    fs::set_permissions(root.0.join("srv/prog"), fs::Permissions::from_mode(0o775)).unwrap();
    let program = linux.update(&system, None).unwrap().program.unwrap();
    assert_eq!(program.old_version, None);
    assert_eq!(fake.log.lock().unwrap().len(), 1, "not run");
}

/// An installation that ended after it wrote [`COPY`].
fn cut_short(root: &Root, linux: &Linux, exe: &Path) -> PathBuf {
    linux
        .dir(Path::new(SETTINGS), 0o750, Owner::Root, false)
        .unwrap();
    linux.begin(false).unwrap();
    linux.saved().unwrap().mark(INSTALLING, "\n").unwrap();
    assert_eq!(linux.exec_path(exe, &mut Vec::new()).unwrap(), COPY);
    root.0.join("usr/local/bin/qconvoy")
}

#[test]
fn the_copy_of_an_unfinished_install_is_deleted_only_when_it_is_that_file_and_does_not_run() {
    let root = Root::new("copy");
    let exe = root.0.join("home-qconvoy");
    fs::write(&exe, b"mock binary").unwrap();
    let (linux, _) = host(&root);
    let copy = cut_short(&root, &linux, &exe);
    let bin = copy.parent().unwrap().to_path_buf();
    fs::write(bin.join(".qconvoy.service-new"), b"mock").unwrap();
    linux.finish(None).unwrap();
    assert_eq!(fs::read_dir(&bin).unwrap().count(), 0);

    // Another program, in the same inode or in a new one.
    for new in [false, true] {
        cut_short(&root, &linux, &exe);
        if new {
            fs::remove_file(&copy).unwrap();
        }
        fs::write(&copy, b"another mock program").unwrap();
        linux.finish(None).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), b"another mock program");
        fs::remove_file(&copy).unwrap();
    }

    // The running program stays, and the next installation takes it over.
    let copy = cut_short(&root, &linux, &exe);
    let fake = Fake {
        root: root.0.clone(),
        image: Some(copy.clone()),
        ..Fake::default()
    };
    let linux = Linux::new(root.0.clone(), Box::new(fake));
    linux.finish(None).unwrap();
    assert!(!root.0.join("etc/qconvoy/service-change").exists());
    let landing = Path::new("/var/lib/qconvoy/landing");
    let staging = linux.staging(landing).unwrap();
    linux.install(&spec(&copy, landing, &staging)).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), b"mock binary");
    let record = fs::read_to_string(root.0.join("etc/qconvoy/service-files")).unwrap();
    assert!(record.lines().any(|l| l == COPY), "{record}");
    linux.remove(&copy).unwrap();
    assert!(!copy.exists());
}
