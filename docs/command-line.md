# Command line

The `qconvoy` program takes the commands and options and returns the exit
statuses below; the [user guide](user-guide.md) covers QConvoy Send and
QConvoy Receive.

## Options

```text
qconvoy send [options] <file-or-folder>...
qconvoy send [options] --watch <dir>
qconvoy send [options] --save
qconvoy receive [options] --landing <dir>
qconvoy keygen <key-file>
qconvoy fingerprint [--key-file <file>]
qconvoy service install [--port <n>] [--landing <dir>] (--key-file <file> | --generate-key) [--start]
qconvoy service remove
qconvoy --help | --version
qconvoy-send [--settings <dir>]
qconvoy-receive [--settings <dir>]
```

The options and what each does are in the user guide's
[Command line](user-guide.md#command-line) table.

Options follow the command, in any order with its files: `--opt value` or
`--opt=value`. `--` ends the options. A command-line error prints a message
to stderr.

```text
qconvoy send --peer=receiver.example.test --key-file send.key -- -report.pdf photos/
```

## Receive service

`qconvoy service install` sets the receiver up as a system service that runs
from startup with no user signed in. It needs root (`sudo`) or an
administrator command prompt, and otherwise exits 1 saying so.

- It writes the configuration and key into the service's folder, owned by the
  service account, and prints the key's fingerprint. The key itself is never
  an argument.
- `--generate-key` makes a new key and writes a copy, `sender.key`, for the
  senders; `--key-file` copies an existing key instead.
- A key that differs from the existing service key replaces it, and the run
  prints a line with the old fingerprint and the file senders now need.
- `--start` starts the service, enables it at boot and watches it for about
  5 s. A service that stops or restarts in that time exits 1 with its state
  and the last error line from its log, and every line of the run then goes to
  stderr in the order the steps ran.
- `service install --help`, `service remove --help` and `service run --help`
  print the help for that command.

On Linux a landing folder outside `/var/lib/qconvoy` is opened to the service
by a drop-in, `/etc/systemd/system/qconvoy-receive.service.d/landing.conf`,
and files arrive in a hidden `.qconvoy-staging` folder inside it: systemd
mounts each folder it opens separately, and a file cannot move between two of
them. Elsewhere the staging folder is `<landing>.staging` beside the landing
folder.

| | Linux | Windows |
|---|---|---|
| Runs as | systemd unit `qconvoy-receive.service`, user `qconvoy` | service `QConvoyReceive`, account `NT SERVICE\QConvoyReceive` |
| Configuration and key | `/etc/qconvoy` (`qconvoy.toml`, `receive.key` readable by `qconvoy` only, `sender.key` by root only) | `C:\ProgramData\QConvoy`, readable by the service and Administrators only; `sender.key` by Administrators only |
| Default landing folder | `/var/lib/qconvoy/landing` | `C:\ProgramData\QConvoy\landing` |
| Log | `/var/log/qconvoy/qconvoy.log` | `C:\ProgramData\QConvoy\qconvoy.log` |
| Also installs | without a `.deb` or `.rpm`, the unit and the `qconvoy` user and `/var/lib/qconvoy` through `sysusers.d` and `tmpfiles.d`; a `qconvoy` in a folder a user other than root can change is copied to `/usr/local/bin/qconvoy` first | an inbound Windows Firewall rule, `QConvoyReceive`, for the port and the service only |
| Refuses | a landing folder under `/home` or `/root`, or with spaces, quotes, `\`, `%` or `$` in its path | a `qconvoy.exe` outside Program Files: install QConvoy for all users |

`qconvoy service remove` stops and removes the service with the firewall rule,
or the unit files and binary copy that `service install` wrote; the
configuration, key and landing folder stay. Without a service it prints so
and exits 0. On Windows it removes only a service that its own `qconvoy.exe`
runs. A Stop from the service manager, or SIGTERM from systemd, enters the
same ordered shutdown as a console stop.

## Send output

`qconvoy send` prints one line per file to standard output, the path once:

| Line | Meaning |
|---|---|
| `landed <path> as <name>` | Landed; ` (landed earlier)` follows when an earlier run landed it |
| `failed <path>: <reason>` | Refused, unreadable, or out of retry time |
| `unknown <path>: <reason>` | The connection ended before the receiver confirmed the file |
| `canceled <path>` | Stopped before the file was sent |

The reason names the operation that failed, such as `open: Permission
denied`, or the receiver and its refusal. A named path that cannot be sent
prints `failed <path>: <operation>: <error>` before the send starts, with
`read metadata`, `read folder`, `read file type`, `resolve link` or `open` as
the operation, or `not a file or folder` or `name is not UTF-8` in place of
operation and error.

## Exit status

| Exit status | Meaning |
|---|---|
| `0` | Every file landed, the command completed, or the receiver stopped cleanly |
| `1` | A file was refused or ran out of retry time, or the command failed |
| `2` | The command line or the configuration is not usable |
| `3` | No usable key |
| `4` | Stopped before every file had an outcome, or an outcome is unknown; the next `send` with the same outbox resolves it |
| `5` | The shutdown did not finish within 10 s, or a second stop request arrived |

After a Windows console close, logoff or shutdown the status is `0` or
`0xC000013A`, the status Windows sets when it ends the process.

QConvoy Send and QConvoy Receive exit:

- `0` after a clean quit, and on macOS after a Quit from the Dock, a logout or
  a shutdown;
- `1` when a thread outlived the 10 s close bound, a worker panicked, more
  than 10 panics on the UI thread within 1 s ended the run, or on Linux GTK is
  older than 4.12 or failed to run;
- `2` when the command line or the settings directory is not usable. They
  first write the reason, and for a rejected option the usage line, to
  standard error, and on Windows show the same text in an error box titled
  with the program's name.
