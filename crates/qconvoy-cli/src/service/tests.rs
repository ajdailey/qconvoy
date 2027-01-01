use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use qconvoy_core::logfile::utc;
use qconvoy_sys::service::{Change, Lock, Paths, Pending, ServiceMain, State, Update};

use super::*;
use crate::testdir::TempDir;

/// What [`Fake`] was asked to install.
#[derive(Debug, Clone)]
pub(super) struct Installed {
    port: u16,
    landing: PathBuf,
    staging: PathBuf,
    pub config: String,
    pub key: String,
}

#[derive(Default)]
pub(super) struct Fake {
    pub elevated: bool,
    pub installed: bool,
    /// The steps of a change that ran, a failed one included.
    pub steps: Mutex<Vec<String>>,
    /// What runs inside the step of that name.
    pub during: Option<(&'static str, fn())>,
    /// The steps that fail.
    pub fail: Vec<&'static str>,
    pub pending: Option<Pending>,
    /// `restore` registers the program in `/mock` again.
    pub undoes_move: bool,
    /// The port that gives a [`Change::port_note`].
    pub other_port: Option<u16>,
    /// `lock` fails.
    pub busy: bool,
    /// `lock` refuses the settings folder.
    pub refused: bool,
    /// The file that `open_file` refuses.
    pub planted: Option<&'static str>,
    /// A file that gets this content as soon as `open_file` has answered.
    pub replaced: Option<(&'static str, String)>,
    /// `lock` finds no settings folder.
    pub no_folder: bool,
    /// What `update` returns; `None` when it refuses.
    pub update: Option<Update>,
    /// The landing directory `update` got.
    pub compared: Mutex<Option<String>>,
    /// A folder `start` creates, as a receiver that ran leaves one.
    pub makes: Option<PathBuf>,
    /// The configuration `commit` got.
    pub committed: Mutex<String>,
    /// The log file `paths` names; `/svc/qconvoy.log` when `None`.
    pub log: Option<PathBuf>,
    /// The states `state` returns in turn, the last one repeated.
    pub states: Vec<State>,
    /// What `manager_log` returns.
    pub manager: Vec<String>,
    pub got: Mutex<Option<Installed>>,
    pub started: Mutex<bool>,
    pub sampled: Mutex<usize>,
    pub removed: Mutex<bool>,
    /// Where `local` puts the files of `paths`; `/svc` when `None`.
    pub root: Option<PathBuf>,
}

/// No wait between samples.
pub(super) const FAST: Watch = Watch {
    samples: 4,
    poll: Duration::ZERO,
};

pub(super) fn running(pid: u32) -> State {
    State {
        running: true,
        active: true,
        pid,
        text: "active (running), result success".into(),
    }
}

impl Fake {
    fn step(&self, name: &'static str, detail: &str) -> io::Result<()> {
        self.steps.lock().unwrap().push(format!("{name}{detail}"));
        if let Some((_, act)) = self.during.filter(|(step, _)| *step == name) {
            act();
        }
        if self.fail.contains(&name) {
            return Err(io::Error::other(format!("mock {name} failure")));
        }
        Ok(())
    }
}

impl Change for Fake {
    fn check_exe(&self, exe: &Path, from: Option<&Path>) -> io::Result<()> {
        let undone = self.undoes_move && self.steps.lock().unwrap().contains(&"restore".into());
        if (undone || exe.starts_with("/other")) && from != Some(Path::new("/mock")) {
            return Err(io::Error::other("the service runs another qconvoy"));
        }
        Ok(())
    }

    fn check_landing(&self, landing: &Path, _staging: &Path) -> io::Result<()> {
        if landing.ends_with("refused") {
            return Err(io::Error::other("mock refusal"));
        }
        Ok(())
    }

    fn update(&self, _exe: &Path, landing: Option<&Path>) -> io::Result<Update> {
        let landing = landing.map(|l| l.display().to_string());
        *self.compared.lock().unwrap() = landing;
        self.update
            .clone()
            .ok_or_else(|| io::Error::other("the service runs a mock package"))
    }

    fn lock(&self) -> io::Result<Lock> {
        if self.busy {
            return Err(io::Error::other("mock busy"));
        }
        let refused = self.refused.then(|| "mock refusal".to_string());
        Ok(Lock::new(refused.map_or(Ok(!self.no_folder), Err), ()))
    }

    fn open_file(&self, file: &Path) -> io::Result<Option<File>> {
        if let Some(name) = self.planted.filter(|name| file.ends_with(name)) {
            let why = format!("mock {name}");
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, why));
        }
        let opened = match qconvoy_sys::file::open_regular(file) {
            Ok(opened) => Some(opened),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(io::Error::other(format!(
                    "cannot read {}: {e}",
                    file.display()
                )));
            }
        };
        if let Some((_, text)) = self
            .replaced
            .as_ref()
            .filter(|(name, _)| file.ends_with(name))
        {
            let other = file.with_extension("other");
            std::fs::write(&other, text)?;
            std::fs::rename(&other, file)?;
        }
        Ok(opened)
    }

    fn begin(&self, active: bool) -> io::Result<()> {
        self.step("begin", &format!(" {active}"))
    }

    fn folders(&self, landing: &Path, _staging: &Path) -> io::Result<Vec<String>> {
        self.step("folders", &format!(" {}", landing.display()))?;
        Ok(vec!["mock folder note".into()])
    }

    fn hold(&self, _config: &[u8]) -> io::Result<()> {
        self.step("hold", "")
    }

    fn stop(&self) -> io::Result<()> {
        self.step("stop", "")
    }

    fn write_program(&self, update: &Update) -> io::Result<()> {
        if update.is_empty() {
            return Ok(());
        }
        self.step("write_program", "")
    }

    fn write_key(&self, key: &[u8]) -> io::Result<()> {
        let psk = Psk::parse(std::str::from_utf8(key).unwrap()).unwrap();
        self.step("write_key", &format!(" {}", psk.fingerprint()))
    }

    fn register(
        &self,
        _exe: &Path,
        port: Option<(u16, u16)>,
        landing: Option<&Path>,
    ) -> io::Result<Vec<String>> {
        let landing = landing.map(|l| l.display().to_string());
        self.step("register", &format!(" {port:?} {landing:?}"))?;
        Ok(Vec::new())
    }

    fn port_note(&self, port: u16) -> Option<String> {
        (port == self.other_port?).then(|| format!("mock rule note {port}"))
    }

    fn commit(&self, config: &[u8]) -> io::Result<()> {
        self.step("commit", "")?;
        *self.committed.lock().unwrap() = String::from_utf8(config.to_vec()).unwrap();
        Ok(())
    }

    fn clean(&self) -> io::Result<()> {
        Ok(())
    }

    fn pending(&self) -> io::Result<Option<Pending>> {
        Ok(self.pending)
    }

    fn restore(&self) -> io::Result<()> {
        self.step("restore", "")
    }

    fn finish(&self, _used: Option<&[PathBuf]>) -> io::Result<()> {
        self.step("finish", "")
    }
}

impl Host for Fake {
    fn paths(&self) -> io::Result<Paths> {
        let base = PathBuf::from("/svc");
        Ok(Paths {
            settings_dir: base.clone(),
            key_file: base.join("receive.key"),
            export_file: base.join("sender.key"),
            default_landing: base.join("landing"),
            log_file: self.log.clone().unwrap_or_else(|| base.join("qconvoy.log")),
            saved_dir: base.join("service-change"),
        })
    }

    fn local(&self, path: &Path) -> PathBuf {
        match (&self.root, path.strip_prefix("/svc")) {
            (Some(root), Ok(rel)) => root.join(rel),
            _ => path.to_path_buf(),
        }
    }

    fn elevated(&self) -> io::Result<bool> {
        Ok(self.elevated)
    }

    fn installed(&self) -> io::Result<bool> {
        Ok(self.installed)
    }

    fn staging(&self, landing: &Path) -> io::Result<PathBuf> {
        Ok(landing.join(".mock-staging"))
    }

    fn install(&self, spec: &Spec<'_>) -> io::Result<Vec<String>> {
        let text = |b: &[u8]| String::from_utf8(b.to_vec()).unwrap();
        *self.got.lock().unwrap() = Some(Installed {
            port: spec.port,
            landing: spec.landing.to_path_buf(),
            staging: spec.staging.to_path_buf(),
            config: text(spec.config),
            key: text(spec.key),
        });
        Ok(vec!["mock note".into()])
    }

    fn start(&self, enable: bool) -> io::Result<()> {
        self.step("start", &format!(" {enable}"))?;
        if let Some(dir) = &self.makes {
            std::fs::create_dir_all(dir)?;
        }
        *self.started.lock().unwrap() = true;
        Ok(())
    }

    fn state(&self) -> io::Result<State> {
        let mut n = self.sampled.lock().unwrap();
        let state = self.states.get(*n).or(self.states.last()).cloned();
        *n += 1;
        state.ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn manager_log(&self, _since: SystemTime) -> io::Result<Vec<String>> {
        Ok(self.manager.clone())
    }

    fn remove(&self, _exe: &Path) -> io::Result<Vec<String>> {
        *self.removed.lock().unwrap() = true;
        Ok(vec!["removed".into()])
    }

    fn dispatch(&self, _main: ServiceMain) -> io::Result<u8> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub(super) fn args(generate: bool, start: bool) -> ServiceArgs {
    ServiceArgs {
        action: Some(ServiceAction::Install),
        generate_key: generate,
        start,
        ..ServiceArgs::default()
    }
}

pub(super) fn exe() -> &'static Path {
    Path::new("/opt/qconvoy/qconvoy")
}

#[test]
fn a_generated_key_is_written_and_the_config_names_it() {
    let host = Fake {
        elevated: true,
        ..Fake::default()
    };
    let lines = command(&args(true, false), None, exe(), &host, FAST).unwrap();
    let got = host.got.lock().unwrap().clone().unwrap();
    assert_eq!(got.port, DEFAULT_PORT);
    assert_eq!(got.landing, PathBuf::from("/svc/landing"));
    assert_eq!(got.staging, PathBuf::from("/svc/landing/.mock-staging"));
    let psk = Psk::parse(&got.key).unwrap();
    assert!(lines.contains(&format!("key fingerprint {}", psk.fingerprint())));
    let export = format!("{}", Path::new("/svc").join("sender.key").display());
    assert!(lines.iter().any(|l| l.contains(&export)), "{lines:?}");
    assert!(lines.contains(&"mock note".to_string()));
    let dir = TempDir::new("svc-config");
    let file = dir.path().join("qconvoy.toml");
    std::fs::write(&file, &got.config).unwrap();
    let loaded = config::load(&file);
    assert_eq!(loaded.warning, None);
    let config = loaded.config;
    assert_eq!(config.receive.address.as_deref(), Some("0.0.0.0:7655"));
    assert_eq!(
        config.receive.key_file,
        Some(PathBuf::from("/svc/receive.key"))
    );
    assert_eq!(
        config.receive.landing_dir,
        Some(PathBuf::from("/svc/landing"))
    );
    assert_eq!(config.receive.staging_dir, Some(got.staging.clone()));
    assert_eq!(config.log.file, Some(PathBuf::from("/svc/qconvoy.log")));
    assert!(config.receive.allow.is_empty());
    assert!(!got.config.contains("allow"), "{}", got.config);
    assert!(
        !got.config.contains(got.key.trim()),
        "the key is not in the config"
    );
    assert!(!*host.started.lock().unwrap());
}

#[test]
fn an_imported_key_is_copied_and_named_for_senders_and_start_starts() {
    let dir = TempDir::new("svc-import");
    let file = dir.path().join("mock.key");
    let psk = Psk::from_bytes([7; 32]);
    keyfile::write_key_file(&file, &psk).unwrap();
    let host = Fake {
        elevated: true,
        states: vec![running(41)],
        ..Fake::default()
    };
    let mut a = args(false, true);
    a.port = Some(7700);
    a.landing = Some(PathBuf::from("/srv/in"));
    a.allow = Some(qconvoy_core::allow::AllowList::parse("192.0.2.0/24 2001:db8::7").unwrap());
    let lines = command(&a, Some(&file), exe(), &host, FAST).unwrap();
    let got = host.got.lock().unwrap().clone().unwrap();
    assert_eq!(got.key, *psk.to_key_line());
    let export = format!("{}", Path::new("/svc").join("sender.key").display());
    assert!(
        lines.contains(&format!("the key for senders is in {export}")),
        "{lines:?}"
    );
    assert_eq!(got.port, 7700);
    assert_eq!(got.staging, PathBuf::from("/srv/in/.mock-staging"));
    assert!(got.config.contains("0.0.0.0:7700"));
    assert!(
        got.config
            .contains("allow = [\"192.0.2.0/24\", \"2001:db8::7\"]"),
        "{}",
        got.config
    );
    assert!(*host.started.lock().unwrap());
    assert_eq!(*host.sampled.lock().unwrap(), 4);
    assert_eq!(
        lines.last().map(String::as_str),
        Some("started the receive service")
    );
}

#[test]
fn start_fails_when_the_service_stops_or_restarts_in_the_window() {
    let stopped = State {
        running: false,
        active: true,
        pid: 0,
        text: "activating (auto-restart), result exit-code".into(),
    };
    for (states, shown) in [
        (vec![stopped.clone()], stopped.text.clone()),
        (vec![running(7), stopped.clone()], stopped.text.clone()),
        (
            vec![running(7), running(7), running(8)],
            format!("{}, restarted: process 7, then 8", running(8).text),
        ),
    ] {
        let host = Fake {
            elevated: true,
            states,
            manager: vec![
                "qconvoy-receive.service: Main process exited".into(),
                "qconvoy-receive.service: Failed with result 'exit-code'.".into(),
            ],
            ..Fake::default()
        };
        let Failure(exit, text, lines, reason) =
            command(&args(true, true), None, exe(), &host, FAST).unwrap_err();
        assert_eq!(exit, Exit::Failed);
        assert_eq!(
            text,
            format!("installed, but the receive service is not running: {shown}")
        );
        assert_eq!(
            reason.as_deref(),
            Some("qconvoy-receive.service: Failed with result 'exit-code'.")
        );
        assert!(
            lines.iter().any(|l| l.starts_with("key fingerprint")),
            "{lines:?}"
        );
        assert!(!lines.iter().any(|l| l.contains("started")), "{lines:?}");
    }
}

#[test]
fn the_reason_is_the_receivers_last_error_since_the_start() {
    let dir = TempDir::new("svc-reason");
    let log = dir.path().join("qconvoy.log");
    let since = SystemTime::now();
    let before = utc(since - Duration::from_secs(60));
    // Later than the start `command` records below.
    let after = utc(since + Duration::from_secs(60));
    std::fs::write(
        &log,
        format!(
            "{before} ERROR [main] qconvoy: an earlier run\n\
             {after} INFO  [main] qconvoy: receiving\n\
             {after} ERROR [main] qconvoy: placement probe: staging and landing must be on one file system\x1b[2J\u{3164}\n\
             {after} WARN  [main] qconvoy: stopping\n\
             qconvoy: a mock line that starts with no time ERROR [\n"
        ),
    )
    .unwrap();
    let manager = vec!["mock ERROR [x] from the journal".to_string()];
    assert_eq!(
        watch::reason(&log, since, &manager).as_deref(),
        Some(
            format!(
                "{after} ERROR [main] qconvoy: placement probe: staging and landing must be on one file system\\u{{1b}}[2J\\u{{3164}}"
            )
            .as_str()
        )
    );
    let missing = dir.path().join("none.log");
    assert_eq!(
        watch::reason(&missing, since, &manager).as_deref(),
        Some("mock ERROR [x] from the journal")
    );
    assert_eq!(watch::reason(&missing, since, &[]), None);
    #[cfg(unix)]
    {
        let link = dir.path().join("link.log");
        std::os::unix::fs::symlink(&log, &link).unwrap();
        assert_eq!(watch::reason(&link, since, &[]), None, "a link");
    }
    let start_failed = State {
        running: false,
        active: false,
        pid: 0,
        text: "failed (exit-code), result exit-code".into(),
    };
    let host = Fake {
        elevated: true,
        log: Some(log),
        states: vec![start_failed],
        ..Fake::default()
    };
    let Failure(.., line) = command(&args(true, true), None, exe(), &host, FAST).unwrap_err();
    assert!(
        line.as_ref()
            .is_some_and(|l| l.ends_with("one file system\\u{1b}[2J\\u{3164}")),
        "{line:?}"
    );
}

#[test]
fn install_without_elevation_or_a_usable_key_changes_nothing() {
    let host = Fake::default();
    let Failure(exit, text, ..) = command(&args(true, true), None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    assert!(text.contains("needs an elevated prompt"), "{text}");
    let missing = Path::new("/no/such/mock.key");
    let host = Fake {
        elevated: true,
        ..Fake::default()
    };
    let Failure(exit, ..) =
        command(&args(false, false), Some(missing), exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Key);
    let Failure(exit, text, ..) =
        command(&args(false, false), None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Usage);
    assert!(text.contains("takes one of --key-file"), "{text}");
    assert!(host.got.lock().unwrap().is_none());
}

#[test]
fn remove_is_a_no_op_without_a_service_and_needs_elevation_with_one() {
    let remove = ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    };
    let host = Fake::default();
    assert_eq!(
        command(&remove, None, exe(), &host, FAST).unwrap(),
        vec!["no receive service is installed".to_string()]
    );
    let host = Fake {
        installed: true,
        ..Fake::default()
    };
    let Failure(exit, ..) = command(&remove, None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    assert!(!*host.removed.lock().unwrap());
    let host = Fake {
        installed: true,
        elevated: true,
        ..Fake::default()
    };
    assert_eq!(
        command(&remove, None, exe(), &host, FAST).unwrap(),
        vec!["removed".to_string()]
    );
}

#[test]
fn installing_the_same_key_again_prints_no_replacement_and_a_bad_old_key_is_named() {
    let dir = TempDir::new("svc-same");
    let file = dir.path().join("mock.key");
    let psk = Psk::from_bytes([9; 32]);
    keyfile::write_key_file(&file, &psk).unwrap();
    let host = Fake {
        elevated: true,
        root: Some(dir.path().to_path_buf()),
        ..Fake::default()
    };
    std::fs::copy(&file, dir.path().join("receive.key")).unwrap();
    let lines = command(&args(false, false), Some(&file), exe(), &host, FAST).unwrap();
    assert!(
        !lines.iter().any(|l| l.starts_with("replaced")),
        "{lines:?}"
    );
    std::fs::write(dir.path().join("receive.key"), "not a key\n").unwrap();
    let lines = command(&args(true, false), None, exe(), &host, FAST).unwrap();
    let export = Path::new("/svc").join("sender.key");
    assert_eq!(
        lines.last(),
        Some(&format!(
            "replaced an unusable key (key file {}: {}); senders need the new key in {}",
            dir.path().join("receive.key").display(),
            Psk::parse("not a key").unwrap_err(),
            export.display()
        ))
    );
}

#[test]
fn a_failure_writes_every_line_to_stderr_in_step_order() {
    let lines = vec![
        "firewall rule".to_string(),
        "key fingerprint mock".to_string(),
    ];
    assert_eq!(
        report(Err(Failure(
            Exit::Failed,
            "not running".into(),
            lines.clone(),
            None
        ))),
        Report {
            exit: Exit::Failed,
            stdout: String::new(),
            stderr: "firewall rule\nkey fingerprint mock\nqconvoy: not running\n".into(),
        }
    );
    assert_eq!(
        report(Ok(lines)),
        Report {
            exit: Exit::Ok,
            stdout: "firewall rule\nkey fingerprint mock\n".into(),
            stderr: String::new(),
        }
    );
}

#[test]
fn the_log_line_of_a_failure_follows_the_message() {
    let log = Some("mock ERROR [x] address in use".to_string());
    let failed = report(Err(Failure(Exit::Failed, "mock".into(), Vec::new(), log)));
    assert_eq!(
        failed.stderr,
        "qconvoy: mock\nFrom the service's log: mock ERROR [x] address in use\n"
    );
}

/// Accepts every command and ownership change; runs as root.
#[cfg(target_os = "linux")]
struct RootOps;

#[cfg(target_os = "linux")]
impl qconvoy_sys::service::Ops for RootOps {
    fn run(&self, _program: &str, _args: &[&str]) -> io::Result<()> {
        Ok(())
    }

    fn output(&self, _program: &str, _args: &[&str]) -> io::Result<String> {
        Ok(String::new())
    }

    fn owner(&self, path: &Path) -> io::Result<u32> {
        Ok(std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(
            path,
        )?))
    }

    fn open_exe(&self, exe: &Path) -> io::Result<std::fs::File> {
        std::fs::File::open(exe)
    }

    fn chown(&self, _file: &std::fs::File, _owner: qconvoy_sys::service::Owner) -> io::Result<()> {
        Ok(())
    }

    fn euid(&self) -> u32 {
        0
    }
}

#[test]
fn generate_key_keeps_an_existing_key() {
    let dir = TempDir::new("svc-keep");
    let psk = Psk::from_bytes([5; 32]);
    keyfile::write_key_file(&dir.path().join("receive.key"), &psk).unwrap();
    let host = Fake {
        elevated: true,
        root: Some(dir.path().to_path_buf()),
        ..Fake::default()
    };
    let lines = command(&args(true, false), None, exe(), &host, FAST).unwrap();
    let got = host.got.lock().unwrap().clone().unwrap();
    assert_eq!(got.key, *psk.to_key_line());
    let key = format!("{}", Path::new("/svc").join("receive.key").display());
    assert!(
        lines.contains(&format!("kept the existing key in {key}")),
        "{lines:?}"
    );
    assert!(lines.contains(&format!("key fingerprint {}", psk.fingerprint())));
    assert!(
        !lines.iter().any(|l| l.starts_with("replaced")),
        "{lines:?}"
    );
    let other = dir.path().join("other.key");
    keyfile::write_key_file(&other, &Psk::from_bytes([6; 32])).unwrap();
    let lines = command(&args(false, false), Some(&other), exe(), &host, FAST).unwrap();
    assert_eq!(
        lines.last(),
        Some(&format!(
            "replaced the key in {key}, fingerprint {}; senders need the new key in {}",
            psk.fingerprint(),
            other.display()
        ))
    );
}

#[test]
fn install_keeps_the_allow_list_of_the_kept_configuration() {
    let dir = TempDir::new("svc-allow");
    let file = dir.path().join("qconvoy.toml");
    let host = Fake {
        elevated: true,
        root: Some(dir.path().to_path_buf()),
        ..Fake::default()
    };
    let run = |args: &ServiceArgs| {
        let lines = command(args, None, exe(), &host, FAST)?;
        let got = host.got.lock().unwrap().take().unwrap();
        let installed = dir.path().join("installed.toml");
        std::fs::write(&installed, &got.config).unwrap();
        let config = config::load_for_receiver(&installed).unwrap();
        Ok::<_, Failure>((lines, config.receive.allow.to_string()))
    };
    let shown = Path::new("/svc").join("qconvoy.toml");
    let kept = format!("kept the existing allow list in {}", shown.display());
    let (lines, allow) = run(&args(true, false)).unwrap();
    assert!(allow.is_empty() && !lines.contains(&kept), "{lines:?}");

    std::fs::write(&file, "[receive]\nallow = [\"192.0.2.1\"]\n").unwrap();
    let new_key = ServiceArgs {
        new_key: true,
        ..args(false, false)
    };
    for a in [args(true, false), new_key] {
        let (lines, allow) = run(&a).unwrap();
        assert_eq!(allow, "192.0.2.1");
        assert!(lines.contains(&kept), "{lines:?}");
    }
    let mut replace = args(true, false);
    replace.allow = Some(qconvoy_core::allow::AllowList::parse("::/0").unwrap());
    let (lines, allow) = run(&replace).unwrap();
    assert_eq!(allow, "::/0");
    assert!(!lines.contains(&kept), "{lines:?}");

    for content in [
        "[receive\n",
        "[receive]\nallow = [\"192.0.2.300\"]\n",
        "[receive]\nalow = [\"192.0.2.1\"]\n",
    ] {
        std::fs::write(&file, content).unwrap();
        let Failure(exit, text, lines, _) = run(&args(true, false)).unwrap_err();
        assert_eq!((exit, lines), (Exit::Usage, Vec::new()), "{content}");
        assert!(text.contains(&file.display().to_string()), "{text}");
        assert!(host.got.lock().unwrap().is_none(), "{content}");
        assert_eq!(run(&replace).unwrap().1, "::/0");
    }
    // Unreadable as a file on every platform.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let Failure(exit, text, ..) = run(&args(true, false)).unwrap_err();
    assert_eq!(exit, Exit::Usage);
    assert!(
        text.contains("cannot read") && !text.contains("Administrators"),
        "{text}"
    );
}

#[test]
fn new_key_replaces_an_existing_key_and_names_the_old_fingerprint() {
    let dir = TempDir::new("svc-new");
    let psk = Psk::from_bytes([5; 32]);
    keyfile::write_key_file(&dir.path().join("receive.key"), &psk).unwrap();
    let host = Fake {
        elevated: true,
        root: Some(dir.path().to_path_buf()),
        ..Fake::default()
    };
    let new_key = ServiceArgs {
        new_key: true,
        ..args(false, false)
    };
    let lines = command(&new_key, None, exe(), &host, FAST).unwrap();
    let got = Psk::parse(&host.got.lock().unwrap().clone().unwrap().key).unwrap();
    assert_ne!(got, psk);
    assert!(!lines.iter().any(|l| l.starts_with("kept")), "{lines:?}");
    let key = Path::new("/svc").join("receive.key");
    let export = Path::new("/svc").join("sender.key");
    assert_eq!(
        lines.last(),
        Some(&format!(
            "replaced the key in {}, fingerprint {}; senders need the new key in {}",
            key.display(),
            psk.fingerprint(),
            export.display()
        ))
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_reinstall_keeps_the_key_and_sender_key_still_matches() {
    let dir = TempDir::new("svc-twice");
    let exe = dir.path().join("mock-qconvoy");
    std::fs::write(&exe, b"mock binary").unwrap();
    let host = qconvoy_sys::service::Linux::new(dir.path().join("root"), Box::new(RootOps));
    let remove = ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    };
    let fingerprint = |lines: &[String]| {
        lines
            .iter()
            .find_map(|l| l.strip_prefix("key fingerprint "))
            .unwrap()
            .to_string()
    };
    let first = command(&args(true, false), None, &exe, &host, FAST).unwrap();
    assert!(!first.iter().any(|l| l.starts_with("kept")), "{first:?}");
    command(&remove, None, &exe, &host, FAST).unwrap();
    let second = command(&args(true, false), None, &exe, &host, FAST).unwrap();
    assert_eq!(fingerprint(&second), fingerprint(&first));
    assert!(
        second.contains(&"kept the existing key in /etc/qconvoy/receive.key".to_string()),
        "{second:?}"
    );
    assert!(
        !second.iter().any(|l| l.starts_with("replaced")),
        "{second:?}"
    );
    let etc = dir.path().join("root/etc/qconvoy");
    let (receive, _) = keyfile::read_key_file(&etc.join("receive.key")).unwrap();
    let (sender, _) = keyfile::read_key_file(&etc.join("sender.key")).unwrap();
    assert_eq!(receive.fingerprint().to_string(), fingerprint(&first));
    assert_eq!(sender.fingerprint(), receive.fingerprint());
}

#[cfg(target_os = "linux")]
#[test]
fn a_key_file_install_rewrites_a_sender_key_that_differs() {
    let dir = TempDir::new("svc-import-over");
    let exe = dir.path().join("mock-qconvoy");
    std::fs::write(&exe, b"mock binary").unwrap();
    let host = qconvoy_sys::service::Linux::new(dir.path().join("root"), Box::new(RootOps));
    command(&args(true, false), None, &exe, &host, FAST).unwrap();
    let remove = ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    };
    command(&remove, None, &exe, &host, FAST).unwrap();
    let file = dir.path().join("mock.key");
    let psk = Psk::from_bytes([8; 32]);
    keyfile::write_key_file(&file, &psk).unwrap();
    let lines = command(&args(false, false), Some(&file), &exe, &host, FAST).unwrap();
    assert!(
        lines.contains(&"the key for senders is in /etc/qconvoy/sender.key".to_string()),
        "{lines:?}"
    );
    let etc = dir.path().join("root/etc/qconvoy");
    for name in ["receive.key", "sender.key"] {
        let (got, _) = keyfile::read_key_file(&etc.join(name)).unwrap();
        assert_eq!(got.fingerprint(), psk.fingerprint(), "{name}");
    }
}

#[test]
fn without_a_settings_folder_nothing_is_read_from_it() {
    let (dir, host) = kept_settings("svc-no-folder", true);
    let lines = command(&args(true, false), None, exe(), &host, FAST).unwrap();
    assert!(!lines.iter().any(|l| l.contains("kept")), "{lines:?}");
    let got = host.got.lock().unwrap().clone().unwrap();
    let old = std::fs::read_to_string(dir.path().join("receive.key")).unwrap();
    assert_ne!(got.key, old);
    assert!(!got.config.contains("allow"), "{}", got.config);

    let (_dir, host) = kept_settings("svc-folder", false);
    let lines = command(&args(true, false), None, exe(), &host, FAST).unwrap();
    assert!(lines.iter().any(|l| l.contains("kept the existing key")));
    assert!(
        host.got
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .config
            .contains("192.0.2.1")
    );

    let (_dir, mut host) = kept_settings("svc-lost-folder", true);
    host.installed = true;
    let Failure(exit, text, ..) =
        command(&args(false, false), None, exe(), &host, FAST).unwrap_err();
    assert_eq!(exit, Exit::Usage);
    assert!(text.contains("folder /svc is missing; run"), "{text}");
}

/// A host whose settings folder holds a key and an allow list.
fn kept_settings(name: &str, no_folder: bool) -> (TempDir, Fake) {
    let dir = TempDir::new(name);
    let key = Psk::from_bytes([5; 32]);
    keyfile::write_key_file(&dir.path().join("receive.key"), &key).unwrap();
    std::fs::write(
        dir.path().join("qconvoy.toml"),
        "[receive]\nallow = [\"192.0.2.1\"]\n",
    )
    .unwrap();
    let host = Fake {
        elevated: true,
        root: Some(dir.path().to_path_buf()),
        no_folder,
        ..Fake::default()
    };
    (dir, host)
}

#[test]
fn a_refused_settings_folder_stops_an_install_and_a_removal_leaves_it() {
    let remove = ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    };
    for installed in [false, true] {
        let host = Fake {
            elevated: true,
            installed,
            refused: true,
            pending: Some(Pending {
                held: true,
                active: true,
            }),
            ..Fake::default()
        };
        let Failure(exit, text, ..) =
            command(&args(true, true), None, exe(), &host, FAST).unwrap_err();
        assert_eq!(exit, Exit::Failed);
        assert_eq!(text, "service install: mock refusal");
        assert!(host.got.lock().unwrap().is_none());
        if installed {
            let lines = command(&remove, None, exe(), &host, FAST).unwrap();
            let left = "left the service's folder as it is: mock refusal";
            assert_eq!(lines, [left, "removed"]);
        }
        assert!(host.steps.lock().unwrap().is_empty());
    }
    let busy = Fake {
        elevated: true,
        installed: true,
        busy: true,
        ..Fake::default()
    };
    assert!(command(&remove, None, exe(), &busy, FAST).is_err());
    assert!(!*busy.removed.lock().unwrap());
}
