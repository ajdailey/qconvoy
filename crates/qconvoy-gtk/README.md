# qconvoy-gtk

`qconvoy-gtk` holds the GTK 4 views of the QConvoy desktop programs on Linux;
the `qconvoy-send` and `qconvoy-receive` binaries of `qconvoy-gui` call its
`send::run` and `receive::run`. The views implement `qconvoy-app`'s view
traits and forward every input to its controllers; they decide no enabled
state and hold no domain state. On Windows and macOS the crate is empty.

---

## Map

| Module | Responsibility |
|---|---|
| `frame` | `Frame`: what both windows share, every `WindowView` call, Manage Profiles and About requests, the ordered quit |
| `frame::chrome` | `Chrome`: the window, menu bar, actions, profile switcher, fingerprint and status bar |
| `indicator` | The connection indicator: the dot and the state word |
| `frame::commands` | `handler`, the handler of every command, and the commands that act on the window |
| `frame::startup` | The dispatcher, the controller's install, the watchdog start, `run` |
| `send` | `qconvoy-send`: `App` over `SendController`, Queue Text |
| `send::widgets`, `send::view`, `send::signals` | The Send widgets, `GtkSendView`, their input |
| `send::drag` | Send table row drag and drops from outside |
| `receive` | `qconvoy-receive`: `App` over `ReceiveController`, `GlibTime` |
| `receive::widgets`, `receive::view`, `receive::signals` | The Receive widgets, `GtkReceiveView`, their input |
| `table` | Text columns, the context menu and its keys, for the Send table and the Received log |
| `manage` | File > Manage Profiles |
| `shell` | `Shell`: the controller slot and the watchdog `Runner` every handler goes through |
| `wake` | `Waker` and `GlibDispatcher`, the path from a worker to the main loop |
| `menus` | Menu bar, context menus, window actions, accelerators, table keys |
| `keys` | Window keys GTK's accelerators match wrongly: function keys, Shift with a digit |
| `fieldmenu` | A text field's menu on Shift+F10 and the Menu key, at the caret |
| `focus` | The focus handoff when a render disables the focused control |
| `dialogs` | The dialog window helper, the `Ask` dialogs, Show Key, text windows |
| `about` | About and the update dialog |
| `keydrop` | The key field's drop target in both programs |
| `help`, `palette` | Show Log, Keyboard Shortcuts; the command palette |
| `theme` | Light, Dark and System at run time; the zoom |
| `icons` | UI icons inked for the theme; the program icons |
| `open` | Opening a URL, a folder or a file's folder without waiting |
| `lifecycle` | Stop signals, the close bound, the exit code, About's runtime facts |

## Build

`gtk4` is built with the `v4_12` feature, so the code calls nothing above GTK
4.12; `run` checks the running GTK and exits 1 below 4.12. `build.rs` compiles
the program icons in `assets/icons/app/` into a GResource with
`glib-compile-resources` (package `libglib2.0-dev-bin`, pulled in by
`libgtk-4-dev`). `scripts/install-gtk-deps.sh` installs the build and test
packages on Debian or Ubuntu. `scripts/build.sh` links the release programs
against glibc 2.35 and pinned Debian trixie GTK 4 libraries with no
`pkg-config` ([Cross toolchain](../../docs/building.md#cross-toolchain)).

## Threading

The controller lives in `Shell` on the main thread. A signal handler reaches
it through `Shell::with`, which runs the call under a static label on the
event-loop watchdog's `Runner`: the call is timed against 100 ms, its label is
on the breadcrumb, and a panic is caught and logged. A view method that sets
a widget can emit that widget's signal while the controller is borrowed; the
handler's call is then skipped, since the change came from the controller.
More than 10 panics within 1 s close the window through the ordered quit, and
the program exits 1.

`GlibDispatcher` queues worker messages under a mutex and wakes the main loop
with one idle source per burst; the drain hands each message to the
controller's `handle` through `Shell`. A drain stops after 30 ms
(`DRAIN_BUDGET`) and continues from the next idle turn, so a burst of landed
files yields to input and painting. The UI-thread callback sits in a
thread-local table, so no closure that touches a widget crosses a thread. The
watchdog thread starts one main-loop turn after the window's first frame (a
tick callback), so the one-time cost of realizing the window and loading the
theme is not reported as a stall; its probe posts through
`glib::idle_add_once`.

A request that ends the controller call (`CloseWindow`) and every dialog
answer runs from a later main-loop turn, never inside the controller call
that caused it.

## Menus and keys

Every command is the window action `win.<name>` from the keymap table, and
`frame::handler` names how each runs: the focused field's own action (Cut,
Copy, Paste, Select All), a window the frame opens (palette, Keyboard
Shortcuts, Show Log, Command-Line Options), the user guide, the program's
code (Queue Text), or the controller's `command`. Its match lists every
command, so a new one does not build without a handler. A check item (Debug
Log File, Receive at Startup) is a stateful action whose state only the
controller's render sets; the Receive at Startup check box shows that action.

A window-scope key is an application accelerator, except the keys `keys`
matches. Cut, Copy, Paste and Select All act on the focused field through its
own `clipboard.*` and `selection.select-all` actions and are not bound, so a
text field keeps its keys; table-scope keys (Delete, Shift+Delete, the Alt
moves) sit in the table's own shortcut controller. The menu shows those keys
through the item's `accel` attribute.

GTK 4 matches an accelerator against the event's keysym with the modifiers
the keymap consumed removed (measured on GTK 4.14, X11 and Wayland):

| Keys | Event | GTK accelerator match |
|---|---|---|
| Ctrl+Shift+1 to 3 (theme) | keysym `exclam`, `at`, `numbersign`, Shift consumed | `<Control>at`; never `<Shift><Control>2` |
| Ctrl+F1 on Wayland (key type `CTRL+ALT`) | keysym `F1`, Ctrl consumed | `F1` and `<Control>F1` both; the first registered runs |

`keys::bind` therefore matches function keys and Shift with a key that is not
a letter itself, in a capture-phase key controller on the main window: the
held Shift, Ctrl and Alt must equal the command's exactly, and the keysym or
the key's unshifted keysym must be the command's key. A disabled action lets
the key pass. GDK's X11 backend does not report Ctrl consumed on F1 with the
same key type (measured under Xvfb), so the second row is Wayland only.

Shift+F10 and the Menu key are bound explicitly; GTK 4 delivers no
context-menu key event. On the Send table and the Received log they open the
row menu below the focused row at the left edge of its first text, or at the
table's top left without a focused row. On each text field `fieldmenu` binds
them in the capture phase, since the text widget binds both to its own popup,
runs the widget's `menu.popup`, and points the opened menu at the caret
rectangle (`Text::compute_cursor_extents`, or the `TextView` insert mark), so
it opens below the caret. A right click opens the menu at the pointer after
selecting the row under it.

GTK leaves the focus on the menu bar after Escape and after a menu item runs.
`chrome::BarFocus` records the control focused before F10 or a mnemonic moved
the focus to the bar, and returns it on Escape with no menu open and when an
action runs from a bar menu: before the command, so an Edit command reaches
that control, and again once the closing menu has moved the focus back to
the bar. A menu counts as open until the main-loop turn after it hides, since
the item's action runs in that turn. The window focus alone does not decide
it: on X11 with no window manager GTK can leave the focus on a bar item while
the operator types an accelerator, and returning the focus then lost the
next accelerator typed after a file chooser closed (measured under Xvfb).

Menu items carry no icon, since GTK 4's popover menus show none beside a
labeled item; the UI icons are on the buttons.

## Focus handoff

GTK clears the window's focus when the focused widget turns insensitive
(measured under Xvfb), so Space and Enter then press nothing.
`focus::Handoff::render` renders the enabled controls first and moves the
focus before it disables the focused one: to the first enabled control
`enablement::takeovers` lists (Receive and Stop, and Send and Cancel, to
each other; Cancel to Test Connection when Send is off), else forward as Tab
moves it past the controls being disabled, and on to the first takeover at
the first later render that enables it while the focus has not moved. The
takeovers are found among all the window's controls,
since a render carries only the changed states. Manage Profiles and the staging clear button move the
focus forward with `focus::leave` before they disable a button.

## Dialogs

Every dialog is built on `dialogs::window`: modal, transient for its owner,
the program icon, Escape to close. A search field (the palette, Keyboard
Shortcuts) takes Escape for itself, so `dialogs::search_field` closes its
window on the field's stop-search signal. `Frame::owner` is Manage Profiles while it
is open, else the main window, so a name, confirmation or chooser opened from
Manage Profiles stays above it. Manage Profiles lists the profiles and runs
Rename, Delete, Export and Import on the selected row through the
controller's `manage_profile`; each button's state comes from
`manage_state` from a later main-loop turn, since the controller is borrowed
while it renders. Help > Command-Line Options shows `catalog::command_line_help`.
Help > User Guide opens `guide.html` beside the binary; when it is missing,
the status line reads "The user guide is not installed: <path>"
(measured under Xvfb). The command palette names each list item and gives a
disabled entry its reason as description and the disabled state; the state
is set from the next main-loop turn, since setting it during the bind fails
GTK 4.14 assertions and ends the process (measured).

## Layout

The windows follow the "Layout rules" of the layout sketches: `widgets::UNIT`
(6 px) between controls and rows, `widgets::GROUP` (12 px) between groups and
as the window and dialog margins. The form rows are a `Grid`: labels
right-aligned in column 0, fields in column 1 ending at one edge, the Browse
buttons starting column 2. The port field shares its address field's cell
after a `:` (`widgets::port_separator`), carrying the name "Port" and a
"Port" placeholder; Sessions shares the fingerprint's cell with its label;
both end at the cell's edge. Receive at Startup and Send's Show Key and
Enter Key start column 2. The fingerprint is a read-only `Entry`, so Tab
reaches it and its text can be selected and copied. A vertical `SizeGroup` gives every field,
drop-down and button of the form one height at every zoom, and
`widgets::square_later` makes the staging clear button as wide as that
height once it is allocated and after each zoom. Receive's log row is a
`FlowBox` (`widgets::wrap_row`) of two groups, the log buttons and Receive
with Stop: in a window narrower than both, Receive and Stop wrap to a row of
their own, right-aligned. A horizontal `SizeGroup` gives Receive and Stop one
width, and Send and Cancel another. Each table keeps at least `widgets::TABLE_MIN` of
height; `table::fit_columns_later` gives each column but the name column the
width of its title or its `catalog::SAMPLE_*` cell, after the first frame and
after each zoom. Dialog button rows put the default button last (Cancel OK, No Yes),
per GNOME. The update dialog's Release channel takes the width of its widest
item (`widgets::fit_widest`), whichever is selected. The status row is the indicator's dot (a 16 px `Image` of a
`MemoryTexture` holding the circle of `assets/icons/ui/dot.svg` in the
state's color, drawn again at a theme switch) and word (as wide as the
program's widest state word), the message, and the new-warning marker.

## Send table

The Send table is a `ColumnView` over a `gio::ListStore` of `RowObject`s,
and a change splices only what it changed, since a store splice costs per
row removed and added. An insert adds new objects; a removal splices the
span from its first to its last range once; a move removes and reinserts
only the blocks `change::blocks` returns, or splices its whole span past
`change::MAX_RANGES` ranges. A removal of every row gives the selection a
new empty store instead, and idle UI tasks then release the old store's
rows 10,000 at a time: GTK finalizes a row object in the task that drops
its last reference, and 100,000 of them take longer than the 100 ms task
bound. Cells of both tables set no tooltip: a cut cell
shows its text on hover (`query-tooltip`), as the palette rows do.

## Send table row drag

Each cell of the Send table has a `GtkDragSource`. A drag from a selected row
carries the selection, from another row that row alone, which it selects
first. The value is a `RowDrag`, a boxed type that never leaves the process.
One `GtkDropTarget` on the table's scrolled window takes a `RowDrag` (move)
or a file list (copy). While a drag is over the table a line shows the drop
position: the upper half of a row drops before it, the lower half after it,
and each row spans its cells plus half the padding to its neighbors, so a
pointer over the padding is on a row rather than past the last one. Within
24 px of the top or bottom edge the table scrolls. A
drop hands the position to the controller: `drag` for rows, `add_paths` for
files and folders, which queue there. The order is the controller's.

In both programs the key field's `GtkDropTarget` (`keydrop`) passes the first
local file of a dropped file list to the controller's `set_key_file`, which
reads it on a worker; an insensitive field takes no drop.

## Received log

The Received log is a `ColumnView` over the controller's rows in id order, so
a removal finds its rows by binary search; Select All on a full log (10,000
rows) reaches the controller in a 38 ms turn in a debug build under Xvfb at
load average 15 (measured). Landing times
are formatted by `GlibTime` in local time. The staging field shows the
default beside the landing folder as placeholder text; the square clear
button after it, Delete or Backspace return a chosen folder to that default. The two keys are
shortcuts in the capture phase, since the field's text child takes them
first.

## Long lists

The profile switcher is a `GtkDropDown` over a list model. The command
palette is a `GtkListView` over a list model and is filled through one
splice per keystroke. GTK 4.14 builds and binds a row for up to about 200
entries on each fill, visible or not (counted: 205 binds over 301 entries),
so a palette bind sets text, the accessible properties and the dim style
only; each row and its Keys label set their tooltip from the bound entry on
hover (`query-tooltip`). Setting tooltips in the bind took two thirds of each
fill under X11, so rows set them on hover. A debug build under load took up
to 85 ms to open the palette, so the display case asserts the 100 ms bound in
a release build only.

## Theme

Light and Dark set `gtk-application-prefer-dark-theme`. System reads
`org.freedesktop.appearance color-scheme` from the settings portal at start
and on every `SettingChanged`, so an OS switch applies while running. The
portal refuses a process that turned off core dumps (it reads
`/proc/<pid>/root`), as both programs do at start; System then reads and
follows GNOME's `org.gnome.desktop.interface color-scheme`. On a desktop
other than GNOME, System is Light. A switch reinks every UI icon. The zoom is
a CSS font size on the program's windows.

## Accessibility

Each control has the accessible name and description of `labels::label` and
the tooltip of `labels::tooltip` in GTK's key form; a disabled control's
description is its reason, as its tooltip. A field is labeled by its visible
label. The scrolled windows of the Send table and the Received log hold the
Tab stop while the table has no row; they take the Group role and the
table's name, since GTK 4.14 exposes no name for a scrolled window's default
role. The Send notebook carries the name "What to send".

Each Send table row has the accessible label of `labels::send_row`: file,
state and, while sending, progress ("report.pdf, Sending, 45%"). The row
factory computes it from the row's properties for shown rows only, so a large
add pays nothing for it. A sending row's bar carries its fraction from 0 to 1
as value and the percent as value text.

`gtk_accessible_announce` needs GTK 4.14, above the floor, so an announcement
("Moved to 3 of 12", "Received report.pdf") sets the status line. The status
line has the Label role and no accessible label of its own: its name is its
text, and each change reaches AT-SPI once as an `accessible-name` event with
the text. Measured on GTK 4.14 with AT-SPI events: the Label, Log, Alert and
Text Box roles carry the text, the Status role an empty name, and no label
role emits a text event. Orca 46 speaks a name change only for the focused
object (`default.onNameChanged`), so it does not speak the status line
(measured against QConvoy Send, speech logged). The connection indicator's
word has the accessible label `catalog::connection_name` ("Receiver:
Listening"), so every state change, announced or not, reaches AT-SPI the same
way and Orca does not speak it either; this stays until the GTK floor
reaches 4.14. Its dot has the Presentation role.

## Startup and ordered quit

`frame::run` turns off core dumps first (`qconvoy_sys::dump`; a dump would
hold the key), resolves the settings directory, points the shader caches into
it ([Portable mode](#portable-mode)), installs the logger, loads the settings
and profiles before the first window, opens the debug log file when it is on,
and runs a non-unique `GtkApplication`:

| Program | Application id | X11 `WM_CLASS` (measured under Xvfb) | Icon |
|---|---|---|---|
| `qconvoy-send` | `io.github.ajdailey.qconvoy.Send` | `qconvoy-send` | `qconvoy` |
| `qconvoy-receive` | `io.github.ajdailey.qconvoy.Receive` | `qconvoy-receive` | `qconvoy-receive` |

### Portable mode

`frame::run` calls `launch::confine_caches` before GTK starts
([qconvoy-app, Settings and profiles](../qconvoy-app/README.md#settings-and-profiles)).
Measured under Xvfb with an empty home directory, both programs and both
modes: without it Mesa writes `~/.cache/mesa_shader_cache`; with it nothing under the home
directory except an empty `~/.config/ibus/bus` directory, which the IBus
input method module creates and which stays, since turning the module off
removes input methods. The dconf client touches `$XDG_RUNTIME_DIR/dconf/user`
while System follows GNOME's color scheme. The NVIDIA cache is not measured,
and neither is a run under Wayland.

### Ordered quit

The window's close, File > Quit, SIGINT, SIGTERM and SIGHUP (GLib Unix signal
sources) and the application's `shutdown` all run `Frame::quit` once: it
publishes the window size, closes Manage Profiles, hides the window, calls
the controller's `close(10 s)`, which stops a running receiver, disposes the
dispatcher and the log listener and stops the theme portal. The exit code is
0 after a clean close and 1 when a thread outlived the bound, a worker
panicked or GTK failed.

## Testing

`cargo test -p qconvoy-gtk` runs the unit tests (menu model, accelerator and
mnemonic forms, icon inking, the portal's color-scheme value, the drain
budget) without a display. `tests/gui.rs` builds real windows on the main
thread with its own harness; `scripts/test.sh` runs it under `xvfb-run -a`
with the X11 backend, and without a display it prints the reason and passes.

| Case | Checks |
|---|---|
| `the_watchdog_starts_after_the_first_frame` | Runs first, since only the process's first window pays the one-time cost: a normal start logs no probe stall WARN; a 300 ms block of the main loop after start logs one. Fails when the watchdog starts with the window (measured) |
| `enablement_renders_from_the_controller` | Send's sensitivity and disabled-reason tooltip follow the controller as fields change; an enabled tooltip carries GTK keys |
| `menus_and_accelerators_cover_the_keymap` | Every keymap command has its action; every window-scope key is its accelerator; table, clipboard and `keys` keys are not, and the window has the capture-phase key controller |
| `theme_switches_at_run_time_and_reinks_icons` | `win.theme` dark and light set GTK's dark preference, the icon ink and the radio state |
| `busy_cursor_follows_the_busy_count_and_rows_render` | A manual update check held by the test's `HeldFetch` shows the busy cursor with Cancel enabled, and Cancel then ends it with no dialog; an add renders a row, the status line and the Details panel |
| `a_menu_item_run_from_the_bar_returns_the_focus` | An action run while a bar menu is open returns the focus to the host field |
| `escape_in_a_search_field_closes_its_window` | Stop-search (Escape in the field) closes the Command Palette and Keyboard Shortcuts |
| `context_keys_are_bound_and_open_the_menu` | The table binds Shift+F10, Menu and the table keys, and the Menu shortcut opens the row menu; the text fields bind Shift+F10 and Menu, and the field's menu points at the caret at the start and the end of the text; the table's scrolled window has the Group role |
| `about_opens_with_the_program_icon` | The window's icon name is `qconvoy`; About opens modal with the same icon and the program image from the GResource |
| `licenses_open_inside_the_task_bound` | Opens Licenses, with the full `THIRD-PARTY.txt`, twice; prints the open time and the longest loop turn after it, each under 100 ms in a release build |
| `the_update_channel_fits_its_widest_item_and_a_change_rechecks` | The update dialog's Release channel is at least as wide as a drop-down showing only the Testing item; choosing Testing closes the dialog and opens a new one with Testing selected |
| `row_drag_moves_rows_through_the_controller` | A `RowDrag` drop moves the row and announces its position; the drop position follows the row halves, row padding included; dropped files queue at the drop position; another value is refused |
| `a_row_reads_as_file_state_and_progress` | Every shown Send row carries an accessible label, and a sending row's bar its value, range and value text |
| `a_keyboard_move_announces_the_new_position` | Move Down moves the row and sets "Moved to 2 of 3" on the Label-role status line |
| `the_table_menu_opens_below_the_focused_row` | Shift+F10 points the menu at the focused row's text edge and bottom |
| `lists_at_the_profile_cap_open_within_the_task_bound` | At 0 and 256 profiles prints the switcher open, palette open and filter times and, in a release build, fails past 100 ms; every palette row and Keys label has a hover tooltip and no tooltip text, and the list holds no more rows than entries |
| `receive_fields_and_enablement_render_from_the_controller` | Receive's fields, staging placeholder and reset (keys in the capture phase), disabled reasons, the key read enabling Receive, the Receive at Startup check box and action |
| `a_busy_worker_shows_busy_with_receive_disabled` | A held update check shows the busy cursor and the Busy reason |
| `a_key_file_dropped_on_the_key_field_is_read` | Receive's key field has a drop target; a dropped key file is read and its fingerprint shown; while a held update check makes the field insensitive a drop is refused |
| `a_receive_menu_item_returns_the_focus` | As the Send case, with the listen address field |
| `the_received_log_keeps_its_cap_and_its_menu` | 10,001 landings keep 10,000 rows with local time and sender; one row enables Show in Folder and Copy Path; the Menu key opens the menu below the focused row; Select All reaches the controller and prints its longest turn, which a release build fails past 100 ms; cells have a hover tooltip and no tooltip text; Delete removes a row |
| `the_receiver_runs_and_the_ordered_quit_leaves_no_thread` | Receive starts a receiver on loopback and disables the fields; the quit is clean and leaves no worker, accept or landing thread |
| `manage_profiles_renders_its_buttons_from_the_controller` | Manage Profiles enables its buttons from `manage_state` and owns the Rename dialog |
| `the_indicator_shows_the_controller_state` | Receive stopped, listening in both themes, and stopped again; Send failing Test Connection to a closed port: the word, its tooltip and the color at the center of the dot's texture |
| `no_button_mnemonic_matches_a_menu_bar_mnemonic` | In both programs no button or check button label underlines the mnemonic of a menu-bar menu or of another button; `every_command_has_a_handler_in_both_programs` and the Manage Profiles case check the same in each window they open |
| `every_command_has_a_handler_in_both_programs` | Every keymap command of each program has its action; every command the frame runs opens its window or status line |
| `the_ordered_quit_leaves_no_worker` | Quit closes cleanly, hides the window, ends every QConvoy worker thread and is idempotent |
| `sigterm_closes_the_window_through_the_ordered_quit` | SIGTERM to the process runs the ordered quit |
| `receive_and_stop_hand_the_focus_to_each_other`, `send_and_cancel_hand_the_focus_to_each_other` | Activating a focused Receive, Stop, Send or Cancel as Space does leaves the focus on the other button; Cancel leaves the row Canceled, so the focus returns to Send, and the resend moves it to Cancel again; prints where GTK leaves the focus with no handoff |
| `receive_rows_share_heights_columns_and_wrap`, `send_rows_share_heights_columns` | At 100 % and 150 % zoom, at 1100 by 760 and at the least size: each form row one top and height, the clear button square and ending the field column, the Browse buttons in one column, the fields ending at one edge, Port above Sessions, Receive and Stop and Send and Cancel one width each, Stop at the right and on their own row exactly when the row is narrower than both groups, every control inside the window, each table at least `TABLE_MIN` high |
| `the_send_table_at_its_row_cap_keeps_the_task_bound` | At 100,000 rows the add, Select All, one row, three moves, a drag, a switch each way, Remove and Remove of every row keep the table and selection right and print their time; every task of the add, and of Remove of every row with its release of the old rows, is held to 100 ms |

The key cases call the bound shortcut's action and no case runs a real drag
between processes; `scripts/gui-check/run.sh` checks key delivery, drag and
drop and the AT-SPI tree with real input under X11 and Wayland.

`tests/shots.rs` writes the README and user guide screenshots for
`scripts/screenshots.sh` and does nothing without `QCONVOY_SCREENSHOTS`
([Screenshots](../../docs/building.md#screenshots)). `send::build_with` and
`receive::build_with` take the engine it delivers through, which holds two
sessions open mid-file, and the clock that fixes the landing times.
