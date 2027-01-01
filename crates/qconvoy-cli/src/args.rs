//! Command-line parsing. Paths given on the command line resolve against the
//! working directory here, once; paths read from the configuration file
//! resolve against the settings base later.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use qconvoy_core::allow::AllowList;

/// The parsed command line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cli {
    pub command: Command,
    pub common: Common,
}

/// The subcommand.
#[derive(Debug, Default, PartialEq, Eq)]
pub enum Command {
    #[default]
    Help,
    Version,
    Send(SendArgs),
    Receive(ReceiveArgs),
    Keygen(PathBuf),
    Fingerprint,
    Service(ServiceArgs),
    /// `service <action> --help`.
    ServiceHelp(ServiceAction),
}

/// Options every subcommand takes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Common {
    pub settings: Option<PathBuf>,
    pub config: Option<PathBuf>,
    pub key_file: Option<PathBuf>,
    pub log: Option<PathBuf>,
    pub debug: bool,
    pub save: bool,
}

/// `send` options.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SendArgs {
    pub peer: Option<String>,
    pub sessions: Option<usize>,
    pub retry_for_secs: Option<u64>,
    pub outbox: Option<PathBuf>,
    pub watch: Option<PathBuf>,
    pub paths: Vec<PathBuf>,
}

/// `receive` options.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ReceiveArgs {
    pub listen: Option<String>,
    pub landing: Option<PathBuf>,
    pub staging: Option<PathBuf>,
    pub max_file_size: Option<u64>,
    pub sessions: Option<usize>,
    /// Every `--allow`; `None` when none is given.
    pub allow: Option<AllowList>,
}

/// `service` options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServiceArgs {
    /// `install`, `remove` or `run`; `None` until the command line names one.
    pub action: Option<ServiceAction>,
    pub port: Option<u16>,
    pub landing: Option<PathBuf>,
    /// Every `--allow`; `None` when none is given.
    pub allow: Option<AllowList>,
    pub generate_key: bool,
    pub new_key: bool,
    pub start: bool,
    /// The folder of the install that setup moves. Only setup gives it: the
    /// usage does not list it.
    pub moved_from: Option<PathBuf>,
}

/// What `service` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceAction {
    Install,
    Remove,
    /// The Windows service process, started by the service control manager.
    Run,
}

/// A command line that does not parse; the text is shown with the usage.
#[derive(Debug, PartialEq, Eq)]
pub struct UsageError(pub String);

/// Parses the arguments after the program name. Relative paths resolve
/// against `cwd`.
pub fn parse<I>(args: I, cwd: &Path) -> Result<Cli, UsageError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    let mut cli = Cli::default();
    let mut positional = Vec::new();
    let mut name: Option<String> = None;
    let mut only_positional = false;
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        if only_positional || !text.starts_with('-') || text == "-" {
            if name.is_none() {
                name = Some(text);
                cli.command = subcommand(name.as_deref())?;
            } else if let Command::Service(s) = &mut cli.command
                && s.action.is_none()
            {
                s.action = Some(service_action(&text)?);
            } else {
                positional.push(cwd.join(arg));
            }
            continue;
        }
        if text == "--" {
            only_positional = true;
            continue;
        }
        let (flag, inline) = match text.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(OsString::from(v))),
            _ => (text.clone(), None),
        };
        let mut value = || -> Result<OsString, UsageError> {
            inline
                .clone()
                .or_else(|| args.next())
                .ok_or_else(|| UsageError(format!("{flag} needs a value")))
        };
        let path = |v: OsString| cwd.join(v);
        match (flag.as_str(), &mut cli.command) {
            (
                "-h" | "--help",
                Command::Service(ServiceArgs {
                    action: Some(action),
                    ..
                }),
            ) => {
                return Ok(Cli {
                    command: Command::ServiceHelp(*action),
                    ..Cli::default()
                });
            }
            ("-h" | "--help", _) => return Ok(Cli::default()),
            ("-V" | "--version", _) => {
                return Ok(Cli {
                    command: Command::Version,
                    ..Cli::default()
                });
            }
            ("--settings", _) => cli.common.settings = Some(path(value()?)),
            ("--config", _) => cli.common.config = Some(path(value()?)),
            ("--key-file", _) => cli.common.key_file = Some(path(value()?)),
            ("--log", _) => cli.common.log = Some(path(value()?)),
            ("--debug", _) => cli.common.debug = true,
            ("--save", Command::Send(_) | Command::Receive(_)) => cli.common.save = true,
            ("--peer", Command::Send(s)) => s.peer = Some(text_of(&flag, value()?)?),
            ("--sessions", Command::Send(s)) => s.sessions = Some(number(&flag, value()?)?),
            ("--retry-for", Command::Send(s)) => {
                s.retry_for_secs = Some(number(&flag, value()?)?);
            }
            ("--outbox", Command::Send(s)) => s.outbox = Some(path(value()?)),
            ("--watch", Command::Send(s)) => s.watch = Some(path(value()?)),
            ("--listen", Command::Receive(r)) => r.listen = Some(text_of(&flag, value()?)?),
            ("--landing", Command::Receive(r)) => r.landing = Some(path(value()?)),
            ("--staging", Command::Receive(r)) => r.staging = Some(path(value()?)),
            ("--max-file-size", Command::Receive(r)) => {
                r.max_file_size = Some(number(&flag, value()?)?);
            }
            ("--sessions", Command::Receive(r)) => r.sessions = Some(number(&flag, value()?)?),
            ("--allow", Command::Receive(r)) => allow(&mut r.allow, &flag, value()?)?,
            ("--allow", Command::Service(s)) => allow(&mut s.allow, &flag, value()?)?,
            ("--port", Command::Service(s)) => s.port = Some(number(&flag, value()?)?),
            ("--landing", Command::Service(s)) => s.landing = Some(path(value()?)),
            ("--generate-key", Command::Service(s)) => s.generate_key = true,
            ("--new-key", Command::Service(s)) => s.new_key = true,
            ("--start", Command::Service(s)) => s.start = true,
            ("--moved-from", Command::Service(s)) => s.moved_from = Some(path(value()?)),
            _ => return Err(UsageError(format!("unknown option: {flag}"))),
        }
    }
    match &mut cli.command {
        Command::Send(s) => {
            s.paths = positional;
            let save_only = cli.common.save && s.watch.is_none() && s.paths.is_empty();
            if s.watch.is_some() == !s.paths.is_empty() && !save_only {
                return Err(UsageError(
                    "send takes files and folders, or --watch <dir>".into(),
                ));
            }
        }
        Command::Keygen(file) => match positional.as_slice() {
            [one] => *file = one.clone(),
            _ => return Err(UsageError("keygen takes one key file path".into())),
        },
        Command::Service(s) => check_service(s, &cli.common, &positional)?,
        _ if let Some(first) = positional.first() => {
            return Err(UsageError(format!(
                "unexpected argument: {}",
                first.display()
            )));
        }
        _ => {}
    }
    Ok(cli)
}

fn subcommand(name: Option<&str>) -> Result<Command, UsageError> {
    Ok(match name {
        Some("send") => Command::Send(SendArgs::default()),
        Some("receive") => Command::Receive(ReceiveArgs::default()),
        Some("keygen") => Command::Keygen(PathBuf::new()),
        Some("fingerprint") => Command::Fingerprint,
        Some("service") => Command::Service(ServiceArgs::default()),
        Some("help") | None => Command::Help,
        Some(other) => return Err(UsageError(format!("unknown command: {other}"))),
    })
}

fn service_action(text: &str) -> Result<ServiceAction, UsageError> {
    match text {
        "install" => Ok(ServiceAction::Install),
        "remove" => Ok(ServiceAction::Remove),
        "run" => Ok(ServiceAction::Run),
        other => Err(UsageError(format!(
            "unknown service action: {other}; use install or remove"
        ))),
    }
}

fn check_service(s: &ServiceArgs, common: &Common, extra: &[PathBuf]) -> Result<(), UsageError> {
    if let Some(first) = extra.first() {
        return Err(UsageError(format!(
            "unexpected argument: {}",
            first.display()
        )));
    }
    let install_only = s.port.is_some()
        || s.landing.is_some()
        || s.allow.is_some()
        || s.generate_key
        || s.new_key
        || s.start
        || s.moved_from.is_some();
    if let Some(flag) = without_effect(s, common) {
        let action = match s.action {
            Some(ServiceAction::Remove) => "remove",
            _ => "install",
        };
        return Err(UsageError(format!(
            "{flag} has no effect with service {action}: the service uses its own folders"
        )));
    }
    let key_sources = [s.generate_key, s.new_key, common.key_file.is_some()];
    match s.action {
        None => Err(UsageError("service takes install or remove".into())),
        Some(ServiceAction::Install) if s.port == Some(0) => {
            Err(UsageError("--port must be 1 to 65535".into()))
        }
        Some(ServiceAction::Install) if key_sources.iter().filter(|s| **s).count() > 1 => {
            Err(UsageError(
                "service install takes only one of --key-file <file>, --generate-key and --new-key"
                    .into(),
            ))
        }
        Some(ServiceAction::Remove | ServiceAction::Run) if install_only => Err(UsageError(
            "--port, --landing, --allow, --generate-key, --new-key and --start go with service install"
                .into(),
        )),
        Some(_) => Ok(()),
    }
}

/// The first option given that `service install` or `remove` would ignore.
/// `service run` takes them, as `receive` does.
fn without_effect(s: &ServiceArgs, common: &Common) -> Option<&'static str> {
    if !matches!(
        s.action,
        Some(ServiceAction::Install | ServiceAction::Remove)
    ) {
        return None;
    }
    let remove = s.action == Some(ServiceAction::Remove);
    [
        ("--settings", common.settings.is_some()),
        ("--config", common.config.is_some()),
        ("--log", common.log.is_some()),
        ("--debug", common.debug),
        ("--key-file", remove && common.key_file.is_some()),
    ]
    .into_iter()
    .find_map(|(flag, given)| given.then_some(flag))
}

/// Adds the entries of one `--allow` value, commas or spaces between them. A
/// value with no entry is an error: the empty list admits every address.
fn allow(list: &mut Option<AllowList>, flag: &str, value: OsString) -> Result<(), UsageError> {
    let text = text_of(flag, value)?;
    let bad = |e: qconvoy_core::allow::AllowError| UsageError(format!("{flag} {e}"));
    let more = AllowList::parse(&text).map_err(bad)?;
    if more.is_empty() {
        return Err(UsageError(format!(
            "{flag} needs an address or prefix; ::/0 allows any address"
        )));
    }
    list.get_or_insert_default().extend(&more).map_err(bad)
}

fn text_of(flag: &str, value: OsString) -> Result<String, UsageError> {
    value
        .into_string()
        .map_err(|_| UsageError(format!("{flag}: not UTF-8")))
}

fn number<T: std::str::FromStr>(flag: &str, value: OsString) -> Result<T, UsageError> {
    let text = text_of(flag, value)?;
    text.parse()
        .map_err(|_| UsageError(format!("{flag}: not a number: {text}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Cli, UsageError> {
        parse(args.iter().map(OsString::from), Path::new("/w"))
    }

    #[test]
    fn send_takes_paths_and_options_in_any_order() {
        let cli = run(&["send", "a", "--peer=h:1", "--sessions", "3", "dir/b"]).unwrap();
        let Command::Send(s) = cli.command else {
            panic!("{:?}", cli.command)
        };
        assert_eq!(s.peer.as_deref(), Some("h:1"));
        assert_eq!(s.sessions, Some(3));
        assert_eq!(
            s.paths,
            vec![PathBuf::from("/w/a"), PathBuf::from("/w/dir/b")]
        );
    }

    #[test]
    fn paths_resolve_against_the_working_directory() {
        let cli = run(&["receive", "--landing", "in", "--key-file", "/k"]).unwrap();
        let Command::Receive(r) = cli.command else {
            panic!("{:?}", cli.command)
        };
        assert_eq!(r.landing, Some(PathBuf::from("/w/in")));
        assert_eq!(cli.common.key_file, Some(PathBuf::from("/k")));
    }

    #[test]
    fn misuse_is_a_usage_error() {
        for args in [
            &["send"][..],
            &["send", "a", "--watch", "d"],
            &["send", "--listen", "x", "a"],
            &["receive", "--sessions", "many"],
            &["receive", "extra"],
            &["keygen"],
            &["fingerprint", "--save"],
            &["service"],
            &["service", "start"],
            &["service", "install", "--generate-key", "--key-file", "k"],
            &["service", "install", "--new-key", "--key-file", "k"],
            &["service", "install", "--new-key", "--generate-key"],
            &["service", "remove", "--new-key"],
            &["service", "install", "--generate-key", "--port", "0"],
            &["service", "install", "--generate-key", "extra"],
            &["service", "remove", "--start"],
            &["receive", "--port", "1"],
            &["frobnicate"],
            &["send", "a", "--peer"],
            &["receive", "--allow", "192.0.2.300"],
            &["receive", "--allow", "192.0.2.0/33"],
            &["send", "a", "--allow", "192.0.2.1"],
            &["service", "remove", "--allow", "192.0.2.1"],
            &[
                "service",
                "install",
                "--generate-key",
                "--allow",
                "host.example.test",
            ],
        ] {
            assert!(run(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn allow_repeats_and_takes_lists() {
        let cli = run(&[
            "receive",
            "--allow",
            "192.0.2.0/24,2001:db8::1",
            "--allow=198.51.100.7",
        ])
        .unwrap();
        let Command::Receive(r) = cli.command else {
            panic!("{:?}", cli.command)
        };
        let allow = r.allow.unwrap();
        assert_eq!(allow.to_string(), "192.0.2.0/24, 2001:db8::1, 198.51.100.7");
        let cli = run(&[
            "service",
            "install",
            "--generate-key",
            "--allow",
            "192.0.2.1",
        ])
        .unwrap();
        let Command::Service(s) = cli.command else {
            panic!("{:?}", cli.command)
        };
        assert_eq!(s.allow.unwrap().to_string(), "192.0.2.1");
        let Err(UsageError(e)) = run(&["receive", "--allow", "10.0.0.0/8 192.0.2.300"]) else {
            panic!("an invalid entry parses")
        };
        assert_eq!(e, "--allow 192.0.2.300: not an IP address or prefix");
        for args in [
            &["receive", "--allow", ""][..],
            &["receive", "--allow="],
            &["receive", "--allow", "192.0.2.1", "--allow", " "],
            &["service", "install", "--generate-key", "--allow", ""],
        ] {
            let UsageError(e) = run(args).unwrap_err();
            assert!(e.starts_with("--allow needs an address"), "{args:?}: {e}");
        }
    }

    #[test]
    fn send_save_alone_takes_no_paths() {
        let cli = run(&["send", "--save", "--peer", "h"]).unwrap();
        let Command::Send(s) = cli.command else {
            panic!("{:?}", cli.command)
        };
        assert!(cli.common.save && s.paths.is_empty() && s.watch.is_none());
    }

    #[test]
    fn service_install_and_remove_refuse_an_option_they_would_ignore() {
        for (flag, value) in [
            ("--settings", Some("s")),
            ("--config", Some("c")),
            ("--log", Some("l")),
            ("--debug", None),
        ] {
            let given: Vec<&str> = [flag].into_iter().chain(value).collect();
            for action in ["install", "remove"] {
                let UsageError(text) =
                    run(&[&["service", action][..], given.as_slice()].concat()).unwrap_err();
                assert_eq!(
                    text,
                    format!(
                        "{flag} has no effect with service {action}: the service uses its own folders"
                    )
                );
            }
            assert!(run(&[&["service", "run"][..], given.as_slice()].concat()).is_ok());
        }
        let UsageError(text) = run(&["service", "remove", "--key-file", "k"]).unwrap_err();
        assert!(text.starts_with("--key-file has no effect"), "{text}");
        // Before the action too.
        assert!(run(&["service", "--debug", "install"]).is_err());
    }

    #[test]
    fn service_install_takes_its_options_and_at_most_one_key_source() {
        let cli = run(&[
            "service",
            "install",
            "--port",
            "7700",
            "--landing",
            "in",
            "--generate-key",
            "--start",
        ])
        .unwrap();
        assert_eq!(
            cli.command,
            Command::Service(ServiceArgs {
                action: Some(ServiceAction::Install),
                port: Some(7700),
                landing: Some(PathBuf::from("/w/in")),
                allow: None,
                generate_key: true,
                new_key: false,
                start: true,
                moved_from: None,
            })
        );
        assert!(run(&["service", "install"]).is_ok());
        let Command::Service(s) = run(&["service", "install", "--new-key"]).unwrap().command else {
            panic!("--new-key")
        };
        assert!(s.new_key && !s.generate_key);
        let cli = run(&["service", "install", "--key-file", "k"]).unwrap();
        assert_eq!(cli.common.key_file, Some(PathBuf::from("/w/k")));
        let moved = run(&["service", "install", "--moved-from", "old"]).unwrap();
        assert!(matches!(
            moved.command,
            Command::Service(s) if s.moved_from == Some(PathBuf::from("/w/old"))
        ));
        assert!(run(&["service", "remove", "--moved-from", "old"]).is_err());
        for (args, action) in [
            (&["service", "remove"][..], ServiceAction::Remove),
            (&["service", "run", "--settings", "s"], ServiceAction::Run),
        ] {
            let Command::Service(s) = run(args).unwrap().command else {
                panic!("{args:?}")
            };
            assert_eq!(s.action, Some(action));
        }
    }

    #[test]
    fn help_and_version_win() {
        assert_eq!(run(&[]).unwrap().command, Command::Help);
        assert_eq!(run(&["send", "--help"]).unwrap().command, Command::Help);
        assert_eq!(run(&["service", "--help"]).unwrap().command, Command::Help);
        for (args, action) in [
            (
                &["service", "install", "--help"][..],
                ServiceAction::Install,
            ),
            (
                &["service", "install", "--port", "0", "-h"],
                ServiceAction::Install,
            ),
            (&["service", "remove", "--help"], ServiceAction::Remove),
            (&["service", "run", "--help"], ServiceAction::Run),
        ] {
            assert_eq!(
                run(args).unwrap().command,
                Command::ServiceHelp(action),
                "{args:?}"
            );
        }
        assert_eq!(run(&["-V"]).unwrap().command, Command::Version);
        assert_eq!(
            run(&["keygen", "k"]).unwrap().command,
            Command::Keygen(PathBuf::from("/w/k"))
        );
    }
}
