# qconvoy-app

`qconvoy-app` holds what `qconvoy-send` and `qconvoy-receive` share across
the Win32, GTK4 and AppKit frontends: the controllers, their models, the view
traits, the settings and profile files, the keymap, the string catalog, the
update check, About, the command palette, tooltips and accessible names, and
the event-loop watchdog.
It has no GUI dependency (`scripts/check-mvc.sh`) and no `unsafe`
(`#![forbid(unsafe_code)]`), and every test runs without a toolkit.

## Map

| Module | Responsibility |
|---|---|
| `send` | `SendController`: the Send table, fields, key, Test Connection and the running batch |
| `send::table` | Rows in send order, row states, the selection and every move |
| `send::change` | Row changes as a view receives them, applied to a view's copy |
| `send::moves` | The table's moves, applied in place |
| `send::batch` | The session workers of one send |
| `send::engine` | `SendEngine`, the transport seam; `CoreSend` over `qconvoy_core::sender` |
| `send::export` | File > Export CLI Configuration |
| `receive` | `ReceiveController`: fields, key, the one receiver, the Received log |
| `receive::log` | The Received log ring of 10,000 rows |
| `receive::engine` | `ReceiveEngine`; `CoreReceive` over `qconvoy_core::receiver` |
| `view` | `WindowView`, `SendView`, `ReceiveView`, dialogs (`Ask`, `Answer`) and requests |
| `connection` | `Connection`, the connection indicator's state, and its dot colors |
| `tasks` | `Tasks`, the one start path for workers, the busy count and `Site`, the start-site table |
| `dispatch` | `Dispatcher`, the path from a worker to the UI thread; `ManualDispatcher` for tests |
| `watchdog` | `Runner` (task timing, caught panics), `Breadcrumb`, `Probe` and the watchdog thread |
| `parts` | Part timing inside a UI task: `begin`, `mark`, `recent` |
| `flush` | `Flush`, the coalesced writer of one settings file |
| `enablement` | `Reason` a control is disabled; `takeovers`, the controls that take the focus when a render disables the focused one |
| `prefs` | The program settings file |
| `last` | The last-used fields: the settings file's `[last]` table |
| `profiles` | The profile list and its file; Export and Import of one profile |
| `fields` | Each program's connection fields and their stored form |
| `keymap` | The one table of commands, menus, keys and scopes |
| `palette` | The command palette's entries and filter |
| `labels` | Every control's accessible name and tooltip |
| `about` | The About dialog's content |
| `update` | The update check: `Fetch`, `HttpsFetch`, versions, the releases response |
| `catalog` | Every user-visible string, English only |
| `logs` | The GUI programs' logger: stderr, the Show Log ring, the Debug Log File |
| `launch` | The GUI programs' command line (`--settings`) and the text a rejected one reports (`resolve`), settings directory and shader cache directories |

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
| Busy | add files and folders, queue text, key reads and writes, Test Connection, receiver start and stop, Generate and Export Key, Export and Import Profile, Export CLI Configuration, Check for Updates |
| Progress | each session of a send batch (rows show progress) |
| Upkeep | removing Text tab files, settings and profile writes, the check at startup, the watchdog thread, opening or stopping the debug log file, creating the log folder for Open Log Folder, work a view hands over after its window shows (Win32: the UI icons of both inks) |

A running batch or receiver is not counted busy. Work stopped on its own runs
on a `Run`, a child `Workers` owner: the batch, each row's delivery, the
receiver, an add or a Test Connection. Cancel cancels the run and bumps the
operation's generation, and a result of an older generation is dropped. Key
reads, batches and receivers carry generations the same way.

Every key load (a key file read, a typed or pasted key, a written key file)
goes through `Base::key_loaded` or `Base::key_failed`. A successful load
replaces a key error still on the status line with Ready; a status set after
the error stays.

`Tasks::close` refuses new work, cancels the owner and every live run, then
joins all of them inside one bound. A controller's `close(bound)` publishes
the settings (the window size and the last-used fields are published only
there), then does that; call
it once the window is hidden. It returns a `CloseReport` naming threads still
running, a settings write stuck past the bound included, and threads that
panicked.

## Event-loop watchdog

Each frontend's dispatcher runs every UI-thread task through
`watchdog::Runner::run` under a static label, and every paint, layout and
input handler enters the same `Breadcrumb`. A task over 100 ms logs one WARN
with its label and the breadcrumb; a panic is caught and logged with it, and
the loop continues. More than 10 panics within 1 s return `Ran::Quit`: the
frontend then runs the ordered quit and exits nonzero. `start_watchdog` on a
controller starts the watchdog thread, which posts a `Probe` every 250 ms
through a closure the frontend supplies; a probe still waiting 100 ms after
its post logs a WARN with the innermost open label, or names an empty
breadcrumb (time in the toolkit or the OS), and its total delay at INFO once
it runs. The breadcrumb's slots are atomics, so the watchdog thread reads them
while the UI thread runs.

`parts::begin` opens a part record for a task on the UI thread, and
`parts::mark` inside the task ends one part (dialog creation, layout, theme,
show, the close's worker join). The record's line names each part's time; it
is logged at INFO beside the stall WARN when the task passed 100 ms, else at
DEBUG, and kept in `parts::recent`. Each frontend's `Shell::with` and
`Shell::run` open one for every task.

## Send

Table order is send order: the batch keeps a queue equal to the Queued rows in
table order, and each free session (1 to 4) takes the topmost one. Move Up,
Move Down, Move to Top, Move to Bottom and a drag are model operations on the
selection; a row in transfer moves in the table and keeps its transfer.
Remove Selected skips rows in transfer; Delete removes them too and cancels
their delivery first. Neither deletes a source file. Either sets the status
line to the number removed, Ready over an empty table, or the batch counts
while a batch runs.

| Row state | Set when |
|---|---|
| Queued | added, left unclaimed by a canceled batch, or Canceled when Send starts |
| Connecting | a session takes the row, or a retry waits |
| Sending | progress arrives below the file size |
| Awaiting acknowledgement | progress reaches the file size |
| Landed, Failed, Outcome unknown, Canceled | the delivery's `ItemOutcome` |

Each row is delivered by `qconvoy_core::sender::send` with one session, so a
row opens its own connection; the outbox is `default_outbox` per peer, shared
with the CLI. Progress is posted at most every 100 ms per row. Send is enabled
while a row is Queued or Canceled; it returns Canceled rows to Queued, and
the outbox's message id resumes each from its last confirmed chunk. Failed,
Outcome unknown and Landed rows are not sent again.

File > Export CLI Configuration writes the host and port, sessions and key
file as a `qconvoy.toml` `[send]` section the CLI reads with `--config`. The
key file path is absolute, since the CLI resolves a relative one against its
own base. The key itself is never written: a key entered as text with no file
is left out, and the CLI then reads `QCONVOY_KEY` or prompts.

The Text tab queues at most 1 MiB as one row. The text is written to a new
owner-only file under `<settings>/text/`, offered as
`text-YYYYMMDD-HHMMSS.txt` (UTC). The file is removed when its row lands or
leaves the table, at close, and at the next start.

Add Files and Add Folder walk on a worker through `sender::collect` and stop
at 100,000 rows (`MAX_ROWS`). An add is ignored while another add or a Test
Connection runs. The controller inserts an add in chunks, one per UI task,
and posts the rest to itself, so the loop paints and takes input between
chunks; Cancel drops the chunks not yet inserted and keeps the rows already
in the table. The first chunk is `ADD_FIRST` (100) rows and each later one
as many as are in, up to `ADD_CHUNK` (2,000): GTK builds widgets for up to
about 200 rows in the task that fills an empty table, 107 ms of a 118 ms
task on ubuntu-24.04-arm with whole chunks (measured, debug build).

`SendView` receives each change alone: inserted rows, removed index ranges,
a move as the new order in index ranges (`send::change`) and one changed row
by index. A move copies no unmoved row into a new allocation, which cost 12
to 16 ms at 100,000 rows in a release build on Linux (measured): the table
rotates each run Move Up or Move Down moves, or extracts the rows a move to
the top or bottom or a drag moves and splices them in at the drop line, and
`change::reorder` does the same for a view's copy of up to four moving
blocks. A refresh passes `set_controls` and `set_commands` only the states
that changed since its last call. The table keeps the selection as sorted indices, and the row-dependent
states (Remove Selected, the moves, Send) stop each scan at its first match.

## Receive

The receiver runs on its own `Run`. Receive binds and starts it on a worker;
Stop closes the run on a worker within 10 s. Address, port, folders and key
are disabled while it runs. Switching profile stops the receiver, and asks
first while `Receiver::transfers` is above zero. With Receive at Startup on,
the receiver starts once the key is read. The status line's count of sessions
receiving is read again at each landing and at each `ReceiveMsg::Transfers`,
which `Receiver::watch_transfers` posts when a session is admitted or ends,
so the count returns to 0 when a sender goes away. After a failed start the
status line keeps the reason.

The Received log keeps the newest 10,000 rows in id order, so selecting and
finding a row is a binary search. Landed names are escaped before
they reach the view. The From column is the sender's address, empty for a
landing finished at start from its landing record. Times come from the
frontend's `LocalTime`, since local time needs the toolkit's clock. Show in Folder and Copy Path are `Request`s the
view carries out; the controller never opens a received file.

Generate Key and Export Key write owner-only files and never replace an
existing file, even after a chooser confirmed the replacement. Export Key is
enabled only while a valid key is loaded (`Reason::KeyNotLoaded` after a
failed read).

## Connection indicator

Each controller computes a `Connection` after every change and passes it to
`WindowView::set_connection` when it differs from the one shown. Every
change after the first state shown is announced, the operator's own
commands (Receive, Stop, Send, Test Connection, Cancel) included, since
Narrator speaks the focus move a command makes and not the state.

| State | Dot | Send | Receive |
|---|---|---|---|
| `Idle` | grey | no test or batch running, and the last one did not fail to connect | stopped or stopping |
| `Pending` | amber | Test Connection running; a batch delivery connecting, before its first connect or once a retry starts | starting |
| `Up` | green | a batch delivery connected, sending, or waiting on a retry with its session still established | listening |
| `Failed` | red | the last test failed; a batch delivery lost its connection and waits to retry; a batch ended with a failed row and never connected | the last start failed (port in use, unusable folder) |

While a delivery waits to retry without a session, the status line shows
its error and wait (`catalog::send_retry_wait`) in place of the counts.
While one waits after reading its source failed (`SendEvent::Retrying`
`source`), the line is the row's escaped name, error and wait
(`catalog::source_retry_wait`), with or without a session, and the
indicator does not turn `Failed`. A
batch that connected ends `Idle` even when rows failed; the status line
carries the counts. `Connection::rgb` gives each dot color for
Light and Dark, at least 3:1 against both frontends' window backgrounds
(unit test). The word, accessible name and tooltip come from
`catalog::connection_word`, `connection_name` and `connection_hint`.

## Settings and profiles

The settings directory comes from `qconvoy_core::settings` (explicit,
portable, per user); a program's own settings file beside the binary does
not select portable mode. Each program has its own files there:

| File | Holds |
|---|---|
| `qconvoy-send.toml`, `qconvoy-receive.toml` | theme, window size, Debug Log File, update options, Receive at Startup, the last-used fields (`[last]`) |
| `qconvoy-send-profiles.toml`, `qconvoy-receive-profiles.toml` | the profiles and the selected id |

Both files are read with a 1 MiB cap; a file over it, unparsable, or of
another version is kept as `<name>.invalid` and the defaults load with one
WARN, and a write over it is refused with the file left as it was. `load`
reads both on the calling thread before the first window, so the theme is
known before anything is drawn. Zoom is not stored. Each start is its own
process, with no single instance or handoff; two copies of one program write
the same settings file, and the last write wins.

Each file has one `Flush`: a change publishes a snapshot, and one upkeep
writer waits 250 ms, writes the latest snapshot and repeats while snapshots
arrive, so a burst of changes writes once. Close cancels the wait and the
latest snapshot is written inside the close bound. A failed write is logged
and shown on the status line.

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

`[last]` holds the fields at close in the profile's stored form, the key file
as a path, and at launch replaces the selected profile's fields. `Base::new`
clears the selection when the profile's fields differ from them, so the
switcher never names a profile the fields do not match; choosing a profile
loads it as before. Each value is read alone: one of the
wrong type takes its default with a warning and leaves the rest of the file
as read, and the profile checks then apply.

Manage Profiles runs Rename, Delete, Export and Import on a list row through
`manage_profile(index, command)`, which does nothing when
`manage_state(command, Some(index))` is disabled: Rename, Delete and Export
need a row in the list, Import room in it.

In portable and explicit mode `launch::confine_caches` points
`MESA_SHADER_CACHE_DIR` and `__GL_SHADER_DISK_CACHE_PATH` at
`<settings>/cache/shaders`, unless the environment sets them, even empty; the
GTK frontend calls it before the toolkit or any thread starts.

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

## Command palette, tooltips and accessible names

`palette::entries`, through each controller's `palette(form)`, lists every
menu command in menu order with its menu path (`View > Theme`), its keys in
the platform's form and its enabled state from `command_state`, then one
`Connect: <name>` (Send) or `Receive: <name>` (Receive) entry per profile.
`palette::filter` keeps entries whose name holds the typed characters in
order, ignoring case and blanks, else whose menu path and name do; rows sort
by score (1 per character, 3 more right after the previous match, 5 more at a
word start), then enabled before disabled, then menu order. `run_entry` runs a
command through `command`, which ignores a disabled one, or switches profile.
Cut, Copy, Paste and Select All act on the focused field, so the frontend runs
them itself.

`labels::label` gives each control and window part its accessible name (also
a field's visible label) and hint from the catalog; `labels::tooltip` is the
disabled reason's text, or the hint followed by the command's keys from the
keymap in the platform's form. The key text field's hint says its text is
never shown or read aloud. A test fails when a control in `SendControl::ALL`,
`ReceiveControl::ALL` or `Part::ALL` lacks a name or hint, or two share a
name.

## Logging

`logs::install` puts the GUI logger behind the `log` facade before the
settings load. WARN and above go to stderr. INFO and above go to a ring of the
last 500 lines that Help > Show Log reads; a listener the frontend sets runs on
the logging thread after each line and must not log. Send's Copy Details
appends the last 20 ring lines that hold the row's file name as a whole word
(`logs::naming`). Help > Debug Log File calls `Logs::set_debug_file` on an
upkeep worker: the first time it creates `<settings>/logs` and opens
`<program>-<pid>.log` (owner-only on Unix), and QConvoy's crates then log at
DEBUG there, others at INFO. Turning it off stops the writes and keeps the
file open for the next toggle. Help > Open Log Folder creates
`<settings>/logs` the same way on an upkeep worker before it opens it, so the
folder opens before any log exists; a failure goes to the status line. At
each startup an upkeep worker deletes the `qconvoy-*.log` files in
`<settings>/logs` older than 7 days, whether or not the debug file is on.
Lines and the 10 MiB roll come from `qconvoy_core::logfile`, shared with the
CLI. The panic hook logs each panic with its thread and place.

## Update check

Help > Check for Updates, and the check at startup when "Check for updates at
startup" is on (off by default), run `update::check` on a worker:

| Channel | Endpoint | Offers |
|---|---|---|
| Stable | `https://api.github.com/repos/ajdailey/qconvoy/releases/latest` | final releases |
| Testing | `https://api.github.com/repos/ajdailey/qconvoy/releases?per_page=10` | final releases and release candidates |

`HttpsFetch` is `ureq` over `rustls` with the `aws-lc-rs` provider, which
offers the hybrid post-quantum group X25519MLKEM768 first: HTTPS only, the
server verified against the operating system's trust store
(`rustls-platform-verifier`), at most 3 redirects, 8 s for the whole request,
the body read up to 1 MiB. Each request builds its own `ureq` agent and drops
it on return, so its connection closes when the check ends instead of idling
in the agent's pool. A tag that does not parse as `vX.Y.Z` or
`vX.Y.Z-rcN` (`continuous` among them) is skipped, and so is a draft. Release
notes are escaped line by line and cut at 16 KiB characters; the release page
URL is built from the parsed tag. This build's version is `QCONVOY_VERSION`
at build time (CI sets it from a `v*` tag), else the crate version.

A manual check opens `Ask::Update` with what it found, the failure included,
and the two update options, which the dialog changes through
`set_update_options`. Each Check for Updates makes a new request. A channel
change sends `Request::CloseUpdate`, which closes the dialog showing the old
channel's result, and checks the new channel; a check still running is
superseded and its result dropped by generation. The check at startup opens
the dialog only for a newer release and logs the rest. Every failed check
logs a WARN naming the channel, the endpoint path and the error, escaped and
cut at 200 characters (`update::failure_log`). Each check reads the package marker on its worker
(`update::installed`): `package.txt` beside the binaries, holding `apt`,
`yum` or `winget`, read up to 64 bytes. A package-managed install
(`Install::Managed`) is told to update through its package manager and gets
no Open Release Page. Nothing is downloaded. Tests use a fake `Fetch` and make no
outbound call. `scripts/check-mvc.sh` fails when the CLI's dependency tree
holds an HTTP or TLS client.

## About

`About::new` assembles the dialog's title (`QConvoy Send 0.1.0`), the fixed
lines (description, `https://github.com/ajdailey/qconvoy`, copyright, license)
and the runtime facts: version, OS name, version and architecture, toolkit,
settings directory and mode. The frontend supplies the OS version and toolkit
line in `Startup::runtime`. `details` is the Copy Details text and holds no
key material. `about::licenses` returns `LICENSE` and `NOTICE`, compiled into
the binary. Help > Report an Issue opens `https://github.com/ajdailey/qconvoy/issues`.

## Tests

`cargo test -p qconvoy-app` drives both controllers against recording fake
views, which fail any call off the UI thread or after dispose, scripted
engines and `ManualDispatcher`, which fails a drain from a second thread. The
suites cover enablement and its reasons, busy on every exit path, the moves
(single rows, selections, first and last row, rows in transfer), send order,
cancel and delete during a transfer, the profile commands (save, rename,
delete, export, import, the full list), key entry and Show Key, the choosers,
Text tab file cleanup, the Received log cap, the profile and settings file
rules and keymap uniqueness, the palette filter, every control's name and
tooltip, the connection indicator per transition with its announce flag
(a failed Receive at Startup included, and no state shown again by a
refresh), each landed row's announcement, the
receiving count after the sessions end, the status line after a removal, the
watchdog's stall, panic and probe cases on a fake clock, the
coalesced writer, the release parser and version order, and the update dialog
over a fake `Fetch`. `lifecycle_tests` closes each controller right after
starting each operation, runs a seeded random sequence of actions before a
close, and moves a 9 MiB file between the two controllers over loopback. The
seed prints first; `QCONVOY_APP_STRESS_SEED` replays it and
`QCONVOY_APP_STRESS_ROUNDS` sets the rounds (default 20).
