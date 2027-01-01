//! `service install` with a service installed: changes the options given,
//! keeps the rest, updates the program where setup or a package does not, and
//! puts the old service back when a step fails.
//!
//! The steps and their order are in [`qconvoy_sys::service::Change`].

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use qconvoy_core::allow::AllowList;
use qconvoy_core::clock::random_key;
use qconvoy_core::config::{self, Config, MAX_CONFIG};
use qconvoy_core::durable::read_capped;
use qconvoy_core::escape;
use qconvoy_core::keyfile;
use qconvoy_core::receiver::default_staging_dir;
use qconvoy_core::settings::CONFIG_FILE;
use qconvoy_proto::key::Psk;
use qconvoy_sys::service::{Host, Paths, Program, State, Update};

use super::{Failure, Watch, failed, old_key, watch};
use crate::args::ServiceArgs;
use crate::options::with_default_port;
use crate::usage::{self, Exit, VERSION};

pub(super) fn unusable(what: impl std::fmt::Display) -> Failure {
    Failure(
        Exit::Usage,
        format!("service install: {what}; nothing was changed"),
        Vec::new(),
    )
}

/// The installed service, as its configuration gives it.
struct Installed {
    config: Config,
    /// The bytes `config` came from.
    bytes: Vec<u8>,
    port: u16,
    landing: PathBuf,
    key_file: PathBuf,
    log: PathBuf,
    state: State,
}

impl Installed {
    /// Refuses a missing file: its defaults would admit any address.
    fn read(host: &dyn Host, paths: &Paths) -> Result<Installed, Failure> {
        let shown = paths.settings_dir.join(CONFIG_FILE);
        let file = host.local(&shown);
        check_settings(host, &file).map_err(unusable)?;
        let bytes = read_capped(&file, MAX_CONFIG)
            .map_err(|e| unusable(format!("cannot read {}: {e}", shown.display())))?;
        let config = config::load_for_receiver(&file).map_err(unusable)?;
        let receive = &config.receive;
        let port = port(&config).ok_or_else(|| {
            unusable(format!(
                "{}: [receive] address {} has no usable port",
                shown.display(),
                escape::line(&with_default_port(
                    receive.address.as_deref().unwrap_or_default()
                ))
            ))
        })?;
        let stored = |path: &Option<PathBuf>| path.as_ref().map(|p| paths.settings_dir.join(p));
        let landing = stored(&receive.landing_dir).unwrap_or_default();
        let key_file = stored(&receive.key_file).unwrap_or_else(|| paths.key_file.clone());
        let log = stored(&config.log.file).unwrap_or_else(|| paths.log_file.clone());
        Ok(Installed {
            port,
            landing,
            key_file,
            log,
            state: host.state().map_err(|e| failed("service state", e))?,
            config,
            bytes,
        })
    }
}

/// The settings in the service's folder, the defaults without a file. An error
/// for a file that a receiver or [`Host`] refuses.
pub(super) fn settings(host: &dyn Host, paths: &Paths) -> Result<Config, String> {
    let file = host.local(&paths.settings_dir.join(CONFIG_FILE));
    check_settings(host, &file)?;
    config::load_for_receiver(&file)
}

fn check_settings(host: &dyn Host, file: &Path) -> Result<(), String> {
    let action = "check what it holds, then let only Administrators own and change it";
    host.check_file(file).map_err(|e| format!("{e}; {action}"))
}

fn split(address: &str) -> Option<(&str, &str)> {
    address.rsplit_once(':')
}

/// The port of `[receive] address`, or the default one when it names none.
pub(super) fn port(config: &Config) -> Option<u16> {
    let address = with_default_port(config.receive.address.as_deref().unwrap_or_default());
    split(&address)?.1.parse().ok()
}

/// What to change. `None` keeps the installed value.
#[derive(Default)]
struct Plan {
    port: Option<(u16, u16)>,
    /// The landing and staging directories.
    landing: Option<(PathBuf, PathBuf)>,
    key: Option<Psk>,
    /// The new `qconvoy.toml`; `None` when every value stays.
    config: Option<Vec<u8>>,
    /// The program and the files that start it.
    update: Update,
    /// What changes, old and new, for the operator.
    lines: Vec<String>,
}

/// The list as text, its entries sorted; `::/0` and no entry admit any address.
fn shown(allow: &AllowList) -> String {
    let text = allow.to_string();
    let mut entries: Vec<&str> = text.split(", ").collect();
    entries.sort_unstable();
    entries.dedup();
    if allow.is_empty() || entries.contains(&"::/0") {
        "any address".into()
    } else {
        entries.join(", ")
    }
}

impl Plan {
    fn new(
        args: &ServiceArgs,
        key_arg: Option<&Path>,
        host: &dyn Host,
        paths: &Paths,
        old: &Installed,
    ) -> Result<Plan, Failure> {
        let mut plan = Plan::default();
        let mut config = old.config.clone();
        let receive = &mut config.receive;
        if let Some(port) = args.port.filter(|port| *port != old.port) {
            let address = with_default_port(receive.address.as_deref().unwrap_or("0.0.0.0"));
            let ip = split(&address).map_or("0.0.0.0", |(ip, _)| ip);
            receive.address = Some(format!("{ip}:{port}"));
            plan.port = Some((old.port, port));
            plan.lines
                .push(format!("changed the port from {} to {port}", old.port));
        }
        if let Some(landing) = args.landing.as_ref().filter(|dir| **dir != old.landing) {
            let staging = host.staging(landing).map_err(unusable)?;
            host.check_landing(landing, &staging).map_err(unusable)?;
            receive.landing_dir = Some(landing.clone());
            receive.staging_dir = Some(staging.clone());
            plan.lines.push(format!(
                "changed the landing folder from {} to {}",
                old.landing.display(),
                landing.display()
            ));
            plan.lines.push(format!(
                "the record of landed files starts over: a file sent again lands again, also one that is in {}",
                old.landing.display()
            ));
            plan.landing = Some((landing.clone(), staging));
        } else if old.config.receive.landing_dir.is_none() {
            return Err(unusable(
                "the installed configuration names no landing folder; give --landing",
            ));
        }
        if let Some(allow) = args
            .allow
            .as_ref()
            .filter(|new| shown(new) != shown(&receive.allow))
        {
            plan.lines.push(format!(
                "changed the allow list from {} to {}",
                shown(&receive.allow),
                shown(allow)
            ));
            receive.allow = allow.clone();
        }
        plan.replace_key(args, key_arg, host, paths, old)?;
        if plan.key.is_some() {
            receive.key_file = Some(paths.key_file.clone());
        }
        if plan.key.is_some() || config != old.config {
            let text = config::to_text(&config).map_err(|e| failed("configuration", e))?;
            plan.config = Some(text.into_bytes());
        }
        Ok(plan)
    }

    /// Adds what of `exe` the service does not run yet. An update takes the
    /// steps of a change, with the same `qconvoy.toml` when no value changes.
    fn update_program(&mut self, exe: &Path, host: &dyn Host, old: &Installed) -> io::Result<()> {
        let landing = self.landing.is_none().then_some(old.landing.as_path());
        self.update = host.update(exe, landing)?;
        if let Some(program) = &self.update.program {
            self.lines.insert(0, updated(program));
        }
        for (file, _) in &self.update.files {
            self.lines.push(format!("updated {}", file.display()));
        }
        if !self.update.is_empty() && self.config.is_none() {
            self.config = Some(old.bytes.clone());
        }
        Ok(())
    }

    /// `--generate-key` keeps a usable key, as a new install does.
    fn replace_key(
        &mut self,
        args: &ServiceArgs,
        key_arg: Option<&Path>,
        host: &dyn Host,
        paths: &Paths,
        old: &Installed,
    ) -> Result<(), Failure> {
        if key_arg.is_none() && !args.new_key && !args.generate_key {
            return Ok(());
        }
        let old = old_key(host, paths, &old.key_file)
            .unwrap_or_else(|| Err(format!("{} is missing", old.key_file.display())));
        let new = match key_arg {
            Some(path) => {
                let (psk, warnings) = keyfile::read_key_file(path)
                    .map_err(|e| Failure(Exit::Key, e.0, Vec::new()))?;
                self.lines.extend(warnings);
                Some(psk)
            }
            None if args.generate_key && old.is_ok() => None,
            None => Some(Psk::from_bytes(
                *random_key().map_err(|e| failed("random source", e))?,
            )),
        };
        let old = old.map(|psk| psk.fingerprint().to_string());
        let new = new.filter(|psk| old.as_deref() != Ok(&psk.fingerprint().to_string()));
        match &new {
            None => {
                let kept = old.unwrap_or_default();
                self.lines
                    .push(format!("kept the existing key, fingerprint {kept}"));
            }
            Some(psk) => {
                self.lines
                    .push(format!("key fingerprint {}", psk.fingerprint()));
                self.lines.push(format!(
                    "the key for senders is in {}",
                    paths.export_file.display()
                ));
                self.lines.push(usage::replaced_key(
                    &paths.key_file,
                    old.as_deref().map_err(String::as_str),
                    key_arg.unwrap_or(&paths.export_file),
                ));
            }
        }
        self.key = new;
        Ok(())
    }
}

/// The line for a replaced program.
fn updated(program: &Program) -> String {
    let old = program
        .old_version
        .as_deref()
        .unwrap_or("an unknown version");
    let path = program.old.display();
    if program.old != program.new {
        let new = program.new.display();
        return format!("the service now runs {new} ({VERSION}) instead of {path} ({old})");
    }
    if old == VERSION {
        return format!("updated {path} to another build of {VERSION}");
    }
    format!("updated {path} from {old} to {VERSION}")
}

/// Changes the installed service. See the module documentation.
pub(super) fn change(
    args: &ServiceArgs,
    key_arg: Option<&Path>,
    exe: &Path,
    host: &dyn Host,
    paths: &Paths,
    watch: Watch,
) -> Result<Vec<String>, Failure> {
    let old = Installed::read(host, paths)?;
    let mut plan = Plan::new(args, key_arg, host, paths, &old)?;
    plan.update_program(exe, host, &old)
        .map_err(|e| failed("service install", format!("{e}; nothing was changed")))?;
    let start = args.start && !old.state.active;
    if plan.config.is_none() && !start {
        if args.start {
            // Enables a service that runs and was not enabled at boot.
            host.start(true).map_err(|e| failed("service install", e))?;
        }
        let mut lines = plan.lines;
        lines.push("the receive service already has these settings; nothing was changed".into());
        lines.extend(host.port_note(old.port));
        return Ok(lines);
    }
    let run = Run {
        host,
        exe,
        paths,
        watch,
        old: &old,
        start: args.start,
    };
    let notes = run.apply(&plan)?;
    let mut lines = plan.lines;
    lines.extend(notes);
    lines.push(
        match (old.state.active, args.start) {
            (true, _) => "restarted the receive service",
            (false, true) => "started the receive service",
            (false, false) => "the receive service is stopped, as before; --start starts it",
        }
        .into(),
    );
    lines.extend(host.port_note(plan.port.map_or(old.port, |(_, new)| new)));
    if let Err(e) = finish(host, paths) {
        lines.push(format!(
            "could not delete the old settings and key in {}: {e}; delete the folder",
            paths.saved_dir.display()
        ));
    }
    Ok(lines)
}

struct Run<'a> {
    host: &'a dyn Host,
    exe: &'a Path,
    paths: &'a Paths,
    watch: Watch,
    old: &'a Installed,
    start: bool,
}

impl Run<'_> {
    /// Runs every step; undoes them when one fails.
    fn apply(&self, plan: &Plan) -> Result<Vec<String>, Failure> {
        let since = SystemTime::now();
        let landing = plan.landing.as_ref().map(|(dir, _)| dir);
        let missing = |dir: &&PathBuf| self.host.local(dir).symlink_metadata().is_err();
        let new = landing.filter(missing);
        self.host
            .begin(self.old.state.active)
            .map_err(|e| failed("service install: save the installed settings", e))?;
        let why = match self.steps(plan) {
            Ok(notes) => return Ok(notes),
            Err(why) => why,
        };
        // Before the undo, whose start writes to the same log.
        let manager = self.host.manager_log(since).unwrap_or_default();
        let reason = watch::reason(&self.host.local(&self.old.log), since, &manager);
        let mut text = format!("service install: {why}; {}", self.undo(&plan.update));
        if let Some(dir) = new.filter(|dir| !missing(dir)) {
            // It can hold a file the changed service landed.
            text.push_str(&format!("; {} stays", dir.display()));
        }
        if let Some(line) = reason {
            text.push('\n');
            text.push_str(&line);
        }
        Err(Failure(Exit::Failed, text, Vec::new()))
    }

    fn steps(&self, plan: &Plan) -> Result<Vec<String>, String> {
        fn step<T>(name: &str, result: io::Result<T>) -> Result<T, String> {
            result.map_err(|e| format!("{name}: {e}"))
        }
        let host = self.host;
        let mut notes = Vec::new();
        if let Some((landing, staging)) = &plan.landing {
            notes.extend(step(
                "create the landing folder",
                host.folders(landing, staging),
            )?);
        }
        if let Some(config) = &plan.config {
            step("set aside qconvoy.toml", host.hold(&self.old.bytes))?;
            step("stop the service", host.stop())?;
            step("update the program", host.write_program(&plan.update))?;
            if let Some(key) = &plan.key {
                step(
                    "write the key",
                    host.write_key(key.to_key_line().as_bytes()),
                )?;
            }
            let landing = plan.landing.as_ref().map(|(dir, _)| dir.as_path());
            notes.extend(step(
                "register the change",
                host.register(self.exe, plan.port, landing),
            )?);
            step("write qconvoy.toml", host.commit(config))?;
        }
        if self.old.state.active || self.start {
            host.start(self.start)
                .map_err(|e| e.to_string())
                .and_then(|()| watch::watch(host, self.watch.samples, self.watch.poll))
                .map_err(|why| format!("the changed service is not running: {why}"))?;
        }
        Ok(notes)
    }

    /// Puts the old service back and says what state is left.
    fn undo(&self, update: &Update) -> String {
        let host = self.host;
        let state = || match host.state() {
            Ok(state) => state.text,
            Err(e) => format!("unknown ({e})"),
        };
        let saved = self.paths.saved_dir.display();
        if let Err(e) = host.restore() {
            let held = host.pending().is_ok_and(|p| p.is_some_and(|p| p.held));
            let cannot = if held {
                ", and it cannot start until they are back"
            } else {
                ""
            };
            return format!(
                "the old settings could not be put back: {e}. The service is {}{cannot}. The old settings and key are in {saved}; run qconvoy service install --start to put them back",
                state()
            );
        }
        let mut text = if update.is_empty() {
            "the old settings are back".to_string()
        } else {
            "the old program and settings are back".to_string()
        };
        let old = &self.old.state;
        if old.active {
            let started = match host.state() {
                Ok(now) if now.active => Ok(()),
                _ => host.start(false).map_err(|e| e.to_string()),
            }
            .and_then(|()| watch::watch(host, self.watch.samples, self.watch.poll));
            match started {
                Ok(()) => text.push_str(" and the service runs"),
                Err(_) if !old.running => {
                    text.push_str(&format!(
                        "; the service was not running before: {}",
                        old.text
                    ));
                }
                Err(e) => text.push_str(&format!(", but the service does not run: {e}")),
            }
        } else {
            text.push_str(" and the service is stopped, as before");
        }
        if let Err(e) = finish(host, self.paths) {
            text.push_str(&format!("; could not delete {saved}: {e}"));
        }
        text
    }
}

/// [`Change::finish`](qconvoy_sys::service::Change::finish) with the folders of
/// the installed service.
fn finish(host: &dyn Host, paths: &Paths) -> io::Result<()> {
    let used = if host.installed()? {
        used(host, paths)
    } else {
        Some(Vec::new())
    };
    host.finish(used.as_deref())
}

/// The folders that the settings name; `None` when they cannot be read.
fn used(host: &dyn Host, paths: &Paths) -> Option<Vec<PathBuf>> {
    let config = settings(host, paths).ok()?;
    let landing = paths.settings_dir.join(config.receive.landing_dir?);
    let staging = match config.receive.staging_dir {
        Some(dir) => paths.settings_dir.join(dir),
        None => default_staging_dir(&landing),
    };
    Some(vec![host.local(&landing), host.local(&staging)])
}

/// Undoes a change that a crash cut short, or deletes what a complete one
/// left. With `start`, starts a service that ran when that change began.
pub(super) fn recover(
    host: &dyn Host,
    paths: &Paths,
    start: bool,
) -> Result<Option<String>, String> {
    let fail = |e: io::Error| {
        let saved = paths.saved_dir.display();
        let mut text = format!(
            "an earlier service install did not finish, and its old settings in {saved} could not be put back: {e}"
        );
        // A damaged record says so itself.
        if e.kind() != io::ErrorKind::InvalidData {
            text.push_str(&format!(
                "; to go on without them, run qconvoy service remove, delete the folder {saved} and install the service again"
            ));
        }
        text
    };
    host.clean()
        .map_err(|e| format!("could not delete a new key: {e}"))?;
    let Some(pending) = host.pending().map_err(fail)? else {
        return Ok(None);
    };
    let installed = host.installed().map_err(fail)?;
    if pending.held {
        host.restore().map_err(fail)?;
    }
    let mut line = if pending.held {
        "an earlier service install did not finish; its old settings are back".to_string()
    } else {
        format!(
            "deleted {}, left by an earlier service install",
            paths.saved_dir.display()
        )
    };
    if start && pending.active && host.state().is_ok_and(|s| !s.active) {
        match host.start(false) {
            Ok(()) => line.push_str(", and the service was started"),
            Err(e) => line.push_str(&format!("; the service did not start: {e}")),
        }
    }
    finish(host, paths).map_err(fail)?;
    if installed && !host.installed().map_err(fail)? {
        line = "an earlier service install did not finish; its service was removed".into();
    }
    Ok(Some(line))
}
