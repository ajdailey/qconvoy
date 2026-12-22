//! Effective options: the command line over the configuration file over the
//! defaults, and `--save`, which writes the command-line values into the
//! configuration file.

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

use qconvoy_core::config::{self, Config};
use qconvoy_core::receiver::{MAX_LANDED_RECORDS, ReceiverSettings, default_staging_dir};
use qconvoy_core::sender::SenderSettings;
use qconvoy_core::settings::Settings;
use qconvoy_proto::limits::DEFAULT_RESUME_RETENTION_SECS;

use crate::args::{ReceiveArgs, SendArgs, UsageError};
use crate::usage::DEFAULT_PORT;

/// Default `send --sessions`.
pub const DEFAULT_SEND_SESSIONS: usize = 2;
/// Largest `send --sessions`.
pub const MAX_SEND_SESSIONS: usize = 16;
/// Default `send --retry-for`, in seconds.
pub const DEFAULT_RETRY_SECS: u64 = 3600;
/// Default `receive --listen`.
pub const DEFAULT_LISTEN: &str = "0.0.0.0";

/// What `send` runs.
#[derive(Debug, Clone)]
pub struct SendPlan {
    pub settings: SenderSettings,
    pub key_file: Option<PathBuf>,
    pub watch: Option<PathBuf>,
}

/// What `receive` runs.
#[derive(Debug, Clone)]
pub struct ReceivePlan {
    pub settings: ReceiverSettings,
    pub key_file: Option<PathBuf>,
}

fn stored(settings: &Settings, path: Option<&PathBuf>) -> Option<PathBuf> {
    path.map(|p| settings.resolve_path(p))
}

/// Merges `send` options. `key_file` is the command-line `--key-file`.
pub fn send_plan(
    args: &SendArgs,
    key_file: Option<&Path>,
    file: &Config,
    settings: &Settings,
) -> Result<SendPlan, UsageError> {
    let s = &file.send;
    let peer = args
        .peer
        .clone()
        .or_else(|| s.peer.clone())
        .ok_or_else(|| UsageError("send needs --peer".into()))?;
    let peer = with_default_port(&peer);
    let sessions = args
        .sessions
        .or(s.sessions)
        .unwrap_or(DEFAULT_SEND_SESSIONS);
    sessions_in_range(sessions)?;
    let retry = args
        .retry_for_secs
        .or(s.retry_for_secs)
        .unwrap_or(DEFAULT_RETRY_SECS);
    let outbox = args
        .outbox
        .clone()
        .or_else(|| stored(settings, s.outbox_dir.as_ref()))
        .unwrap_or_else(|| qconvoy_core::sender::default_outbox(&settings.dir, &peer));
    let watch = if args.paths.is_empty() {
        args.watch
            .clone()
            .or_else(|| stored(settings, s.watch_dir.as_ref()))
    } else {
        None
    };
    if watch.is_none() && args.paths.is_empty() {
        return Err(UsageError(
            "send takes files and folders, or --watch <dir>".into(),
        ));
    }
    Ok(SendPlan {
        settings: SenderSettings {
            peer,
            sessions,
            retry_for: Duration::from_secs(retry),
            outbox_dir: Some(outbox),
            remove_landed: false,
        },
        key_file: key_file
            .map(Path::to_path_buf)
            .or_else(|| stored(settings, s.key_file.as_ref())),
        watch,
    })
}

/// Checks the `send --sessions` given on the command line, if any.
pub fn check_send_sessions(args: &SendArgs) -> Result<(), UsageError> {
    args.sessions.map_or(Ok(()), sessions_in_range)
}

fn sessions_in_range(sessions: usize) -> Result<(), UsageError> {
    if (1..=MAX_SEND_SESSIONS).contains(&sessions) {
        Ok(())
    } else {
        Err(UsageError(format!(
            "--sessions must be 1 to {MAX_SEND_SESSIONS}"
        )))
    }
}

/// Merges `receive` options. `key_file` is the command-line `--key-file`.
pub fn receive_plan(
    args: &ReceiveArgs,
    key_file: Option<&Path>,
    file: &Config,
    settings: &Settings,
) -> Result<ReceivePlan, UsageError> {
    let r = &file.receive;
    let listen = args
        .listen
        .clone()
        .or_else(|| r.address.clone())
        .unwrap_or_else(|| DEFAULT_LISTEN.to_string());
    let listen = with_default_port(&listen);
    let address = resolve_listen(&listen)?;
    let landing = args
        .landing
        .clone()
        .or_else(|| stored(settings, r.landing_dir.as_ref()))
        .ok_or_else(|| UsageError("receive needs --landing <dir>".into()))?;
    let staging = args
        .staging
        .clone()
        .or_else(|| stored(settings, r.staging_dir.as_ref()))
        .unwrap_or_else(|| default_staging_dir(&landing));
    let sessions = args
        .sessions
        .or(r.sessions)
        .unwrap_or(qconvoy_proto::limits::DEFAULT_SESSIONS);
    if sessions == 0 {
        return Err(UsageError("--sessions must be at least 1".into()));
    }
    Ok(ReceivePlan {
        settings: ReceiverSettings {
            address,
            landing_dir: landing,
            staging_dir: staging,
            max_file_size: args.max_file_size.or(r.max_file_size).unwrap_or(0),
            sessions,
            resume_retention_secs: DEFAULT_RESUME_RETENTION_SECS,
            max_landed_records: MAX_LANDED_RECORDS,
            allow: args.allow.clone().unwrap_or_else(|| r.allow.clone()),
        },
        key_file: key_file
            .map(Path::to_path_buf)
            .or_else(|| stored(settings, r.key_file.as_ref())),
    })
}

fn resolve_listen(listen: &str) -> Result<SocketAddr, UsageError> {
    let bad = |e: String| UsageError(format!("--listen {listen}: {e}"));
    listen
        .to_socket_addrs()
        .map_err(|e| bad(e.to_string()))?
        .next()
        .ok_or_else(|| bad("no address".into()))
}

/// `text` with [`DEFAULT_PORT`] appended when it names no port: a bare host
/// name, IPv4 address, IPv6 address or bracketed IPv6 address.
pub fn with_default_port(text: &str) -> String {
    if text.parse::<SocketAddr>().is_ok() {
        return text.to_string();
    }
    if let Ok(ip) = text.parse::<IpAddr>() {
        return SocketAddr::new(ip, DEFAULT_PORT).to_string();
    }
    if text.ends_with(']') || !text.contains(':') {
        return format!("{text}:{DEFAULT_PORT}");
    }
    text.to_string()
}

/// Writes the `send` options given on the command line over the
/// configuration file's values. Paths are stored through
/// [`Settings::store_path`].
pub fn save_send(
    path: &Path,
    mut file: Config,
    args: &SendArgs,
    key_file: Option<&Path>,
    settings: &Settings,
) -> std::io::Result<()> {
    let store = |p: &PathBuf| PathBuf::from(settings.store_path(p));
    let s = &mut file.send;
    s.peer = args.peer.clone().or(s.peer.take());
    s.sessions = args.sessions.or(s.sessions);
    s.retry_for_secs = args.retry_for_secs.or(s.retry_for_secs);
    s.outbox_dir = args.outbox.as_ref().map(store).or(s.outbox_dir.take());
    s.watch_dir = args.watch.as_ref().map(store).or(s.watch_dir.take());
    s.key_file = key_file
        .map(|k| store(&k.to_path_buf()))
        .or(s.key_file.take());
    config::save(path, &file)
}

/// Writes the `receive` options given on the command line over the
/// configuration file's values.
pub fn save_receive(
    path: &Path,
    mut file: Config,
    args: &ReceiveArgs,
    key_file: Option<&Path>,
    settings: &Settings,
) -> std::io::Result<()> {
    let store = |p: &PathBuf| PathBuf::from(settings.store_path(p));
    let r = &mut file.receive;
    r.address = args.listen.clone().or(r.address.take());
    r.landing_dir = args.landing.as_ref().map(store).or(r.landing_dir.take());
    r.staging_dir = args.staging.as_ref().map(store).or(r.staging_dir.take());
    r.max_file_size = args.max_file_size.or(r.max_file_size);
    r.sessions = args.sessions.or(r.sessions);
    if let Some(allow) = &args.allow {
        r.allow = allow.clone();
    }
    r.key_file = key_file
        .map(|k| store(&k.to_path_buf()))
        .or(r.key_file.take());
    config::save(path, &file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use qconvoy_core::allow::AllowList;
    use qconvoy_core::settings::Mode;

    fn settings(mode: Mode) -> Settings {
        Settings {
            mode,
            dir: PathBuf::from("/conf"),
            install_dir: PathBuf::from("/app"),
        }
    }

    #[test]
    fn a_missing_port_gets_the_default() {
        assert_eq!(with_default_port("host"), "host:7655");
        assert_eq!(with_default_port("host:9"), "host:9");
        assert_eq!(with_default_port("10.0.0.1"), "10.0.0.1:7655");
        assert_eq!(with_default_port("::1"), "[::1]:7655");
        assert_eq!(with_default_port("[::1]"), "[::1]:7655");
        assert_eq!(with_default_port("[::1]:9"), "[::1]:9");
    }

    #[test]
    fn the_command_line_wins_and_file_paths_resolve_against_the_base() {
        let mut file = Config::default();
        file.send.peer = Some("file-host".into());
        file.send.sessions = Some(3);
        file.send.key_file = Some(PathBuf::from("keys/send.key"));
        file.send.watch_dir = Some(PathBuf::from("out"));
        let s = settings(Mode::Explicit);
        let args = SendArgs {
            peer: Some("cli-host:1".into()),
            ..SendArgs::default()
        };
        let plan = send_plan(&args, None, &file, &s).unwrap();
        assert_eq!(plan.settings.peer, "cli-host:1");
        assert_eq!(plan.settings.sessions, 3);
        assert_eq!(plan.key_file, Some(PathBuf::from("/conf/keys/send.key")));
        assert_eq!(plan.watch, Some(PathBuf::from("/conf/out")));
        let other = send_plan(
            &SendArgs {
                peer: Some("other".into()),
                ..SendArgs::default()
            },
            None,
            &file,
            &s,
        )
        .unwrap();
        assert_ne!(plan.settings.outbox_dir, other.settings.outbox_dir);
    }

    #[test]
    fn receive_needs_a_landing_directory() {
        let s = settings(Mode::PerUser);
        let args = ReceiveArgs::default();
        assert!(receive_plan(&args, None, &Config::default(), &s).is_err());
        let args = ReceiveArgs {
            landing: Some(PathBuf::from("/in")),
            listen: Some("127.0.0.1".into()),
            ..ReceiveArgs::default()
        };
        let plan = receive_plan(&args, None, &Config::default(), &s).unwrap();
        assert_eq!(plan.settings.address.port(), DEFAULT_PORT);
        assert_eq!(plan.settings.staging_dir, PathBuf::from("/in.staging"));
        assert!(plan.settings.allow.is_empty());
    }

    #[test]
    fn a_command_line_allow_list_replaces_the_file_list() {
        let s = settings(Mode::PerUser);
        let mut file = Config::default();
        file.receive.allow = AllowList::parse("192.0.2.0/24").unwrap();
        let mut args = ReceiveArgs {
            landing: Some(PathBuf::from("/in")),
            ..ReceiveArgs::default()
        };
        let plan = receive_plan(&args, None, &file, &s).unwrap();
        assert_eq!(plan.settings.allow, file.receive.allow);
        args.allow = Some(AllowList::parse("198.51.100.7").unwrap());
        let plan = receive_plan(&args, None, &file, &s).unwrap();
        assert_eq!(plan.settings.allow.to_string(), "198.51.100.7");
    }
}
