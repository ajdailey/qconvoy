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
- A case waits on the effect it reads, bounded by the harness's `WAIT` (30 s),
  through `wait_for`, `wait_until`, `drain` or `settle`. No case pumps for a
  fixed time.
- Some 100 ms bounds fail only in a release build, where
  `scripts/slow-tests.sh` runs them (`scripts/gui-release.sh`); the row-cap add
  and Remove of every row fail past 100 ms in every build. Stall and late-probe
  checks read `qconvoy_app::watchdog::record`, never the 500-line log ring.

## Screenshots

`tests/shots.rs` writes the README and user guide screenshots for
`scripts/screenshots.sh` and does nothing without `QCONVOY_SCREENSHOTS`
([Screenshots](../../docs/building.md#screenshots)).

## Coverage

| File in `tests/gui/` | Guards |
|---|---|
| `send_cases.rs` | Send enablement, keymap, theme, focus return, context menus, row drag, announcements, the ordered quit, the palette and switcher at 256 profiles |
| `receive_cases.rs` | Receive fields, key read and drop, the Received log at its cap, a loopback receiver, a handler for every command, Manage Profiles |
| `allow_cases.rs` | The Allow from error and disabled Receive; the contrast of placeholders, error texts, the link, dim labels and column headers in both themes; a long placeholder's ellipsis |
| `focus_cases.rs` | The focus handoff |
| `layout_cases.rs` | The layout rules at 100 % and 150 % zoom and at the least size |
| `indicator_cases.rs` | The connection indicator |
| `about_cases.rs` | Licenses within 100 ms; the update channel |
| `cap_cases.rs` | 100,000 Send rows: adds and removals within 100 ms |

`the_watchdog_starts_after_the_first_frame` runs first, since only the
process's first window pays the one-time startup cost; it fails when the
watchdog starts with the window (measured).

## Not covered

The key cases call the bound shortcut's action, and no case runs a real drag
between processes. [`scripts/gui-check`](../../scripts/gui-check/README.md)
checks key delivery, drag and drop and the AT-SPI tree with real input under
X11 and Wayland.
