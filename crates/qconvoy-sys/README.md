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
| `file` | Unix, Windows | `open_no_follow`: a source file opened without following a link; `open_regular`: a key or settings file opened only when regular; Windows `identity` (volume serial number and file id) |
| `env` | Linux | `set_alone`: an environment variable set only while the process runs one thread (`/proc/self/task`); `Unsupported` elsewhere |
| `windows_acl` | Windows | The key-file read check on an open handle and the owner-only DACL of a new key file |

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
`FileIdInfo` from the handle.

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
`windows_acl::restrict_to_owner` sets the protected DACL `D:P(A;;FA;;;OW)`,
full access for the owner only. `qconvoy-core` applies it to a new key file
before writing the key.

## Testing

The stop paths are tested through the `qconvoy` binary in
`crates/qconvoy-cli/tests/stop.rs`. `tests/stop_listener.rs` checks one
listener per process, a request, a wake and a timeout (Unix), the
`request_stop` refusals and each event's name. The `ConsoleChild`
command-line quoting has a unit test.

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
