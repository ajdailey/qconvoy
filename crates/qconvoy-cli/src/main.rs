//! The `qconvoy` command-line program.

#![forbid(unsafe_code)]
// Restriction lints for code that handles peer and file input; tests are
// exempt.
#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::cast_possible_truncation,
        clippy::dbg_macro,
        clippy::indexing_slicing,
        clippy::mem_forget,
        clippy::print_stderr,
        clippy::print_stdout,
        clippy::string_slice
    )
)]

mod args;
mod keys;
mod logger;
mod options;
mod output;
mod receive;
mod run;
mod send;
mod service;
#[cfg(test)]
mod testdir;
mod usage;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use log::{error, info, warn};
use qconvoy_core::config::{self, Config};
use qconvoy_core::settings::{self, Settings};

use args::{Cli, Command, Common, ReceiveArgs, ServiceAction, ServiceArgs};
use logger::LogFile;
use run::{Run, Shutdown};
use usage::{Exit, HELP};

fn main() -> ExitCode {
    // Before any key is read; a failure is logged once logging starts.
    let dumps = qconvoy_sys::dump::core_dumps().disable();
    let cwd = std::env::current_dir().unwrap_or_default();
    let cli = match args::parse(std::env::args_os().skip(1), &cwd) {
        Ok(cli) => cli,
        Err(e) => {
            output::err_line(&format!("qconvoy: {}\nRun qconvoy --help for usage.", e.0));
            return Exit::Usage.into();
        }
    };
    if let Command::Service(ServiceArgs {
        action: Some(ServiceAction::Run),
        ..
    }) = &cli.command
    {
        return service_run(cli, dumps);
    }
    match &cli.command {
        Command::Help => {
            output::out(HELP.as_bytes());
            Exit::Ok.into()
        }
        Command::ServiceHelp(action) => {
            output::out(usage::service_help(*action).as_bytes());
            Exit::Ok.into()
        }
        Command::Version => {
            // The packages' version, set by scripts/build.sh; the crate version otherwise.
            let version = option_env!("QCONVOY_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
            output::out_line(&format!("qconvoy {version}"));
            Exit::Ok.into()
        }
        Command::Service(args) => service_command(args, &cli.common),
        Command::Keygen(path) => {
            if let Err(e) = &dumps {
                output::err_line(&format!("qconvoy: warning: {}", dump_warning(e)));
            }
            keygen(path)
        }
        _ => run_command(&cli, &dumps, &|| {}).into(),
    }
}

fn service_command(args: &ServiceArgs, common: &Common) -> ExitCode {
    let exe = std::env::current_exe().unwrap_or_default();
    let host = qconvoy_sys::service::host();
    // Ctrl+C or a signal does not cut a change short: the command ends when
    // the change is complete or undone.
    let _stop = matches!(args.action, Some(ServiceAction::Install))
        .then(qconvoy_sys::stop::StopListener::install);
    let result = service::command(args, common.key_file.as_deref(), &exe, host, service::WATCH);
    let report = service::report(result);
    output::out(report.stdout.as_bytes());
    output::err(report.stderr.as_bytes());
    report.exit.into()
}

/// `service run`: the receiver under the Windows service control manager,
/// which reports it running once it listens. A Stop or Preshutdown control
/// enters the ordered shutdown.
fn service_run(cli: Cli, dumps: std::io::Result<()>) -> ExitCode {
    let main = Box::new(move |status: &dyn qconvoy_sys::service::Status| {
        run_command(&cli, &dumps, &|| status.running()) as u8
    });
    match qconvoy_sys::service::host().dispatch(main) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            output::err_line(&format!(
                "qconvoy: service run is for the Windows service control manager: {e}"
            ));
            Exit::Usage.into()
        }
    }
}

fn dump_warning(e: &std::io::Error) -> String {
    format!("could not turn off core dumps: {e}")
}

fn keygen(path: &Path) -> ExitCode {
    match keys::keygen(path) {
        Ok(fingerprint) => {
            output::out_line(&format!(
                "wrote {}, fingerprint {fingerprint}",
                path.display()
            ));
            Exit::Ok.into()
        }
        Err(e) => {
            output::err_line(&format!("qconvoy: {e}"));
            Exit::Failed.into()
        }
    }
}

/// Settings, configuration, logger and stop handlers, then the command.
/// `ready` runs once a receiver listens.
fn run_command(cli: &Cli, dumps: &std::io::Result<()>, ready: &dyn Fn()) -> Exit {
    let install_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let Some(settings) = settings::resolve(cli.common.settings.as_deref(), &install_dir) else {
        output::err_line("qconvoy: no settings directory: set HOME or give --settings <dir>");
        return Exit::Usage;
    };
    let config_path = cli
        .common
        .config
        .clone()
        .unwrap_or_else(|| settings.config_file());
    let service_log = service_log(&cli.command);
    let service_log = service_log.as_deref();
    let loaded = if receives(&cli.command) {
        match config::load_for_receiver(&config_path) {
            Ok(config) => config::Loaded {
                config,
                warning: None,
                bad_allow: None,
            },
            Err(why) => {
                // A service has no stderr: an operator reads the reason in
                // the log the file still names, or in the service's own.
                let file = config::load(&config_path).config;
                return refuse_config(&cli.common, &file, &settings, service_log, &why);
            }
        }
    } else {
        config::load(&config_path)
    };
    let target = log_target(&cli.common, &loaded.config, &settings, service_log);
    if let Err(e) = logger::init(&target, debug(&cli.common, &loaded.config)) {
        let why = match (service_log, &target) {
            (Some(_), LogFile::Named(path)) => format!("log {}: {e}", path.display()),
            _ => format!("log: {e}"),
        };
        return refuse_config(&cli.common, &loaded.config, &settings, service_log, &why);
    }
    install_panic_hook();
    if let Err(e) = dumps {
        warn!("{}", dump_warning(e));
    }
    if let Some(w) = &loaded.warning {
        warn!("{w}");
    }
    if let Some(why) = &loaded.bad_allow {
        warn!("{why}");
    }
    let mut run = match Run::new() {
        Ok(r) => r,
        Err(e) => {
            error!("could not set up stop handling: {e}");
            return Exit::Failed;
        }
    };
    let ctx = Ctx {
        common: &cli.common,
        file: loaded.config,
        config_path,
        settings,
    };
    let exit = match &cli.command {
        Command::Send(args) => send_command(args, &ctx, &mut run),
        Command::Receive(args) => receive_command(args, &ctx, &mut run, ready),
        Command::Service(_) => receive_command(&ReceiveArgs::default(), &ctx, &mut run, ready),
        Command::Fingerprint => fingerprint_command(&ctx, &mut run),
        _ => Exit::Usage,
    };
    // The end of the command is a stop path like any other.
    let exit = match run.shutdown() {
        Shutdown::Clean => exit,
        Shutdown::Panicked => exit.max(Exit::Failed),
        Shutdown::Forced => Exit::Forced,
    };
    info!("stopped, exit code {}", exit as u8);
    log::logger().flush();
    // Last: Windows ends the process when a held console handler returns.
    run.release();
    exit
}

/// True for the commands that start a receiver, which refuse a malformed
/// configuration file, or one with an unknown setting, instead of loading the
/// defaults.
fn receives(command: &Command) -> bool {
    matches!(command, Command::Receive(_) | Command::Service(_))
}

/// The log file `service run` uses when the configuration names none that
/// opens; `None` for every other command.
fn service_log(command: &Command) -> Option<PathBuf> {
    match command {
        Command::Service(_) => Some(qconvoy_sys::service::host().paths().ok()?.log_file),
        _ => None,
    }
}

/// Logs `why` through the logger `common` and `file` name, then through
/// `service_log`, or to stderr when neither starts, and returns the usage
/// exit.
fn refuse_config(
    common: &Common,
    file: &Config,
    settings: &Settings,
    service_log: Option<&Path>,
    why: &str,
) -> Exit {
    let debug = debug(common, file);
    let named = log_target(common, file, settings, service_log);
    let own = service_log.map(|path| LogFile::Named(path.to_path_buf()));
    if [Some(named), own]
        .iter()
        .flatten()
        .any(|target| logger::init(target, debug).is_ok())
    {
        error!("{why}");
        log::logger().flush();
    } else {
        output::err_line(&format!("qconvoy: {why}"));
    }
    Exit::Usage
}

struct Ctx<'a> {
    common: &'a Common,
    file: Config,
    config_path: PathBuf,
    settings: Settings,
}

fn debug(common: &Common, file: &Config) -> bool {
    common.debug || file.log.debug == Some(true)
}

/// The log file `common` or `file` names, else the debug log with DEBUG on,
/// else `service_log`.
fn log_target(
    common: &Common,
    file: &Config,
    settings: &Settings,
    service_log: Option<&Path>,
) -> LogFile {
    match (&common.log, &file.log.file, service_log) {
        (Some(p), _, _) => LogFile::Named(p.clone()),
        (None, Some(p), _) => LogFile::Named(settings.resolve_path(p)),
        (None, None, _) if debug(common, file) => LogFile::Debug(settings.log_dir()),
        (None, None, Some(p)) => LogFile::Named(p.to_path_buf()),
        (None, None, None) => LogFile::None,
    }
}

/// Logs a panic, with its thread and location, through the logger.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        error!("panic in {}: {info}", thread.name().unwrap_or("-"));
        log::logger().flush();
    }));
}

fn usage(e: &args::UsageError) -> Exit {
    error!("{}; run qconvoy --help for usage", e.0);
    Exit::Usage
}

fn send_command(args: &args::SendArgs, ctx: &Ctx<'_>, run: &mut Run) -> Exit {
    let key_arg = ctx.common.key_file.as_deref();
    if ctx.common.save && args.paths.is_empty() && args.watch.is_none() {
        return save_send_only(args, ctx);
    }
    let plan = match options::send_plan(args, key_arg, &ctx.file, &ctx.settings) {
        Ok(p) => p,
        Err(e) => return usage(&e),
    };
    if ctx.common.save
        && let Err(exit) = save_send(args, ctx)
    {
        return exit;
    }
    let psk = match keys::load(plan.key_file.as_deref(), run) {
        Ok(k) => k,
        Err(_) if run.stopped().is_some() => return Exit::Incomplete,
        Err(e) => {
            error!("{e}");
            return Exit::Key;
        }
    };
    let settings = plan.settings;
    let started = match plan.watch {
        Some(dir) => run.start("watch", move |w, t| send::watch(settings, psk, &dir, w, t)),
        None => {
            let paths = args.paths.clone();
            run.start("send", move |w, t| {
                send::send_list(settings, psk, &paths, w, t)
            })
        }
    };
    let slot = match started {
        Ok(s) => s,
        Err(e) => {
            error!("send: {e}");
            return Exit::Failed;
        }
    };
    run.wait();
    let ended = run.shutdown();
    match slot.take() {
        Some(exit) => exit,
        None if ended == Shutdown::Forced => Exit::Forced,
        None => Exit::Failed,
    }
}

/// `send --save` with no files: writes the options and sends nothing.
fn save_send_only(args: &args::SendArgs, ctx: &Ctx<'_>) -> Exit {
    if let Err(e) = options::check_send_sessions(args) {
        return usage(&e);
    }
    save_send(args, ctx).err().unwrap_or(Exit::Ok)
}

/// Writes the `send` options. A file a receiver would refuse is not
/// replaced: the values read from it lack its allow list or the setting that
/// is wrong, so the next receiver would admit every address.
fn save_send(args: &args::SendArgs, ctx: &Ctx<'_>) -> Result<(), Exit> {
    if let Err(why) = config::load_for_receiver(&ctx.config_path) {
        error!("save {why}; the file is unchanged");
        return Err(Exit::Failed);
    }
    let key_arg = ctx.common.key_file.as_deref();
    let file = ctx.file.clone();
    options::save_send(&ctx.config_path, file, args, key_arg, &ctx.settings).map_err(|e| {
        error!("save {}: {e}", ctx.config_path.display());
        Exit::Failed
    })
}

fn receive_command(args: &ReceiveArgs, ctx: &Ctx<'_>, run: &mut Run, ready: &dyn Fn()) -> Exit {
    let key_arg = ctx.common.key_file.as_deref();
    let plan = match options::receive_plan(args, key_arg, &ctx.file, &ctx.settings) {
        Ok(p) => p,
        Err(e) => return usage(&e),
    };
    if ctx.common.save
        && let Err(e) = options::save_receive(
            &ctx.config_path,
            ctx.file.clone(),
            args,
            key_arg,
            &ctx.settings,
        )
    {
        error!("save {}: {e}", ctx.config_path.display());
        return Exit::Failed;
    }
    let psk = match keys::load(plan.key_file.as_deref(), run) {
        Ok(k) => k,
        Err(_) if run.stopped().is_some() => return Exit::Ok,
        Err(e) => {
            error!("{e}");
            return Exit::Key;
        }
    };
    if let Err(e) = receive::start(&plan.settings, psk, run) {
        error!("receive: {e}");
        return Exit::Failed;
    }
    ready();
    run.wait();
    Exit::Ok
}

fn fingerprint_command(ctx: &Ctx<'_>, run: &mut Run) -> Exit {
    match keys::load(ctx.common.key_file.as_deref(), run) {
        Ok(psk) => {
            output::out_line(&psk.fingerprint().to_string());
            Exit::Ok
        }
        Err(_) if run.stopped().is_some() => Exit::Incomplete,
        Err(e) => {
            error!("{e}");
            Exit::Key
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receive_and_service_run_refuse_a_malformed_config_file() {
        let run = ServiceArgs {
            action: Some(ServiceAction::Run),
            ..ServiceArgs::default()
        };
        assert!(receives(&Command::Receive(ReceiveArgs::default())));
        assert!(receives(&Command::Service(run)));
        assert!(!receives(&Command::Fingerprint));
    }
    // The one unit test that sets the process's logger.
    #[test]
    fn a_service_logs_a_refused_configuration_to_its_own_file() {
        let dir = testdir::TempDir::new("svc-log");
        let own = dir.path().join("qconvoy.log");
        let settings = settings::resolve(Some(dir.path()), Path::new("/app")).unwrap();
        let common = Common::default();
        let none = Config::default();
        assert_eq!(
            log_target(&common, &none, &settings, None),
            LogFile::None,
            "receive"
        );
        assert_eq!(
            log_target(&common, &none, &settings, Some(&own)),
            LogFile::Named(own.clone())
        );
        let mut named = Config::default();
        // A folder does not open as a log file.
        named.log.file = Some(dir.path().to_path_buf());
        let exit = refuse_config(&common, &named, &settings, Some(&own), "mock reason");
        assert_eq!(exit, Exit::Usage);
        let text = std::fs::read_to_string(&own).unwrap();
        assert!(
            text.contains(" ERROR [") && text.ends_with(": mock reason\n"),
            "{text}"
        );
    }
}
