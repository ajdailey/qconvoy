# qconvoy-app

`qconvoy-app` holds what `qconvoy-send` and `qconvoy-receive` share across
the Win32, GTK4 and AppKit frontends: the controllers, their models, the view
traits, the settings and profile files, the keymap and the string catalog.
It has no GUI dependency (`scripts/check-mvc.sh`) and no `unsafe`
(`#![forbid(unsafe_code)]`), and every test runs without a toolkit.

## Map

| Module | Responsibility |
|---|---|
| `send` | `SendController`: the Send table, fields, key, Test Connection and the running batch |
| `send::table` | Rows in send order, row states, the selection and every move |
| `send::batch` | The session workers of one send |
| `send::engine` | `SendEngine`, the transport seam; `CoreSend` over `qconvoy_core::sender` |
| `receive` | `ReceiveController`: fields, key, the one receiver, the Received log |
| `receive::log` | The Received log ring of 10,000 rows |
| `receive::engine` | `ReceiveEngine`; `CoreReceive` over `qconvoy_core::receiver` |
| `view` | `WindowView`, `SendView`, `ReceiveView`, dialogs (`Ask`, `Answer`) and requests |
| `tasks` | `Tasks`, the one start path for workers, the busy count and `Site`, the start-site table |
| `dispatch` | `Dispatcher`, the path from a worker to the UI thread; `ManualDispatcher` for tests |
| `enablement` | `Reason` a control is disabled |
| `prefs` | The program settings file |
| `profiles` | The profile list and its file; Export and Import of one profile |
| `fields` | Each program's connection fields and their stored form |
| `keymap` | The one table of commands, menus, keys and scopes |
| `catalog` | Every user-visible string, English only |

## Threading

A controller lives on the UI thread and is not `Send` (it holds a
`PhantomData<Rc<()>>`), so the compiler refuses a call from a worker. A view
method runs on the UI thread only. Work that reads or writes a file, opens a
socket or walks a folder runs on a worker started by `Tasks::start`, which
returns its result as a message; the frontend's `Dispatcher` hands the message
to the controller's `handle` on the UI thread. No code waits on the UI thread
from a worker.

`Tasks::start` takes a `Site`. A `Shows::Busy` site raises the busy count
before the thread starts; a guard lowers it when the thread ends, a panic and
a refused start included, then posts the program's busy message so the view
re-renders the busy cursor. A result is posted before its busy message, so a
result handler can still see its own busy count raised. The test
`every_site_is_listed_and_started` holds the start-site table: it fails when a
`Site` is added, its display changes, or no code starts it, and when a file
other than `tasks.rs` calls `spawn`. Clippy `disallowed_methods` keeps thread
creation inside `Workers`.

| Shows | Sites |
|---|---|
| Busy | add files and folders, queue text, key reads and writes, Test Connection, receiver start and stop, Generate and Export Key, settings, profile save, Export and Import |
| Progress | each session of a send batch (rows show progress) |
| Upkeep | removing Text tab files |

A running batch or receiver is not counted busy. Work stopped on its own runs
on a `Run`, a child `Workers` owner: the batch, each row's delivery, the
receiver, an add or a Test Connection. Cancel cancels the run and bumps the
operation's generation, and a result of an older generation is dropped. Key
reads, batches and receivers carry generations the same way.

`Tasks::close` refuses new work, cancels the owner and every live run, then
joins all of them inside one bound. A controller's `close(bound)` does that,
then writes the settings and profile files on the calling thread; call it once
the window is hidden. It returns a `CloseReport` naming threads still running
and threads that panicked.

## Send

Table order is send order: the batch keeps a queue equal to the Queued rows in
table order, and each free session (1 to 4) takes the topmost one. Move Up,
Move Down, Move to Top, Move to Bottom and a drag are model operations on the
selection; a row in transfer moves in the table and keeps its transfer.
Remove Selected skips rows in transfer; Delete removes them too and cancels
their delivery first. Neither deletes a source file.

| Row state | Set when |
|---|---|
| Queued | added, or left unclaimed by a canceled batch |
| Connecting | a session takes the row, or a retry waits |
| Sending | progress arrives below the file size |
| Awaiting acknowledgement | progress reaches the file size |
| Landed, Failed, Outcome unknown, Canceled | the delivery's `ItemOutcome` |

Each row is delivered by `qconvoy_core::sender::send` with one session, so a
row opens its own connection; the outbox is `default_outbox` per peer, shared
with the CLI. Progress is posted at most every 100 ms per row.

The Text tab queues at most 1 MiB as one row. The text is written to a new
owner-only file under `<settings>/text/`, offered as
`text-YYYYMMDD-HHMMSS.txt` (UTC). The file is removed when its row lands or
leaves the table, at close, and at the next start.

Add Files and Add Folder walk on a worker through `sender::collect` and stop
at 100,000 rows. An add is ignored while another add or a Test Connection
runs.

## Receive

The receiver runs on its own `Run`. Receive binds and starts it on a worker;
Stop closes the run on a worker within 10 s. Address, port, folders and key
are disabled while it runs. Switching profile stops the receiver, and asks
first while `Receiver::transfers` is above zero. With Receive at Startup on,
the receiver starts once the key is read.

The Received log keeps the newest 10,000 rows. Landed names are escaped before
they reach the view. Times come from the frontend's `LocalTime`, since local
time needs the toolkit's clock. Show in Folder and Copy Path are `Request`s the
view carries out; the controller never opens a received file.

Generate Key and Export Key write owner-only files and never replace an
existing file, even after a chooser confirmed the replacement.

## Settings and profiles

The settings directory comes from `qconvoy_core::settings` (explicit,
portable, per user). Each program has its own files there:

| File | Holds |
|---|---|
| `qconvoy-send.toml`, `qconvoy-receive.toml` | theme, window size, Debug Log File, update options, Receive at Startup |
| `qconvoy-send-profiles.toml`, `qconvoy-receive-profiles.toml` | the profiles and the selected id |

Both files are read with a 1 MiB cap; a file over it, unparsable, or of
another version is kept as `<name>.invalid` and the defaults load with one
WARN. `load` reads both on the calling thread before the first window, so the
theme is known before anything is drawn. Zoom is not stored. A change while a
write is in flight writes again when it ends, so the last state reaches disk.

A profile has a stable 16-digit hexadecimal id; the selection is stored by
id. At load an entry with a malformed or repeated id or an invalid name is
dropped with a warning, and so are entries past 256. Names are 1 to 100
characters, unique ignoring ASCII case, with no control or format character.
A profile stores the key FILE PATH, never the key. In explicit and portable
mode a path under the base is stored relative; a stored relative path with a
`..`, root or prefix component is dropped, so a profile cannot reach outside
the base by a relative value. Export writes one profile with absolute paths;
Import reads at most 1 MiB, needs exactly one valid profile, skips an id
already present and suffixes a taken name with ` (n)`. A profile without a
key path asks for the key text when selected, held in memory only.

## Keymap and catalog

`keymap::commands(program)` lists every command in menu order with its menu,
separator group, keys, scope and item kind. Every command has keys except
Check for Updates. `Scope::Table` keys (Delete, Shift+Delete, the Alt moves)
act only while the table has focus. `Keys::text` writes keys in the Windows,
GTK or macOS form; macOS adds Cmd to the Option moves. Labels mark the
mnemonic with `&`; `display` and `mnemonic` read them. Tests keep keys unique
per program and platform form and mnemonics unique in each menu.

Key text crosses the view seam only as `view::Secret`, which is zeroized on
drop and whose `Debug` shows no text.

## Tests

`cargo test -p qconvoy-app` drives both controllers against recording fake
views, which fail any call off the UI thread or after dispose, scripted
engines and `ManualDispatcher`, which fails a drain from a second thread. The
suites cover enablement and its reasons, busy on every exit path, the moves
(single rows, selections, first and last row, rows in transfer), send order,
cancel and delete during a transfer, the profile and settings file rules and
keymap uniqueness. `lifecycle_tests` closes each controller right after
starting each operation, runs a seeded random sequence of actions before a
close, and moves a 9 MiB file between the two controllers over loopback. The
seed prints first; `QCONVOY_APP_STRESS_SEED` replays it and
`QCONVOY_APP_STRESS_ROUNDS` sets the rounds (default 20).
