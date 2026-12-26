# Testing

Unit and display tests of `qconvoy-gtk`. Crate overview:
[README.md](README.md).

## Running

- `cargo test -p qconvoy-gtk` runs the unit tests (menu model, accelerator
  and mnemonic forms, icon inking, the portal's color-scheme value, the drain
  budget) without a display.
- `tests/gui.rs` builds real windows on the main thread with its own harness.
  `scripts/test.sh` runs it under `xvfb-run -a` with the X11 backend; without
  a display it prints the reason and passes.
- A case waits on the effect it reads, bounded by the harness's `WAIT`
  (30 s): `wait_for` polls a check and `wait_until` a condition, `drain`
  waits for a low-priority idle task queued behind every ready task, and
  `settle` drains around a painted frame, so a queued style change and resize
  are laid out. No case pumps for a fixed time. The 100,000-row fill waits
  up to 120 s. Animations are off, so a painted frame shows no style
  transition part way through.
- The palette and switcher, Select All, Licenses and row-cap partial removal
  bounds fail only in a release build, where `scripts/slow-tests.sh` runs
  them (`scripts/gui-release.sh`); the row-cap add and Remove of every row
  fail past 100 ms in every build. Stall and late-probe checks read
  `qconvoy_app::watchdog::record`, never the 500-line log ring.

## Screenshots

`tests/shots.rs` writes the README and user guide screenshots for
`scripts/screenshots.sh` and does nothing without `QCONVOY_SCREENSHOTS`
([Screenshots](../../docs/building.md#screenshots)). `send::build_with` takes
the engine it delivers through, which holds two sessions open mid-file;
`receive::build_with` also takes the clock that fixes the landing times.

## Coverage

| File in `tests/gui/` | Guards |
|---|---|
| `send_cases.rs` | Send enablement and tooltips; keymap actions, accelerators and the `keys` controller; theme switch and icon ink; busy cursor and Cancel; bar focus return; Escape in search fields; context keys and menu points; About icon; row drag, row labels and move announcements; ordered quit and SIGTERM; palette and switcher at 256 profiles within 100 ms |
| `receive_cases.rs` | Receive fields, staging reset, disabled reasons and the key read; busy cursor; bar focus return; key file drop; the Received log at its 10,000-row cap and Select All within 100 ms; a loopback receiver and a quit that leaves no thread; mnemonics clear of the menu bar; a handler for every command; Manage Profiles |
| `focus_cases.rs` | Receive and Stop, Send and Cancel hand the focus to each other; prints where GTK leaves the focus with no handoff |
| `layout_cases.rs` | The layout rules at 100 % and 150 % zoom, at 1100 by 760 and at the least size, including the log row wrap |
| `indicator_cases.rs` | The indicator's word, tooltip and dot color for Receive and for a failing Test Connection |
| `about_cases.rs` | Licenses within 100 ms; the update channel width and a channel change |
| `cap_cases.rs` | 100,000 Send rows: every add task and Remove of every row, with its release of the old rows, held to 100 ms; Remove of every other row and of all but the first, with the release, held to 100 ms in a release build |

`the_watchdog_starts_after_the_first_frame` runs first, since only the
process's first window pays the one-time startup cost; it fails when the
watchdog starts with the window (measured).

## Not covered

The key cases call the bound shortcut's action, and no case runs a real drag
between processes. [`scripts/gui-check`](../../scripts/gui-check/README.md)
checks key delivery, drag and drop and the AT-SPI tree with real input under
X11 and Wayland.
