# qconvoy-cli

`qconvoy-cli` builds the `qconvoy` binary: `send`, `receive`, `keygen`,
`fingerprint` and `service` over `qconvoy-core`. Commands, options and exit
codes are in [docs/command-line.md](../../docs/command-line.md); `qconvoy
--help` prints them. On Windows `build.rs` embeds `packaging/icons/qconvoy.ico`
and the version information (`win_res.rs`) in `qconvoy.exe`.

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

`receive` and `service run` read the file through
`config::load_for_receiver`: a malformed or unreadable file, or one with an
unknown section or setting, ends them with exit 2 before the key is read.
`send` and `fingerprint` use `config::load`, which loads the defaults for a
malformed file, and log that and a `[receive]` `allow` entry that does not
parse (`Loaded::bad_allow`) as a warning.

No command renames the file or writes over one that a receiver would refuse:
the next `receive` would find no `allow` list and admit every address. `send
--save` checks the file with `load_for_receiver` and exits 1. An `--allow`
value with no entry is a usage error for the same reason.

`send` keeps pending message ids in `<settings>/outbox/<hash of the peer>`
unless `--outbox` or `outbox_dir` names a directory. One outbox per receiver
keeps an id that is outcome-unknown at one receiver from being finished by a
landing at another.

## Service mode

`service run` is the Windows service's command line. `main` passes it to
`Host::dispatch`, which runs `run_command` as a `receive` from the
`--settings` configuration on the service's thread. `receive_command` calls
`Status::running` once the receiver listens, and the Stop control reaches
`Run::wait` as a stop request, so the service stops through the ordered
shutdown. From a console, and on Linux and macOS, `service run` exits 2.

`service install`:

- Writes `0.0.0.0:<port>`, the landing directory, the staging directory
  `Host::staging` returns, the key file and the log file into `qconvoy.toml`.
  The key goes only into the key files.
- Reads the key at `Host::local(key_file)` before `Host::install` rewrites
  it. `--generate-key` installs that key when it parses, and a new one when
  the file is missing or unusable, so a reinstall over kept settings keeps
  the senders' key. `--new-key` installs a new key whatever is there. When
  the installed key differs from the old one, a line names the old
  fingerprint.
- Without `--allow`, reads the `allow` list of the existing `qconvoy.toml`
  through `config::load_for_receiver` before `Host::install` rewrites it, and
  a line says the list was kept. A file it refuses ends the command with
  exit 2 and nothing installed. The file's other values are not kept.
- Writes the installed key to `export_file` (`sender.key`) on every install,
  `--key-file` included, so it never holds a key other than `key_file`'s.
- With `--start`, `service/watch.rs` samples `Host::state` 20 times, 250 ms
  apart. A sample not running, or running another process than the first,
  exits 1 with the state and a reason line: the last ERROR line the receiver
  wrote to the log file since the start, else from `Host::manager_log` the
  last ERROR line, the first line naming a failure, or the last line.
- `service::report` writes a failed command's lines to stderr ahead of the
  failure, not to stdout: PowerShell's `2>&1` merges two streams out of
  order.

`src/service/tests.rs` runs the commands against a recording `Host` on every
platform, and on Linux against `Linux` under a temporary root.

## Core dumps

`main` calls `qconvoy_sys::dump::core_dumps().disable()` before it parses the
command line, so no key is in memory yet. A dump would hold the pre-shared key
and the session keys. A failure is one WARN line once logging starts; `keygen`
prints it to stderr. The process continues either way.

## Ordered shutdown

`Run::new` installs the stop handlers (`qconvoy_sys::stop`) before any work
starts. `send` runs its job on a worker and `main` blocks in `Run::wait` until
the job returns or a stop request arrives; `receive` waits for a stop request
only. `Run::shutdown` then refuses new work, cancels every worker and waits
for all of them at once for up to 10 s:

| Ends with | Exit code |
|---|---|
| every worker ended | the command's own code |
| every worker ended, one panicked | at least 1 |
| the 10 s bound expired, or a second stop request arrived | 5, logging the threads still running |

`main` then logs `stopped, exit code <n>`, flushes the log, calls
`Run::release` and returns; nothing calls `std::process::exit`.

- `Run::release` releases a Windows console handler held on CTRL_CLOSE,
  CTRL_LOGOFF or CTRL_SHUTDOWN. Windows ends the process when that handler
  returns, so the release is the last step, and the exit status after one of
  these events is whichever comes first: 0xC000013A
  (`STATUS_CONTROL_C_EXIT`) from Windows, or the code above.
- The key prompt polls for a stop request every 50 ms on Unix. On Windows the
  console read cannot be interrupted, so a stop request during the prompt
  takes effect after Enter.

## Watched directory and links

`send --watch` scans its directory every 2 s and sends regular files whose
size and modification time are unchanged since the previous scan, skipping
links and names that start with `.`:

- Each file's identity is taken when it is chosen; a path replaced since
  then, by a link or another file, is neither sent nor removed.
- `watch` sets `SenderSettings::remove_landed`: the sender removes each
  landed file while it matches the stamp sent, and keeps the outbox's landed
  mark until then.
- A file that fails, or is still there after it landed, is skipped until it
  changes; one with an unknown outcome is offered again under its outbox id.

A file named on the command line that is a link is followed once, when the
list is collected; the item then holds its target.

## Logging

Without a log file, WARN and above go to stderr. `--log <file>` adds the file
at INFO; `--debug` raises QConvoy's own crates to DEBUG and, without `--log`,
writes `<settings>/logs/qconvoy-<pid>.log`, pruning `qconvoy-*.log` files
older than 7 days at startup. Other crates log to the file at INFO at most.

| Event | Level | Line |
|---|---|---|
| Transfer start | INFO | `<peer>: sending <id> <name> (<size> bytes)`; `receiving` on the receiver |
| Resume | INFO | `<peer>: resuming <id> at chunk <n> of <count>` |
| Receiver stop, per authenticated session | INFO | `<peer>: stop ended session <n>: <k> files landed, mid-transfer <id>`, or `idle` |
| Refused before admission, failed handshake | WARN | `<peer>: not admitted: the sender holds a different key (AUTH_FAILED)`, `<peer>: not admitted: the address is not in the allow list`, `<peer>: handshake failed: the sender did not answer in time (TIMEOUT)`; together up to 10 a minute |
| Closed at a connection or handshake limit | WARN | at most once a minute |
| End of run | INFO | `stopped, exit code <n>` |

A later line counts the rate-limited lines left out.

`qconvoy_core::logfile` writes the file:

- Each line is one unbuffered append, so a crash loses no written line. A
  line break inside a message is written as `\u{a}`.
- On Unix the log directory is created 0700 and the file 0600.
- At 10 MiB the file is renamed to `<name>.1` and a new one started. A failed
  rename writes one WARN line, keeps appending and is retried after another
  1 MiB.
- The file handle is locked only to clone or swap it, never across a write or
  the rename.

## Testing

`cargo test -p qconvoy-cli` runs the unit tests and three suites against the
built binary, each test under a 120 s watchdog that aborts the test process
with the test's name:

| Suite | Covers |
|---|---|
| `tests/cli.rs` | Version, help, `keygen`, `fingerprint`, files and folders landing, `--save`, a watched directory; on Linux, a running receiver is not dumpable |
| `tests/exits.rs` | Each exit code for a bad key, option (an `--allow` entry included), path or configuration (an `allow` entry and an unknown setting included), with the file left in place by every command; `--save`, `--debug` and `--max-file-size`; on Unix a watch and a receiver exiting 0 on SIGTERM |
| `tests/stop.rs` | Unix: SIGINT, SIGTERM and SIGHUP stop a receiver with exit 0, and SIGINT a sender in its handshake with exit 4. Windows: CTRL_BREAK and a closed pseudoconsole stop a receiver with exit 0, each skipped when the runner cannot provide the console |

Each stop test waits for the process to exit, checks the code and that stderr
has no "still running" line, then removes its directory, which fails on
Windows while a handle is open. CTRL_C cannot be delivered to one child
process, and CTRL_LOGOFF and CTRL_SHUTDOWN need a real session end; these
three are not tested.
