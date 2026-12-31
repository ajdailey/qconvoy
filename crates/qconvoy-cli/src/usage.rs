//! Help text, exit codes and the default port.

use std::path::Path;
use std::process::ExitCode;

use crate::args::ServiceAction;

/// The port `send --peer` and `receive --listen` use when none is given.
/// Unassigned in the IANA service-name and port registry and below every
/// common ephemeral range.
pub const DEFAULT_PORT: u16 = 7655;

/// The version of this build, as `--version` prints it: the packages'
/// version, set by scripts/build.sh, or the crate version.
pub const VERSION: &str = match option_env!("QCONVOY_BUILD_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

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

/// The `service install` options, shared by [`HELP`] and
/// [`SERVICE_INSTALL_HELP`].
macro_rules! install_options {
    () => {
        "  A new service needs a key option. With a service installed, the command
  changes the options given and keeps the rest.
  --port <n>              port to listen on (default 7655)
  --landing <dir>         landing folder (default /var/lib/qconvoy/landing,
                          or C:\\ProgramData\\QConvoy\\landing on Windows)
  --key-file <file>       copy this key to the service
  --generate-key          keep the service's existing key, or generate one
                          when there is none
  --new-key               generate a key, replacing the service's existing one
  --allow <addr[/len]>    accept connections only from this address or
                          prefix, such as 192.0.2.0/24; repeat it, or
                          separate entries with commas (default: the
                          service's existing list, or any address when there
                          is none; ::/0 for any address)
  --start                 start the service and enable it at boot; a change
                          restarts a running service without it
"
    };
}

/// `qconvoy --help`.
pub const HELP: &str = concat!(
    "\
QConvoy moves files between two hosts with exactly-once delivery.

Usage:
  qconvoy send [options] <file-or-folder>...
  qconvoy send [options] --watch <dir>
  qconvoy send [options] --save
  qconvoy receive [options] --landing <dir>
  qconvoy keygen <key-file>
  qconvoy fingerprint [--key-file <file>]
  qconvoy service install [options] [--key-file <file> | --generate-key | --new-key]
  qconvoy service remove
  qconvoy --help | --version

send:
  --peer <host[:port]>    receiver address
  --sessions <n>          files sent at once, 1 to 16 (default 2)
  --retry-for <seconds>   how long one file is retried without progress (default 3600)
  --outbox <dir>          folder for files not yet confirmed
                          (default <settings>/outbox/<receiver>)
  --watch <dir>           send each file that appears in <dir> and stays
                          unchanged for 2 s, then delete it once it lands;
                          write each file elsewhere, then rename it into <dir>
  A folder sends every file under it and skips symbolic links.

receive:
  --listen <addr[:port]>  address to listen on (default 0.0.0.0:7655)
  --landing <dir>         folder files land in
  --staging <dir>         folder for files while they arrive, on the landing
                          folder's disk (default <landing>.staging)
  --max-file-size <bytes> largest file accepted, 0 for no limit (default 0)
  --sessions <n>          connections received at once (default 16)
  --allow <addr[/len]>    accept connections only from this address or
                          prefix, such as 192.0.2.0/24 or 2001:db8::/32;
                          repeat it, or separate entries with commas
                          (default: the configuration file's list, or any
                          address; ::/0 for any address)

service install (as root, or from an administrator prompt):
",
    install_options!(),
    "\
service remove stops and removes the service; its settings, key and landing
folder stay.
qconvoy service <install|remove|run> --help prints that command's help.

Every command, except as noted:
  --settings <dir>        settings folder
  --config <file>         configuration file (default <settings>/qconvoy.toml)
  --key-file <file>       key file
  --log <file>            also write the log to <file>, at INFO level
  --debug                 log at DEBUG level, to <settings>/logs without --log
  --save                  write the send or receive options given to the
                          configuration file; send --save with no files or
                          --watch writes them and exits
  --                      end of options; the remaining arguments are files
  service install and remove refuse --settings, --config, --log and --debug:
  the service uses its own folders.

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
  0  every file landed, the command completed, or the receiver stopped cleanly
  1  a file was refused or ran out of retry time, or the command failed
  2  the command line or the configuration is not usable
  3  no usable key
  4  stopped before every file had an outcome, or an outcome is unknown;
     the next send with the same outbox resolves it
  5  the shutdown did not finish within 10 s, or a second stop request arrived
"
);

/// `qconvoy service install --help`.
pub const SERVICE_INSTALL_HELP: &str = concat!(
    "\
Installs the receiver as a system service: a systemd unit on Linux, a Windows
service on Windows. Run it as root, or from an administrator prompt.

Usage:
  qconvoy service install [options] [--key-file <file> | --generate-key | --new-key]

Options:
",
    install_options!(),
    "
Prints the key's fingerprint and the file to copy to the senders. A run that
replaces an existing service key prints the old fingerprint.

With a service installed, the command prints each changed value, old and new,
and restarts the service if it runs. If nothing differs, it says so and does
not restart it. If a change fails, the old settings and key are put back, the
service runs again if it ran before, and the command exits 1.

On Linux without a .deb or .rpm, the service runs a copy of qconvoy. Run this
command with a newer qconvoy to update that copy.

For a new service with --start, the command exits 1 when the service is not
running about 5 s later, and prints its state and last error line. After a
failure every line goes to stderr, in the order the steps ran.
"
);

/// `qconvoy service remove --help`.
pub const SERVICE_REMOVE_HELP: &str = "\
Stops and removes the receive service with its Windows Firewall rule, or the
systemd unit files and binary copy that service install wrote. The
configuration, key and landing folder stay. Run it as root, or from an
administrator prompt. If no service is installed, it says so and exits 0.

Usage:
  qconvoy service remove
";

/// `qconvoy service run --help`.
pub const SERVICE_RUN_HELP: &str = "\
The Windows service process. The service control manager starts it with the
service's settings folder, and it runs the receiver until a stop request.
It is not run from a prompt; on Linux the systemd unit runs qconvoy receive.

Usage:
  qconvoy service run --settings <dir>
";

/// The help page for `service <action> --help`.
pub fn service_help(action: ServiceAction) -> &'static str {
    match action {
        ServiceAction::Install => SERVICE_INSTALL_HELP,
        ServiceAction::Remove => SERVICE_REMOVE_HELP,
        ServiceAction::Run => SERVICE_RUN_HELP,
    }
}

/// The line `service install` prints when it replaces the key at
/// `key_file`: `old` is the replaced key's fingerprint, or why it did not
/// read as a key; `senders` holds the key senders need now.
pub fn replaced_key(key_file: &Path, old: Result<&str, &str>, senders: &Path) -> String {
    let (key_file, senders) = (key_file.display(), senders.display());
    match old {
        Ok(fp) => format!(
            "replaced the key in {key_file}, fingerprint {fp}; senders need the new key in {senders}"
        ),
        Err(e) => format!("replaced an unusable key ({e}); senders need the new key in {senders}"),
    }
}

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
