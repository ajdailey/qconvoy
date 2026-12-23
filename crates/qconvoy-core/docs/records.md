# Records

Record handling of the `qconvoy-core` receiver. Crate overview:
[README.md](../README.md).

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

The index maps an id to its log, offset and length by linear probing over
32-byte slots:

- `Records::open` creates it as a sparse file with twice `max_landed_records`
  in slots, rounded up to a power of two (2,097,152 slots, 64 MiB at the
  default 1,000,000).
- An insert that would fill more than half the slots doubles the index by
  rewriting it under the index lock, blocking every lookup meanwhile. Only
  more ids than the cap reach it: logs kept under a higher cap, or landings
  accepted together just under the cap.
- `Records::open` fills the index from the logs in batches of 65,536 entries,
  touching each 4 KiB block once per batch: 1,000,000 records take 1.5 s on
  ext4 (measured).
- The index is never synced and never read at start, so a crash or a restore
  cannot leave it stale. It is removed when its store drops; pruning removes
  index files other stores left.
- A slot's position is a BLAKE3 hash of the id keyed with bytes drawn at open,
  so ids a peer chooses do not build long probe runs.
- A lookup reads one or two 4 KiB index blocks, then the entry; an id not
  landed reads no log. Process memory holds one summary per log and per
  damaged hour, not per record.

Two locks are held across I/O, as exceptions to no lock across I/O: the log
lock across an append and its sync (landing thread and pruning only), and the
index lock across index block reads and slot writes (a lookup takes its read
side). Lock order: logs, then index.

`Records::open` does not change a log; `Receiver::bind` opens the records only
after it takes the staging lock. Another process reads a landed record with
`records::landed_in`, which scans the id's hour without an index.

A receiver ignores one-file landed records (`landed/<id>`) of earlier builds
and pruning removes them: an id an earlier build landed lands again when
re-offered within 7 days.

### Offer lookup

The landing thread writes the landed record, removes the id's registry slot,
then removes its landing record. `receiver::lookup` reads in the reverse
order: the registry and the landing record, then the landed record, then the
resume record. A re-offer that finds no slot and no landing record then finds
the landed record of a landing that ended between its reads, so it is
answered "landed earlier" or `IN_PROGRESS`. An offer whose records begin a
transfer claims the id and reads them again under the claim
(`receiver::claim`), so a landing that ends between the lookup and `Begin`
is answered the same way and the id never lands twice.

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

`staging::prefix_intact` holds when the resume record reads back with a valid
check line and the staging file opens and is at least as long as the confirmed
chunks. It runs after a staging failure and at every `OFFER`; when it fails,
the staged data and record are discarded and the transfer starts from chunk 0.
Content damage inside the prefix is not checked: it fails at `DIGEST` with
`HASH_MISMATCH`, which saves a second read of the staged data at `OFFER`.

`Staging::begin` truncates the staging file to the first chunk, or to the file
size when every chunk is confirmed, so a resume never pads the file to the
chunk boundary.
