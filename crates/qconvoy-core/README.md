# qconvoy-core

`qconvoy-core` runs QConvoy protocol version 1 over TCP: the receiver (accept
loop, sessions, staging, landing, records), the sender (connections, chunk
reads, resume, retries, the outbox of pending ids), the configuration file, key
files and the worker threads. `qconvoy-proto` supplies the frames and the
session state machines; `PROTOCOL.md` is the specification.

The crate has no GUI dependency and no `unsafe` (`#![forbid(unsafe_code)]`).
It calls `qconvoy-sys` to open source and staging files without following a
link and for the no-replace rename, and on Windows for key-file ACLs, file
identity, write-through renames and the directory flush.

---

## Map

| Module | Responsibility |
|---|---|
| `receiver` | `Receiver::bind` and `start`: directories, recovery and pruning at bind, then the landing and accept threads |
| `receiver::accept` | The accept thread: the allow list, admission through `Gate`, the connection and handshake caps, one `session-N` thread per admitted connection, hourly pruning |
| `receiver::admission` | `Gate`, owned by the accept thread: the connections awaiting their first flight, the admission block check, the replay cache |
| `receiver::session` | One connection: drives `ReceiverSession` and carries out its actions |
| `receiver::lookup` | The records an `OFFER` is resolved against, read in the reverse order of the landing thread's writes |
| `receiver::claim` | The claim of an offered id before its offer is resolved, and the second read under it |
| `receiver::handshakes` | The handshake caps, the cause of a failed handshake, the WARN rate limits |
| `receiver::describe` | The cause in a not-admitted or failed-handshake line: a phrase from the receiver's side, then the reason name in parentheses (`the sender holds a different key (AUTH_FAILED)`) |
| `receiver::stoplog` | The INFO line for each session a stop ends |
| `receiver::registry` | Which session owns each id in flight, and its open staging file |
| `allow` | `AllowList`: IPv4 and IPv6 addresses and prefixes, matched against a peer's canonical address (an IPv4-mapped peer matches its IPv4 entries); empty admits every address; an IPv6 prefix with host bits set that covers the IPv4-mapped range (`::ffff:192.0.2.0/24`) is an error; at most 1024 entries; an entry that does not parse in the configuration file sets `Loaded::bad_allow` |
| `staging` | `Staging`: chunk writes, the incremental hash, `prefix_intact`; `staging::sync` runs the sync every 2048 chunks and the resume record update on the file's sync thread |
| `landing` | The landing thread: the landing record, placement, the landed record, crash recovery, the retry of a placed landing left unrecorded |
| `placement` | `Placement::place`, create-only; `probe` chooses the mode and checks directory sync |
| `records` | Landed records in an append-only log per id hour with an on-disk hash index (`records::landed`, `index`, `scan`, `entry`); resume and landing records, one checked text file per id; pruning |
| `sender` | `send`: items over N sessions, retry with backoff, outcomes and events |
| `sender::link` | `Link`: one connection, `deliver` of one file, the second-read prefix hash |
| `sender::describe` | Operator text for a session end, a refusal and a failed attempt: a phrase, then the reason name in parentheses (`the file is larger than the receiver accepts (TOO_LARGE)`); a session end that repeats the attempt's reason is left out |
| `sender::window` | `RetryWindow`: how long one file is retried without progress ([Sender retry window](#sender-retry-window)) |
| `sender::verify` | The end-of-file and stamp check before `DIGEST`, the source hash compared with the `ACK` hash |
| `sender::outbox` | Pending message ids by source path and stamp, and the landed mark until the source is removed, kept across sender restarts |
| `sender::collect` | The files a send names: files as given, folders walked without following links, up to a cap; `default_outbox`, one outbox per peer |
| `wire` | `Conn`: tick-bounded reads, the 2-byte framing, the lingering close after a write |
| `workers`, `cancel` | `Workers`, `CancelToken`, `BusyGuard` |
| `clock` | Wall-clock milliseconds, fresh message ids and nonces, `random_key` |
| `config` | The TOML file, loaded for a receiver or for another command; `load_file`, with its `.invalid` handling, and `save_file` for any settings file |
| `settings` | The settings directory (explicit, portable, per user) and stored-path resolution |
| `keyfile` | Key file, environment variable, prompt; key file writing |
| `escape` | Escaping of peer-supplied text for logs and screens |
| `oplog` | The INFO lines for a transfer's start and resume, on both sides |
| `logfile` | Log lines, the appended log file with its roll at 10 MiB, the owner-only log directory and the 7-day prune, for the CLI and the GUI programs |
| `source` | `FileId` and `Stamp`; opening a source file only while it is the file chosen, and removing it only while it matches the stamp sent |
| `durable` | File creation (every file the crate creates), owner-only directories, atomic replace, rename, no-replace rename and remove with the held-file retry, directory sync, capped reads |
| `platform` | Directory sync, rename, no-replace rename and remove, key-file permission check, private file and directory creation, the staging file open, the log file, positional reads and writes, opening without following a link, file identity, the per-user settings directory, the connect-error hint, per platform |
| `fuzzing` | Fuzz target bodies for records and the settings file; test and fuzz builds only |

## Threads

`Workers` creates every thread:

- A task receives the owner's `CancelToken`.
- `Workers::close` refuses new tasks, cancels the token and waits for every
  task at once inside one bound.
- A task enters the live set before the closed flag is checked, so a task
  started during `close` is refused or waited on, never missed.
- A task's exit guard removes it from the live set on every exit path; a
  panic is recorded by name (`take_panicked`).
- Each new task's thread joins every finished thread before it runs the
  task: an unjoined thread keeps its stack mapped, and a receiver or a
  `send --watch` starts threads per file. `Workers::spawn` never joins: a
  finished thread can still be exiting in the OS, and on a loaded Windows
  runner that join measured 100 ms on the UI thread.

| Thread | Count | Waits on |
|---|---|---|
| `accept` | 1 | the socket, polled each 50 ms tick (10 ms while a connection awaits its first flight), and the cancel token |
| `session-N` | one per admitted connection | its socket (one tick per read), its id's registry slot, the previous staging sync; during a landing, the landing thread's reply (one tick per wait) with a non-blocking socket read |
| `staging-sync` | one per open staging file | its sync requests; ends when the staging file closes, and the close waits for it |
| `landing` | 1 | the job queue for up to 2 s, then retries placed landings left unrecorded; ends when every job sender is dropped |
| `send-N` | `SenderSettings::sessions` | its socket and the backoff wait |
| `prefix-hash` | one per resumed transfer | the source file |

A session thread blocks at most one tick on its socket or the landing
reply, so it notices cancellation, displacement and its deadline within 50 ms,
and sends `ACK` or `NAK` as soon as the landing thread replies. Writes block
for at most the 60 s blocked-write deadline.

Hashing and syncing on the session thread:

- Chunks are hashed as they arrive.
- For a resumed transfer, `Staging::catch_up` hashes the staged prefix back
  from the file in 8 MiB slices between reads; new chunks are hashed from the
  file until the catch-up reaches them.
- After `DIGEST` the session thread finishes the catch-up, compares the hash,
  waits for the sync in flight and syncs the staging file; the landing thread
  then places the file and records the id. Only placement is serialized
  across sessions.
- Every 2048 chunks the session thread hands the written chunk count to the
  file's `staging-sync` thread, which runs `sync_data` and then writes the
  resume record. At most one sync is in flight; the next request waits.
- A failed sync fails the next chunk write or tick with `STAGING_FAILED`.
- Closing a staging file waits for its sync in flight, so a displaced
  session's record write cannot follow the new session's `Staging::begin`.

## Displacement

`Registry` holds one slot per id in flight: the owning session, a landing flag
and the open `Staging`. A session writes its staging file only while it owns
the slot, under the slot lock. An offer that begins a transfer claims the
slot before it is resolved (`receiver::claim`): the claim makes the new
session the owner and closes the old staging file under that lock, so the
displaced session has stopped writing before the new session sends `ACCEPT`.
The displaced session sees the change on its next tick or write and ends with
`ERROR` `DISPLACED`. A slot that is landing is never claimed, displaced or
discarded: the offer is answered `IN_PROGRESS` and the landing keeps its
staging file. `Registry::discard` removes staged data only for the slot's
owner and does nothing for an id with no slot, so a late discard from a
displaced session leaves the id's staging file and resume record in place; a
session discards data that failed its hash before it releases the slot. The
slot lock is held across staging I/O, an exception
to "no lock across I/O"; the `receiver::registry` module doc lists the
operations it covers and the lock order.

## Placement

The landing thread places a file with a create-only operation chosen at
`Receiver::bind` by `placement::probe`. Both modes fail with `AlreadyExists`
on an existing landed name, and the landing thread tries the next candidate.

| Mode | Used when | Operation | Names after a crash |
|---|---|---|---|
| `Rename` | the no-replace rename works between the two directories and refuses an existing target | `qconvoy_sys::file::rename_no_replace`: Linux `renameat2(RENAME_NOREPLACE)`, macOS `renameatx_np(RENAME_EXCL)`, Windows `MoveFileExW(MOVEFILE_WRITE_THROUGH)` without `MOVEFILE_REPLACE_EXISTING` | the staging name or the landed name |
| `Link` | that rename is `Unsupported` (`EINVAL`, `ENOSYS`, `EOPNOTSUPP`, `ENOTSUP`; Windows `ERROR_INVALID_FUNCTION`, `ERROR_NOT_SUPPORTED`) or replaced the probe's target, and a hard link works | `hard_link(staging, landed)`, then remove the staging name | both, between the two calls |

- `probe` then syncs the landing, staging and record directories and logs the
  mode at INFO.
- `Receiver::bind` fails when neither operation works (different file systems,
  or neither call supported) or a directory sync fails.
- A `placement` test asserts `Rename` on each test platform's temp directory.
  Other file systems are assumed: `Rename` on ext4, xfs, btrfs, APFS and NTFS;
  `Link` on NFS, whose client rejects `RENAME_NOREPLACE`.
- Before placement the landing thread compares the staging file with the
  identity (Unix: device and inode; Windows: volume serial number and file id)
  and length `Staging::sync_all` took after the hash check. On a difference it
  logs an error, keeps the staged data and answers `NAK` `LANDING_FAILED`,
  which the sender retries as a resume. Recovery at startup places without the
  check.
- Once the file is under its landed name, a failure to remove the staging name
  is logged and the landing completes; it is never repeated under another
  name.

## Records

The receiver keeps its records under `<staging>/records/`:

- a resume record per id from `Begin` until the file lands or its staged
  data is discarded;
- a landing record per id from the hash check until the landed record is
  written;
- landed records in an append-only log per id hour with an on-disk hash
  index, pruned 7 days after the hour's last landing.

Their formats and lifetimes, the index, offer lookup, the staging directory
lock, crash recovery and the intact prefix check are in
[docs/records.md](docs/records.md).

## Admission

The accept thread admits a connection before it counts the connection or
starts a thread for it ([`PROTOCOL.md` Admission
block](../../PROTOCOL.md#admission-block)). A connection from outside a
non-empty `ReceiverSettings::allow` is closed first, with no reply, before
the pending list or any count, and logged as a failed admission.
`receiver::admission::Gate` sets each accepted socket nonblocking, since Linux
does not pass the listener's mode to an accepted socket, and reads the 40-byte
first flight:

- A connection whose 40 bytes have not arrived waits in the pending list, read
  every 10 ms, until they arrive or the 2 s first-flight deadline closes it
  with no reply. The list holds `MAX_PENDING` (256); a new connection at the
  bound closes the oldest.
- A complete flight is checked by `AdmissionKey::check`, then its tag against
  the replay cache, which keeps each admitted tag until the block's time plus
  10 minutes. At `MAX_REPLAY` (65,536) tags the cache drops expired ones; if
  none has expired, the connection closes with no reply.
- A refused flight gets its refusing receiver preamble in one nonblocking
  write, then a write-side shutdown and close. The accept thread never waits
  on a peer.
- An admitted connection meets the connection and handshake caps, then gets a
  `session-N` thread with its sender preamble and accept time. The 10 s
  handshake deadline runs from accept.

`Link::connect` writes the preamble and the admission block, timed by the
sender's clock, in one write. `Conn::finish` waits up to 1 s for the peer's
end of stream only after the connection wrote something.

## Shutdown

`Workers::close(bound)` cancels the token. Then:

1. The accept loop exits and closes the listening socket, and drops its landing
   job sender.
2. Each session thread in `RECEIVING`, `AWAITING_DIGEST` or `IDLE` sends
   `ERROR` `SHUTTING_DOWN` and retains its staged data. A session waiting on
   the landing thread waits for the outcome, sends `ACK` or `NAK`, then
   `SHUTTING_DOWN`. Before `SHUTTING_DOWN`, an authenticated session logs
   one INFO line (`receiver::stoplog`): the peer address, the files landed in
   that session, and the id mid-transfer or `idle`.
3. The landing thread lands every queued job and exits when the last session
   has dropped its job sender.
4. A sender before `DIGEST` sends `ABORT` with retain and reports
   `ItemOutcome::Canceled`; after `DIGEST` it closes and reports
   `ItemOutcome::Unknown`. Both keep the id in the outbox.

`close` returns `StillRunning` with the thread names when the bound expires.
Staging files close when their `Staging` drops; every confirmed chunk is
already synced.

## Caller contracts

- Keep the staging directory on the landing directory's file system;
  `Receiver::bind` refuses otherwise. The default is `<landing>.staging` beside
  the landing directory.
- Build each `Item` with `Item::new`, which records the file's identity
  (`source::FileId`) without following a link. Every open of the source
  (`Link::deliver`, the second read of a resume) checks that identity:

  | Source at open | Result |
  |---|---|
  | a link, a non-regular file or another file | `ItemOutcome::Failed`, nothing offered |
  | not found or access denied (`source::is_denied_or_missing`) | `ItemOutcome::Failed`, nothing offered |
  | a sharing or lock violation (Windows), or changed during a transfer | retried |

- `Link::deliver` takes the source's `source::Stamp` (identity, size,
  modification time) from the open handle at `OFFER`. It sends `DIGEST` only
  when a read past the last chunk returns nothing and the stamp is unchanged;
  otherwise it sends `ABORT` with discard and returns `Attempt::SourceChanged`,
  retried. It reports a landing only when the `ACK` hash equals the `DIGEST`
  hash, or for "landed earlier" a hash of the open file read to the offered
  size; a difference is `Attempt::Conflict`, `ItemOutcome::Failed`, source
  kept.
- Remove a landed source only through `SenderSettings::remove_landed` or
  `source::remove_sent`: it renames the file to a hidden name beside it,
  checks the stamp sent there, then removes it, so a file changed after the
  send or renamed into the path during the check stays.
- Use the same `outbox_dir` across sender runs. Without one, ids live in
  memory only, and a restarted sender can land a file a second time after an
  unknown outcome. The outbox:
  - keeps one record per source path with the stamp of the file its id was
    minted for; a file at the path with another stamp gets a new id;
  - with `remove_landed`, marks the record landed until the removal succeeds,
    and a later send of the unchanged file removes it without sending;
  - removes the record without a directory sync after a final outcome; one
    left by a crash offers its id again, answered "landed earlier".
- Call `Workers::close` on every stop path, and only after it returns, remove
  the directories the threads use.
- Escape peer-supplied text with `escape::escape`, and a path another user
  may have named with `escape::path`, before it reaches a log or a screen.
  `escape::path` prints each separator as one character; a backslash inside
  a Unix file name is doubled. `ItemOutcome::Landed` names are escaped
  already.
- Show the item's path beside an `ItemOutcome::Failed`, `Unknown` or
  `SendEvent::Retrying` reason: the reason names the operation that failed
  (`open: <error>`) and omits the path. A `collect` error carries its own
  path: `<path>: <operation>: <error>`. `SendEvent::Retrying` `source` is
  true when reading the source failed, false for the connection or the
  receiver.
- Match a refusal on its reason name in parentheses, not on its phrase:
  `describe_refusal` gives `refused: <phrase> (<NAME>)`, and `unknown reason
  0x<code>` for a code version 1 does not define.
- Remove or rename a file another program may hold with `durable::remove` or
  `durable::rename`.
- `keyfile::load_key` takes the key file, then `QCONVOY_KEY`, then the prompt
  callback; the configuration file never holds a key. A key file, like every
  capped read, opens through `qconvoy_sys::file::open_regular`, so a FIFO,
  device or socket fails at once as "not a regular file". The permission
  warning reads the handle the key was read through. The bytes read, key text
  and `Psk` are zeroized on drop.
- `config::load_for_receiver` returns a malformed, over-1 MiB or unreadable
  file, and one with a section or setting not in `config::KNOWN`, as an error
  naming the file. A new setting goes in `KNOWN` too; a test compares the two.
- `config::load` returns the defaults with one warning for the caller to log,
  and ignores an unknown setting. When only `[receive]` `allow` does not
  parse, it returns the other values and sets `Loaded::bad_allow`, naming the
  entry.
- Neither renames the file. A receiver started after a rename would load the
  defaults, which admit every address.
- `config::load_file`, for the other settings files, renames a malformed or
  over-1 MiB file to `<name>.invalid` and returns the defaults with one
  warning. `config::save_file` refuses a text over 1 MiB and leaves the file
  as it was.
- `Receiver::bind` calls `on_received` on the landing thread with the landed
  record, its path and the sender's address; `peer` is `None` for a landing
  finished at start from its landing record.
- `clock::random_key` returns a `Zeroizing` array.
- `Receiver::transfers` returns a handle to the count of authenticated
  sessions; a GUI asks the user to confirm before stopping a receiver while
  it is above zero.
- `Receiver::watch_transfers`, set before `start`, is called on the session's
  thread with the new count when a session authenticates and takes a slot, and
  when one ends, a dropped connection included.

## Settings directory

`settings::resolve` chooses the directory holding `qconvoy.toml` and `logs/`:

| Mode | Chosen when | Directory |
|---|---|---|
| `Explicit` | `--settings <dir>` is given | that directory, a relative one against the working directory at startup |
| `Portable` | the binary's directory holds `portable.txt` or `qconvoy.toml` | the binary's directory |
| `PerUser` | otherwise | Linux `$XDG_CONFIG_HOME/qconvoy`, or `~/.config/qconvoy` when that is unset, empty or relative; macOS `~/Library/Application Support/QConvoy`; Windows `%APPDATA%\QConvoy` |

- A portable copy reads and writes nothing per user.
- `Settings::base` is the settings directory in explicit mode and the
  binary's directory otherwise.
- `Settings::resolve_path` resolves a relative value against the base, never
  the working directory.
- In explicit and portable mode, `Settings::store_path` writes a path whose
  real path is at or under the real base relative to it, `/`-separated, `.`
  for the base itself, so a moved settings or portable folder keeps working.
  Per-user mode writes paths as given.

## Socket options and free space

`wire::Conn::new` sets `TCP_NODELAY`, `SO_KEEPALIVE` with a 30 s idle time, a
10 s probe interval and 3 probes (through `socket2`), a 60 s write timeout
and the tick read timeout.

At `OFFER` the receiver passes the bytes available to this process on the
staging file system (`fs4::available_space`), so a file larger than the free
space is answered `NAK` `INSUFFICIENT_SPACE`. A failed query is logged and
allows any size; a full disk then fails as `STAGING_FAILED`.

## Held files on Windows

On Windows a rename or removal fails while another process (a scanner, an
indexer) holds the file. `durable::rename` and `durable::remove` retry such a
failure every 50 ms for up to 2 s; on Unix they try once. Every rename and
removal in the crate goes through them.

On Windows every rename, placement included, uses `MoveFileExW` with
`MOVEFILE_WRITE_THROUGH`, and directory sync is `FlushFileBuffers` on a handle
opened with `FILE_FLAG_BACKUP_SEMANTICS`. Their cost and whether the flush
persists the directory entries are not measured.

## Local Network hint on macOS

`Link::connect` appends `platform::connect_hint` to a failed connect's error,
which reaches the sender's retry reason, the CLI log and the Send row. For a
local-network address (private or link-local IPv4, link-local or unique local
IPv6, either mapped; not loopback) and the error `EHOSTUNREACH`, which macOS
returns for an app the user has not allowed, `Platform::local_connect_hint` on
macOS names System Settings > Privacy & Security > Local Network. Linux and
Windows give no hint.

## Bounds

| Resource | Bound |
|---|---|
| Socket read buffer | one maximal frame (64 KiB plus 2) plus one 64 KiB read, per connection |
| Connections awaiting the first flight | `MAX_PENDING` (256), each for at most 2 s, with no thread; the oldest is closed when a new one arrives at the bound |
| Replay cache | `MAX_REPLAY` (65,536) tags of 24 bytes plus hash table overhead; only blocks with a valid tag add one |
| Connections | `sessions` plus 8 admitted connections; one past that is closed at admission |
| Admitted connections in the handshake | `MAX_HANDSHAKES` (16, the default session limit, so every default session can reconnect at once) and `MAX_HANDSHAKES_PER_SOURCE` (4) per IPv4 address or IPv6 /64; an admitted connection past either is closed with no thread started. A session leaves both counts at authentication |
| WARN lines | admission and handshake failures together at most `FAILURE_WARNS` (10) a minute; `closed at accept` at most one a minute ([Failure WARN lines](#failure-warn-lines)) |
| Thread handles | `Workers` holds one per task running, plus those ended since the last task's thread started |
| Sessions | `ReceiverSettings::sessions` (default 16) authenticated sessions, in any state; one past it gets `ERROR` `TOO_MANY_SESSIONS` |
| Staged bytes | the free space at each `OFFER`, and `max_file_size` per file when set |
| Catch-up hashing | 8 MiB per call into one 256 KiB buffer |
| Sender reads | one chunk per frame; prefix hash through a 1 MiB buffer |
| Sender retries | `retry_for` without progress, backoff from 1 s doubling to 60 s ([Sender retry window](#sender-retry-window)) |
| Records, configuration, key files | read with a cap: resume and landing records 4 KiB, configuration 1 MiB, key files 4 KiB; a landed entry's `len` is checked against 81 to 336 before the entry is read |
| Landings placed and not recorded | retried every 2 s until recorded |
| Landed records | one per id landed in the last 7 days, at most `max_landed_records` (default 1,000,000); past it `NAK` `LANDED_RECORDS_FULL` for an id not landed, one WARN per run of refusals, until pruning removes records |
| Landed record disk use | 83 bytes plus the name (84 to 338 bytes); at the cap 84 to 338 MB of logs plus the 64 MiB index (computed); process memory does not grow with the records |

Pruning (at start and hourly) and the prefix hash check their cancel token per
log, per record or per read.

### Failure WARN lines

| Line | Causes |
|---|---|
| `<peer>: not admitted: <cause>` | `the sender holds a different key (AUTH_FAILED)`, `a copy of an earlier connection's first message (AUTH_FAILED)`, `<phrase> (CLOCK_SKEW)`, `<phrase> (VERSION_UNSUPPORTED)`, `not a QConvoy sender`, `the address is not in the allow list`, `the connection did not send its first message within 2 seconds`, `closed for a newer connection; 256 connections were already waiting to start`, `this receiver admitted 65536 connections in the last 10 minutes, as many as it checks for copies`, `connection closed` |
| `<peer>: handshake failed: <cause>` | the cleartext refusal sent as `<phrase> (<NAME>)` (`AUTH_FAILED`, `MALFORMED_FRAME`, `TIMEOUT`), else `refusal from the sender`, `handshake error` or `connection closed` |
| `<peer>: closed at accept: <limit>` | a connection or handshake limit |

After the minute one line counts the suppressed lines. A stop logs no failure
for the handshakes it ends.

### Sender retry window

The `retry_for` window restarts when an attempt resumes from a later chunk
than every earlier attempt. An attempt that sent data gets one more attempt
past the window, because only the next offer's reply shows whether the
receiver kept the data.

## Testing

`cargo test -p qconvoy-core` runs the unit tests and twelve integration suites
on loopback, with ephemeral ports and temp directories removed by `Drop`. An
integration test that holds a `tests/common` `watchdog` aborts the test
process with its name after 300 s (1 h in `tests/slow.rs`), so CI reports the
hung test.

| Suite | Guards |
|---|---|
| `tests/transfer.rs` | sizes around the chunk and sync boundaries, collisions, duplicates and `ID_CONFLICT`, the landed-record cap, a replaced source, wrong key, resume with no refused landing and no restart from chunk 0, `HASH_MISMATCH` then restart, displacement, staging failure with the prefix kept (Unix) |
| `tests/lifecycle.rs` | receiver stop mid-transfer and resume, the stop's INFO line, landing recovery reported with no sender, sender cancel and outbox reuse, a cancel after `DIGEST` with no outcome (unknown, not canceled), the staging directory lock |
| `tests/recovery.rs` | landing recovery from each state a crash and a consumer leave, and `IN_PROGRESS` until a placed landing is recorded |
| `tests/source_safety.rs` | removal of a landed source only when unchanged, a "landed earlier" conflict, a failed removal finished by the next run |
| `tests/refusals.rs` | refusals with and without retry, the `retry_for` bound, unreachable and wrong peers, damaged records, cancel during connect and retry wait, session-end text |
| `tests/allow.rs` | a connection from outside the allow list closed with no reply and no session, its WARN lines within the failure rate; one from inside it admitted |
| `tests/admission.rs` | `AUTH_FAILED`, replay and `CLOCK_SKEW` at admission, the 2 s first-flight close, keyed connects reaching `WELCOME` within 1 s during a flood (not on macOS) |
| `tests/limits.rs` | connection and handshake caps, the handshake deadline, the WARN rate limits, a landed name with no free suffix |
| `tests/sources.rs` | `collect` errors and cancel, `hash_file`, deleted, unreadable and locked (Windows) sources |
| `tests/sessions.rs` | the authenticated-session count and watcher after a clean end and a killed sender process |
| `tests/stress.rs` | receiver and sender stopped in random order and restarted until each file lands once; no thread, busy count, panic or (Linux) descriptor left |
| `tests/slow.rs` | ignored: a 3 GiB transfer with a cut halfway, and two deadline measurements |

Cases that hold connections from 127.0.0.2 and up do not run on macOS, which
configures 127.0.0.1 only. The staging-failure case makes the resume directory
read-only; it returns early when the process can still write there (root), and
is Unix-only because a read-only Windows directory still allows file creation.

`tests/common` supplies, one module per group:

- `proxy.rs`, a proxy that cuts the first connection after a byte count, and
  names its first failure in the assertion message;
- `silent.rs`, `Silent`, a fake receiver that runs the receiver session to
  `OFFER` or `DIGEST`, then holds the connection open or closes it without
  an outcome;
- `raw.rs`, `Raw`, a sender driven frame by frame;
- `rx.rs`, a receiver on an ephemeral port, and `Rx::probe`, its tasks and
  staged files logged every interval;
- `logs.rs`, `log_to_stderr`, every record at DEBUG with the elapsed time
  and thread name;
- `events.rs`, `Events`, the sender's events, and `assert_resumed_cleanly`,
  which fails a resume test whose sender retried after a refused landing or
  resent from chunk 0, either of which still lands the file;
- `files.rs` (temp directories, generated files) and `watchdog.rs` (aborts
  a hung test with its name).

`tests/stress.rs` prints its seed first. `QCONVOY_STRESS_SEED` replays a seed
and `QCONVOY_STRESS_ITERATIONS` sets the rounds: 3 in the gate, 40 in
`scripts/slow-tests.sh`.

Unit tests:

- `records`: entry round trip and check, torn and damaged logs, pruning, index
  growth checked against a map, a start above a lowered cap.
- `landing`: `Lander` under both placements, including a name created between
  check and placement and a staging file changed after verification.
- `placement`, `outbox`, `logfile`: the probe's choice, the landed mark, a
  failed roll.
- `durable`, `source`, `keyfile`: held files (Windows), link-safe opens, the
  owner-only key file.
- `receiver::lookup`: a test hook pauses a lookup between its reads while a
  landing ends; the offer must read as landed or in progress.
- `receiver::claim`: a test hook pauses between the lookup and the claim
  while another session's landing ends, answered "landed earlier" with one
  file landed, or starts, answered `IN_PROGRESS` with that landing intact.
  A discard for an id with no slot removes neither its staging file nor its
  resume record.

An ignored test measures the index rebuild from 1,000,000 entries:

```sh
cargo test --release -p qconvoy-core --lib rebuild_from_a_million -- --ignored --nocapture
```

Run the slow tests in release mode, as CI and `scripts/container.sh slow` do:

```sh
scripts/slow-tests.sh
cargo test --release -p qconvoy-core --test slow -- --ignored --nocapture --test-threads=1
```

The second command adds the measurements; `--test-threads=1` keeps them from
sharing the disk. Repeating a test is in
[docs/building.md](../../docs/building.md#repeating-a-test).
