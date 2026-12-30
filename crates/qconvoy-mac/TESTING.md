# Testing

Icon and display tests of `qconvoy-mac`. Crate overview:
[README.md](README.md).

## Running

- `cargo test -p qconvoy-mac` runs `svg`'s tests and `tests/svg.rs`, which
  reads every icon in `assets/icons/`, on every platform.
- On macOS `tests/gui.rs` builds real windows on the test's main thread with
  its own harness, pumping the run loop in its default mode. The `test` and
  `coverage` jobs run it on the macOS runners, whose logged-in session draws
  windows.
- A case waits on the effect it reads, bounded by the harness's `WAIT`
  (30 s): `wait_for` polls a check, and `drain` waits for a marker block
  queued on the main queue behind every task a step queued. A fixed `pump`
  precedes no assertion; the watchdog cases keep their timed idle spells
  and blocks.
- Each case and each event the pump hands on run inside an autorelease
  pool, as under `NSApplication::run`. Without one, nothing AppKit
  autoreleases is freed: every closed sheet's window stays alive with its
  controls attached (measured on both macOS runners).
- The harness prints every Objective-C exception as it is thrown (`gui: objc
  exception`, with the throwing stack): AppKit ends the process on one raised
  inside its display flush without printing it.
- The 100 ms bounds fail only in a release build; `scripts/slow-tests.sh`
  runs the row-cap, zoom and Received log cases in release
  (`scripts/gui-release.sh`).
- Select All in the Received log holds `selectAll:` and the window's selection
  callback to 100 ms. AppKit's redraw after it is printed only: Core Animation
  can wait there on the GPU or its shader compiler, past 100 ms on both macOS
  runners, and on macos-15-intel in 8 of 230 runs with no Select All sent.
- Licenses is timed but not run in release on macOS, so its bound is not
  enforced there: on macos-15-intel the same sheet with a 14-character text
  passes 100 ms in 12 of 390 opens (the full text in 24 of 390), a delay of
  the sheet and the runner. On macos-15 (arm64) 0 of 525 opens pass it.
- Late-probe checks read `qconvoy_app::watchdog::record`, never the 500-line
  log ring.

## Screenshots

With `QCONVOY_SHOTS` naming a directory, `shot_cases.rs` writes PNGs in Light
and Dark to `<dir>/macos`, which the `test` job uploads: both windows, Send's
Text tab, and the About, Keyboard Shortcuts, palette, Show Log, Manage
Profiles, Command-Line Options, update, Save As, Preferences and Enter Key
dialogs.

## Coverage

| File in `tests/gui/` | Guards |
|---|---|
| `plumbing_cases.rs` | The watchdog start and an idle window's probe lines; keymap items, key equivalents and the application menu; theme switch; busy display; About; a handler for every command; the palette; Preferences; Return in Show Log; window tabbing off; the ordered quit and SIGTERM |
| `watch_cases.rs` | A run loop waiting in a mode that runs no posted task logs no late probe, while a blocking task still does |
| `receive_cases.rs` | Receive fields, staging reset, disabled reasons and the key read; the Received log at its 10,000-row cap and Select All with its callback within 100 ms, AppKit's redraw printed; a loopback receiver and the indicator; Manage Profiles; the Receive and Stop focus handoff |
| `send_cases.rs` | Send fields and disabled reasons; key file drop; Send keymap and table keys; moves, row and file drops, the row menu and a sending row's accessibility; the Text tab; the indicator over Test Connection; the Send and Cancel focus handoff; a disabled button's reason on hover |
| `layout_cases.rs` | The layout rules at 100 % and 150 % zoom, at 1100 by 760 and at the least size; the first display laid out without a resize; a zoom growing the window to its least size |
| `zoom_cases.rs` | Button bezels span their row, drop-down text centers in its bezel, table rows and headers scale with the zoom, read from pixels; an ended sheet's and a quit window's controls leave the zoom lists; the zoom task bound |
| `leak_cases.rs` | Each dialog's window and tables freed after it closes, and the window count and the live zoom-list entries back to their start |
| `about_cases.rs` | About's icon and text column; Licenses opens, timed (see Running) |
| `shot_cases.rs` | Both windows and ten dialogs draw in Light and Dark |
| `cap_cases.rs` | 100,000 Send rows: add, select, moves, a drag, theme switches and removals each timed; of a selection change only the window's task is held to 100 ms, and AppKit's part is printed |

## Not covered

- The focus handoff cases need Full Keyboard Access and print that they are
  not checked without it.
- The hover tooltip case checks only where the runner shows a tooltip.
