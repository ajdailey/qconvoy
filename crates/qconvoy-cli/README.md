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
| `service` | `service install`, over an installed service too (`service/change.rs`), and `remove` through `qconvoy_sys::service::Host`: elevation, the key, `qconvoy.toml`, the lines printed |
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

Once the receiver listens, a worker logs `Host::port_note` at WARN when the
firewall rule does not allow the port. Only Windows returns one.

A Windows service has no stderr. When `qconvoy.toml` is malformed, names no log
or names one that does not open, `service run` logs to `Paths::log_file`, so
the reason for exit 2 is in the service's log.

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
  through `config::parse_for_receiver` before `Host::install` rewrites it, and
  a line says the list was kept. A file it refuses ends the command with
  exit 2 and nothing installed. The file's other values are not kept.
- Reads `qconvoy.toml` and a key in the settings folder from the file that
  `Change::open_file` returns. A refused `qconvoy.toml` is an error like one that does not
  parse; a refused key is an unusable one.
- Writes the installed key to `export_file` (`sender.key`) on every install,
  `--key-file` included, so it never holds a key other than `key_file`'s.
- With `--start`, `service/watch.rs` samples `Host::state` for 5 s. A service
  that stops or restarts meanwhile exits 1 with the state and a reason line
  from the receiver's log file, else from `Host::manager_log`.
- `service::report` must write a failed command's lines to stderr, not stdout:
  PowerShell's `2>&1` merges two streams out of order.
- `service::report` passes each text through `escape::line`, a line break in it
  included: a link target, a setting and the log's last error can hold text of
  another account. Give the log line as `Failure`'s last field, not in the message:
  `report` writes "From the service's log:" before it.

`install` and `remove` call `Host::lock` before any access to the settings
folder. When it refuses the folder, `install` ends with exit 1, and `remove`
removes the service, leaves the folder as it is and prints why.

`service install` with a service installed (`service/change.rs`):

- Compares the options given with the installed `qconvoy.toml` and
  `receive.key` and changes the ones that differ. Every other value of the file
  stays; comments do not. A file that is missing, that `Change::open_file` or
  `config::parse_for_receiver` refuses, or that names no landing folder or port
  ends the command with exit 2.
- On Windows `Change::check_exe` refuses a service that another `qconvoy.exe` runs,
  unless it is in the folder that `--moved-from` names. Only setup gives that
  option, when it moves an install; the usage text does not list it. The check
  runs again after an interrupted change was undone, which can register the old
  program.
- Updates the program and unit files that differ from the running `qconvoy`
  (`Change::update`). An update alone writes the installed `qconvoy.toml` back
  byte for byte.
- Runs the `Change` steps
  ([qconvoy-sys](../qconvoy-sys/README.md#changing-an-installed-service)),
  then `service/watch.rs`. A failed step, or a changed service that does not
  keep running, calls `Change::restore` and starts the old service if it was
  active.
- `service::uninterrupted` holds a `StopListener` for `service install`, so Ctrl+C or SIGTERM does
  not end the command between two steps.
- `install` and `remove` first undo a change that a crash cut short. When no
  service is left after that, `install` takes the usable key, the port, the
  landing folder and the allow list that are there for options not given.

`src/service/tests.rs`, `change_tests.rs` and `change_tests/` run the commands against a
recording `Host` on every platform, and on Linux against `Linux` under a
temporary root, with a failure at every command and a crash after every step.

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
  CTRL_LOGOFF or CTRL_SHUTDOWN. It must be the last step, since Windows ends the
  process when that handler returns; the exit status after one of these events
  is then 0xC000013A (`STATUS_CONTROL_C_EXIT`) or the code above.
- On Windows a stop request during the key prompt takes effect after Enter.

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
- At 10 MiB the file is renamed to `<name>.1` and a new one started.

## Testing

`cargo test -p qconvoy-cli` runs the unit tests and three suites against the
built binary, each test under a 120 s watchdog that aborts the test process
with the test's name:

| Suite | Covers |
|---|---|
| `tests/cli.rs` | Version, help, `keygen`, `fingerprint`, files and folders landing, `--save`, a watched directory; on Linux, a running receiver is not dumpable |
| `tests/exits.rs` | Each exit code, with the configuration file left in place by every command |
| `tests/stop.rs` | Unix: SIGINT, SIGTERM and SIGHUP. Windows: CTRL_BREAK and a closed pseudoconsole, each skipped when the runner cannot provide the console |

Each stop test checks the exit code, that no thread was still running and that
no handle keeps its directory. CTRL_C, CTRL_LOGOFF and CTRL_SHUTDOWN are not
tested.
