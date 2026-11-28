# qconvoy-core

`qconvoy-core` runs QConvoy protocol version 1 over TCP: the receiver (accept
loop, sessions, staging, landing, records), the sender (connections, chunk
reads, resume, retries, the outbox of pending ids), the configuration file, key
files and the worker threads. `qconvoy-proto` supplies the frames and the
session state machines; `PROTOCOL.md` is the specification.

The crate has no GUI dependency and no `unsafe` (`#![forbid(unsafe_code)]`).
It uses `std::net` only: see [Socket options and free space](#socket-options-and-free-space).

---

## Map

| Module | Responsibility |
|---|---|
| `receiver` | `Receiver::bind` and `start`: directories, recovery, pruning, the accept loop, connection and session limits |
| `receiver::session` | One connection: drives `ListenerSession` and carries out its actions |
| `receiver::registry` | Which session owns each id in flight, and its open staging file |
| `staging` | `Staging`: chunk writes, the sync every 512 chunks, the resume record, the incremental hash; `prefix_intact` |
| `landing` | The landing thread: create-only placement, the landed record, crash recovery; `probe` chooses the placement mode |
| `records` | Landed, resume and landing records, one checked text file per id, and pruning |
| `sender` | `send`: items over N sessions, retry with backoff, outcomes and events |
| `sender::link` | `Link`: one connection, `deliver` of one file, the second-read prefix hash |
| `sender::outbox` | Pending message ids by source path, kept across sender restarts |
| `wire` | `Conn`: tick-bounded reads, the 2-byte framing, the lingering close |
| `workers`, `cancel` | `Workers`, `CancelToken`, `BusyGuard` |
| `config` | The TOML file and its `.invalid` handling |
| `settings` | The settings directory (explicit, portable, per user) and stored-path resolution |
| `keyfile` | Key file, environment variable, prompt; key file writing |
| `escape` | Escaping of peer-supplied text for logs and screens |
| `durable` | Atomic replace, directory sync, capped reads |
| `platform` | Directory sync, key-file permission check, private file creation, file identity, the per-user settings directory, per platform |

## Threads

`Workers` creates every thread. A task receives the owner's `CancelToken`;
`Workers::close` refuses new tasks, cancels the token and waits for every task
at once inside one bound. A task enters the live set before the closed flag is
checked, so a task started during `close` is refused or waited on, never
missed. A task's exit guard removes it from the live set on every exit path,
and a panic is recorded by name (`take_panicked`).

| Thread | Count | Waits on |
|---|---|---|
| `accept` | 1 | the socket, polled each 50 ms tick, and the cancel token |
| `session-N` | one per connection | its socket (one tick per read), the registry slot of its id, the reply of the landing thread |
| `landing` | 1 | the job queue; it ends when every job sender is dropped |
| `send-N` | `SenderSettings::sessions` | its socket and the backoff wait |
| `prefix-hash` | one per resumed transfer | the source file |

A session thread never blocks for longer than one tick on its socket, so it
notices cancellation, displacement, its deadline and the landing outcome within
50 ms. Writes block for at most the 60 s blocked-write deadline.

The receiver session thread hashes chunks as they arrive. For a resumed
transfer it hashes the staged prefix back from the file in 8 MiB slices between
reads (`Staging::catch_up`), and new chunks are hashed from the file until the
catch-up reaches them. After `DIGEST` the session thread finishes any remaining
catch-up, compares the hash and syncs the staging file; the landing thread then
places the file and records the id. Hashing and the final sync run in
parallel across sessions; only placement is serialized.

## Displacement

`Registry` holds one slot per id in flight: the owning session, a landing flag
and the open `Staging`. A session writes its staging file only while it owns
the slot, under the slot lock. `Action::Displace` makes the new session the
owner and closes the old staging file under that lock, so the displaced session
has stopped writing before the new session sends `ACCEPT`. The displaced
session sees the ownership change on its next tick or write and ends with
`ERROR` `DISPLACED`.

## Placement

The landing thread places a file with a create-only operation chosen at
startup by `landing::probe`:

| Mode | Used when | Operation | Exposure |
|---|---|---|---|
| `Link` | the file system supports hard links | `hard_link(staging, landed)`, then remove the staging name | none: the link fails when the name exists |
| `Rename` | hard links fail | existence check, then `rename` | a file another process creates under the chosen name between the check and the rename is replaced |

`Receiver::bind` fails when the staging and landing directories are on
different file systems, since placement would then copy the file.

Once the file is under its landed name, a failure to remove the staging name is
logged and the landing completes; it is never repeated under another name.

## Records

Records live under `<staging>/records/`: `landed/<id>`, `resume/<id>` and
`landing/<id>`. Staging files are `<staging>/<id>.part`. Each record is UTF-8
text: a header line, `key=value` lines and a `check=` line with the BLAKE3 hash
of the bytes before it.

| Record | Written | Removed |
|---|---|---|
| resume | at `Begin`, then after each sync of the staging file (every 512 chunks and after the last) | on landing, `ABORT` discard, `HASH_MISMATCH`, a size change, or pruning after the advertised resume retention since the last chunk |
| landing | after the hash check and the final sync, before placement | after the landed record |
| landed | after placement and the landing directory sync | by pruning, once the landing time and the id timestamp are both more than 7 days old |

### Staging directory lock

Records stay in the staging directory in every settings mode, so they follow
the staged data, and two receivers on one landing directory with one staging
directory would share them. `Receiver::bind` takes an exclusive lock on
`<staging>/records/lock` (`File::try_lock`) and fails when another receiver
holds it. The landing thread releases the lock when it ends. Two receivers on
one landing directory need two staging directories; each then keeps its own
landed records, so duplicate detection does not span them.

### Crash behavior

`durable::write_atomic` writes `<record>.tmp`, syncs it, renames it over the
record and syncs the directory. A crash leaves the previous record or the new
one. A torn `.tmp` file is ignored and removed by pruning.

| Record fails its check or parse | Effect |
|---|---|
| resume | discarded with its staging file; the next offer starts from chunk 0 |
| landed | kept; every offer of the id is answered `NAK` `ID_CONFLICT`, so the id never lands twice |
| landing | kept and logged as an error at each start |

`Receiver::bind` finishes interrupted landings from their landing records
before it accepts a connection:

| Found at start | Action |
|---|---|
| landed record present | remove the staging file and the records left behind |
| landed file present, staging file absent or the same file (Unix: device and inode; Windows: equal sizes) | sync, write the landed record |
| staging file present with the full size, no landed file | place it again |
| neither file | log an error, remove the records |

### Intact prefix

After a staging failure, the receiver keeps the confirmed prefix when
`staging::prefix_intact` holds: the resume record reads back with a valid check
line and the staging file opens and is at least as long as the confirmed
chunks. Otherwise it discards both. The same check runs at every `OFFER`, so a
truncated or missing staging file restarts from chunk 0 instead of being
resumed. Content damage inside the prefix is not checked here; it fails at
`DIGEST` with `HASH_MISMATCH`, and the sender restarts from chunk 0.

## Shutdown

`Workers::close(bound)` cancels the token. Then:

1. The accept loop exits and closes the listening socket, and drops its landing
   job sender.
2. Each session thread in `RECEIVING`, `AWAITING_DIGEST` or `IDLE` sends
   `ERROR` `SHUTTING_DOWN` and retains its staged data. A session waiting on
   the landing thread waits for the outcome, sends `ACK` or `NAK`, then
   `SHUTTING_DOWN`.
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
- Give each source file one outbox entry: `send` reuses a pending id for a path
  until the file lands or fails, even when the content changed. Use the same
  `outbox_dir` across sender runs; without one, ids live in memory only and a
  restarted sender can land a file a second time after an unknown outcome.
- Call `Workers::close` on every stop path, and only after it returns, remove
  the directories the threads use.
- Escape peer-supplied text with `escape::escape` before it reaches a log or a
  screen. `ItemOutcome::Landed` names are escaped already.
- `keyfile::load_key` takes the key file, then `QCONVOY_KEY`, then the prompt
  callback. The configuration file never holds a key.
- `config::load` renames a malformed or over-1 MiB file to `<name>.invalid`
  and returns the defaults with one warning for the caller to log.

## Settings directory

`settings::resolve` chooses the directory holding `qconvoy.toml` and `logs/`:

| Mode | Chosen when | Directory |
|---|---|---|
| `Explicit` | `--settings <dir>` is given | that directory |
| `Portable` | the binary's directory holds `portable.txt` or `qconvoy.toml` | the binary's directory |
| `PerUser` | otherwise | Linux `$XDG_CONFIG_HOME/qconvoy` or `~/.config/qconvoy`; macOS `~/Library/Application Support/QConvoy`; Windows `%APPDATA%\QConvoy` |

A portable copy reads and writes nothing per user. In explicit and portable
mode, `Settings::store_path` writes a path whose real path is at or under the
install directory (the binary's directory) relative to it, `/`-separated, `.`
for the directory itself; per-user mode writes paths as given.
`Settings::resolve_path` resolves a relative value against the install
directory, never the working directory, so a moved portable folder keeps
working.

## Socket options and free space

The crate does not depend on `socket2` or a free-space crate, because both
reach `windows-sys`, which `scripts/check-mvc.sh` rejects in a core crate. So:

- Sockets set `TCP_NODELAY`, a 60 s write timeout and tick read timeouts.
  `SO_KEEPALIVE` and its 30 s / 10 s / 3 probe settings are not set; every wait
  is still bounded by a protocol deadline.
- `OFFER` free-space checks pass `u64::MAX`, so `INSUFFICIENT_SPACE` is not
  raised; a full disk fails as `STAGING_FAILED`.
- On Windows the key-file permission check is not implemented and directory
  sync is a no-op.

## Testing

`cargo test -p qconvoy-core` runs the unit tests and three integration suites
on loopback with ephemeral ports and temp directories removed by `Drop`:

| Suite | Covers |
|---|---|
| `tests/transfer.rs` | sizes 0, 1, one chunk, one chunk + 1 and 20 MiB (past the sync interval); `name (1).ext` collision; duplicate id answered from the landed record and `ID_CONFLICT`; wrong key; resume after a cut; `HASH_MISMATCH` after a resume, then a restart from chunk 0; displacement; staging failure with the prefix kept (Unix) |
| `tests/lifecycle.rs` | receiver stop mid-transfer (`SHUTTING_DOWN`), restart and resume; landing recovery before and after placement; sender cancel, then a second run reusing the outbox id and resuming; the staging directory lock |
| `tests/slow.rs` | ignored: a 3 GiB transfer with a cut halfway, and the two deadline measurements |

`tests/common` supplies a proxy that closes the first connection after a byte
count, and `Raw`, a sender driven frame by frame for displacement, staging and
shutdown cases. The staging-failure case makes the resume directory read-only;
it returns early when the process can still write there (running as root), and
is Unix-only because a read-only attribute on a Windows directory does not
stop file creation.

Run the slow tests in release mode, as CI and `scripts/container.sh slow` do:

```sh
scripts/slow-tests.sh
cargo test --release -p qconvoy-core --test slow -- --ignored --nocapture --test-threads=1
```

The second command adds the measurements; `--test-threads=1` keeps them from
sharing the disk.
