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
| `file` | Unix, Windows | `open_no_follow`: a source file opened without following a link; `open_or_create_no_follow`: a staging file; `open_regular`: a key or settings file opened only when regular; `rename_no_replace`: the landing placement; Windows `identity` (volume serial number and file id), `link_count`, `rename_replace`, `set_sparse` and `sync_dir` |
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
| Linux | `setrlimit(RLIMIT_CORE, 0)`, `prctl(PR_SET_DUMPABLE, 0)` | no core file; not dumpable, so the kernel dumps to neither a file nor a `core_pattern` pipe such as systemd-coredump, unless `fs.suid_dumpable` is 2; a same-user `ptrace` attach fails |
| macOS, other Unix | `setrlimit(RLIMIT_CORE, 0)` | no core file |
| Windows | `SetErrorMode` adding `SEM_NOGPFAULTERRORBOX` | Windows Error Reporting is not invoked for an unhandled fault |

Windows does not use `WerAddExcludedApplication`, which writes the exclusion to
the registry for every later run, or `WerSetFlags`, whose flags shape a report
rather than prevent it. Not verified: whether a fail-fast exit
(`__fastfail`, assumed to back `process::abort`) still reaches WER and writes a
dump.

## Source files

`file::open_no_follow` opens a path for reading and returns `InvalidInput` when
it is a symbolic link or another reparse point. Unix opens with `O_NOFOLLOW`
and `O_NONBLOCK`, so a FIFO put in the file's place does not block the open.
Windows opens with `FILE_FLAG_OPEN_REPARSE_POINT` and rejects a handle whose
attributes include `FILE_ATTRIBUTE_REPARSE_POINT`. `file::identity` reads
`FileIdInfo` from the handle, `file::link_count` `nNumberOfLinks` from
`GetFileInformationByHandle`.

`file::open_or_create_no_follow` opens a staging file for reading and
writing, creating it owner-only (0600 on Unix), with the same link refusal.

`file::rename_no_replace` renames in one step that fails with `AlreadyExists`
on an existing target: Linux `renameat2(RENAME_NOREPLACE)` and macOS
`renameatx_np(RENAME_EXCL)` through rustix, Windows `MoveFileExW` with
`MOVEFILE_WRITE_THROUGH` and without `MOVEFILE_REPLACE_EXISTING`. A kernel or
file system without the call returns `Unsupported`. On Windows
`file::rename_replace` is the same call with `MOVEFILE_REPLACE_EXISTING`, and
both pass absolute `\\?\` paths, so `MAX_PATH` does not apply.
`file::sync_dir` calls `FlushFileBuffers` on a directory handle opened with
`FILE_FLAG_BACKUP_SEMANTICS` and write access. `file::set_sparse` sends
`FSCTL_SET_SPARSE` through `DeviceIoControl`; a file system without sparse
files fails it.

`file::open_regular` follows links and returns `InvalidInput` "not a regular
file" at once for anything else. Unix opens with `O_NONBLOCK`, so a FIFO
without a writer does not block the open, checks the handle, then clears
`O_NONBLOCK`; a socket fails the open and is reported the same way. Windows
refuses a directory and a handle whose `GetFileType` is not `FILE_TYPE_DISK`
(a named pipe, `NUL`, a console), which std's `is_file` accepts.
`qconvoy-core` reads key files, settings and records through it.

## Stop requests

`StopListener::install` replaces the default action of each stop request,
which ends the process without running destructors, and `StopListener::wait`
returns them. One listener exists per process.

| Platform | Requests | Handler |
|---|---|---|
| Unix | SIGINT, SIGTERM, SIGHUP | sets the signal's flag and writes one byte to a socket pair the waiting thread reads |
| Windows | CTRL_C, CTRL_BREAK, CTRL_CLOSE, CTRL_LOGOFF, CTRL_SHUTDOWN | queues the event; for CTRL_CLOSE, CTRL_LOGOFF and CTRL_SHUTDOWN then blocks until `StopListener::finished` or 20 s |
| Windows service | the Stop and Preshutdown controls | the control handler queues `ServiceStop` or `ServiceShutdown` the same way; CTRL_CLOSE, CTRL_LOGOFF and CTRL_SHUTDOWN are ignored, since Windows sends a service CTRL_LOGOFF whenever a user signs out |

Windows ends the process when the handler of the last three returns, and at
its own limit regardless (5 s for CTRL_CLOSE). Callers must call `finished`
last, after the final log line is written and flushed; dropping the listener
also does. Windows can end the process before work after `finished` runs.

Two helpers serve tests. `request_stop` delivers a request to another process:
a signal on Unix, CTRL_BREAK on Windows to a process started in a new process
group on the same console. `ConsoleChild` starts a process on a Windows
pseudoconsole; `close_console` closes it, and the console host sends the
process CTRL_CLOSE. The caller must read `output` to the end on a thread of its
own, or the console host blocks on a full pipe.

## Receive service

`service::host()` is the one `Host` of the build. `qconvoy-cli` checks
elevation and builds the key and `qconvoy.toml`; the host writes them and
registers the service. `paths.rs` holds the checks shared as text, tested on
every platform: `is_under` (a path strictly inside Program Files, case-blind)
and `unit_path_ok` (a path a unit file can name as one word).

Windows (`windows.rs`, `windows_scm.rs`, `windows_run.rs`):

- `install` refuses a `qconvoy.exe` that is not under the `ProgramFilesDir`
  registry value, then creates `QConvoyReceive` (auto start, virtual account
  `NT SERVICE\QConvoyReceive`, command `"<exe>" service run --settings
  "<ProgramData>\QConvoy"`), with an unrestricted service SID, a 20 s
  preshutdown time, and a restart after 5 s on the first two failures,
  nonzero exits included. A step that fails after that deletes the service
  and the rule.
- The folder gets owner Administrators and the protected DACL
  `D:P(A;OICI;FA;;;BA)(A;OICI;<modify>;;;<service SID>)`; an existing folder
  that Administrators or SYSTEM do not own is refused, since its owner could
  change the DACL back. `qconvoy.toml` and `receive.key` get
  `D:P(A;;FA;;;BA)(A;;FR;;;<service SID>)`, read-only for the service, and
  `sender.key` `D:P(A;;FA;;;BA)`, each set on the empty file before its
  contents are written, then renamed into place. A landing or staging folder
  outside the service folder keeps its DACL and gains an inherited modify ACE
  for the service. A link or junction in place of any of them is refused.
- `netsh advfirewall firewall` from the system folder adds the inbound rule
  `QConvoyReceive`: TCP, the port, `program=` the binary and `service=` the
  service.
- `remove` reads the service's `ImagePath` and refuses when it names another
  `qconvoy.exe`; it stops the service, waits up to 30 s for Stopped and 15 s
  for the process to exit, deletes it and the rule.
- `dispatch` hands the main thread to `StartServiceCtrlDispatcherW`. The
  service main reports start pending, runs the CLI's receiver, and reports
  stopped with its exit code (`ERROR_SERVICE_SPECIFIC_ERROR` and the code when
  nonzero). The CLI reports running through `Status::running` once the
  receiver listens; until then the service accepts no control.

Linux (`linux.rs`) works under a root directory, `/` for the system, and
makes every command and ownership change through `Ops`, so its tests run in
a temporary root with systemd absent:

- `install` uses the unit, `sysusers.d` and `tmpfiles.d` files a package put
  under `/usr/lib`, and otherwise writes them under `/etc` from the files in
  `packaging/systemd/`, with `ExecStart` naming the binary. A binary that a
  user other than root owns, or under a folder that one owns or that is group-
  or world-writable, is copied to `/usr/local/bin/qconvoy` (root, 0755)
  first; an existing file there is refused. It then runs `systemd-sysusers`
  and `systemd-tmpfiles --create` on those files, writes `/etc/qconvoy`
  (0750 root:qconvoy), `qconvoy.toml` (0640 root:qconvoy), `receive.key`
  (0600 qconvoy) and `sender.key` (0600 root), each through a new file
  renamed into place, creates the landing and staging directories it does
  not find (0750 qconvoy), adds a drop-in `ReadWritePaths=<landing>` for a
  landing directory outside `/var/lib/qconvoy`, and runs `systemctl
  daemon-reload`.
- `staging` returns `<landing>.staging` for a landing directory under
  `/var/lib/qconvoy` and `<landing>/.qconvoy-staging` otherwise; `install`
  refuses any other staging directory, and a path with a `.` or `..`
  component. Under `ProtectSystem=strict` systemd bind-mounts each
  `ReadWritePaths=` entry separately, so a rename between two entries fails
  with `EXDEV` and the receiver's placement probe stops the unit.
- `state` reads `systemctl show` (`ActiveState`, `SubState`, `MainPID`,
  `Result`); `manager_log` reads the unit's journal since a time with
  `journalctl -u`.
- Every file it writes, the binary copy included, is listed in
  `/etc/qconvoy/service-files`; `remove` runs `systemctl disable --now` and
  deletes those.

## Hidden prompt

`read_hidden` reads at most 4096 bytes from `/dev/tty` or `CONIN$` with echo
off and restores the terminal mode on every return. Every buffer that held the
line is zeroized, and the returned `Zeroizing<String>` is zeroized on drop. It
returns `Ok(None)` when the process has no terminal. On Unix it reads without
blocking, waits up to 50 ms between reads, and returns `Interrupted` once the
caller's cancel check is true; where `poll` reports `POLLNVAL` for the
terminal, the wait is a 50 ms sleep. On
Windows the console read blocks until Enter; the check runs before and after
it.

## Key-file ACLs

`windows_acl::readable_by_others` reads the DACL of an open handle
(`GetSecurityInfo`) and reports whether an access-allowed ACE that applies to
the file grants read access to anyone but the owner, the Owner Rights SID,
SYSTEM or Administrators. A missing DACL counts as readable.
The process's own account counts as trusted too: the receive service's
virtual account reads a key it does not own.
`windows_acl::restrict_to_owner` sets the protected DACL `D:P(A;;FA;;;OW)`,
full access for the owner only. `qconvoy-core` applies it to a new key file
before writing the key.

## Testing

The stop paths are tested through the `qconvoy` binary in
`crates/qconvoy-cli/tests/stop.rs`. `tests/stop_listener.rs` checks one
listener per process, a request, a wake and a timeout (Unix), the
`request_stop` refusals and each event's name. The `ConsoleChild`
command-line quoting has a unit test.

`service/linux/tests.rs` installs and removes the Linux service in a
temporary root with a recording `Ops`: a tarball install (unit, account and
state files, binary copy, modes and owners, command order), a package
install with a drop-in naming only another landing directory and staging
inside it, refused landing and staging paths leaving nothing behind, and the
`systemctl show` and `journalctl` calls. CI's bundle job runs the Windows service
(`check-service.ps1`) and the Linux one (`check-linux-packages.sh`) on the
real service managers.

`tests/prompt_pty.rs` (Linux and macOS) runs `read_hidden` in a child process
whose controlling terminal is a pseudo-terminal: echo is off
while it waits and restored after, the typed key is not echoed, Ctrl+D ends the read, a line that
is not UTF-8 or longer than 4096 bytes is `InvalidData`, a cancel is
`Interrupted`, and a process with no terminal gets `Ok(None)`. Each wait in a
case fails after 20 s, and a watchdog aborts the binary with the case's name
after 60 s. Each `dump` module has a test that calls
`disable` and reads the setting back: `getrlimit` and `PR_GET_DUMPABLE` on
Linux, `getrlimit` elsewhere on Unix, `GetErrorMode` on Windows. The `file`
unit tests refuse a FIFO (Unix) or a named pipe (Windows) without a writer
inside 2 s, and a directory, a device and, on Unix, a socket. The Windows
modules compile only on Windows and are checked by the Windows CI jobs.
