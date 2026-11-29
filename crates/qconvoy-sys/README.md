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
| `file` | Unix, Windows | `open_no_follow`: a source file opened without following a link; Windows `identity` (volume serial number and file id) |
| `windows_acl` | Windows | The key-file read check on an open handle and the owner-only DACL of a new key file |

The Unix modules use `signal-hook` and `rustix` and contain no `unsafe`.

## Source files

`file::open_no_follow` opens a path for reading and returns `InvalidInput` when
it is a symbolic link or another reparse point. Unix opens with `O_NOFOLLOW`
and `O_NONBLOCK`, so a FIFO put in the file's place does not block the open.
Windows opens with `FILE_FLAG_OPEN_REPARSE_POINT` and rejects a handle whose
attributes include `FILE_ATTRIBUTE_REPARSE_POINT`. `file::identity` reads
`FileIdInfo` from the handle.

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
once the ordered shutdown is done; dropping the listener also does.

`request_stop` delivers a request to another process for tests: a signal on
Unix, CTRL_BREAK on Windows to a process started in a new process group on the
same console.

## Hidden prompt

`read_hidden` reads at most 4096 bytes from `/dev/tty` or `CONIN$` with echo
off and restores the terminal mode on every return. Every buffer that held the
line is zeroized, and the returned `Zeroizing<String>` is zeroized on drop. It
returns `Ok(None)` when the process has no terminal. On Unix it polls every
50 ms and returns `Interrupted` once the caller's cancel check is true. On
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
`crates/qconvoy-cli/tests/stop.rs`. The Windows modules compile only on Windows
and are checked by the Windows CI jobs.
