# Testing

Display tests of `qconvoy-win`. Crate overview: [README.md](README.md).

## Running

- `tests/gui.rs` builds hidden windows on the test's main thread with its own
  harness and drives them with messages; no case sends real input. It runs on
  the Windows runners of CI's `test` and `coverage` jobs.
- A case waits on the effect it reads, bounded by the harness's `WAIT` (30 s),
  through `wait_for` or `drain`. A fixed `pump` precedes no assertion.
- A drop goes through `sys::droptarget::simulate`, which calls the registered
  target with a shell data object.
- Licenses, the zoom case and the row-cap cases fail past 100 ms only in a
  release build, where `scripts/slow-tests.sh` runs them
  (`scripts/gui-release.sh`); `no_ui_task_passed_its_bound` fails on any stall
  of the run in every build. Stall checks read
  `qconvoy_app::watchdog::record`, never the 500-line log ring.

## Screenshots

With `QCONVOY_SHOTS` set, `shot_cases.rs` writes a `WM_PRINT` BMP of each
window and dialog of both programs in Light and Dark at 100 % and 150 % zoom.
CI uploads them as `layout-shots-<runner>`, named after the test job's runner
image (`windows-latest`, `windows-11-arm`).

## Coverage

| File in `tests/gui/` | Guards |
|---|---|
| `cases.rs` | Menus and accelerators, Receive enablement, the Received log at its cap, every frame command's window, the ordered quit on each stop path, no UI task past 100 ms |
| `send_cases.rs` | Send menus, moves, drops, the Text tab, a loopback send that lands in a Receive window |
| `allow_cases.rs` | The Allow from error and disabled Receive; the contrast of cues, the error, the hint labels and the About link in both themes; a long cue's ellipsis |
| `theme_cases.rs` | Live switches restyle both programs and an open dialog, read from pixels; System following the app mode |
| `check_cases.rs` | Check box text in the Receive window and both update dialogs: 4.5:1 in both themes, after a switch and a dark start; its place under Dark as under Light at each zoom, with the mnemonic underline and the focus rectangle; a contrast theme keeps Windows' text |
| `icon_cases.rs` | A switch or new icon size waits for the worker's render; a panicked render is started again |
| `title_cases.rs` | Dialog title bars across app-mode changes; a switch closes an open pop-up menu (skipped on windows-11-arm, where the menu does not open) |
| `window_cases.rs` | Windows and dialogs inside the work area; row menu states; UI Automation names; the fingerprint Tab stop |
| `layout_cases.rs`, `shot_cases.rs` | The layout rules at 100 % and 150 % zoom in both programs and every dialog, in Light and Dark |
| `render_cases.rs` | Every control's enabled state equals the controller's; disabled button text under Dark |
| `focus_cases.rs` | The focus handoff |
| `edit_cases.rs` | Edit margins stay 0 after a zoom and a theme switch |
| `indicator_cases.rs` | The indicator's word, UI Automation name and dot color |
| `announce_cases.rs` | A UI Automation client hears each change once over a loopback send |
| `about_cases.rs` | Every line of the About details visible at each zoom; Licenses within 100 ms and past 32,767 characters; the update dialog handle |
| `startup_cases.rs` | A rejected command line reaches the `Notice` once |
| `cap_cases.rs` | 100,000 Send rows keep every UI task under 100 ms; Add Folder of 100,000 files keeps the window answering (release only) |

## Not covered

- Real key and pointer input: a real row drag, an Explorer drag, edge scroll.
- The choosers.
- The dark look on screen: tooltips, pop-up menus, the file choosers.
- The menu bar while a menu is open.
- A DPI change.
- Tooltips over disabled controls.
- What Narrator reads.
- The real error box.
