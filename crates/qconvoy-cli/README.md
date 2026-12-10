# qconvoy-cli

`qconvoy-cli` builds the `qconvoy` binary: `send`, `receive`, `keygen`,
`fingerprint` and `service` over `qconvoy-core`. Command-line use is in the root `README.md`;
`qconvoy --help` lists every option and exit code. On Windows `build.rs`
embeds `packaging/icons/qconvoy.ico` in `qconvoy.exe`.

---

## Map

| Module | Responsibility |
|---|---|
| `main` | Core dumps off, then settings, configuration, logger and panic hook, the command and the shutdown |
| `args` | Command-line parsing; command-line paths resolve against the working directory |
| `options` | The command line over the configuration file over the defaults; `--save` |
| `run` | `Run`: the stop listener, the `Workers` owner and the ordered shutdown |
| `send` | File lists, the folder walk and the watched directory; one result line per file, naming its path once (the core's reasons omit it) |
| `receive` | Binds and starts the receiver; one `received` line per landed file, naming the sender except for a landing finished at start |
| `keys` | The key for a command, `keygen` |
| `service` | `service install` and `remove` through `qconvoy_sys::service::Host`: elevation, the key, `qconvoy.toml`, the lines printed |
| `logger` | The `log` backend: stderr and the log file, through `qconvoy_core::logfile` |
| `output` | Every write to stdout and stderr; clippy `disallowed_methods` keeps `std::io::stdout` and `std::io::stderr` out of other modules |
| `usage` | Help text and the `service` command pages, the key replacement line, exit codes, the default port |

## Option precedence

A command-line value wins over the configuration file, which wins over the
default. Configuration paths resolve through `Settings::resolve_path`: against
the settings directory with `--settings`, against the binary's directory
otherwise. `--save` writes only the options given on the command line into the
configuration file, keeping its other values, and stores paths through
`Settings::store_path`. Nothing else writes the file. `send --save` with no
files or `--watch` checks `--sessions`, writes the file and exits without
reading the key.

`send` keeps pending message ids in `<settings>/outbox/<hash of the peer>`
unless `--outbox` or `outbox_dir` names a directory. One outbox per receiver
keeps an id that is outcome-unknown at one receiver from being finished by a
landing at another.

## Service mode

`service run` is the command line of the Windows service. `main` hands it to
`Host::dispatch`, which runs `run_command` as a `receive` from the
`--settings` configuration on the service's thread; `receive_command` calls
`Status::running` once the receiver listens, and the Stop control reaches
`Run::wait` as a stop request, so the service stops through the same ordered
shutdown. From a console, and on Linux and macOS, `service run` exits 2.
`service install` writes `0.0.0.0:<port>`, the landing directory, the
staging directory `Host::staging` returns, the key file and the log file into
`qconvoy.toml`; the key goes only into the key files. With `--start`,
`service/watch.rs` samples `Host::state` 20 times, 250 ms apart: a sample
not running, or running another process than the first, exits 1 with the
state and a reason line. The reason is the last ERROR line the receiver
wrote to the log file since the start, else from `Host::manager_log` the
last ERROR line, the first line naming a failure, or the last line.
`service::report` writes a failed command's lines to stderr ahead of the
failure, not to stdout: PowerShell's `2>&1` merges two streams out of order.
`install` reads the fingerprint of the key at `Host::local(key_file)` before
`Host::install` replaces it, and prints a line naming it when it differs from
the new key. The tests in `src/service/tests.rs` run it against a recording
`Host` on every platform, and on Linux against `Linux` under a temporary
root.

## Core dumps

`main` calls `qconvoy_sys::dump::core_dumps().disable()` before it parses the
command line, so no key is in memory yet. A dump would hold the pre-shared key
and the session keys. A failure is one WARN line once logging starts; `keygen`
prints it to stderr. The process continues either way.

## Ordered shutdown

`Run::new` installs the stop handlers (`qconvoy_sys::stop`) before any work
starts. `send` runs its job on a worker and `main` blocks in `Run::wait` until
the job returns or a stop request arrives; `receive` waits for a stop request
only. Either way `Run::shutdown` then refuses new work, cancels every worker
and waits for all of them at once for up to 10 s:

| Ends with | Exit code |
|---|---|
| every worker ended | the command's own code |
| every worker ended, one panicked | at least 1 |
| the 10 s bound expired, or a second stop request arrived | 5, logging the threads still running |

`main` then logs `stopped, exit code <n>`, flushes the log, calls
`Run::release` and returns; nothing calls `std::process::exit`.
`Run::release` releases a Windows console handler held on CTRL_CLOSE,
CTRL_LOGOFF or CTRL_SHUTDOWN, and Windows ends the process when that handler
returns, so the release is the last step. The exit status after one of these
events is whichever exit comes first: 0xC000013A (`STATUS_CONTROL_C_EXIT`)
from Windows, or the code above from `main`. The key
prompt polls for a stop request every 50 ms on Unix. On Windows the console
read cannot be interrupted, so a stop request during the prompt takes effect
after Enter.

`send --watch` scans its directory every 2 s and sends regular files whose
size and modification time are unchanged since the previous scan, skipping
links and names that start with `.`. Each file's identity is taken when it is
chosen; a path replaced since then, by a link or another file, is neither sent
nor removed. `watch` sets `SenderSettings::remove_landed`, so the sender
removes each landed file while it matches the stamp sent and keeps the
outbox's landed mark until then. A file that fails, or is still there after it
landed, is skipped until it changes; one with an unknown outcome is offered
again under its outbox id.

A file named on the command line that is a link is followed once, when the
list is collected; the item then holds its target.

## Logging

Without a log file, WARN and above go to stderr. At INFO the sender and the
receiver log each transfer's start (`<peer>: sending <id> <name> (<size>
bytes)`, `receiving` on the receiver) and a resume (`<peer>: resuming <id> at
chunk <n> of <count>`). A receiver stop logs one line for each authenticated
session it ends (`<peer>: stop ended session <n>: <k> files landed,
mid-transfer <id>`, or `idle`); the last line of a run is `stopped, exit code
<n>`. The receiver logs a connection refused before admission and a failed
handshake at WARN (`<peer>: not admitted: AUTH_FAILED`, `<peer>: handshake
failed: TIMEOUT`), together up to 10 a minute, and a connection closed at a
connection or handshake limit at most once a minute; a later line counts the
rest.
`--log <file>` adds the file at INFO; `--debug` raises QConvoy's own crates to
DEBUG and, without `--log`, writes `<settings>/logs/qconvoy-<pid>.log`, pruning
`qconvoy-*.log` files older than 7 days at startup. Other crates log to the
file at INFO at most.

Each line is one unbuffered append, so a crash loses no written line. A line
break inside a message is written as `\u{a}`. On Unix the log directory is
created 0700 and the file 0600. At 10 MiB the file is renamed to `<name>.1`
and a new one started. A failed rename writes one WARN line, keeps appending
and is retried after another 1 MiB. The file handle is locked only to clone or
swap it, never across a write or the rename.

## Testing

`cargo test -p qconvoy-cli` runs the unit tests and three suites against the
built binary, each test under a 120 s watchdog that aborts the test process
with the test's name:

| Suite | Covers |
|---|---|
| `tests/cli.rs` | version, help and the usage exit code; `keygen` and `fingerprint` through `QCONVOY_KEY`; files and a walked folder landing, then a second run; `--save` storing a path relative to the settings folder; a watched directory; on Linux, a running receiver's core limit is 0 and its `/proc` entries are owned by root (not dumpable) |
| `tests/exits.rs` | exit 3 for a missing key file and a non-UTF-8 `QCONVOY_KEY` (Unix); exit 2 with the option named for `--sessions` and `--watch` misuse; an unusable `--log`, `--config` or landing path; `receive --save` written before the key is read; `send --save` alone writing the file and exiting 0 without the key or a receiver, and exit 2 for its `--sessions 99`; `--debug` logging to `<settings>/logs`; `--max-file-size` refusing a file while a `--`-escaped name lands, then a receiver exiting 0 on SIGTERM (Unix); a missing path failing the run with exit 1 while the other file lands; on Unix a watch that keeps a refused file and one that logs a WARN for its missing directory, each exiting 0 on SIGTERM |
| `tests/stop.rs` | Unix: a receiver stopped by SIGINT, SIGTERM and SIGHUP exits 0 with `stopped, exit code 0` as its last log line; a sender held in its handshake exits 4 on SIGINT. Windows: a receiver in its own process group exits 0 on CTRL_BREAK, skipped when the runner has no console; a receiver whose pseudoconsole is closed logs `stop requested: CTRL_CLOSE` and ends its log with `stopped, exit code 0`, skipped when no pseudoconsole can be created |

Each stop test waits for the process to exit, checks the code and that stderr
has no "still running" line, then removes its directory, which fails on
Windows while a handle is open. CTRL_C cannot be delivered to one child
process; CTRL_LOGOFF and CTRL_SHUTDOWN need a real session end. These three
are not tested.
