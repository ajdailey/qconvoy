use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

use qconvoy_sys::service::{Paths, ServiceMain};

use super::*;
use crate::testdir::TempDir;

/// What [`Fake`] was asked to install.
#[derive(Debug, Clone)]
struct Installed {
    port: u16,
    landing: PathBuf,
    staging: PathBuf,
    config: String,
    key: String,
    export: Option<String>,
}

#[derive(Default)]
struct Fake {
    elevated: bool,
    installed: bool,
    got: Mutex<Option<Installed>>,
    started: Mutex<bool>,
    removed: Mutex<bool>,
}

impl Host for Fake {
    fn paths(&self) -> io::Result<Paths> {
        let base = PathBuf::from("/svc");
        Ok(Paths {
            settings_dir: base.clone(),
            key_file: base.join("receive.key"),
            export_file: base.join("sender.key"),
            default_landing: base.join("landing"),
            log_file: base.join("qconvoy.log"),
        })
    }

    fn elevated(&self) -> io::Result<bool> {
        Ok(self.elevated)
    }

    fn installed(&self) -> io::Result<bool> {
        Ok(self.installed)
    }

    fn install(&self, spec: &Spec<'_>) -> io::Result<Vec<String>> {
        let text = |b: &[u8]| String::from_utf8(b.to_vec()).unwrap();
        *self.got.lock().unwrap() = Some(Installed {
            port: spec.port,
            landing: spec.landing.to_path_buf(),
            staging: spec.staging.to_path_buf(),
            config: text(spec.config),
            key: text(spec.key),
            export: spec.export.map(text),
        });
        Ok(vec!["mock note".into()])
    }

    fn start(&self) -> io::Result<()> {
        *self.started.lock().unwrap() = true;
        Ok(())
    }

    fn remove(&self, _exe: &Path) -> io::Result<Vec<String>> {
        *self.removed.lock().unwrap() = true;
        Ok(vec!["removed".into()])
    }

    fn dispatch(&self, _main: ServiceMain) -> io::Result<u8> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn args(generate: bool, start: bool) -> ServiceArgs {
    ServiceArgs {
        action: Some(ServiceAction::Install),
        generate_key: generate,
        start,
        ..ServiceArgs::default()
    }
}

fn exe() -> &'static Path {
    Path::new("/opt/qconvoy/qconvoy")
}

#[test]
fn a_generated_key_is_written_and_exported_and_the_config_names_it() {
    let host = Fake {
        elevated: true,
        ..Fake::default()
    };
    let lines = command(&args(true, false), None, exe(), &host).unwrap();
    let got = host.got.lock().unwrap().clone().unwrap();
    assert_eq!(got.port, DEFAULT_PORT);
    assert_eq!(got.landing, PathBuf::from("/svc/landing"));
    assert_eq!(got.staging, PathBuf::from("/svc/landing.staging"));
    assert_eq!(got.export.as_deref(), Some(got.key.as_str()));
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
    assert_eq!(config.log.file, Some(PathBuf::from("/svc/qconvoy.log")));
    assert!(
        !got.config.contains(got.key.trim()),
        "the key is not in the config"
    );
    assert!(!*host.started.lock().unwrap());
}

#[test]
fn an_imported_key_is_copied_without_an_export_and_start_starts() {
    let dir = TempDir::new("svc-import");
    let file = dir.path().join("mock.key");
    let psk = Psk::from_bytes([7; 32]);
    keyfile::write_key_file(&file, &psk).unwrap();
    let host = Fake {
        elevated: true,
        ..Fake::default()
    };
    let mut a = args(false, true);
    a.port = Some(7700);
    a.landing = Some(PathBuf::from("/srv/in"));
    let lines = command(&a, Some(&file), exe(), &host).unwrap();
    let got = host.got.lock().unwrap().clone().unwrap();
    assert_eq!(got.key, *psk.to_key_line());
    assert_eq!(got.export, None);
    assert_eq!(got.port, 7700);
    assert_eq!(got.staging, PathBuf::from("/srv/in.staging"));
    assert!(got.config.contains("0.0.0.0:7700"));
    assert!(*host.started.lock().unwrap());
    assert_eq!(
        lines.last().map(String::as_str),
        Some("started the receive service")
    );
}

#[test]
fn install_without_elevation_or_over_a_service_changes_nothing() {
    let host = Fake::default();
    let Failure(exit, text) = command(&args(true, true), None, exe(), &host).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    assert!(text.contains("needs an elevated prompt"), "{text}");
    let host = Fake {
        elevated: true,
        installed: true,
        ..Fake::default()
    };
    let Failure(_, text) = command(&args(true, true), None, exe(), &host).unwrap_err();
    assert!(text.contains("service remove first"), "{text}");
    assert!(host.got.lock().unwrap().is_none());
    let missing = Path::new("/no/such/mock.key");
    let host = Fake {
        elevated: true,
        ..Fake::default()
    };
    let Failure(exit, _) = command(&args(false, false), Some(missing), exe(), &host).unwrap_err();
    assert_eq!(exit, Exit::Key);
}

#[test]
fn remove_is_a_no_op_without_a_service_and_needs_elevation_with_one() {
    let remove = ServiceArgs {
        action: Some(ServiceAction::Remove),
        ..ServiceArgs::default()
    };
    let host = Fake::default();
    assert_eq!(
        command(&remove, None, exe(), &host).unwrap(),
        vec!["no receive service is installed".to_string()]
    );
    let host = Fake {
        installed: true,
        ..Fake::default()
    };
    let Failure(exit, _) = command(&remove, None, exe(), &host).unwrap_err();
    assert_eq!(exit, Exit::Failed);
    assert!(!*host.removed.lock().unwrap());
    let host = Fake {
        installed: true,
        elevated: true,
        ..Fake::default()
    };
    assert_eq!(
        command(&remove, None, exe(), &host).unwrap(),
        vec!["removed".to_string()]
    );
}
