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
| `windows_acl` | Windows | The key-file read check and the owner and change checks of a folder on an open handle, the owner-only DACL of a new key file, and the receive service's DACLs and account SID |
| `service` | Linux, Windows | `host()`: install, change, start and remove the receive service; Windows service mode (`dispatch`); `Unsupported` on macOS |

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
- `identity` (volume serial number and file id) and `link_count` of a handle.
- `sync_dir`: flushes a directory handle.
- `set_sparse`: fails on a file system without sparse files.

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

Two helpers serve tests: `request_stop` delivers a request to another process,
and `ConsoleChild` starts one on a Windows pseudoconsole that `close_console`
closes. The caller must read `output` to the end on its own thread, or the
console host blocks on a full pipe.

## Receive service

`service::host()` is the build's one `Host`. `qconvoy-cli` checks elevation
and builds the key and `qconvoy.toml`; the host writes them and registers the
service. `paths.rs` holds the path checks, tested on every platform:
`is_under` (strictly inside Program Files, case-blind) and `unit_path_ok` (a
path a unit file can name as one word).

### Windows

`windows.rs`, `windows_folder.rs`, `windows_path.rs`, `windows_place.rs`,
`windows_lock.rs`, `windows_change.rs`, `windows_scm.rs`, `windows_run.rs`,
`windows_exit.rs`, `windows_registry.rs`, `windows_rule.rs`, `windows_move.rs` and
`windows_image.rs`:

- `install` refuses a `qconvoy.exe` that is not under the `ProgramFilesDir`
  registry value. It creates `QConvoyReceive`: auto start, virtual account
  `NT SERVICE\QConvoyReceive`, command `"<exe>" service run --settings
  "<ProgramData>\QConvoy"`, an unrestricted service SID, a 20 s preshutdown
  time, and a restart after 5 s on the first two failures, nonzero exits
  included. A later step that fails deletes the service and the rule. Until
  the last step, the service's display name is "QConvoy Receive (installation
  not finished)".
- `windows_path::open` opens a landing or staging folder level by level through
  handles, and creates the missing levels. It refuses a link or junction at any
  level with an error that names the path without it; a volume mounted in a
  folder is accepted. A DACL change, its undo and the deletion of a folder that
  `install` created must use a handle from it, not the path.
- `windows_place::own` refuses a landing or staging folder that is the service
  folder or above it, and the root of a volume.
  - In the service folder it refuses a first level with one of the service's names,
    except `landing` and `landing.staging` themselves. `names::is_own` knows each
    constant of `names.rs`, and it with a `.` and more appended. Code that creates a
    file or folder there must take its name from a constant there.
  - It refuses a folder there that holds a settings or key file that Administrators
    or SYSTEM owns. A landed file of that name belongs to the service account and
    does not count.
  - Another folder there gets no access of its own: it inherits the service
    folder's permissions, as `landing` does.
  - It compares the volume serial numbers and file ids of the open folders, so
    case, 8.3 names, links and shares do not matter, and the text of a part that
    does not exist yet.
  - `check_landing` calls it for a new folder only, and refuses a staging folder as
    landing folder there: a service that already has a refused one keeps it, and its
    other settings can change.
- `windows_folder::pin` holds a file open in the service folder. Until it closes,
  no process can rename or delete the folder or one above it, so later calls
  can use its path. `lock` and `install` use it.
- `windows_folder::trusted` and `trusted_file` check the owner and the DACL
  through a handle. `pin` calls `trusted` before any other access to the service
  folder. `open_file` reads through the handle that `open_trusted` checked.

  | Folder or file | Refused when |
  |---|---|
  | Service folder | It is a link, a junction or another reparse point, or Administrators or SYSTEM does not own it |
  | Service folder, no service installed | Also when an account other than Administrators, SYSTEM and the service can change it |
  | Saved folder of a change | As the service folder, or when an account other than Administrators and SYSTEM can change it |
  | `qconvoy.toml`, `receive.key` | It is a reparse point or a folder, it has another hard link, Administrators or SYSTEM does not own it, or another account can change it. Files that version 0.1.0 wrote pass |

- `install` creates the folder and files below with their final DACL in one
  call. A file is written under `<name>.new` and renamed into place.

  | Object | Owner and DACL |
  |---|---|
  | Service folder | Owner Administrators, `D:P(D;;SD;;;<service SID>)(A;OICI;FA;;;BA)(A;OICI;<modify>;;;<service SID>)`: the service can change what is in the folder, and cannot delete or rename the folder. An existing one that `trusted` accepts gets both |
  | `qconvoy.toml`, `receive.key` | Owner Administrators, `D:P(A;;FA;;;BA)(A;;FR;;;<service SID>)`, read-only for the service |
  | `sender.key` | `D:P(A;;FA;;;BA)` |
  | Landing or staging folder outside the service folder | Keeps its DACL and gains an inherited modify ACE for the service |

- `lock` adds the deny ACE to the folder of an installed service that lacks it.
- `netsh advfirewall firewall`, run from the system folder, adds the inbound
  rule `QConvoyReceive`: TCP, the port, `program=` the binary and `service=`
  the service. Its environment holds only `SystemRoot` and `windir`, set to the
  folder Windows reports.
- `port_note` reads the rule from the registry, because the output of `netsh`
  is localized. It returns `None` when the rule covers the port, is missing or
  cannot be read.
- `remove` reads the service's `ImagePath` and refuses when it names another
  `qconvoy.exe`. It stops the service, waits up to 30 s for Stopped and 15 s
  for the process to exit, then deletes the service and the rule.
- `dispatch` passes the main thread to `StartServiceCtrlDispatcherW`. The
  service main reports start pending, runs the CLI's receiver, and reports
  stopped with its exit code through `windows_exit.rs`. The CLI reports
  running through `Status::running` once the receiver listens; until then the
  service accepts no control.
- `windows_exit.rs` maps the exit code to the pair Windows logs as event 7023
  or 7024. Windows looks up its own message for the number, so a small code
  must not be reported as it is: 2 would read "The system cannot find the file
  specified". A nonzero exit always gives a nonzero `dwWin32ExitCode`, which
  the restart actions need. `state` and `start` print QConvoy's code.

  | Exit code | `dwWin32ExitCode` | `dwServiceSpecificExitCode` | Event text |
  |---|---|---|---|
  | 0 | 0 | 0 | No error event |
  | 2 | `ERROR_BAD_CONFIGURATION` (1610) | 0 | 7023, "The configuration data for this product is corrupt. Contact your support personnel." |
  | Any other | `ERROR_SERVICE_SPECIFIC_ERROR` (1066) | `0x20000000` plus the code | 7024, `%%` and the number: Windows has no message for it |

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

- `folders.rs` creates these directories, and deletes the ones an undone change
  created, level by level through open handles, because the service account can
  replace a name in `/var/lib/qconvoy` or in its landing directory. A link in
  the path is followed only when it is in a directory that root owns and no
  group or other user can write. A link as the last name is refused.
- A landing directory outside `/var/lib/qconvoy` gets a drop-in
  `ReadWritePaths=<landing>`; `install` ends with `systemctl daemon-reload`.
- `staging` returns `<landing>.staging` for a landing directory under
  `/var/lib/qconvoy` and `<landing>/.qconvoy-staging` otherwise. `install`
  refuses any other staging directory, and a path with a `.` or `..`
  component. Under `ProtectSystem=strict` systemd bind-mounts each
  `ReadWritePaths=` entry separately, so a rename between two entries fails
  with `EXDEV` and the receiver's placement probe stops the unit.
- `state` reads `systemctl show`; `manager_log` reads the unit's journal.
- Every file `install` writes, the binary copy included, is listed in
  `/etc/qconvoy/service-files`; `remove` runs `systemctl disable --now` and
  deletes those.

### Changing an installed service

The `Change` steps edit the service in place. Neither platform deletes or
registers it again: the registration names the binary and the settings folder
only, so its account, start type and permissions stay. On Windows a move changes
the binary that it names.

`update` compares the program the service runs with the running `qconvoy`,
read through one open handle (`/proc/self/exe`), and `write_program` replaces
it. On Windows setup replaces a program in its place, and `update` returns only a
move: the service runs the `qconvoy.exe` of the folder that the caller passed to
`check_exe`, and the running one is under Program Files. `windows_move.rs` then
changes the path in the service's command and in its firewall rule, and nothing
else of the two.

| Linux service | The running `qconvoy` differs |
|---|---|
| `service-files` lists the copy `/usr/local/bin/qconvoy` | The copy is replaced |
| The unit in `/etc` names another program | The unit names the running one, which only root can change; any other is refused |
| The unit is a package's | Refused |

- `update` runs the old program as root for its version, by its path without
  links and only when root alone can change it and every folder above it. Else
  the version is unknown.
- The two refusals keep a `qconvoy.toml` from reaching a program that ignores
  one of its settings, such as `allow`.
- The unit, `sysusers.d`, `tmpfiles.d` and `landing.conf` files that
  `service-files` lists are replaced when they differ from this version's.

| Step | Changes | A crash after it leaves |
|---|---|---|
| `begin` | Creates the saved folder, `service-change` in the settings folder. Windows: turns the restart actions off | The old service, running |
| `folders` | Records the missing folders, then creates the landing and staging folders with the service's access | The old service, running, and the new folders |
| `hold` | Moves `qconvoy.toml` to the saved folder | The old process, running; the service cannot start again |
| `stop` | Ordered shutdown, waits for the process | No service running |
| `write_program` | Linux: hard-links the old program beside itself, renames the new one over it, replaces the unit files. Windows: a move only, records the old command in the mark `program`, then changes the command and the rule's program | No service running; either program |
| `write_key` | Moves both key files to the saved folder, writes the new ones | No service running |
| `register` | Windows: the firewall rule's port. Linux: the landing folder's drop-in and `service-files` | No service running |
| `commit` | Writes the new `qconvoy.toml` | The new service, stopped |
| `finish` | Windows: restores the restart actions. Linux: deletes the old program. Deletes the saved folder | The new service |

- `hold` must come before `write_key` and `commit` after `register`. A receiver
  without `qconvoy.toml` has no landing folder and exits before it binds, so no
  start at boot or by the service manager runs the old allow list with the new
  key or port.
- `write_program` must run between them, with each rename synced before the next
  step: an old program must not find a new `qconvoy.toml`.
- `hold` fails when the file does not hold the bytes the caller read.
- `restore` works from the saved folder and the program beside the new one, puts `qconvoy.toml` back last,
  and can run again after it failed.
- `restore` of a move keeps the new program when the old one is gone: an
  uninstaller has deleted it since then.
- A mark, a small file in the saved folder that says what to undo, is synced
  under `<name>.new` and renamed. `restore` returns an error for a damaged mark
  before it changes anything; `remove` still works.
- `pending` reports a change that a crash cut short. When only the saved folder
  has a `qconvoy.toml` that `trusted_file` accepts, the caller must `restore`;
  otherwise it must `finish`.
- On Windows the service account can create files in the settings folder. Read
  `qconvoy.toml` or a key there only from the file that `open_file` returns: the path
  can name another file after the check. `restore` and each write replace what has
  the file's name or its `.new` name, a folder included. On Linux only root can
  create a file there, and `open_file` accepts all.
- `finish` deletes the empty folders that the record names when the change had not
  reached `hold`, and keeps those of a complete one. The caller passes the
  folders of the installed service: one of these, or one above it, stays with its
  access, since an older version can have installed a service there after the
  crash. `None`, for settings that cannot be read, keeps every folder.
- `Host::install` records a new installation in the saved folder too, under the
  mark `new-install`, before the registration and the first folder. `finish`
  keeps a complete service, also one that another version installed since then,
  and undoes an unfinished one. The settings and keys stay.
  - Linux deletes the files the mark lists and the folders. The installation is
    complete once `service-files` is there. `/usr/local/bin/qconvoy` is deleted
    only when it is the file that the installation wrote (mark `copy`: inode,
    size and time) and does not run; a running one goes to the next `install`.
  - Windows deletes the registration, the firewall rule and the folders, and
    `installed` turns false. The installation is complete once the service has
    its final display name or the firewall rule is there.
- `restore` without an installed service, which `remove` of an older version
  leaves, puts back the settings and keys only.
- `clean` deletes `receive.key.new` and `sender.key.new`, which a crash during an
  installation or a change can leave. Call it before `pending`.
- `lock` keeps a second `service` command out until its result drops or the
  process ends. Call it before any other access to the settings folder, and
  read nothing from the folder unless `Lock::folder` is `Ok(true)`. The service
  account can open neither lock:
  - Linux: `flock` on `/run/qconvoy-service.lock`, mode 0600 root.
  - Windows: a mutex in a private namespace whose boundary holds the
    Administrators SID. It also pins the settings folder.
- Only administrators may read the saved folder: mode 0700 root, or DACL
  `D:P(A;OICI;FA;;;BA)` set when it is created. On Windows the service account
  can create entries in the settings folder, so `pending` checks the saved
  folder with `trusted`.

## Hidden prompt

`read_hidden` reads at most 4096 bytes from `/dev/tty` or `CONIN$` with echo
off and restores the terminal mode on every return. Every buffer that held the
line is zeroized, and the returned `Zeroizing<String>` is zeroized on drop. It
returns `Ok(None)` when the process has no terminal.

- Unix: returns `Interrupted` within 50 ms once the caller's cancel check is
  true.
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
| `tests/stop_listener.rs` | One listener per process, a request, a wake and a timeout (Unix) |
| `service/linux/tests.rs` | Installs and removal in a temporary root with a recording `Ops`: files, modes, owners, command order, refused paths leaving nothing behind |
| `tests/prompt_pty.rs` (Linux, macOS) | `read_hidden` on a pseudo-terminal: no echo of the key, echo restored, cancel, no terminal |
| `dump` module tests | `disable`, then the setting read back |
| `service/windows_image.rs` module tests (every platform) | The service's command with another program, and the record that undoes it |
| `service/windows_exit.rs` module tests (every platform) | Every exit code to Windows and back, and a code Windows set |
| `file` unit tests | A FIFO or named pipe, a directory, a device and a socket refused at once |

CI's bundle job runs the Windows service (`check-service.ps1`) and the Linux
one (`check-linux-packages.sh`) on the real service managers.
