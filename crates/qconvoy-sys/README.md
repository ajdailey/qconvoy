# qconvoy-sys

`qconvoy-sys` holds the operating-system calls `std` does not expose, and with
them every `unsafe` block outside the GUI crates. Each block carries a
`// SAFETY:` comment. Every other non-GUI crate is `#![forbid(unsafe_code)]`.
The crate has no GUI dependency and is inside the `scripts/check-mvc.sh` check.

---

## Map

| Module | Platforms | Responsibility |
|---|---|---|
| `stop` | Unix, Windows | `StopListener`: stop requests from signals and console events |
| `prompt` | Unix, Windows | `read_hidden`: one line from the terminal with echo off |
| `dump` | Linux, other Unix, Windows | `core_dumps().disable()`: no core or crash dump of this process |
| `file` | Unix, Windows | Opens that refuse links or non-regular files, the no-replace rename, and Windows file identity, link count, sparse files and directory sync ([Source files](#source-files)) |
| `env` | Linux | `set_alone`: an environment variable set only while the process runs one thread (`/proc/self/task`); `Unsupported` elsewhere |
| `windows_acl` | Windows | The key-file read check on an open handle, the owner-only DACL of a new key file, and the receive service's DACLs and account SID |
| `service` | Linux, Windows | `host()`: install, start and remove the receive service; Windows service mode (`dispatch`); `Unsupported` on macOS |

The Unix modules use `signal-hook` and `rustix`; the one Unix `unsafe` block is
`env`'s `set_var`.

## Core dumps

`dump::CoreDumps::disable` stops the operating system writing a dump of the
process and returns the first failure. Each setting lasts for the life of the
process; none changes a system setting.

| Platform | Calls | Effect |
|---|---|---|
| Linux | `setrlimit(RLIMIT_CORE, 0)`, `prctl(PR_SET_DUMPABLE, 0)` | No core file or `core_pattern` pipe (systemd-coredump) unless `fs.suid_dumpable` is 2; a same-user `ptrace` attach fails |
| macOS, other Unix | `setrlimit(RLIMIT_CORE, 0)` | No core file |
| Windows | `SetErrorMode` adding `SEM_NOGPFAULTERRORBOX` | Windows Error Reporting is not invoked for an unhandled fault |

Windows does not use `WerAddExcludedApplication`, which writes the exclusion to
the registry for every later run, or `WerSetFlags`, whose flags shape a report
rather than prevent it. Not verified: whether a fail-fast exit
(`__fastfail`, assumed to back `process::abort`) still reaches WER and writes a
dump.

## Source files

| Function | Contract | Unix | Windows |
|---|---|---|---|
| `open_no_follow` | Opens a source file for reading; `InvalidInput` for a symbolic link or other reparse point | `O_NOFOLLOW`, `O_NONBLOCK` (a FIFO in the file's place does not block) | `FILE_FLAG_OPEN_REPARSE_POINT`, then rejects `FILE_ATTRIBUTE_REPARSE_POINT` |
| `open_or_create_no_follow` | Opens or creates a staging file for reading and writing, owner-only, with the same link refusal | 0600 | as above |
| `open_regular` | Follows links; `InvalidInput` "not a regular file" at once for anything else | `O_NONBLOCK`, checks the handle, then clears `O_NONBLOCK`; a socket fails the open | Refuses a directory and a `GetFileType` other than `FILE_TYPE_DISK` (named pipe, `NUL`, console), which std's `is_file` accepts |
| `rename_no_replace` | One-step rename; `AlreadyExists` on an existing target, `Unsupported` without the call | Linux `renameat2(RENAME_NOREPLACE)`, macOS `renameatx_np(RENAME_EXCL)` | `MoveFileExW` with `MOVEFILE_WRITE_THROUGH`, without `MOVEFILE_REPLACE_EXISTING` |

`qconvoy-core` reads key files, settings and records through `open_regular`.
The Windows-only functions:

- `rename_replace`: `rename_no_replace` with `MOVEFILE_REPLACE_EXISTING`.
  Both pass absolute `\\?\` paths, so `MAX_PATH` does not apply.
- `identity`: `FileIdInfo` from the handle (volume serial number and file id);
  `link_count`: `nNumberOfLinks` from `GetFileInformationByHandle`.
- `sync_dir`: `FlushFileBuffers` on a directory handle opened with
  `FILE_FLAG_BACKUP_SEMANTICS` and write access.
- `set_sparse`: `FSCTL_SET_SPARSE` through `DeviceIoControl`; fails on a file
  system without sparse files.

## Stop requests

`StopListener::install` replaces the default action of each stop request,
which ends the process without running destructors, and `StopListener::wait`
returns them. One listener exists per process.

| Platform | Requests | Handler |
|---|---|---|
| Unix | SIGINT, SIGTERM, SIGHUP | Sets the signal's flag and writes one byte to a socket pair the waiting thread reads |
| Windows | CTRL_C, CTRL_BREAK, CTRL_CLOSE, CTRL_LOGOFF, CTRL_SHUTDOWN | Queues the event; for the last three then blocks until `StopListener::finished` or 20 s |
| Windows service | Stop and Preshutdown controls | Queues `ServiceStop` or `ServiceShutdown`; ignores CTRL_CLOSE, CTRL_LOGOFF and CTRL_SHUTDOWN, since Windows sends a service CTRL_LOGOFF whenever a user signs out |

Callers must call `finished` last, after the final log line is written and
flushed; dropping the listener also calls it. Windows ends the process when
the handler of CTRL_CLOSE, CTRL_LOGOFF or CTRL_SHUTDOWN returns, and at its own
limit regardless (5 s for CTRL_CLOSE), so work after `finished` can be cut
off.

Two helpers serve tests:

- `request_stop` delivers a request to another process: a signal on Unix,
  CTRL_BREAK on Windows to a process started in a new process group on the
  same console.
- `ConsoleChild` starts a process on a Windows pseudoconsole; `close_console`
  closes it, and the console host sends the process CTRL_CLOSE. The caller
  must read `output` to the end on its own thread, or the console host blocks
  on a full pipe.

## Receive service

`service::host()` is the build's one `Host`. `qconvoy-cli` checks elevation
and builds the key and `qconvoy.toml`; the host writes them and registers the
service. `paths.rs` holds the path checks, tested on every platform:
`is_under` (strictly inside Program Files, case-blind) and `unit_path_ok` (a
path a unit file can name as one word).

### Windows

`windows.rs`, `windows_scm.rs` and `windows_run.rs`:

- `install` refuses a `qconvoy.exe` that is not under the `ProgramFilesDir`
  registry value. It creates `QConvoyReceive`: auto start, virtual account
  `NT SERVICE\QConvoyReceive`, command `"<exe>" service run --settings
  "<ProgramData>\QConvoy"`, an unrestricted service SID, a 20 s preshutdown
  time, and a restart after 5 s on the first two failures, nonzero exits
  included. A later step that fails deletes the service and the rule.
- `install` sets the DACLs below. Each file's DACL is set on the empty file
  before its contents are written, then the file is renamed into place. A
  link or junction in place of any of them is refused.

  | Object | Owner and DACL |
  |---|---|
  | Service folder | Owner Administrators, `D:P(A;OICI;FA;;;BA)(A;OICI;<modify>;;;<service SID>)`; an existing folder not owned by Administrators or SYSTEM is refused, since its owner could change the DACL back |
  | `qconvoy.toml`, `receive.key` | `D:P(A;;FA;;;BA)(A;;FR;;;<service SID>)`, read-only for the service |
  | `sender.key` | `D:P(A;;FA;;;BA)` |
  | Landing or staging folder outside the service folder | Keeps its DACL and gains an inherited modify ACE for the service |

- `netsh advfirewall firewall`, run from the system folder, adds the inbound
  rule `QConvoyReceive`: TCP, the port, `program=` the binary and `service=`
  the service.
- `remove` reads the service's `ImagePath` and refuses when it names another
  `qconvoy.exe`. It stops the service, waits up to 30 s for Stopped and 15 s
  for the process to exit, then deletes the service and the rule.
- `dispatch` passes the main thread to `StartServiceCtrlDispatcherW`. The
  service main reports start pending, runs the CLI's receiver, and reports
  stopped with its exit code (`ERROR_SERVICE_SPECIFIC_ERROR` and the code when
  nonzero). The CLI reports running through `Status::running` once the
  receiver listens; until then the service accepts no control.

### Linux

`linux.rs` works under a root directory, `/` for the system, and makes every
command and ownership change through `Ops`, so its tests run in a temporary
root with systemd absent.

- `install` uses the unit, `sysusers.d` and `tmpfiles.d` files a package put
  under `/usr/lib`, else writes them under `/etc` from `packaging/systemd/`,
  with `ExecStart` naming the binary.
- A binary owned by a user other than root, or under a folder such a user
  owns or that is group- or world-writable, is first copied to
  `/usr/local/bin/qconvoy` (root, 0755); an existing file there is refused.
- `install` then runs `systemd-sysusers` and `systemd-tmpfiles --create` on
  those files, writes the files below, each through a new file renamed into
  place, and creates the directories:

  | Path | Mode and owner |
  |---|---|
  | `/etc/qconvoy` | 0750 root:qconvoy |
  | `qconvoy.toml` | 0640 root:qconvoy |
  | `receive.key` | 0600 qconvoy |
  | `sender.key` | 0600 root |
  | landing and staging directories it does not find | 0750 qconvoy |

- A landing directory outside `/var/lib/qconvoy` gets a drop-in
  `ReadWritePaths=<landing>`; `install` ends with `systemctl daemon-reload`.
- `staging` returns `<landing>.staging` for a landing directory under
  `/var/lib/qconvoy` and `<landing>/.qconvoy-staging` otherwise. `install`
  refuses any other staging directory, and a path with a `.` or `..`
  component. Under `ProtectSystem=strict` systemd bind-mounts each
  `ReadWritePaths=` entry separately, so a rename between two entries fails
  with `EXDEV` and the receiver's placement probe stops the unit.
- `state` reads `systemctl show` (`ActiveState`, `SubState`, `MainPID`,
  `Result`); `manager_log` reads the unit's journal since a time with
  `journalctl -u`.
- Every file `install` writes, the binary copy included, is listed in
  `/etc/qconvoy/service-files`; `remove` runs `systemctl disable --now` and
  deletes those.

## Hidden prompt

`read_hidden` reads at most 4096 bytes from `/dev/tty` or `CONIN$` with echo
off and restores the terminal mode on every return. Every buffer that held the
line is zeroized, and the returned `Zeroizing<String>` is zeroized on drop. It
returns `Ok(None)` when the process has no terminal.

- Unix: reads without blocking, waits up to 50 ms between reads, and returns
  `Interrupted` once the caller's cancel check is true. Where `poll` reports
  `POLLNVAL` for the terminal, the wait is a 50 ms sleep.
- Windows: the console read blocks until Enter; the check runs before and
  after it.

## Key-file ACLs

`windows_acl::readable_by_others` reads the DACL of an open handle
(`GetSecurityInfo`) and reports whether an access-allowed ACE that applies to
the file grants read access to anyone but the owner, the Owner Rights SID,
SYSTEM, Administrators, the process's own account or
`RECEIVE_SERVICE_SID`, the service SID of `NT SERVICE\QConvoyReceive`. The
service's virtual account reads a key it does not own, and the service key's
DACL grants it read access, so an administrator reading that key sees no
warning. `RECEIVE_SERVICE_SID` is a constant, `S-1-5-80-` and the SHA-1 of the
upper-case service name, so the check does no account lookup. Any other
trustee, such as Users, Authenticated Users or Everyone, counts as readable,
and so does a missing DACL.

`windows_acl::restrict_to_owner` sets the protected DACL `D:P(A;;FA;;;OW)`,
full access for the owner only. `qconvoy-core` applies it to a new key file
before writing the key.

## Testing

| Test | Covers |
|---|---|
| `crates/qconvoy-cli/tests/stop.rs` | The stop paths, through the `qconvoy` binary |
| `tests/stop_listener.rs` | One listener per process, a request, a wake and a timeout (Unix), the `request_stop` refusals, each event's name; `ConsoleChild` quoting has a unit test |
| `service/linux/tests.rs` | Tarball and package installs and removal in a temporary root with a recording `Ops`: files, modes, owners, command order, refused paths leaving nothing behind |
| `tests/prompt_pty.rs` (Linux, macOS) | `read_hidden` on a pseudo-terminal: echo off and restored, no echo of the key, Ctrl+D, `InvalidData`, `Interrupted`, `Ok(None)` without a terminal |
| `dump` module tests | `disable`, then the setting read back (`getrlimit`, `PR_GET_DUMPABLE`, `GetErrorMode`) |
| `file` unit tests | A FIFO (Unix) or named pipe (Windows) without a writer refused inside 2 s, a directory, a device and, on Unix, a socket |

Each `prompt_pty` wait fails after 20 s, and a watchdog aborts the binary
with the case's name after 60 s. CI's bundle job runs the Windows service
(`check-service.ps1`) and the Linux one (`check-linux-packages.sh`) on the
real service managers. The Windows modules compile only on Windows and are
checked by the Windows CI jobs.
