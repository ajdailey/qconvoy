//! `service install` and `service remove`: the receiver as a Windows service
//! or a systemd unit, through [`Host`]. `service run` is in `main`.

use std::path::Path;

use qconvoy_core::clock::random_key;
use qconvoy_core::config::{self, Config, LogSection, ReceiveSection};
use qconvoy_core::keyfile;
use qconvoy_core::receiver::default_staging_dir;
use qconvoy_proto::key::Psk;
use qconvoy_sys::service::{Host, Spec};

use crate::args::{ServiceAction, ServiceArgs};
use crate::usage::{DEFAULT_PORT, Exit};

/// Why a `service` command stopped: the exit code and the message.
#[derive(Debug, PartialEq, Eq)]
pub struct Failure(pub Exit, pub String);

fn failed(what: &str, e: impl std::fmt::Display) -> Failure {
    Failure(Exit::Failed, format!("{what}: {e}"))
}

/// Runs `install` or `remove` on `host` and returns the lines for stdout.
/// `key_file` is `--key-file`; `exe` is the running binary.
pub fn command(
    args: &ServiceArgs,
    key_file: Option<&Path>,
    exe: &Path,
    host: &dyn Host,
) -> Result<Vec<String>, Failure> {
    match args.action {
        Some(ServiceAction::Install) => install(args, key_file, exe, host),
        Some(ServiceAction::Remove) => remove(exe, host),
        _ => Err(Failure(
            Exit::Usage,
            "service takes install or remove".into(),
        )),
    }
}

fn need_elevated(host: &dyn Host, action: &str) -> Result<(), Failure> {
    if host.elevated().map_err(|e| failed("service", e))? {
        return Ok(());
    }
    Err(Failure(
        Exit::Failed,
        format!(
            "service {action} needs an elevated prompt: run it with sudo, or from a command prompt opened with Run as administrator"
        ),
    ))
}

fn install(
    args: &ServiceArgs,
    key_file: Option<&Path>,
    exe: &Path,
    host: &dyn Host,
) -> Result<Vec<String>, Failure> {
    let paths = host.paths().map_err(|e| failed("service install", e))?;
    need_elevated(host, "install")?;
    if host.installed().map_err(|e| failed("service install", e))? {
        return Err(Failure(
            Exit::Failed,
            "a receive service is installed; run qconvoy service remove first".into(),
        ));
    }
    let (psk, warnings) = match key_file {
        Some(path) => keyfile::read_key_file(path).map_err(|e| Failure(Exit::Key, e.0))?,
        None => (
            Psk::from_bytes(*random_key().map_err(|e| failed("random source", e))?),
            Vec::new(),
        ),
    };
    let port = args.port.unwrap_or(DEFAULT_PORT);
    let landing = args
        .landing
        .clone()
        .unwrap_or_else(|| paths.default_landing.clone());
    let staging = default_staging_dir(&landing);
    let config = Config {
        receive: ReceiveSection {
            address: Some(format!("0.0.0.0:{port}")),
            landing_dir: Some(landing.clone()),
            key_file: Some(paths.key_file.clone()),
            ..ReceiveSection::default()
        },
        log: LogSection {
            file: Some(paths.log_file.clone()),
            debug: None,
        },
        ..Config::default()
    };
    let config = config::to_text(&config).map_err(|e| failed("configuration", e))?;
    let key = psk.to_key_line();
    let generated = key_file.is_none();
    let spec = Spec {
        exe,
        port,
        landing: &landing,
        staging: &staging,
        config: config.as_bytes(),
        key: key.as_bytes(),
        export: generated.then_some(key.as_bytes()),
    };
    let mut lines = warnings;
    lines.extend(
        host.install(&spec)
            .map_err(|e| failed("service install", e))?,
    );
    lines.push(format!(
        "installed the receive service on port {port}, landing in {}",
        landing.display()
    ));
    lines.push(format!("key fingerprint {}", psk.fingerprint()));
    if generated {
        lines.push(format!(
            "the key for senders is in {}",
            paths.export_file.display()
        ));
    }
    if args.start {
        host.start()
            .map_err(|e| failed("installed, but the service did not start", e))?;
        lines.push("started the receive service".into());
    }
    Ok(lines)
}

fn remove(exe: &Path, host: &dyn Host) -> Result<Vec<String>, Failure> {
    host.paths().map_err(|e| failed("service remove", e))?;
    if !host.installed().map_err(|e| failed("service remove", e))? {
        return Ok(vec!["no receive service is installed".into()]);
    }
    need_elevated(host, "remove")?;
    host.remove(exe).map_err(|e| failed("service remove", e))
}

#[cfg(test)]
mod tests;
