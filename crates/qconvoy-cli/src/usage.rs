//! Help text, exit codes and the default port.

use std::process::ExitCode;

/// The port `send --peer` and `receive --listen` use when none is given.
/// Unassigned in the IANA service-name and port registry and below every
/// common ephemeral range.
pub const DEFAULT_PORT: u16 = 7655;

/// Process exit codes, listed in [`HELP`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Exit {
    /// Every file landed, or the command completed; a receiver stopped cleanly.
    Ok = 0,
    /// A file was refused or ran out of retry time, or the command failed.
    Failed = 1,
    /// The command line or the configuration is not usable.
    Usage = 2,
    /// No usable key.
    Key = 3,
    /// Stopped before every file had an outcome, or an outcome is unknown.
    Incomplete = 4,
    /// The shutdown did not finish inside its bound, or a second stop request
    /// arrived.
    Forced = 5,
}

impl From<Exit> for ExitCode {
    fn from(e: Exit) -> ExitCode {
        ExitCode::from(e as u8)
    }
}

/// `qconvoy --help`.
pub const HELP: &str = "\
QConvoy moves files between two hosts with exactly-once delivery.

Usage:
  qconvoy send [options] <file-or-folder>...
  qconvoy send [options] --watch <dir>
  qconvoy send [options] --save
  qconvoy receive [options] --landing <dir>
  qconvoy keygen <key-file>
  qconvoy fingerprint [--key-file <file>]
  qconvoy service install [options] (--key-file <file> | --generate-key)
  qconvoy service remove
  qconvoy --help | --version

send:
  --peer <host[:port]>    receiver address
  --sessions <n>          parallel connections, 1 to 16 (default 2)
  --retry-for <seconds>   how long one file is retried without progress (default 3600)
  --outbox <dir>          pending message ids (default <settings>/outbox)
  --watch <dir>           send each file that appears in <dir> and stays
                          unchanged for 2 s, then remove it once it lands
  Folders are walked; symbolic links inside them are skipped.

receive:
  --listen <addr[:port]>  address to listen on (default 0.0.0.0:7655)
  --landing <dir>         directory files land in
  --staging <dir>         staging directory, on the landing file system
                          (default <landing>.staging)
  --max-file-size <bytes> largest file accepted, 0 for no limit (default 0)
  --sessions <n>          concurrent sessions (default 16)

service install (as root, or from an administrator prompt):
  --port <n>              port to listen on (default 7655)
  --landing <dir>         landing directory (default /var/lib/qconvoy/landing,
                          or C:\\ProgramData\\QConvoy\\landing on Windows)
  --key-file <file>       copy this key to the service
  --generate-key          generate a key and export a copy for senders
  --start                 start the service and enable it at boot
service remove stops and removes the service; its settings, key and landing
directory stay.

Every command:
  --settings <dir>        settings directory
  --config <file>         configuration file (default <settings>/qconvoy.toml)
  --key-file <file>       key file
  --log <file>            write the log to <file> at INFO level
  --debug                 log at DEBUG level, to <settings>/logs without --log
  --save                  write the send or receive options given to the
                          configuration file; send --save with no files or
                          --watch writes them and exits

The key comes from --key-file or the configuration file, then from the
QCONVOY_KEY environment variable, then from a prompt on the terminal. It is
never read from the command line. The default port is 7655.

User guide (guide.html):
  Linux .deb, .rpm        /opt/qconvoy/guide.html
  Windows setup           the install folder, by default
                          Program Files\\QConvoy (all users) or
                          %LOCALAPPDATA%\\Programs\\QConvoy (one user)
  portable archive        beside qconvoy
  macOS                   QConvoy Send.app/Contents/Resources/guide.html

Exit codes:
  0  every file landed, or the receiver stopped cleanly
  1  a file was refused or ran out of retry time, or the command failed
  2  the command line or the configuration is not usable
  3  no usable key
  4  stopped before every file had an outcome, or an outcome is unknown;
     the next send with the same outbox resolves it
  5  the shutdown did not finish within 10 s, or a second stop request arrived
";

#[cfg(test)]
mod tests {
    use super::HELP;

    #[test]
    fn help_names_the_installed_guide_on_every_platform() {
        for path in [
            "/opt/qconvoy/guide.html",
            "Program Files\\QConvoy",
            "%LOCALAPPDATA%\\Programs\\QConvoy",
            "beside qconvoy",
            "QConvoy Send.app/Contents/Resources/guide.html",
        ] {
            assert!(HELP.contains(path), "{path}");
        }
    }
}
