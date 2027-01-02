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
- A case waits on the effect it reads, bounded by the harness's `WAIT` (30 s),
  through `wait_for` or `drain`. A fixed `pump` precedes no assertion.
- Each case and each event the pump hands on must run inside an autorelease
  pool, or every closed sheet's window stays alive.
- The harness prints every Objective-C exception as it is thrown: AppKit ends
  the process on one raised inside its display flush without printing it.
- The 100 ms bounds fail only in a release build, where
  `scripts/slow-tests.sh` runs the row-cap, zoom and Received log cases
  (`scripts/gui-release.sh`). Two times are printed only: AppKit's redraw after
  Select All in the Received log, and Licenses, whose sheet passes 100 ms on
  macos-15-intel at times whatever its text.
- Late-probe checks read `qconvoy_app::watchdog::record`, never the 500-line
  log ring.

## Screenshots

With `QCONVOY_SHOTS` naming a directory, `shot_cases.rs` writes PNGs of the
windows and dialogs in Light and Dark to `<dir>/macos`, which the `test` job
uploads.

## Coverage

| File in `tests/gui/` | Guards |
|---|---|
| `plumbing_cases.rs` | The watchdog start, keymap and application menu, theme, busy display, a handler for every command, the palette, Preferences, the ordered quit and SIGTERM |
| `watch_cases.rs` | A waiting run loop logs no late probe, a blocking task does |
| `receive_cases.rs` | Receive fields and key read, the Received log at its cap, a loopback receiver, Manage Profiles, the focus handoff |
| `send_cases.rs` | Send fields, keys, moves, drops, the Text tab, the indicator, the focus handoff |
| `allow_cases.rs` | The Allow from error and disabled Receive |
| `placeholder_cases.rs` | The drawn contrast of every placeholder, hint label, error, link and status text in each theme; a long placeholder cut at the end |
| `disabled_icon_cases.rs` | The drawn contrast of a disabled button's icon beside that of its text, across theme, Increase Contrast and enabled-state switches, in a main window and an open dialog |
| `layout_cases.rs` | The layout rules at 100 % and 150 % zoom and at the least size |
| `zoom_cases.rs` | Bezels, drop-down text and table rows scale with the zoom; the zoom task bound |
| `leak_cases.rs` | Each dialog's window, tables and zoom-list entries freed after it closes |
| `about_cases.rs` | About's layout; Licenses, timed |
| `shot_cases.rs` | Both windows and ten dialogs draw in Light and Dark |
| `cap_cases.rs` | 100,000 Send rows: add, select, moves, a drag, theme switches and removals, timed |

## Not covered

- Text contrast with Increase Contrast, unless the system setting is on;
  the case prints whether it is.
- Disabled icons with Increase Contrast outside a GitHub runner, unless the
  system setting is on: the case changes the setting of the whole session, so it
  does so only where `GITHUB_ACTIONS` is set.
- The focus handoff cases need Full Keyboard Access and print that they are
  not checked without it.
- The hover tooltip case checks only where the runner shows a tooltip.
