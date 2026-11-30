# qconvoy-win

`qconvoy-win` holds the Win32 views of the QConvoy desktop programs on
Windows, over the `windows` crate; `qconvoy-gui`'s `qconvoy-receive` calls
`receive::run`. The views implement `qconvoy-app`'s view traits and forward
every input to its controllers; they decide no enabled state and hold no
domain state. On Linux and macOS the crate is empty. `qconvoy-send` has no
Win32 window yet; the frame, dialogs and plumbing here are shared, so its
window adds only its own controls.

## Map

| Module | Responsibility |
|---|---|
| `sys` | Every Win32 call and every `unsafe` block: windows, the window procedure, controls, menus, GDI objects, SVG rendering, choosers and the shell, theme and announcements, process setup |
| `frame` | `Frame`: what both windows share, every `WindowView` call, deferred UI work, the window messages both handle, the ordered quit |
| `frame::commands` | `handler`, the handler of every command |
| `frame::run` | The program's `run`: settings, logger, process setup, message loop, exit code |
| `receive` | `qconvoy-receive`: `App` over `ReceiveController`, its controls, layout and `WinReceiveView` |
| `shell` | `Shell`: the controller slot and the watchdog `Runner` every handler goes through |
| `dispatch` | `WinDispatcher`, the path from a worker to the UI thread |
| `menus` | The menu bar, context menus and accelerators from the keymap |
| `icons` | UI icons inked for the theme; the program icons |
| `theme` | Light, Dark and System at start: colors and control themes |
| `layout` | Row layout sized from the font |
| `form` | `Dialog`, the helper every dialog is built on |
| `dialogs`, `about`, `help`, `palette`, `manage`, `fieldmenu` | The `Ask` dialogs, Show Key and text windows; About and the update dialog; Show Log and Keyboard Shortcuts; the command palette; Manage Profiles; a text field's menu |

## Platform module

Every `unsafe` block is in `sys`, each with a `// SAFETY:` comment; the crate
denies `unsafe_code` elsewhere through the workspace lints. `sys` exposes
handles as values (`Hwnd` is a number, so it crosses threads for a post) and
decodes the messages the frontend handles into `sys::Event`. A window of the
crate's class owns an `Rc<dyn Handler>` in `GWLP_USERDATA` from
`WM_NCCREATE` to `WM_NCDESTROY`. An edit or list control is subclassed, and
its keys and context menu reach the handler of its top-level window as
`Event::Key` and `Event::ContextMenu`. A panic in a handler is caught in the
window procedure and logged.

## Threading

The controller lives in `Shell` on the UI thread. A handled message reaches
it through `Shell::with`, which runs the call under a static label on the
event-loop watchdog's `Runner`. A view method that sets a control can make
the control notify its parent (`EN_CHANGE` on `SetWindowTextW`) while the
controller is borrowed; that call is skipped, since the change came from the
controller.

`WinDispatcher::post` queues a worker message and posts `WM_APP + 1` to the
main window unless a wake is pending. The window drains the queue for at most
30 ms (`DRAIN_BUDGET`) per wake and posts another wake for the rest. The
watchdog's probe posts `WM_APP + 2`, a log line `WM_APP + 3`. The watchdog
starts from a 1 ms timer set after the window is built: `WM_TIMER` comes after
the first `WM_PAINT`.

Work a controller call starts on the window (a dialog, the window's close, a
selection report) is queued with `Frame::defer` and runs from `WM_APP + 4`,
never inside the controller call. Dialog answers reach the controller the
same way. A file chooser, a popup menu and the menu bar run their own modal
loops; they run outside the `Runner`, so the time a menu stays open is not a
stall, and the loop they run still dispatches posted wakes.

Opening a URL or a folder uses `ShellExecuteExW` with `SEE_MASK_ASYNCOK`, and
Show in Folder `SHOpenFolderAndSelectItems`; each shows the busy cursor for
1 s and runs under the `Runner`, so a slow call logs its stall. The crate
starts no thread.

## Menus and keys

A command's menu id is its position in `keymap::commands` plus 1000. An item
reads `label<Tab>keys`, keys in the Windows form, with the label's `&`
mnemonic. Window-scope keys are one accelerator table (`TranslateAcceleratorW`
on the main window), except Cut, Copy, Paste and Select All, which the focused
edit handles; the menu items send `WM_CUT`, `WM_COPY`, `WM_PASTE` or
`EM_SETSEL` to it, and Select All on the Received log selects every row.
Table-scope keys act in the table's key handler. `=`, `-`, `.` and `/` map to
the US-layout `VK_OEM_*` keys.

`IsDialogMessageW` runs for every top-level window: Tab and Shift+Tab move in
creation order, which `sys::window::order` sets to reading order with each
field's label right before it. Shift+F10 and the Menu key reach a control as
`WM_CONTEXTMENU` without a point: the Received log opens its menu below the
focused row's first column, an edit below the caret; a right click opens at
the pointer, after the list selected the row under it. A control that an
enablement change disables while it has the focus passes the focus to the
next Tab stop.

Every menu item has an icon from `assets/icons/ui/`, faded while disabled;
check and radio items show the checked or unchecked icon of their state.
The assets hold no arrow icons, so the move commands use the zoom icons.

## Dialogs

Every dialog is a `form::Dialog`: owned by the window that opened it (Manage
Profiles while it is open, else the main window), the owner's icons, the
window's theme and zoom, the owner disabled while it is open, Enter for the
default button (`IDOK`), Escape and the close box for Cancel (`IDCANCEL`),
and the focus returned to the control that had it. An `Ask` dialog answers
once; a dialog closed any other way answers Cancel. Key text is read with
`controls::secret_text`, whose buffers are zeroized, and the field is cleared.
The ordered quit destroys every open dialog.

## Theme

View > Theme applies to the main window when chosen; System reads Windows'
app mode (`AppsUseLightTheme`) once at start. Dark sets
`DWMWA_USE_IMMERSIVE_DARK_MODE`, the `DarkMode_Explorer`, `DarkMode_CFD` and
`DarkMode_ItemsView` control themes, list view colors and `WM_CTLCOLOR*`
colors; Light restores the default themes. The menu bar and check box text
stay light: Windows has no documented dark form of either. Dialogs open at a
switch keep their theme. Following an OS change while running is not built.

## DPI and zoom

The process is per-monitor DPI aware (v2). Fonts are the system message font
at the window's DPI, scaled by the zoom; the layout is in multiples of the
font's height, so zoom and DPI scale every row. `WM_DPICHANGED` moves the
window to the suggested rectangle and rebuilds fonts and icons; a dialog moved
to another monitor keeps its font.

## Icons

The SVGs are compiled in and rendered by Direct2D's SVG renderer on a WIC
bitmap (Windows 10 1703 or later) at the system's small icon size for the
DPI, inked `#303030` or `#e6e6e6`. The window icons are the program SVG at the
small and large icon sizes; About shows the variant of the theme.

## Accessibility

A field's accessible name is the label right before it in z-order; buttons
and check boxes are named by their text, and the icon-only staging reset
button by its window text. Tooltips come from `labels::tooltip` with the keys
in the Windows form and `TTS_NOPREFIX`, so `&` stays literal. Each control has
a tool on itself and a rectangle tool on its parent, which receives the
pointer over a disabled control. An announcement sets the status line and
raises `UiaRaiseNotificationEvent` on it.

## Ordered quit

The window's close, File > Quit, `WM_ENDSESSION` (logoff and shutdown) and a
console close all run `Frame::quit` once: it publishes the window size in
logical pixels, destroys the open dialogs, hides the window, calls the
controller's `close(10 s)`, which stops a running receiver, and disposes the
dispatcher and the log listener. A console event posts `WM_CLOSE`; for a
close, logoff or shutdown its handler then waits until `run` has written its
last log line and called `process::stop_finished`, since Windows ends the
process when the handler returns. A program built for the `windows`
subsystem has no console and gets `WM_QUERYENDSESSION` and `WM_ENDSESSION`
instead. The exit code is 0 after a clean close and 1 when a thread outlived
the bound or a worker panicked.

## Testing

`tests/gui.rs` builds hidden windows on the test's main thread with its own
harness and drives them with messages; no case sends real input. It runs on
the Windows runners of CI's `test` and `coverage` jobs.

| Case | Checks |
|---|---|
| `menus_and_accelerators_cover_the_keymap` | Every keymap command has its menu item, text and id; every window-scope key is one accelerator, clipboard and table keys are not; table keys resolve to their commands; mnemonics are unique per menu |
| `icons_render_on_menus_and_buttons` | Every menu item has a bitmap; a UI icon and the program icon render with ink |
| `the_theme_chosen_at_start_applies` | Dark, Light and System set the title bar and the radio item |
| `enablement_and_tooltips_render_from_the_controller` | Receive's state and disabled-reason tooltip follow the fields and the key read; the enabled tooltip has Windows keys; the Receive at Startup check box follows the controller |
| `a_busy_worker_shows_the_busy_cursor` | A held update check shows the busy cursor and the Busy reason, and its end clears both |
| `the_received_log_keeps_its_cap_and_its_menu` | 10,001 posted landings keep 10,000 rows with local time and sender; one row enables Copy Path; Select All and Remove from Log empty the log |
| `every_frame_command_opens_its_window` | The palette, Keyboard Shortcuts, Show Log, Command Line Options, About and Manage Profiles open modal and re-enable the window on close; User Guide reports the missing guide |
| `a_dialog_answer_reaches_the_controller` | Save Profile As opens its modal name dialog; OK adds the profile to the switcher and re-enables the window |
| `the_receiver_runs_and_the_ordered_quit_leaves_no_thread` | Receive starts a loopback receiver and disables the fields; the window's close is clean and leaves no worker, accept or landing thread |
| `quit_from_the_menu_is_ordered_and_idempotent` | File > Quit destroys the window, closes cleanly and leaves no worker |
| `a_session_end_runs_the_ordered_quit` | `WM_ENDSESSION` runs the quit before it returns |
| `a_console_close_waits_for_the_ordered_quit` | The console handler posts the close and waits until `stop_finished` |
| `no_ui_task_passed_its_bound` | No UI task in the run logged a stall past 100 ms |

Not covered by a test: real key and pointer input, the choosers, the dark
look of each control, a DPI change, tooltips over disabled controls, and what
Narrator reads.
