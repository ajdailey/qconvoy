//! `service install` and `service remove`: the receiver as a Windows service
//! or a systemd unit, through [`Host`]. `install` over an installed service
//! changes it, in [`change`]. `service run` is in `main`.

use std::path::Path;
use std::time::{Duration, SystemTime};

use qconvoy_core::clock::random_key;
use qconvoy_core::config::{self, Config, LogSection, ReceiveSection};
use qconvoy_core::escape;
use qconvoy_core::keyfile;
use qconvoy_core::settings::CONFIG_FILE;
use qconvoy_core::workers::Workers;
use qconvoy_proto::key::Psk;
use qconvoy_sys::service::{Host, Paths, Spec};
use qconvoy_sys::stop::StopListener;

use crate::args::{ServiceAction, ServiceArgs};
use crate::usage::{self, DEFAULT_PORT, Exit};

mod change;
mod installed;
mod watch;

/// Why a `service` command stopped: the exit code, the message, the lines from
/// the steps that completed, and the log line that explains it.
#[derive(Debug, PartialEq, Eq)]
pub struct Failure(pub Exit, pub String, pub Vec<String>, pub Option<String>);

/// What a `service` command writes to the standard streams.
#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    pub exit: Exit,
    pub stdout: String,
    pub stderr: String,
}

/// The lines on stdout after a success. After a failure every line goes to
/// stderr, the completed steps first: two streams merged by a reader such as
/// PowerShell's `2>&1` lose their relative order. Each text is one line, a line
/// break in it escaped: it can hold a name that another account chose. The log
/// line says where it is from, because the service's account writes the log.
pub fn report(result: Result<Vec<String>, Failure>) -> Report {
    let text = |lines: &[String]| {
        let lines = lines.iter().map(|l| escape::line(l) + "\n");
        lines.collect::<String>()
    };
    match result {
        Ok(lines) => Report {
            exit: Exit::Ok,
            stdout: text(&lines),
            stderr: String::new(),
        },
        Err(Failure(exit, message, mut lines, reason)) => {
            lines.push(format!("qconvoy: {message}"));
            lines.extend(reason.map(|line| format!("From the service's log: {line}")));
            Report {
                exit,
                stdout: String::new(),
                stderr: text(&lines),
            }
        }
    }
}

fn failed(what: &str, e: impl std::fmt::Display) -> Failure {
    Failure(Exit::Failed, format!("{what}: {e}"), Vec::new(), None)
}

/// How `install --start` samples the started service.
#[derive(Debug, Clone, Copy)]
pub struct Watch {
    /// The number of samples.
    pub samples: u32,
    /// The time between samples.
    pub poll: Duration,
}

/// About 5 s of samples.
pub const WATCH: Watch = Watch {
    samples: watch::SAMPLES,
    poll: watch::POLL,
};

/// [`command`], with an `install` that Ctrl+C or a signal does not cut short:
/// it ends when the change is complete or undone.
pub fn uninterrupted(
    args: &ServiceArgs,
    key_file: Option<&Path>,
    exe: &Path,
    host: &dyn Host,
    watch: Watch,
) -> Result<Vec<String>, Failure> {
    let _stop = matches!(args.action, Some(ServiceAction::Install)).then(StopListener::install);
    command(args, key_file, exe, host, watch)
}

/// Logs the line for a firewall rule that does not allow `port`, from a worker:
/// the service receives meanwhile, and a rule that cannot be read is no error.
pub fn log_port_note(workers: &Workers, port: u16) {
    let task = move |_| {
        if let Some(note) = qconvoy_sys::service::host().port_note(port) {
            log::warn!("{note}");
        }
    };
    if let Err(e) = workers.spawn("port-note", task) {
        log::debug!("the firewall rule was not read: {e}");
    }
}

/// Runs `install` or `remove` on `host` and returns the lines for stdout.
/// `key_file` is `--key-file`; `exe` is the running binary; `install
/// --start` samples the service as `watch` says.
pub fn command(
    args: &ServiceArgs,
    key_file: Option<&Path>,
    exe: &Path,
    host: &dyn Host,
    watch: Watch,
) -> Result<Vec<String>, Failure> {
    match args.action {
        Some(ServiceAction::Install) => install(args, key_file, exe, host, false, watch),
        Some(ServiceAction::Remove) => remove(exe, host),
        _ => Err(Failure(
            Exit::Usage,
            "service takes install or remove".into(),
            Vec::new(),
            None,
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
        Vec::new(),
        None,
    ))
}

/// `resumed` is true when an installation that did not finish was undone.
fn install(
    args: &ServiceArgs,
    key_file: Option<&Path>,
    exe: &Path,
    host: &dyn Host,
    mut resumed: bool,
    watch: Watch,
) -> Result<Vec<String>, Failure> {
    let paths = host.paths().map_err(|e| failed("service install", e))?;
    need_elevated(host, "install")?;
    // Before `installed`, which another command could change.
    let lock = host.lock().map_err(|e| failed("service install", e))?;
    let installed = host.installed().map_err(|e| failed("service install", e))?;
    let check_exe = || {
        host.check_exe(exe, args.moved_from.as_deref())
            .map_err(|e| failed("service install", e))
    };
    if installed {
        check_exe()?;
    }
    let folder = lock
        .folder
        .clone()
        .map_err(|e| failed("service install", e))?;
    let mut lines = Vec::new();
    if folder {
        let line =
            change::recover(host, &paths, installed).map_err(|e| failed("service install", e))?;
        resumed |= line.is_some();
        lines.extend(line);
        if installed && !host.installed().map_err(|e| failed("service install", e))? {
            // A new installation that did not finish is gone. The folder is
            // checked again, as for every new one.
            drop(lock);
            let more = install(args, key_file, exe, host, resumed, watch);
            return with_lines(lines, more);
        }
        if installed && let Err(other) = check_exe() {
            // The undo of a move registered the old program again.
            return with_lines(lines, Err(other));
        }
    }
    let done = match (installed, folder) {
        (true, true) => change::change(args, key_file, exe, host, &paths, watch),
        (true, false) => Err(change::unusable(format!(
            "the service's folder {} is missing; run qconvoy service remove and install the service again",
            paths.settings_dir.display()
        ))),
        (false, _) => {
            let left = Left { folder, resumed };
            install_new(args, key_file, exe, host, &paths, left, watch)
        }
    };
    with_lines(lines, done)
}

/// `result` with `lines` before its own.
fn with_lines(
    mut lines: Vec<String>,
    result: Result<Vec<String>, Failure>,
) -> Result<Vec<String>, Failure> {
    match result {
        Ok(more) => {
            lines.extend(more);
            Ok(lines)
        }
        Err(Failure(exit, text, more, reason)) => {
            lines.extend(more);
            Err(Failure(exit, text, lines, reason))
        }
    }
}

/// What an earlier installation left.
#[derive(Clone, Copy)]
struct Left {
    /// The settings folder.
    folder: bool,
    /// The earlier command did not finish: the port, landing folder and key it
    /// left are the defaults of this one.
    resumed: bool,
}

fn install_new(
    args: &ServiceArgs,
    key_file: Option<&Path>,
    exe: &Path,
    host: &dyn Host,
    paths: &Paths,
    Left { folder, resumed }: Left,
    watch: Watch,
) -> Result<Vec<String>, Failure> {
    // Read before `host.install` replaces it.
    let old = folder.then(|| old_key(host, &paths.key_file)).flatten();
    let resumes = resumed && matches!(old, Some(Ok(_)));
    if key_file.is_none() && !args.generate_key && !args.new_key && !resumes {
        return Err(Failure(
            Exit::Usage,
            "a new receive service takes one of --key-file <file>, --generate-key or --new-key"
                .into(),
            Vec::new(),
            None,
        ));
    }
    let old_fingerprint = old.as_ref().map(|key| match key {
        Ok(psk) => Ok(psk.fingerprint().to_string()),
        Err(e) => Err(e.clone()),
    });
    // `--generate-key` keeps a usable existing key, so a reinstall over kept
    // settings does not cut off the senders that hold it; `--new-key` does not.
    let (psk, warnings, kept) = match (key_file, old) {
        (Some(path), _) => {
            let (psk, warnings) = keyfile::read_key_file(path)
                .map_err(|e| Failure(Exit::Key, e.0, Vec::new(), None))?;
            (psk, warnings, false)
        }
        (None, Some(Ok(psk))) if !args.new_key => (psk, Vec::new(), true),
        (None, _) => (
            Psk::from_bytes(*random_key().map_err(|e| failed("random source", e))?),
            Vec::new(),
            false,
        ),
    };
    let config_file = paths.settings_dir.join(CONFIG_FILE);
    // Read before `host.install` replaces it. A file that a receiver would
    // refuse stops the install: its list would be lost.
    let config = folder.then(|| installed::settings(host, paths));
    let kept_config = match config {
        Some(Ok(config)) => config,
        Some(Err(why)) if args.allow.is_none() => {
            return Err(Failure(
                Exit::Usage,
                format!(
                    "service install: {why}; nothing was installed. Correct the file, or give --allow to replace its allow list"
                ),
                Vec::new(),
                None,
            ));
        }
        _ => Config::default(),
    };
    let kept_allow = args.allow.is_none() && !kept_config.receive.allow.is_empty();
    let allow = args
        .allow
        .clone()
        .unwrap_or_else(|| kept_config.receive.allow.clone());
    let earlier = resumed.then_some(kept_config);
    let port = args
        .port
        .or_else(|| change::port(earlier.as_ref()?))
        .unwrap_or(DEFAULT_PORT);
    let landing = args
        .landing
        .clone()
        .or_else(|| Some(paths.settings_dir.join(earlier?.receive.landing_dir?)))
        .unwrap_or_else(|| paths.default_landing.clone());
    let staging = host
        .staging(&landing)
        .map_err(|e| failed("service install", e))?;
    let config = Config {
        receive: ReceiveSection {
            address: Some(format!("0.0.0.0:{port}")),
            landing_dir: Some(landing.clone()),
            staging_dir: Some(staging.clone()),
            key_file: Some(paths.key_file.clone()),
            allow,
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
    let spec = Spec {
        exe,
        port,
        landing: &landing,
        staging: &staging,
        config: config.as_bytes(),
        key: key.as_bytes(),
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
    if kept {
        lines.push(format!(
            "kept the existing key in {}",
            paths.key_file.display()
        ));
    }
    if kept_allow {
        lines.push(format!(
            "kept the existing allow list in {}",
            config_file.display()
        ));
    }
    let fingerprint = psk.fingerprint().to_string();
    lines.push(format!("key fingerprint {fingerprint}"));
    lines.push(format!(
        "the key for senders is in {}",
        paths.export_file.display()
    ));
    if let Some(old) = old_fingerprint.filter(|old| old.as_deref() != Ok(fingerprint.as_str())) {
        let senders = key_file.unwrap_or(&paths.export_file);
        lines.push(usage::replaced_key(
            &paths.key_file,
            old.as_deref().map_err(String::as_str),
            senders,
        ));
    }
    if args.start {
        let since = SystemTime::now();
        let started = host
            .start(true)
            .map_err(|e| e.to_string())
            .and_then(|()| watch::watch(host, watch.samples, watch.poll));
        if let Err(state) = started {
            let manager = host.manager_log(since).unwrap_or_default();
            let text = format!("installed, but the receive service is not running: {state}");
            let reason = watch::reason(&paths.log_file, since, &manager);
            return Err(Failure(Exit::Failed, text, lines, reason));
        }
        lines.push("started the receive service".into());
    }
    Ok(lines)
}

/// The key at `path`; `None` when no file is there, the error text when one
/// is there but does not read as a key, or when [`Host`] refuses it.
fn old_key(host: &dyn Host, path: &Path) -> Option<Result<Psk, String>> {
    let shown = host.local(path);
    match host.open_file(&shown) {
        Ok(None) => None,
        Ok(Some(file)) => Some(
            keyfile::read_open_key(&file, &shown)
                .map(|(psk, _)| psk)
                .map_err(|e| e.0),
        ),
        Err(e) => Some(Err(e.to_string())),
    }
}

const NO_SERVICE: &str = "no receive service is installed";

/// Without a service, undoes what an installation that a crash cut short left.
/// Another command that runs, or a refused folder, is left alone.
fn leftovers(host: &dyn Host, paths: &Paths) -> Vec<String> {
    if !host.elevated().unwrap_or(false) {
        return Vec::new();
    }
    match host.lock() {
        Ok(lock) if lock.folder == Ok(true) => match change::recover(host, paths, false) {
            Ok(line) => line.into_iter().collect(),
            Err(why) => vec![why],
        },
        _ => Vec::new(),
    }
}

fn remove(exe: &Path, host: &dyn Host) -> Result<Vec<String>, Failure> {
    let paths = host.paths().map_err(|e| failed("service remove", e))?;
    if !host.installed().map_err(|e| failed("service remove", e))? {
        let mut lines = leftovers(host, &paths);
        lines.push(NO_SERVICE.into());
        return Ok(lines);
    }
    need_elevated(host, "remove")?;
    host.check_exe(exe, None)
        .map_err(|e| failed("service remove", e))?;
    let lock = host.lock().map_err(|e| failed("service remove", e))?;
    // The settings stay, so they are put back; a failure does not keep the
    // service installed. The removal itself does not open the folder.
    let recovered = match &lock.folder {
        Ok(true) => change::recover(host, &paths, false),
        Ok(false) => Ok(None),
        Err(why) => Err(format!("left the service's folder as it is: {why}")),
    };
    let mut lines: Vec<String> = match recovered {
        Ok(line) => line.into_iter().collect(),
        Err(why) => vec![why],
    };
    if !host.installed().map_err(|e| failed("service remove", e))? {
        lines.push(NO_SERVICE.into());
        return Ok(lines);
    }
    match host.remove(exe) {
        Ok(more) => {
            lines.extend(more);
            Ok(lines)
        }
        Err(e) => Err(Failure(
            Exit::Failed,
            format!("service remove: {e}"),
            lines,
            None,
        )),
    }
}

#[cfg(test)]
mod change_tests;
#[cfg(test)]
mod tests;
