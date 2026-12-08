# qconvoy-win

`qconvoy-win` holds the Win32 views of the QConvoy desktop programs on
Windows, over the `windows` crate; `qconvoy-gui`'s `qconvoy-send` and
`qconvoy-receive` call `send::run` and `receive::run`. The views implement
`qconvoy-app`'s view traits and forward every input to its controllers; they
decide no enabled state and hold no domain state. On Linux and macOS the
crate is empty. Both windows share the frame, the dialogs and the platform
module, and add only their own controls.

## Map

| Module | Responsibility |
|---|---|
| `sys` | Every Win32 call and every `unsafe` block: windows, the window procedure, controls, menus, GDI objects, SVG rendering, choosers and the shell, theme, the announcing UI Automation provider, process setup, the error box (`sys::message`) |
| `sys::droptarget`, `sys::rows` | The OLE drop target for files from other programs; list view row geometry, the mouse capture, the tab control |
| `sys::dark` | Dark header text and tab strip; owned tooltips and combo lists; the pixel read of the tests |
| `sys::menubar` | The dark menu bar and the pop-up menu side, through undocumented Windows interfaces |
| `sys::edits` | Long edit text past the 32,767-character default limit; edit margins, held at 0 across font and theme changes |
| `frame` | `Frame`: what both windows share, every `WindowView` call, deferred UI work, the window messages both handle, the ordered quit |
| `frame::commands` | `handler`, the handler of every command |
| `frame::run` | The program's `run`: settings, logger, process setup, message loop, exit code; `start`, which reports a rejected command line through a `Notice`, the error box in a program |
| `receive` | `qconvoy-receive`: `App` over `ReceiveController`, its controls, layout and `WinReceiveView` |
| `send` | `qconvoy-send`: `App` over `SendController`, its controls (`widgets`) and layout (`layout`), `WinSendView`, its input (`input`), row drag and drops (`drag`) |
| `shell` | `Shell`: the controller slot and the watchdog `Runner` every handler goes through |
| `dispatch` | `WinDispatcher`, the path from a worker to the UI thread |
| `menus` | The menu bar, context menus and accelerators from the keymap |
| `icons` | UI icons inked for the theme; the program icons |
| `indicator` | The connection indicator: the dot and the state word |
| `keydrop` | The key field's drop target in both programs |
| `theme` | Light, Dark and System: colors, control themes, the live switch |
| `layout` | Row layout sized from the font |
| `focus` | The focus handoff when a render disables the focused control |
| `announce` | The screen reader announcements waiting for a loop turn |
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

Work a controller call starts on the window (a dialog, a selection report) is
queued with `Frame::defer` and runs from `WM_APP + 4`, never inside the
controller call. Dialog answers reach the controller the same way; File >
Quit posts `WM_CLOSE` instead (Ordered quit). A file chooser, a popup menu and the menu bar run their own modal
loops; they run outside the `Runner`, so the time a menu stays open is not a
stall, and the loop they run still dispatches posted wakes. A file chooser
also runs under `Probe::modal`, which logs no late probe while it is open:
the chooser keeps the program's windows disabled, so no input waits on the
delay.

Opening a URL or a folder uses `ShellExecuteExW` with `SEE_MASK_ASYNCOK`, and
Show in Folder `SHOpenFolderAndSelectItems`; each shows the busy cursor for
1 s and runs under the `Runner`, so a slow call logs its stall. OLE calls a
drop target from the message loop of the UI thread, which holds its handler;
a call on another thread refuses the drop. The drop reaches the controller
through `Shell::with`. The crate starts no thread.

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
field's label right before it. A multi-line edit answers `WM_GETDLGCODE`
without Tab and Escape, and with Enter only while editable: an edit that
takes every key sends Tab's focus move to a parent that is not a dialog,
which drops it, and posts `WM_CLOSE` to it on Escape, which would quit the
main window. Shift+F10 and the Menu key reach a control as
`WM_CONTEXTMENU` without a point: the Received log opens its menu below the
focused row's first column, an edit below the caret; a right click opens at
the pointer, after the list selected the row under it.

Every menu item has an icon from `assets/icons/ui/`, faded while disabled;
check and radio items show the checked or unchecked icon of their state.

## Focus handoff

`EnableWindow` clears the focus when it disables the focused control, which
leaves Tab with nothing to move from. `focus::Handoff` moves it after each
render: to the first enabled control `enablement::takeovers` lists, else to
the next Tab stop, and on to the first takeover at the first later render
that enables it while the focus has not moved. Receive and Stop, and Send
and Cancel, hand the focus to each other; Cancel hands it to Test
Connection when Send is off, as at the end of a batch whose rows all
landed. Stop disables both buttons until the receiver ends, so its focus
waits on the next Tab stop. Manage Profiles and the staging reset button
hand off the same way.

## Dialogs

A context menu item and its icon take one state: a row menu reports a
pending selection change to the controller before it reads the command
states, and a field's menu focuses the field first, so Cut and Copy follow
the selection on screen. Manage Profiles keeps a button disabled while the
controller cannot be read and reads it again from a later turn. Each file
chooser lists the file types of its kind (`catalog::chooser_types`).

Every dialog is a `form::Dialog`: owned by the window that opened it (Manage
Profiles while it is open, else the main window), the owner's window icons,
the window's zoom, its palette and UI icons (`theme::Current`, so a switch
reaches the dialog), the owner disabled while it is open, Enter for the
default button (`IDOK`), Escape and the close box for Cancel (`IDCANCEL`),
and the focus returned to the control that had it. An `Ask` dialog answers
once; a dialog closed any other way answers Cancel. Key text is read with
`controls::secret_text`, whose buffers are zeroized, and the field is cleared.
The ordered quit destroys every open dialog.

## Layout

Both programs follow the layout rules of the GTK frontend: the gap (`u`) is
half the text height, between controls and between the rows of a group;
groups and the window and dialog margins are two gaps apart. Form labels
are right-aligned (`SS_RIGHT`) in one column. A row is the natural height of a single-line edit: the text
height plus, above and below, the 3D border at the window's DPI
(`SM_CYEDGE`) and 1 px. An edit draws its text that far below its top at any
height, and the border does not grow with the zoom, so labels and button
text, centered in the row, sit on the edit's text line. Edit margins stay 0
through every font and theme change (`sys::edits::zero_margins`):
`WM_SETFONT` derives margins from the font only on an edit wide enough for
them, so a zoom would otherwise move the text right. After a zoom or DPI
change the window grows to its minimum size, which on Receive fits the log
row. Buttons, edits and drop-down lists (`set_combo_height`) take the
row's height and the layout's gap. The rows with fields lay out as a grid:
every field ends at one column edge and the controls after it start there,
so the Browse buttons line up; Generate Key and Export Key follow the
fingerprint, and on Send Show Key and Enter Key follow the fingerprint, so
Browse sits alone in its column. The port field follows its address field
after a `:` (`catalog::PORT_SEPARATOR`), named "Port" through
`IAccPropServices` with a "Port" cue; it and Sessions with its label end at
the field edge (`layout::inline`), the field before them shortened, and
Receive at Startup starts the button column. The Received heading takes the
bold window font (`Frame::add_heading`). Send's Details wraps and shows its
vertical scroll bar only while the text overflows (`controls::fit_scroll_bar`). A table's name column takes the width the others
leave; each other column fits its title or its `catalog::SAMPLE_*` cell
(`layout::fit_columns`), at every layout. The frame's own controls (profile
switcher, fingerprint, status line, warning marker) take the window font when
they are created. The staging reset button is square and ends the staging
field's column. Receive's log row holds Show in Folder, Copy
Path and Remove from Log at the left and Receive and Stop, one width, at the
right, with
the no-Open hint between them shown only where it fits. Narrower than the
two button groups, as at 150 % zoom on a 1024 px screen, Receive and Stop
take a row of their own below. Send's Send and Cancel are one width too. The status row below
(`Frame::place_status_row`) holds the connection indicator, the message and
the new-warning marker. The indicator's dot is an image static of
`assets/icons/ui/dot.svg` in the state's color at the text height, drawn
again at a switch, a zoom or a DPI change; its word is a label as wide as the
program's widest state word, so the message does not move. A window's
minimum size never exceeds its monitor's work area.

`form::Dialog::lay` places a dialog's rows: a row with a spacer is the
button row, two gaps below the content and right-aligned, affirmative button
first (OK Cancel, Yes No); a label in a one-line row is centered on it and a
drop-down list takes its height. The update dialog's Release channel is as
wide as its widest item at the dialog's DPI and zoom (`Metrics::combo`). The
frame holds the open update dialog's handle until the dialog's `WM_DESTROY`
clears it, so `Request::CloseUpdate` posts `WM_CLOSE` only to that dialog and
never to a reused handle. Prompts and questions are wrapped statics
measured with `DrawText` (`DT_CALCRECT | DT_WORDBREAK`), so a long question
never clips. A text button's icon carries half its side of transparent space
on its right (`Icons::with_button`), which the button draws between the
icon and the text; an icon-only button takes the icon alone.

## Send window

The Files and Text tabs are a tab control's strip of tabs above the page;
`Widgets::show_tab` shows one page's controls and hides the other's, so the
hidden page leaves the Tab order. The sessions field is a drop-down list of
1 to 4. The Text tab is a multi-line edit limited to `MAX_TEXT` characters;
`EN_CHANGE` passes its UTF-8 length to the controller, which enables Queue
Text. An edit sends no `EN_CHANGE` for a multi-line `WM_SETTEXT`, and the
controller never sets that text.

The Send table is a virtual list view over the view's copy of the
controller's `RowView`s in send order: `rows_inserted`, `rows_removed` and
`rows_moved` apply each change to the copy (`send::change`) and set the row
count or repaint, `set_row` repaints one row, and a cell's text is formatted
when the list asks for it, so only the rows on screen cost a format.
`set_selection` returns early when the list already shows that selection and
selects every row with one call when all are selected.
Progress shows as a percent with a bar drawn along the bottom of the cell
after the list painted it.

`LVN_BEGINDRAG` starts a row drag of the selection, or of the row under the
pointer alone, which it selects first. The main window takes the mouse
capture; the release over the table moves the rows to the drop line through
the controller's `drag`, a release outside it, Escape (the `IDCANCEL` that
`IsDialogMessageW` sends) or a lost capture ends the drag with no move. A
drag from another program reaches the table's OLE drop target, which accepts
a copy of a `CF_HDROP` list while Add Files is enabled and passes at most
100,000 paths to `add_paths` at the drop line. During either drag the drop line is
drawn in the list's post-paint stage at the gap nearest the pointer, and
within 24 logical px of the top or bottom edge a 30 ms timer scrolls the rows.
In both programs the key field's target (`keydrop::KeyDrop`) passes the first
file dropped while the field is enabled to the controller's `set_key_file`,
which reads it on a worker. The drop targets are revoked at the main window's
`WM_DESTROY`.

## Theme

A View > Theme switch restyles the main window and every open dialog in
place, so each keeps its position, size, selection, scroll and typed text.
The main window and every open dialog's title bar change in the switch's
task; the menu and button icons and the rest of each open dialog follow in
two later tasks (`theme-icons`, `theme-dialogs`), each timed as its own UI
task. A switch closes an open pop-up menu (`EndMenu`): `FlushMenuThemes`
recolors an open pop-up's rows but not its separators, which keep the old
theme until it opens again, and Windows has no documented call that
redraws an open pop-up with a new theme.
System follows Windows' app mode (`AppsUseLightTheme`), read at start and
again at each `WM_SETTINGCHANGE` on the UI thread; the message's parameters
are not read. While a modal dialog is open only an app-mode change reaches
it.

The themes and colors each part takes under Dark and Light, and the
undocumented interfaces the menu bar and scroll bars use, are in
[docs/win32-dark.md](docs/win32-dark.md).

## DPI and zoom

The process is per-monitor DPI aware (v2). Fonts are the system message font
at the window's DPI, scaled by the zoom; the layout is in multiples of the
font's height, so zoom and DPI scale every row. `WM_DPICHANGED` moves the
window to the suggested rectangle and rebuilds fonts and icons, the window
icons included, and reapplies the theme; a zoom rebuilds the fonts only and
repaints, since the window icons and the control themes depend on the DPI. A
dialog moved to another monitor keeps its font. Each main window and dialog is shrunk to
its monitor's work area and moved inside it when it opens, and the main
window again after `WM_DPICHANGED`: a 900 by 640 logical client area at
150 % is taller than a 1080 px screen's work area.

## Icons

The SVGs are compiled in and rendered by Direct2D's SVG renderer on a WIC
bitmap (Windows 10 1703 or later) at the system's small icon size for the
DPI, inked `#303030` or `#e6e6e6`. The window icons are the program SVG at the
small and large icon sizes; About shows the variant of the theme.

Each main window keeps one cache of UI icons at its icon size
(`icons::Icons`), shared by its dialogs: each icon's pixels per ink, rendered
once, and the menu bitmaps and button icons made from them on first use.
After the first paint, and after a DPI change, a worker (`Site::ViewRender`)
renders every icon the cache lacks in both inks and posts the pixels back; a
render for a replaced cache is dropped. A switch then only makes handles from
cached pixels, and a switch to a theme already shown renders nothing and
creates no handle. A DPI change that gives another icon size replaces the
cache after every item holds the new handles; a zoom keeps it. With every icon in both inks and every
variant, the cache holds about 1,160 bytes per square pixel of icon side:
0.3 MB at 16 px (100 %), 7.4 MB at 80 px (500 %). The handles are released
when the cache drops.

After the first paint the same worker site also creates and destroys a
hidden password edit (`sys::controls::warm_password_edit`). The first
password edit after a runner starts took 8-205 ms in `CreateWindowExW`, a
later one under 2 ms in any process (measured on the CI runners), so the
first Enter Key dialog does not pay it on the UI thread.

## Accessibility

A field's accessible name is the label right before it in z-order; buttons
and check boxes are named by their text, and the icon-only staging reset
button by its window text. Each Browse button and each table carries the
name of its control from `labels` through dynamic annotation
(`IAccPropServices`), since the text alone reads "Browse...". Each table's
header row is named "<table> column headers" the same way; unnamed, Narrator
reads it as "Header Control". The fingerprint is a read-only field, so
Tab reaches it. Tooltips come from `labels::tooltip` with the keys
in the Windows form and `TTS_NOPREFIX`, so `&` stays literal. Each control has
a tool on itself and a rectangle tool on its parent, which receives the
pointer over a disabled control; every layout moves every rectangle tool,
since a stale one shows a neighbor's tip over a disabled control. The
staging reset button's tip is the hint, the staging field's disabled reason
or "The default staging folder is in use".

Announcements are UI Automation notifications
(`UiaRaiseNotificationEvent`) on the status line, whose element
`sys::announcer` serves from its own provider at `WM_GETOBJECT` (type Text,
named by the window text). The event carries the text, so a screen reader
speaks the text of the moment it was raised, once. A connection change the
controller announces carries `catalog::connection_name` ("Receiver:
Listening"), the indicator word's name through `IAccPropServices`, and every
one is spoken (`NotificationProcessing_All`). A request
(`Request::Announce`: "one.txt: Landed", "Moved to 3 of 12") sets the status
line, and a new one replaces those of its kind still waiting to be spoken
(`NotificationProcessing_MostRecent`); of the requests made in one loop
turn only the last is raised.

`announce::Queue` raises them from the next loop turn, after the focus move
the same render makes, since Narrator drops speech a later focus change
interrupts. Until `announce::OPEN_DELAY` (500 ms) after the first paint it
only holds them, at most 32, since Narrator also drops speech raised while
it reads a window that has just opened (the Receive at Startup failure; the
delay is assumed, not measured). Do not announce through a live region
(`EVENT_OBJECT_LIVEREGIONCHANGED`): Narrator reads the region's name when it
handles the event, so a state replaced before then is not spoken and its
successor is spoken twice. Do not raise them on the host provider
`UiaHostProviderFromHwnd` returns: the call succeeds and no client receives
the event (measured with an in-process UI Automation client on the
`windows-latest` runner).

## Ordered quit

The window's close, File > Quit, `WM_ENDSESSION` (logoff and shutdown) and a
console close all run `Frame::quit` once: it publishes the window size in
logical pixels, destroys the open dialogs, hides the window, calls the
controller's `close(10 s)`, which stops a running receiver, and disposes the
dispatcher and the log listener. File > Quit posts `WM_CLOSE`, so its quit
runs as the close box's does, outside every `Runner` task: the wait for the
workers is not a UI task. A console event posts `WM_CLOSE`; for a close, logoff or shutdown its handler then waits until `run` has written its
last log line and called `process::stop_finished`, since Windows ends the
process when the handler returns. A program built for the `windows`
subsystem has no console and gets `WM_QUERYENDSESSION` and `WM_ENDSESSION`
instead. The exit code is 0 after a clean close and 1 when a thread outlived
the bound or a worker panicked.

## Testing

`tests/gui.rs` builds hidden windows on the test's main thread with its own
harness and drives them with messages; no case sends real input. A drop
goes through `sys::droptarget::simulate`, which calls the registered
target's `DragEnter`, `DragOver` and `Drop` with a shell data object holding
the paths. It runs on
the Windows runners of CI's `test` and `coverage` jobs.

| Case | Checks |
|---|---|
| `about_opens_inside_the_task_bound` | Runs first, twice: renders the program icon, opens a dialog with a link, memo and button, and opens About, printing the time of each |
| `licenses_open_inside_the_task_bound` | Opens Licenses, with the full `THIRD-PARTY.txt`, twice; prints the open time and the longest loop turn after it, each under 100 ms in a release build |
| `licenses_show_and_copy_the_full_text` | The Licenses edit holds the whole text, over 32,767 characters, and Copy puts it on the clipboard |
| `a_destroyed_update_dialog_clears_its_handle` | Two update dialogs open in turn; destroying the older keeps the newer one's handle, and destroying the newer clears it, so `Request::CloseUpdate` never posts to a reused handle |
| `no_button_mnemonic_matches_a_menu_bar_mnemonic` | In both programs no button or check box has the mnemonic of File, Edit, View or Help, which Alt and the letter would otherwise press, or of another button; `every_window_and_dialog_keeps_the_layout_rules` checks the same among each dialog's buttons |
| `menus_and_accelerators_cover_the_keymap` | Every keymap command has its menu item, text and id; every window-scope key is one accelerator, clipboard and table keys are not; table keys resolve to their commands; mnemonics are unique per menu |
| `icons_render_on_menus_and_buttons` | Every menu item has a bitmap; a UI icon and the program icon render with ink |
| `the_theme_chosen_at_start_applies` | Dark, Light and System set the title bar and the radio item |
| `a_live_switch_restyles_both_programs_and_a_dialog` | With both programs and Keyboard Shortcuts open, two switches each way turn the title bars, a field, a button, the tab strip, the tables and their header text, read from `WM_PRINTCLIENT` pixels; windows, text and sizes stay; no thread is left |
| `a_dark_start_returns_fields_and_buttons_to_light` | After a dark start and a switch to Light, a field holding text, buttons, the Text tab field and the empty table read light |
| `scroll_bars_follow_every_switch` | From a dark and a light start, the scroll bars of the Received log, the Send table, the Text tab, Keyboard Shortcuts and both of Show Log's read from `WM_PRINT` pixels at the start and after Dark, Light and Dark |
| `a_switch_back_reuses_both_programs_icons` | After Dark and Light, a second Dark and Light leaves both programs' icon caches the same size, so the switch back renders nothing; prints each cache's bytes |
| `the_first_switch_renders_no_icon_on_the_ui_thread` | Once the worker's render arrives, the first switch to Dark renders no icon on the UI thread |
| `dialog_title_bars_follow_every_app_mode_change` | Under System, with each modal dialog of both programs open and shown, 20 app-mode changes each: the dialog's title attribute, its title bar on the screen where the runner shows it, and the active window unchanged |
| `a_switch_closes_an_open_pop_up_menu` | An app-mode change arriving while the File menu is open closes it and reaches the window; skipped where the menu does not open (windows-11-arm) |
| `move_commands_draw_the_arrow_icons` | The move commands map to the arrow icons, which render with ink in both inks |
| `the_menu_bar_follows_every_switch` | From a dark and a light start, both programs through three switches, then System with a dark, light and dark app mode: the bar's drawing after each step, and the bar and the line under it read from `WM_PRINT` pixels and, where the runner shows the window, from the screen |
| `receive_rows_share_heights_gaps_and_columns`, `send_rows_share_heights_gaps_and_columns` | At 100 % and 150 % zoom: each button row one top and height, the gap between neighbors, the reset button square, the Browse buttons in one column, the fields ending at one edge, Receive and Stop on the log row with Stop at the right edge, Receive and Stop and Send and Cancel one width each, an edit's text within 2 px of its label's |
| `text_buttons_keep_a_gap_after_the_icon` | A text button's icon is its side plus half wide; the icon-only clear button's is square |
| `tables_name_their_header_row` | The Received log's header row reads "Received files column headers" through UI Automation |
| `a_disabled_icon_button_draws_its_icon_and_no_text` | In Light and Dark, the disabled staging clear button draws its icon and no `#808080` text |
| `buttons_render_the_controllers_enabled_state` | In Light and Dark, every Receive and Send control's enabled state equals the controller's at idle; the profile switcher holds "No saved profile" and Sessions "2" (`WM_PRINT` draws neither, so the BMPs show both empty); under Dark, a disabled button's text is at most 160 of 255 bright |
| `every_window_and_dialog_keeps_the_layout_rules` | Both programs in Light and Dark at 100 % and 150 % zoom: every control inside the main window at its size and at its least size, and inside Save Profile As, the Delete Profile question, Manage Profiles, Keyboard Shortcuts, the palette, About, Show Log, Command-Line Options and Enter Key; each button row in order (OK Cancel, Yes No) ending at the right margin. With `QCONVOY_SHOTS` set, a `WM_PRINT` BMP of each, which CI uploads as `layout-shots-<os>` |
| `system_follows_an_app_mode_change` | Under System, a simulated app mode and `WM_SETTINGCHANGE` turn both programs and an open palette each way; Light holds under a dark app mode |
| `enablement_and_tooltips_render_from_the_controller` | Receive's state and disabled-reason tooltip follow the fields and the key read; the enabled tooltip has Windows keys; the Receive at Startup check box follows the controller |
| `a_busy_worker_shows_the_busy_cursor` | A held update check shows the busy cursor and the Busy reason, and its end clears both |
| `a_key_file_dropped_on_the_key_field_is_read` | A key file dropped through Receive's key field target is read and its fingerprint shown; while a held update check disables the field the target refuses a drop |
| `the_received_log_keeps_its_cap_and_its_menu` | 10,001 posted landings keep 10,000 rows with local time and sender; one row enables Copy Path; Select All and Remove from Log empty the log |
| `every_frame_command_opens_its_window` | The palette, Keyboard Shortcuts, Show Log, Command-Line Options, About and Manage Profiles open modal and re-enable the window on close; User Guide reports the missing guide |
| `a_dialog_answer_reaches_the_controller` | Save Profile As opens its modal name dialog; OK adds the profile to the switcher and re-enables the window |
| `the_receiver_runs_and_the_ordered_quit_leaves_no_thread` | Receive starts a loopback receiver and disables the fields; the window's close is clean and leaves no worker, accept or landing thread |
| `quit_from_the_menu_is_ordered_and_idempotent` | File > Quit destroys the window, closes cleanly and leaves no worker |
| `a_session_end_runs_the_ordered_quit` | `WM_ENDSESSION` runs the quit before it returns |
| `a_console_close_waits_for_the_ordered_quit` | The console handler posts the close and waits until `stop_finished` |
| `no_ui_task_passed_its_bound` | No UI task in the run logged a stall past 100 ms |
| `windows_and_dialogs_fit_the_work_area` | A saved 20,000 px window, Keyboard Shortcuts and the palette open inside the work area; Send's minimum height fits a 1008 px work area at 150 % |
| `context_menu_items_take_their_state` | Each row menu item is enabled as its state says and has its icon |
| `the_staging_reset_tip_names_its_state` | The reset button's tip, read by a hit test over the disabled button, is "default in use" at idle and the Receiving reason while receiving |
| `manage_profiles_disables_row_buttons_with_no_profile` | Rename, Delete and Export are disabled with no profile; Import is enabled |
| `browse_buttons_and_tables_carry_their_names` | UI Automation reads each Browse button and table by its control name |
| `the_fingerprint_is_a_tab_stop` | The fingerprint is a read-only field that Tab reaches |
| `send_menus_and_the_row_menu_cover_the_keymap` | Every Send keymap command has a menu item; every row menu command is a Send command |
| `the_send_view_renders_the_controller` | Send's disabled reason, the fields, the key read and fingerprint, the sessions list, a queued row's cells, and every control's enabled state follow the controller |
| `a_busy_send_worker_shows_the_busy_cursor` | A held update check shows the busy cursor and disables Browse with the Busy reason |
| `moves_and_a_row_drag_reach_the_controller` | Move to Top reorders and announces; a row drag shows the drop line and moves the row below the last; a canceled drag moves nothing |
| `a_drop_reaches_the_controller` | A file and a folder dropped through the table's COM drop target queue at the drop line; a key file dropped on the key field is read |
| `the_text_tab_queues_a_row` | The Text tab shows its page; typed text enables Queue Text, which queues one row and keeps the text |
| `a_file_sent_lands_in_the_receive_window` | Send delivers a file over loopback to a Receive window in the same process; the row reads Landed |
| `the_send_quit_leaves_no_thread` | Quit during a Test Connection to a silent listener is clean, leaves no worker and revokes the drop targets |
| `no_send_task_passed_its_bound` | No UI task of the Send cases logged a stall past 100 ms |
| `receive_and_stop_hand_the_focus_to_each_other`, `send_and_cancel_hand_the_focus_to_each_other` | Space on a focused Receive, Stop, Send or Cancel, posted through the loop: the focus ends on the other button; Cancel leaves the row Canceled, so the focus returns to Send, and the resend moves it to Cancel again |
| `edit_margins_return_after_a_zoom_and_a_theme_switch` | In both programs, after Zoom In twice, Reset Zoom, Dark and Light, `EM_GETMARGINS` reads each edit's start margins |
| `the_send_table_at_its_row_cap_keeps_the_task_bound` | At 100,000 rows the add (first chunk, then the rest), Select All, the selection report, Move to Bottom, Move to Top, Move Down, a drag, cell text, a switch each way, Remove and Remove of every row each print their time, then every UI task past 100 ms; a release build fails on either. `scripts/slow-tests.sh` runs it in release on Windows |
| `add_folder_at_the_row_cap_keeps_the_loop_answering` | Release build only (`scripts/slow-tests.sh`): Add Folder of 100,000 files from the chooser's answer on, while one thread times the window's answer to `WM_NULL` and another samples the breadcrumb every 2 ms; prints the five longest answers and each task's longest sampled time, and fails on a stall or an answer at 100 ms or more |
| `each_change_reaches_a_screen_reader_once` | A UI Automation client in the process listens to both windows over a send of two files on loopback: "Receiver: Listening", "Connection: Connected" and "Connection: Not connected" arrive once, "Connection: Connecting" at most once, and each "Received <name>" and "<name>: Landed" at most once with at least one of each; the focus moves from Cancel to Test Connection when the batch ends; prints what each window's client heard and whether a notification on a static's host provider arrived |
| `the_indicator_shows_the_controller_state` | Receive stopped, listening in Light and Dark, and stopped again; Send failing Test Connection to a closed port: the word, its UI Automation name, and the dot's color at its center in `WM_PRINT` pixels |
| `a_rejected_command_line_shows_the_error_and_usage` | For both programs, `--debug`, `--settings` without a directory and an escape sequence each reach a recording `Notice` once, under the program's display name, with the stderr text: the reason, escaped, and the usage line; `start` returns no settings |
| `an_accepted_command_line_shows_nothing` | `--settings <dir>` resolves that directory and reaches no `Notice` |

Not covered by a test: real key and pointer input (a real row drag, an
Explorer drag, edge scroll), the choosers, the dark look on screen
(tooltips, check boxes, pop-up menus, the file choosers), the
menu bar while a menu is open, a DPI change, tooltips over disabled controls, what Narrator reads, and the real error box.
