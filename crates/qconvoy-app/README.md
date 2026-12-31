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
| `base` | `Base`, embedded in both controllers: the settings files, profiles, theme and zoom, the key read, open dialogs |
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
| `ink` | `Ink`, the colors of error texts, links and hints |
| `connection` | `Connection`, the connection indicator's state, and its dot colors |
| `tasks` | `Tasks`, the one start path for workers, the busy count and `Site`, the start-site table |
| `dispatch` | `Dispatcher`, the path from a worker to the UI thread; `ManualDispatcher` for tests |
| `watchdog` | `Runner` (task timing, caught panics), `Breadcrumb`, `Probe`, the watchdog thread and the stall `record` |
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
| `launch` | The GUI command line (`--settings`), the text a rejected one reports (`resolve`), the settings and shader cache directories |

## Threading

A controller lives on the UI thread and is not `Send` (it holds a
`PhantomData<Rc<()>>`), so the compiler rejects a call from a worker. A view
method runs on the UI thread only. Work that reads or writes a file, opens a
socket or walks a folder runs on a worker started by `Tasks::start`, which
returns its result as a message; the frontend's `Dispatcher` passes the
message to the controller's `handle` on the UI thread. No worker waits on the
UI thread.

`Tasks::start` takes a `Site`, whose `Shows` says how the site is displayed:
`Busy` raises the busy count, `Progress` is a send session whose rows show
progress, `Upkeep` shows nothing. A guard lowers the count when the thread ends,
a panic and a refused start included. The test
`every_site_is_listed_and_started` fails when a `Site` is added or changed
without its table row, or when a file other than `tasks.rs` calls `spawn`.
Clippy `disallowed_methods` keeps thread creation inside `Workers`.

A running batch or receiver is not counted busy. Work stopped on its own (the
batch, each row's delivery, the receiver, an add, a Test Connection) runs on a
`Run`, a child `Workers` owner. Cancel cancels the run and bumps the operation's
generation; a result of an older generation is dropped. Key reads, batches and
receivers carry generations the same way.

Every key load goes through `Base::key_loaded` or `Base::key_failed`.

`Tasks::close` refuses new work, cancels the owner and every live run, then
joins all of them inside one bound. A controller's `close(bound)` publishes
the settings (the window size and the last-used fields are published only
there), then closes the tasks; call it once the window is hidden. It returns
a `CloseReport` naming threads still running, a settings write stuck past the
bound included, and threads that panicked.

## Event-loop watchdog

Each frontend's dispatcher runs every UI-thread task through
`watchdog::Runner::run` under a static label, and every paint, layout and
input handler enters the same `Breadcrumb`. A task over 100 ms logs one WARN
with its label and the breadcrumb. A panic is caught and logged the same way,
and the loop continues; more than 10 panics within 1 s return `Ran::Quit`, and
the frontend runs the ordered quit and exits nonzero.

`start_watchdog` starts the watchdog thread, which posts a `Probe` every
250 ms through a closure the frontend supplies. A probe still waiting 100 ms
after its post logs a WARN with the innermost open label, or names an empty
breadcrumb (time in the toolkit or the OS).

A frontend that can see its loop wait builds the probe with
`Probe::with_waiting` and reports each wake to `Probe::woke`, so a late wake
from the OS, or a loop mode that runs no posted task, logs no stall. macOS does
this; Win32 and GTK use `Probe::default`, whose lateness counts from the post.

Display tests read stalls from `watchdog::record`, which counts every stall and
late-probe WARN of the process, never from the 500-line log ring, which evicts
them.

`parts::begin` and `parts::mark` time the parts of a UI task (dialog creation,
layout, theme, show, worker join). The record is logged beside the stall WARN,
and `parts::slow` keeps those past 100 ms. The display tests print
`parts::report` at the end of a run, for `scripts/repeat-gui.sh`.

## Send

Table order is send order: each free session (1 to 4) takes the topmost Queued
row. A row in transfer moves in the table and keeps its transfer. Remove
Selected skips rows in transfer; Delete removes them too and cancels their
delivery first. Neither deletes a source file.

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
while a row is Queued or Canceled; it returns Canceled rows to Queued, and the
outbox's message id resumes each from its last confirmed chunk. Failed,
Outcome unknown and Landed rows are not sent again.

File > Export CLI Configuration writes a `qconvoy.toml` `[send]` section for the
CLI's `--config`, with an absolute key file path, since the CLI resolves a
relative one against its own base. The key itself is never written.

The Text tab queues at most 1 MiB as one row, written to a new owner-only file
under `<settings>/text/` and offered as `text-YYYYMMDD-HHMMSS.txt` (UTC). The
file is removed when its row lands or leaves the table, at close, and at the
next start.

Add Files and Add Folder walk on a worker through `sender::collect` and stop
at 100,000 rows (`MAX_ROWS`). An add is ignored while another add or a Test
Connection runs. The controller inserts an add in chunks, one per UI task, so
the loop paints and takes input between chunks; Cancel drops the chunks not
yet inserted and keeps the rows already in the table.

`send::pace` sizes each chunk to fit `ADD_TASK` (5 ms). Do not size a chunk from
the last task alone: a task's time includes waits for a CPU, and on a loaded
host the chunks fall to one row.

Every view update must cost what it changes, not the table's length:

- `SendView` receives each change alone (`send::change`): inserted rows,
  removed index ranges, a move as the new order in index ranges, and one
  changed row by index.
- A table holds its rows as `change::Rows`, one pointer per row, and a move works
  in place: moving the first of 100,000 rows to the end shifts pointers, not the
  rows' 28 MB.
- A refresh passes `set_controls` and `set_commands` only the states that
  changed since its last call.
- A removal of `ADD_CHUNK` rows or more is freed on a worker, since freeing
  100,000 rows on the UI thread took up to 39 ms (measured, debug build). It
  starts at the end of the refresh: the view's own changes use the same allocator
  and would wait for it.

## Receive

The receiver runs on its own `Run`:

- Receive binds and starts it on a worker; Stop closes the run on a worker
  within 10 s. Address, port, Allow from, folders and key are disabled while
  it runs.
- `ReceiveFields::allow` keeps the Allow from text as typed and stored, and
  the receiver starts with `allow_list()`. While it does not parse, Receive
  is disabled (`Reason::AllowInvalid`) and `ReceiveView::set_allow_error`
  shows the entry. A stored value that does not parse is kept with a load
  warning rather than dropped, since the empty default admits every address.
  A stored array reads as its entries, and another type as its TOML text.
- `ReceiveFields::from_disk` logs a stored setting it does not know. When no
  list is stored beside it, `allow` becomes `unknown-setting:<name>`, which
  does not parse, so a misspelled `allow` disables Receive and Receive at
  Startup until the operator edits the field.
- Switching profile stops the receiver, and asks first while
  `Receiver::transfers` is above zero.
- With Receive at Startup on, the receiver starts once the key is read.
- The status line shows the count of authenticated sessions; after a failed
  start it keeps the reason.

The Received log keeps the newest 10,000 rows in id order. Landed names are
escaped before they reach the view. The From column is empty for a landing
finished at start from its landing record. Show in Folder and Copy Path are
`Request`s the view carries out; the controller never opens a received file.

Generate Key and Export Key write owner-only files and never replace an
existing file, even after a chooser confirmed the replacement. Export Key is
enabled only while a valid key is loaded.

## Connection indicator

Each controller computes a `Connection` after every change and passes it to
`WindowView::set_connection` when it differs from the one shown. Every change
after the first state shown is announced.

| State | Dot | Send | Receive |
|---|---|---|---|
| `Idle` | grey | no test or batch running, and the last one did not fail to connect | stopped or stopping |
| `Pending` | amber | Test Connection running; a delivery connecting, or once a retry starts | starting |
| `Up` | green | a delivery connected, sending, or waiting on a retry with its session up | listening |
| `Failed` | red | the last test failed; a delivery lost its connection and waits to retry; a batch ended with a failed row and never connected | the last start failed |

While a delivery waits to retry without a session, or after a failed source
read, the status line shows its error and wait in place of the counts; a failed
source read does not turn the indicator `Failed`. A batch that connected ends
`Idle` even when rows failed. `Connection::rgb` gives each dot color for Light
and Dark at 3:1 or more against the window backgrounds (unit test).

## Settings and profiles

The settings directory comes from `qconvoy_core::settings` (explicit,
portable, per user); a program's own settings file beside the binary does
not select portable mode. Each program has its own files there:

| File | Holds |
|---|---|
| `qconvoy-send.toml`, `qconvoy-receive.toml` | theme, window size, Debug Log File, update options, Receive at Startup, the last-used fields (`[last]`) |
| `qconvoy-send-profiles.toml`, `qconvoy-receive-profiles.toml` | the profiles and the selected id |

- Both files are read with a 1 MiB cap. A file over it, unparsable, or of
  another version is kept as `<name>.invalid` and the defaults load with one
  WARN; a write over the cap is refused with the file left as it was.
- `load` reads both on the calling thread before the first window, so the
  theme is known before anything is drawn. Zoom is not stored.
- There is no single instance: two copies of one program write the same
  settings file, and the last write wins.

Each file has one `Flush`, which writes the latest snapshot after 250 ms on an
upkeep worker. Close writes the latest snapshot inside the close bound. A
failed write is logged and shown on the status line.

Profiles:

- Each has a stable 16-digit hexadecimal id; the selection is stored by id.
- At load an entry with a malformed or repeated id or an invalid name is
  dropped with a warning, and so are entries past 256.
- Names are 1 to 100 characters, unique ignoring ASCII case, with no control
  or format character.
- A profile stores the key FILE PATH, never the key. A profile without a key
  path asks for the key text when selected and holds it in memory only.
- In explicit and portable mode a path under the base is stored relative. A
  stored relative path with a `..`, root or prefix component is dropped, so a
  profile cannot reach outside the base.
- Export writes one profile with absolute paths. Import reads at most 1 MiB,
  needs exactly one valid profile, skips an id already present and suffixes a
  taken name with ` (n)`.

`[last]` holds the fields at close in the profile's stored form and at launch
replaces the selected profile's fields. `Base::new` clears the selection when
the profile's fields differ, so the switcher never names a profile the fields
do not match. A value of the wrong type takes its default with a warning.

Manage Profiles runs Rename, Delete, Export and Import through
`manage_profile`, which does nothing when `manage_state` disables the
command.

In portable and explicit mode `launch::confine_caches` points
`MESA_SHADER_CACHE_DIR` and `__GL_SHADER_DISK_CACHE_PATH` at
`<settings>/cache/shaders`, unless the environment sets them; the GTK
frontend calls it before the toolkit or any thread starts.

## Keymap and catalog

`keymap::commands(program)` lists every command in menu order with its menu,
separator group, keys, scope and item kind. Every command except Check for
Updates has keys. `Scope::Table` keys (Delete, Shift+Delete, the Alt moves)
act only while the table has focus. `Keys::text` writes keys in the Windows,
GTK or macOS form; macOS adds Cmd to the Option moves. Labels mark the
mnemonic with `&`. Tests keep keys unique per program and platform form and
mnemonics unique in each menu.

Key text crosses the view seam only as `view::Secret`, which is zeroized on
drop and whose `Debug` shows no text.

## Command palette, tooltips and accessible names

`palette::entries` lists every menu command in menu order, then one `Connect:
<name>` (Send) or `Receive: <name>` (Receive) entry per profile.
`palette::filter` keeps entries that hold the typed characters in order; rows
sort by score, then enabled first, then menu order. `run_entry` runs a command
through `command`, which ignores a disabled one, or switches profile. Cut,
Copy, Paste and Select All act on the focused field, so the frontend runs them
itself.

`labels::label` gives each control and window part its accessible name and
hint; `labels::tooltip` is the disabled reason's text, or the hint followed by
the command's keys. The key field's hint says its text is never shown or read
aloud. A test fails when a control or part lacks a name or hint, or two share a
name.

## Focus handoff

Each frontend moves the focus when a render disables the focused control, in
its `focus` module:

1. to the first enabled control `enablement::takeovers` lists (Receive and
   Stop, and Send and Cancel, to each other; Cancel to Test Connection when
   Send is off);
2. else forward, as Tab moves it;
3. then to the first takeover at the first later render that enables it,
   while the focus has not moved.

The takeovers are found among all the window's controls, since a render
carries only the changed states.

## Logging

`logs::install` puts the GUI logger behind the `log` facade before the
settings load. WARN and above go to stderr. INFO and above go to a ring of the
last 500 lines that Help > Show Log reads; a listener the frontend sets runs on
the logging thread after each line and must not log. Send's Copy Details
appends the last 20 ring lines that name the row's file (`logs::naming`).

Each of these runs on an upkeep worker:

- Help > Debug Log File opens `<settings>/logs/<program>-<pid>.log` (owner-only
  on Unix); QConvoy's crates then log at DEBUG there, others at INFO. Turning
  it off stops the writes and keeps the file open.
- Help > Open Log Folder creates `<settings>/logs` before it opens it.
- At each startup, `qconvoy-*.log` files in `<settings>/logs` older than 7
  days are deleted.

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
offers the hybrid post-quantum group X25519MLKEM768 first:

- HTTPS only; the server is verified against the operating system's trust
  store (`rustls-platform-verifier`).
- At most 3 redirects, 8 s for the whole request, a body of up to 1 MiB.
- Each request builds its own `ureq` agent and drops it on return, so no
  connection stays open after the check.
- A failure is reported through the catalog as unreachable, no secure
  connection, or an HTTP status.

A tag that does not parse as `vX.Y.Z` or `vX.Y.Z-rcN` (`continuous`
among them) is skipped, and so is a draft. Release notes are escaped line by
line and cut at 16 KiB characters; the release page URL is built from the
parsed tag. This build's version is `QCONVOY_VERSION` at build time (CI sets
it from a `v*` tag), else the crate version.

A manual check opens `Ask::Update` with its result, a failure included, and
the two update options. A channel change closes the dialog
(`Request::CloseUpdate`) and checks the new channel. The check at startup opens
the dialog only for a newer release and logs the rest. The WARN of a failed
check and the dialog show the error escaped and cut at 200 characters
(`update::excerpt`).

Each check reads the package marker (`update::installed`): `package.txt`
beside the binaries, holding `apt` or `yum`, read up to 64 bytes. A
package-managed install is told to update through its package manager and gets
no Open Release Page. Nothing is downloaded. Tests use a fake `Fetch` and make
no outbound call.
`scripts/check-mvc.sh` fails when the CLI's dependency tree holds an HTTP or
TLS client.

## About

`About::new` assembles the dialog's title, the fixed lines and the runtime
facts; the frontend supplies the OS version and toolkit in `Startup::runtime`.
`details` is the Copy Details text and holds no key material.
`about::licenses` returns `LICENSE` and `NOTICE`, compiled into the binary.

## Tests

`cargo test -p qconvoy-app` drives both controllers against recording fake
views, which fail any call off the UI thread or after dispose, scripted
engines, and `ManualDispatcher`. `lifecycle_tests` closes each controller right
after starting each operation and runs a seeded random sequence of actions. The
seed prints first; `QCONVOY_APP_STRESS_SEED` replays it and
`QCONVOY_APP_STRESS_ROUNDS` sets the rounds (default 20).
