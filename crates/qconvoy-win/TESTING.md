# Testing

Display tests of `qconvoy-win`. Crate overview: [README.md](README.md).

## Running

- `tests/gui.rs` builds hidden windows on the test's main thread with its own
  harness and drives them with messages; no case sends real input. It runs on
  the Windows runners of CI's `test` and `coverage` jobs.
- A case waits on the effect it reads, bounded by the harness's `WAIT`
  (30 s): `wait_for` polls a check, and `drain` waits for a marker task
  queued behind the frame's deferred tasks, so every task a step queued has
  run. A fixed `pump` precedes no assertion.
- A drop goes through `sys::droptarget::simulate`, which calls the registered
  target's `DragEnter`, `DragOver` and `Drop` with a shell data object holding
  the paths.
- Licenses, the zoom case and the row-cap cases fail past 100 ms only in a
  release build; `no_ui_task_passed_its_bound` fails on any stall of the run
  in every build. Stall checks read `qconvoy_app::watchdog::record`, never
  the 500-line log ring. `scripts/slow-tests.sh` runs Licenses, the zoom
  case and the row-cap cases in release (`scripts/gui-release.sh`).

## Screenshots

With `QCONVOY_SHOTS` set, `shot_cases.rs` writes a `WM_PRINT` BMP of each
window and dialog of both programs in Light and Dark at 100 % and 150 % zoom.
CI uploads them as `layout-shots-<runner>`, named after the test job's runner
image (`windows-latest`, `windows-11-arm`).

## Coverage

| File in `tests/gui/` | Guards |
|---|---|
| `cases.rs` | Keymap menu items, ids and accelerators; menu and program icons; the theme chosen at start; Receive enablement, tooltips and busy cursor; the Received log at its 10,000-row cap; every frame command's window; a dialog answer; key file drop; a zoom that keeps the window icons; Quit, `WM_ENDSESSION` and console close run the ordered quit and leave no thread; no UI task past 100 ms |
| `send_cases.rs` | Send menus and row menu; the view following the controller; busy cursor; moves and a row drag; table and key field drops; the Text tab; a loopback send that lands in a Receive window; a quit that revokes the drop targets |
| `theme_cases.rs` | Live switches restyle both programs and an open dialog, read from `WM_PRINTCLIENT` pixels; a dark start back to light; System following the app mode; menu bar and scroll bars after every switch; a switch back renders no icon, and the first renders none on the UI thread |
| `icon_cases.rs` | A switch before the worker's icon render waits for it and renders no icon on the UI thread; while it waits, a context menu renders none; a new icon size waits for its render; after a panicked render the next switch renders and applies its icons |
| `title_cases.rs` | Dialog title bars across 20 app-mode changes; a switch closes an open pop-up menu (skipped on windows-11-arm, where the menu does not open); the arrow icons |
| `window_cases.rs` | Windows and dialogs inside the work area; row menu states; the staging reset tip; Manage Profiles with no profile; UI Automation names of Browse buttons and tables; the fingerprint Tab stop; mnemonics clear of the menu bar |
| `layout_cases.rs`, `shot_cases.rs` | The layout rules at 100 % and 150 % zoom in both programs and every dialog, in Light and Dark |
| `render_cases.rs` | Every control's enabled state equals the controller's; disabled button text under Dark at most 160 of 255 bright; the disabled icon button draws no text |
| `focus_cases.rs` | Receive and Stop, Send and Cancel hand the focus to each other |
| `edit_cases.rs` | Edit margins stay 0 after a zoom and a theme switch |
| `indicator_cases.rs` | The indicator's word, UI Automation name and dot color |
| `announce_cases.rs` | An in-process UI Automation client hears each change once over a loopback send; prints whether a notification on a static's host provider arrived |
| `about_cases.rs` | About's part timings; Licenses within 100 ms; Licenses past 32,767 characters, its copy while it fills and its top line after; the update dialog handle |
| `startup_cases.rs` | A rejected command line reaches the `Notice` once with the escaped reason and usage; an accepted one reaches none |
| `cap_cases.rs` | 100,000 Send rows keep every UI task under 100 ms, the menu icons timed from the worker-rendered cache; Add Folder of 100,000 files keeps the window answering `WM_NULL` under 100 ms (release only) |

## Not covered

- Real key and pointer input: a real row drag, an Explorer drag, edge scroll.
- The choosers.
- The dark look on screen: tooltips, check boxes, pop-up menus, the file
  choosers.
- The menu bar while a menu is open.
- A DPI change.
- Tooltips over disabled controls.
- What Narrator reads.
- The real error box.
