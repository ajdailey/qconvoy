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
| `receiver` | `Receiver::bind` and `start`: directories, recovery, pruning, the accept loop, connection, handshake and session limits |
| `receiver::admission` | `Gate`, owned by the accept thread: the connections awaiting their first flight, the admission block check, the replay cache |
| `receiver::session` | One connection: drives `ReceiverSession` and carries out its actions |
| `receiver::lookup` | The records an `OFFER` is resolved against, read in the reverse order of the landing thread's writes |
| `receiver::handshakes` | The handshake caps, the cause of a failed handshake, the WARN rate limits |
| `receiver::stoplog` | The INFO line for each session a stop ends |
| `receiver::registry` | Which session owns each id in flight, and its open staging file |
| `staging` | `Staging`: chunk writes, the incremental hash, `prefix_intact`; `staging::sync` runs the sync every 2048 chunks and the resume record update on the file's sync thread |
| `landing` | The landing thread: the landing record, placement, the landed record, crash recovery, the retry of a placed landing left unrecorded |
| `placement` | `Placement::place`, create-only; `probe` chooses the mode and checks directory sync |
| `records` | Landed records in an append-only log per id hour with an on-disk hash index (`records::landed`, `index`, `scan`, `entry`); resume and landing records, one checked text file per id; pruning |
| `sender` | `send`: items over N sessions, retry with backoff, outcomes and events |
| `sender::link` | `Link`: one connection, `deliver` of one file, the second-read prefix hash |
| `sender::verify` | The end-of-file and stamp check before `DIGEST`, the source hash compared with the `ACK` hash |
| `sender::outbox` | Pending message ids by source path and stamp, and the landed mark until the source is removed, kept across sender restarts |
| `sender::collect` | The files a send names: files as given, folders walked without following links, up to a cap; `default_outbox`, one outbox per peer |
| `wire` | `Conn`: tick-bounded reads, the 2-byte framing, the lingering close after a write |
| `workers`, `cancel` | `Workers`, `CancelToken`, `BusyGuard` |
| `config` | The TOML file and its `.invalid` handling; `load_file` and `save_file` for any settings file |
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

`Workers` creates every thread. A task receives the owner's `CancelToken`;
`Workers::close` refuses new tasks, cancels the token and waits for every task
at once inside one bound. A task enters the live set before the closed flag is
checked, so a task started during `close` is refused or waited on, never
missed. A task's exit guard removes it from the live set on every exit path,
and a panic is recorded by name (`take_panicked`). `Workers::spawn` joins every
thread that has finished: an unjoined thread keeps its stack mapped, and a
receiver or a `send --watch` starts threads for each file.

| Thread | Count | Waits on |
|---|---|---|
| `accept` | 1 | the socket, polled each 50 ms tick, or each 10 ms while a connection awaits its first flight, and the cancel token |
| `session-N` | one per admitted connection | its socket (one tick per read), the registry slot of its id, the previous staging sync when the next is due; during a landing, the reply of the landing thread (one tick per wait) with a non-blocking socket read |
| `staging-sync` | one per open staging file | its sync requests; it ends when the staging file closes, and the close waits for it |
| `landing` | 1 | the job queue for up to 2 s, then retries the placed landings left unrecorded; it ends when every job sender is dropped |
| `send-N` | `SenderSettings::sessions` | its socket and the backoff wait |
| `prefix-hash` | one per resumed transfer | the source file |

A session thread never blocks for longer than one tick on its socket or on the
landing reply, so it notices cancellation, displacement and its deadline within
50 ms, and sends `ACK` or `NAK` as soon as the landing thread replies. Writes
block for at most the 60 s blocked-write deadline.

The receiver session thread hashes chunks as they arrive. For a resumed
transfer it hashes the staged prefix back from the file in 8 MiB slices between
reads (`Staging::catch_up`), and new chunks are hashed from the file until the
catch-up reaches them. After `DIGEST` the session thread finishes any remaining
catch-up, compares the hash, waits for the sync in flight and syncs the staging
file; the landing thread then places the file and records the id. Hashing and
the final sync run in parallel across sessions; only placement is serialized.

Every 2048 chunks the session thread hands the written chunk count to the
staging file's `staging-sync` thread and keeps reading its socket. That thread
runs `sync_data`, then writes the resume record with the count. At most one
sync is in flight: the next request waits for the previous one. A failed sync
fails the next chunk write or the next tick with `STAGING_FAILED`. Closing a
staging file waits for its sync in flight, so a displaced session's record write
cannot follow the new session's `Staging::begin`.

## Displacement

`Registry` holds one slot per id in flight: the owning session, a landing flag
and the open `Staging`. A session writes its staging file only while it owns
the slot, under the slot lock. `Action::Displace` makes the new session the
owner and closes the old staging file under that lock, so the displaced session
has stopped writing before the new session sends `ACCEPT`. The displaced
session sees the ownership change on its next tick or write and ends with
`ERROR` `DISPLACED`. The slot lock is held across staging writes, a recorded
exception to no lock across I/O; `receiver::registry` states it and the lock
order.

## Placement

The landing thread places a file with a create-only operation chosen at
`Receiver::bind` by `placement::probe`. Both modes fail with `AlreadyExists`
on an existing landed name, and the landing thread tries the next candidate.

| Mode | Used when | Operation | Names after a crash |
|---|---|---|---|
| `Rename` | the no-replace rename works between the two directories and refuses an existing target | `qconvoy_sys::file::rename_no_replace`: Linux `renameat2(RENAME_NOREPLACE)`, macOS `renameatx_np(RENAME_EXCL)`, Windows `MoveFileExW(MOVEFILE_WRITE_THROUGH)` without `MOVEFILE_REPLACE_EXISTING` | the staging name or the landed name |
| `Link` | that rename is `Unsupported` (`EINVAL`, `ENOSYS`, `EOPNOTSUPP`, `ENOTSUP`; Windows `ERROR_INVALID_FUNCTION`, `ERROR_NOT_SUPPORTED`) or replaced the probe's target, and a hard link works | `hard_link(staging, landed)`, then remove the staging name | both, between the two calls |

`probe` then syncs the landing, staging and record directories and logs the
mode at INFO. `Receiver::bind` fails when neither operation works (the two
directories on different file systems, or a file system with neither call) or
a directory sync fails. A `placement` test asserts `Rename` on the temp
directory of each test platform. Other file systems are assumed: `Rename` on
ext4, xfs, btrfs, APFS and NTFS, `Link` on NFS, whose client rejects
`RENAME_NOREPLACE`.

Before placement the landing thread compares the staging file with the
identity (Unix: device and inode; Windows: volume serial number and file id)
and length `Staging::sync_all` took after the hash check. On a difference it
logs an error, keeps the staged data and answers `NAK` `LANDING_FAILED`, which
the sender retries as a resume; recovery at startup places without the check.

Once the file is under its landed name, a failure to remove the staging name is
logged and the landing completes; it is never repeated under another name.

## Records

Records live under `<staging>/records/`: the landed logs in `landed/`,
`resume/<id>`, `landing/<id>` and the index `landed-<random>.index`. Staging
files are `<staging>/<id>.part`. A resume or landing record is UTF-8 text: a
header line `qconvoy-record-v2 <kind>`, `key=value` lines and a `check=` line
with the BLAKE3 hash of the bytes before it.

| Record | Written | Removed |
|---|---|---|
| resume | at `Begin`, then after each sync of the staging file (every 2048 chunks and after the last) | on landing (no directory sync), `ABORT` discard, `HASH_MISMATCH`, a size change, or pruning after the advertised resume retention since the last chunk |
| landing | after the hash check and the final sync, before placement: id, size, chosen name, offered base name, hash, staging identity and length | after the landed record (no directory sync); at once when the landing fails before placement |
| landed | after placement and the landing directory sync: an entry appended to the log of the id's hour and synced (the directory too when the log is new): id, size, landed name, hash, landing time | by pruning, a whole log at a time, once its hour ended and its latest landing time passed more than 7 days ago |

### Landed logs

`records::landed` appends each landed record to
`landed/<hour>.<generation>.log`, where `<hour>` is the id's timestamp divided
by one hour and `<generation>` is 0 unless a damaged log of that hour exists.
An entry is 83 bytes plus the landed name: `len`, version, id, size, landing
time, file hash, name, and the first 16 bytes of the BLAKE3 hash of the bytes
before it (`records::entry`). Only the landing thread appends.

The index maps an id to its log, offset and length: linear probing over
32-byte slots. `Records::open` creates it with twice `max_landed_records` in
slots, rounded up to a power of two (2,097,152 slots, 64 MiB at the default
1,000,000), as a sparse file. An insert that would fill more than half the
slots doubles the index by rewriting it under the index lock, which blocks
every lookup for the rewrite; only more ids than the cap reach it, from logs
kept under a higher cap or from landings accepted together just under the cap.
`Records::open` fills the index from the logs in batches of 65,536 entries,
reading and writing each 4 KiB block a batch touches once: a start with
1,000,000 records takes 1.5 s on ext4 (measured). The index is never synced
and never read at start, so a crash or a restore cannot leave it stale.
A slot's position is a BLAKE3 hash of the id keyed with bytes drawn at open, so
ids a peer chooses do not build long probe runs. A lookup reads one or two
4 KiB index blocks, then the entry; an id not landed reads no log. Process
memory holds one summary per log and per damaged hour, not per record. The
index file is removed when its store drops, and pruning removes index files
other stores left.

Two locks are held across I/O, as exceptions to no lock across I/O: the log
lock across an append and its sync, taken only by the landing thread and
pruning, and the index lock across index block reads and slot writes, whose
read side a lookup takes. Lock order: logs, then index.

`Records::open` does not change a log; `Receiver::bind` opens the records only
after it takes the staging lock. Another process reads a landed record with
`records::landed_in`, which scans the id's hour without an index.

A receiver ignores the one-file landed records (`landed/<id>`) of earlier
builds, and pruning removes them: an id an earlier build landed lands again
when re-offered within 7 days.

### Offer lookup

The landing thread writes the landed record, removes the id's registry slot,
then removes its landing record. `receiver::lookup` reads in the reverse
order: the registry and the landing record, then the landed record, then the
resume record. A re-offer that finds no slot and no landing record then finds
the landed record of a landing that ended between its reads, so it is
answered "landed earlier" or `IN_PROGRESS` and never lands twice.

### Staging directory lock

Records stay in the staging directory in every settings mode, so they follow
the staged data, and two receivers on one landing directory with one staging
directory would share them. `Receiver::bind` takes an exclusive lock on
`<staging>/records/lock` (`File::try_lock`) and fails when another receiver
holds it. The landing thread releases the lock when it ends. Two receivers on
one landing directory need two staging directories; each then keeps its own
landed records, so duplicate detection does not span them.

### Crash behavior

`durable::write_atomic` writes resume and landing records: it removes a stale
`<record>.tmp`, creates it with `create_new`, so a link planted under that
name is not followed, writes and syncs it, renames it over the record and
syncs the directory. A crash leaves the previous record or the new one. A torn
`.tmp` file is ignored and removed by pruning.

`Records::open` scans every landed log and checks every entry:

| Log at start | Effect |
|---|---|
| bytes that are no entry after the last valid entry | an append cut short: WARN. The landing record is still there, so recovery appends the entry again; the next append first truncates the log to its last valid entry |
| bytes that are no entry before a valid entry, or an entry of another hour | damaged: ERROR at each start, the log kept unchanged; appends for its hour go to the next generation; an offer of an id of that hour with no entry is answered `NAK` `ID_CONFLICT` until pruning deletes the log |

The logs assume a device does not damage bytes outside a write on power loss.
An append rewrites the sector holding the end of the previous entry; a device
that tears that sector damages the previous entry, which the next start reads
as an append cut short, and that id can land again. QConvoy does not detect
this.

`durable::remove` syncs the directory after a removal; `remove_unsynced` does
not. The resume and landing records of a landed id are removed without the
sync, so a crash can leave either. Recovery removes a landing record left
this way, with the resume record; a resume record alone stays until pruning.
An offer of the id is answered from the landed record first.

| Record fails its check or parse | Effect |
|---|---|
| resume | discarded with its staging file; the next offer starts from chunk 0 |
| landed entry the index points to | kept; every offer of the id is answered `NAK` `ID_CONFLICT`, so the id never lands twice |
| landing | kept and logged as an error at each start; its id is answered `IN_PROGRESS` until the record is removed |

While a landing record exists without a landed record, an offer of the id is
answered `NAK` `IN_PROGRESS`, so a landing that failed after placement never
restarts the transfer. `Receiver::bind` finishes interrupted landings from
their landing records before it accepts a connection:

| Found at start | Action |
|---|---|
| landed record present | remove the staging file and the records left behind |
| staging file absent | placement happened: sync, write the landed record, whether or not the landed file is still there |
| staging file differs from the recorded identity or length | discard it and the records; nothing lands |
| staging file is the file under the chosen name (Unix: device and inode; Windows: volume serial number and file id) | a hard link made before the staging name was removed: sync, write the landed record |
| staging file has more than one hard link | a hard link made before the staging name was removed, since renamed by a consumer: sync, write the landed record |
| staging file present, chosen name absent or another file | place it under the first free candidate of the offered base name |

Under `Link`, a crash between the hard link and the staging removal followed
by a consumer deleting the landed file, or moving it to another file system,
leaves the files of a crash before the link: recovery places the file again.
`Rename` leaves no such state.

A landing whose landing-directory sync or landed record fails after placement
answers `NAK` `LANDING_FAILED` and keeps its landing record. The landing
thread retries it every 2 s and before each job, so the next re-offer after
the retry succeeds is answered "landed earlier"; the sender sees
`IN_PROGRESS` until then.

### Intact prefix

After a staging failure, the receiver keeps the confirmed prefix when
`staging::prefix_intact` holds: the resume record reads back with a valid check
line and the staging file opens and is at least as long as the confirmed
chunks. Otherwise it discards both. The same check runs at every `OFFER`, so a
truncated or missing staging file restarts from chunk 0 instead of being
resumed. Content damage inside the prefix is not checked here; it fails at
`DIGEST` with `HASH_MISMATCH`, and the sender restarts from chunk 0. The
prefix is not read back at `OFFER`: the digest catches the damage without a
second read of the staged data.

`Staging::begin` truncates the staging file to the first chunk, or to the file
size when every chunk is confirmed, so a resume never pads the file to the
chunk boundary.

## Admission

The accept thread admits a connection before it counts the connection or
starts a thread for it ([`PROTOCOL.md` Admission
block](../../PROTOCOL.md#admission-block)). `receiver::admission::Gate` sets
each accepted socket nonblocking, since Linux does not pass the listener's
mode to an accepted socket, and reads the 40-byte first flight:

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
  (`Link::deliver` and the second read of a resume) checks that identity; a
  path that names a link, a non-regular file or another file fails the item
  with `ItemOutcome::Failed`, nothing offered. So does a source that cannot be
  opened because it is not found or access is denied
  (`source::is_denied_or_missing`); a sharing or lock violation (Windows) and
  a source that changes during a transfer are retried.
- `Link::deliver` takes the source's `source::Stamp` (identity, size,
  modification time) from the open handle at `OFFER`. It sends `DIGEST` only
  when a read past the last chunk returns nothing and the handle's stamp is
  unchanged; otherwise it sends `ABORT` with discard and returns
  `Attempt::SourceChanged`, retried. It reports a landing only when the `ACK`
  hash equals the `DIGEST` hash, or for "landed earlier" a hash of the open
  file read to the offered size; a difference is `Attempt::Conflict`,
  `ItemOutcome::Failed`, source kept.
- Remove a landed source only through `SenderSettings::remove_landed` or
  `source::remove_sent`: it renames the file to a hidden name beside it,
  checks the stamp sent there, then removes it, so a file changed after the
  send or renamed into the path during the check stays.
- `send` keeps one outbox record per source path with the stamp of the file
  its id was minted for; a file at the path with another stamp gets a new id.
  With `remove_landed`, the record is marked landed until the removal
  succeeds, and a later send of the unchanged file removes it without sending.
  The record is removed without a directory sync after a final outcome; one
  left by a crash offers its id again, answered "landed earlier".
  Use the same `outbox_dir` across sender runs; without one, ids live in
  memory only and a restarted sender can land a file a second time after an
  unknown outcome.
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
- Remove or rename a file another program may hold with `durable::remove` or
  `durable::rename`.
- `keyfile::load_key` takes the key file, then `QCONVOY_KEY`, then the prompt
  callback. The configuration file never holds a key. A key file, like every
  capped read, opens through `qconvoy_sys::file::open_regular`, so a FIFO,
  device or socket fails at once as "not a regular file". The permission
  warning reads the handle the key was read through. The bytes read, key text
  and `Psk` are zeroized on drop.
- `config::load` and `config::load_file` rename a malformed or over-1 MiB
  file to `<name>.invalid` and return the defaults with one warning for the
  caller to log. `config::save_file` refuses a text over 1 MiB and leaves the
  file as it was.
- `Receiver::bind` calls `on_received` on the landing thread with the landed
  record, its path and the sender's address; `peer` is `None` for a landing
  finished at start from its landing record. `clock::random_key` returns a
  `Zeroizing` array.
- `Receiver::transfers` reads how many sessions are admitted; a GUI asks
  before stopping a receiver while it is above zero.
  `Receiver::watch_transfers`, set before `start`, is called on the session's
  thread with the new count when a session is admitted and when an admitted
  session ends, a dropped connection included.

## Settings directory

`settings::resolve` chooses the directory holding `qconvoy.toml` and `logs/`:

| Mode | Chosen when | Directory |
|---|---|---|
| `Explicit` | `--settings <dir>` is given | that directory, a relative one against the working directory at startup |
| `Portable` | the binary's directory holds `portable.txt` or `qconvoy.toml` | the binary's directory |
| `PerUser` | otherwise | Linux `$XDG_CONFIG_HOME/qconvoy`, or `~/.config/qconvoy` when that is unset, empty or relative; macOS `~/Library/Application Support/QConvoy`; Windows `%APPDATA%\QConvoy` |

A portable copy reads and writes nothing per user. `Settings::base` is the
settings directory in explicit mode and the binary's directory otherwise.
`Settings::resolve_path` resolves a relative value against the base, never the
working directory. In explicit and portable mode, `Settings::store_path` writes
a path whose real path is at or under the real base relative to it,
`/`-separated, `.` for the base itself; per-user mode writes paths as given.
A moved settings or portable folder keeps working.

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
removal in the crate goes through them, and callers outside it removing a file
another program may hold must use them too.

On Windows every rename, placement included, uses `MoveFileExW` with
`MOVEFILE_WRITE_THROUGH`, and directory sync is `FlushFileBuffers` on a handle
opened with `FILE_FLAG_BACKUP_SEMANTICS`. Their cost and whether the flush
persists the directory entries are not measured.

## Local Network hint on macOS

`Link::connect` appends `platform::connect_hint` to a failed connect's error,
which reaches the sender's retry reason, the CLI log and the Send row. For an
address on the local network (private or link-local IPv4, link-local or
unique local IPv6, either mapped; not loopback), `Platform::local_connect_hint`
gives the hint: macOS names System Settings > Privacy & Security > Local
Network when the error is `EHOSTUNREACH`, which macOS returns for an app the
user has not allowed; Linux and Windows give none.

## Bounds

| Resource | Bound |
|---|---|
| Socket read buffer | one maximal frame (64 KiB plus 2) plus one 64 KiB read, per connection |
| Connections awaiting the first flight | `MAX_PENDING` (256), each for at most 2 s, with no thread; the oldest is closed when a new one arrives at the bound |
| Replay cache | `MAX_REPLAY` (65,536) tags of 24 bytes plus hash table overhead; only blocks with a valid tag add one |
| Connections | `sessions` plus 8 admitted connections; one past that is closed at admission |
| Admitted connections in the handshake | `MAX_HANDSHAKES` (16, the default session limit, so every default session can reconnect at once) and `MAX_HANDSHAKES_PER_SOURCE` (4) per IPv4 address or IPv6 /64; an admitted connection past either is closed with no thread started. A session leaves both counts at authentication |
| WARN lines | a connection closed before admission logs `<peer>: not admitted: <cause>`, and a failed handshake `<peer>: handshake failed: <cause>`, together at most `FAILURE_WARNS` (10) a minute. Admission causes: `AUTH_FAILED`, `AUTH_FAILED (replayed block)`, `CLOCK_SKEW`, `malformed preamble`, `no common version`, `no first flight within 2 s`, `evicted from the full pending list`, `replay cache full`, `connection closed`. Handshake causes: the cleartext refusal sent (`AUTH_FAILED`, `MALFORMED_FRAME`, `TIMEOUT`), or `TIMEOUT` or `connection closed`. A connection closed at a limit logs `<peer>: closed at accept: <limit>`, at most one a minute. After the minute one line counts the rest. A stop logs no failure for the handshakes it ends |
| Thread handles | `Workers` holds one per task running, plus those ended since the last `Workers::spawn` |
| Sessions in `RECEIVING` | `ReceiverSettings::sessions` (default 16) |
| Staged bytes | the free space at each `OFFER`, and `max_file_size` per file when set |
| Catch-up hashing | 8 MiB per call into one 256 KiB buffer |
| Sender reads | one chunk per frame; prefix hash through a 1 MiB buffer |
| Sender retries | `retry_for` without progress, with backoff from 1 s doubling to 60 s; the window restarts when an attempt resumes from a later chunk than every earlier one, and an attempt that sent data gets one more attempt past the window, because only the next offer's reply shows whether the receiver kept it |
| Records, configuration, key files | read with a cap: resume and landing records 4 KiB, configuration 1 MiB, key files 4 KiB; a landed entry's `len` is checked against 81 to 336 before the entry is read |
| Landings placed and not recorded | retried every 2 s until recorded |
| Landed records | one per id landed in the last 7 days, at most `max_landed_records` (default 1,000,000); past it an id not landed is refused `NAK` `LANDED_RECORDS_FULL`, with one WARN per run of refusals, until pruning removes records. A record is an 83-byte entry plus the name: 104 bytes with a 21-byte name, 338 with a 255-byte name; at the cap about 100 to 340 MB of logs plus the 64 MiB index (computed). Process memory does not grow with the records kept |

Pruning (at start and hourly) and the prefix hash check their cancel token per
log, per record or per read.

## Testing

`cargo test -p qconvoy-core` runs the unit tests and ten integration suites
on loopback with ephemeral ports and temp directories removed by `Drop`. Each
integration test runs under a watchdog that aborts the test process with the
test's name after 300 s (1 h for the slow suite), so CI reports the hung test:

| Suite | Covers |
|---|---|
| `tests/transfer.rs` | sizes 0, 1, one chunk, one chunk + 1 and the sync interval plus 4 MiB; `name (1).ext` collision; duplicate id answered from the landed record and `ID_CONFLICT`; the landed-record cap; a source replaced after it was chosen; wrong key; resume after a cut; `HASH_MISMATCH` after a resume, then a restart from chunk 0; displacement; staging failure with the prefix kept (Unix) |
| `tests/lifecycle.rs` | receiver stop mid-transfer (`SHUTTING_DOWN`), restart and resume; the stop's INFO line for an idle session and one mid-transfer; a stop after the last chunk, then a resume that lands the exact size; landing recovery before and after placement, reported with no sender; sender cancel, then a second run reusing the outbox id and resuming; the staging directory lock |
| `tests/recovery.rs` | landing recovery at start, each with the files a crash and a consumer leave: renamed and taken, renamed and present, hard-linked, already recorded, a foreign file of the same size at the chosen name, a second candidate (no stacked suffix), a rewritten staging file, a corrupt landing record left in place; a landed record that fails at the live landing, `IN_PROGRESS` to the re-offer, then "landed earlier" once recorded, one file landed; resume and landing records left after a landing, removed by recovery or answered "landed earlier" |
| `tests/source_safety.rs` | a source that grows after the offer lands whole and is then removed; "landed earlier" with other content is a conflict and keeps the source; a landed source whose removal failed is removed by the next run without a send (Unix: a read-only directory, skipped as root; Windows: a handle without delete sharing); an outbox record left after a landing answered "landed earlier" |
| `tests/refusals.rs` | `TOO_LARGE` with no retry; a retryable refusal given up before the next retry would pass `retry_for`, with the time spent; an unreachable receiver; a peer that is not a receiver; no common version; an id of a damaged landed log answered `ID_CONFLICT`; a corrupt resume record discarded; a canceled connect; a cancel during the retry wait; the text of each session end |
| `tests/admission.rs` | a wrong key and a replay answered `AUTH_FAILED` and a time 11 minutes off either way `CLOCK_SKEW`; a silent connection closed at 2 s with no thread and its WARN; a block sent 500 ms after connect admitted from the pending list; 20 of 20 connects with the key reaching `WELCOME` within 1 s during a 200 a second flood of silent and wrong-key connections from 127.0.0.2 to 127.0.0.5 (not on macOS); ignored: the same at 1,000 a second for 100 connects |
| `tests/limits.rs` | the connection cap and the per-source handshake cap for admitted connections, each closing at admission, with one WARN for a burst; an admitted connection that sends nothing more refused `TIMEOUT` at the handshake deadline (10 s) with its WARN; a malformed preamble's WARN; `FAILURE_WARNS` lines for more wrong-key admissions; a landed name with no free suffix retried as `LANDING_FAILED`, then resumed once a name is free. The cases holding connections from 127.0.0.2 to 127.0.0.4 do not run on macOS, which configures 127.0.0.1 only |
| `tests/sources.rs` | `collect` errors, each naming its path and operation, for a missing path, a socket, a non-UTF-8 name (Linux) and an unreadable folder (Unix); a canceled walk; `hash_file`; a deleted and an unreadable source failing at once with the receiver's session count back to 0; a locked source retried and landed after the unlock (Windows) |
| `tests/sessions.rs` | the admitted-session count and its watcher return to 0 after a clean end and after a sender process is killed mid-transfer (the test binary runs itself as the child sender) |
| `tests/stress.rs` | receiver and sender stopped in a random order after a random delay, then restarted until each file lands exactly once; a stop right after `Receiver::start` and right after `send` starts. Each close must leave no thread, no busy count and no panic; on Linux the descriptor count must return to its start value |
| `tests/slow.rs` | ignored: a 3 GiB transfer with a cut halfway, and the two deadline measurements |

`tests/common` supplies a proxy that closes the first connection after a byte
count, and `Raw`, a sender driven frame by frame for displacement, staging and
shutdown cases. The staging-failure case makes the resume directory read-only;
it returns early when the process can still write there (running as root), and
is Unix-only because a read-only attribute on a Windows directory does not
stop file creation.

`tests/stress.rs` prints its seed first. `QCONVOY_STRESS_SEED` replays a seed
and `QCONVOY_STRESS_ITERATIONS` sets the rounds: 3 in the gate, 40 in
`scripts/slow-tests.sh`. The padding regression in `tests/lifecycle.rs` was
found by it.

`durable` has a Windows-only test that holds a file open without sharing and
replaces and removes it once released, and a Unix test that a link at the
`.tmp` name is not followed. `source` tests a file replaced by another file
and by a link (skipped where the account cannot create links), a source that
grew after it was sent (not removed, no hidden name left) and, on Unix, a
FIFO. The key-file tests run on every platform (a FIFO key path on Unix); on
Windows they exercise the owner-only DACL and the ACL check.

`records` unit tests cover the landed entry round trip at name lengths 0, 21
and 255 and its check; a `len` out of range; append, reopen and an index
rebuilt to match the logs; a log cut at every byte of its last entry and one
with a zero-filled tail, each followed by a clean append; a damaged log;
pruning by hour, a late landing and cancel; memory held per log, not per
entry; one-file records of the earlier layout ignored and pruned; index files
per store; random index inserts and deletes, and batched inserts with
repeated ids, checked against a map through growth; an index sized from the
cap that grows only past it; and a start with more entries than a lowered cap,
every one found. `receiver::lookup` pauses a lookup between its reads, through a test
hook, while a landing ends on the landing thread; the offer must read as
landed or in progress. An ignored test measures the index rebuild from
1,000,000 entries:

```sh
cargo test --release -p qconvoy-core --lib rebuild_from_a_million -- --ignored --nocapture
```

`landing` unit tests drive `Lander` directly under both placements: a free
name and the recorded hash; a name another process creates between the check
and the placement, through a test hook in `Placement::place`, kept and the
file landed under the next name; a missing staging file; a record directory
replaced by a file, before placement (no file placed) and after it (the
landing record kept, then recorded by the retry once writable); a hard-linked
pair whose landed file was taken (`Link`); and a staging file replaced or
extended after verification (nothing placed, the resume record kept, the next
landing succeeds). `placement` tests the probe's choice, a directory that
cannot be synced, and that both modes refuse an existing target. `outbox`
tests a different file at a pending path and the landed mark. `logfile` tests
a roll that fails on a directory at `<name>.1`: one WARN line, appending
continues.

Run the slow tests in release mode, as CI and `scripts/container.sh slow` do:

```sh
scripts/slow-tests.sh
cargo test --release -p qconvoy-core --test slow -- --ignored --nocapture --test-threads=1
```

The second command adds the measurements; `--test-threads=1` keeps them from
sharing the disk. Repeating a test, the multi-GB one included, is in
[docs/building.md](../../docs/building.md#repeating-a-test).

The multi-GB test and the corrupt resume record test in `tests/refusals.rs`
install `log_to_stderr` from `tests/common`, which writes every record at DEBUG
with the seconds since start and the thread name: the sender's retries, each
session's end on both sides (on the sender with its `SessionEnd` and a frame
that failed to decrypt), and from the multi-GB test's proxy each
accept and, per direction, the bytes moved and what ended it (the cut, end of
stream, or a read or write error). `Rx::probe` logs the receiver's running
tasks, the sessions receiving a file and each staged file with its size every
2 s. The proxy keeps its first failure (a failed accept, a failed connect to
the receiver, a panic, or its accept thread ending) and the assertion message
names it.
