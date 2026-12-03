//! Command-line parsing. Paths given on the command line resolve against the
//! working directory here, once; paths read from the configuration file
//! resolve against the settings base later.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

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
        Some("help") | None => Command::Help,
        Some(other) => return Err(UsageError(format!("unknown command: {other}"))),
    })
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
            &["frobnicate"],
            &["send", "a", "--peer"],
        ] {
            assert!(run(args).is_err(), "{args:?}");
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
    fn help_and_version_win() {
        assert_eq!(run(&[]).unwrap().command, Command::Help);
        assert_eq!(run(&["send", "--help"]).unwrap().command, Command::Help);
        assert_eq!(run(&["-V"]).unwrap().command, Command::Version);
        assert_eq!(
            run(&["keygen", "k"]).unwrap().command,
            Command::Keygen(PathBuf::from("/w/k"))
        );
    }
}
