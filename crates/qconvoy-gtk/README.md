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
| `frame::commands` | `handler`, the handler of every command, and the commands that act on the window |
| `frame::startup` | The dispatcher, the controller's install, the watchdog start, `run` |
| `send` | `qconvoy-send`: `App` over `SendController`, Queue Text |
| `send::widgets`, `send::view`, `send::signals` | The Send widgets, `GtkSendView`, their input |
| `send::drag` | Send table row drag and drops from outside |
| `receive` | `qconvoy-receive`: `App` over `ReceiveController`, `GlibTime` |
| `receive::widgets`, `receive::view`, `receive::signals` | The Receive widgets, `GtkReceiveView`, their input |
| `table` | Text columns, the context menu and its keys, for the Send table and the Received log |
| `shell` | `Shell`: the controller slot and the watchdog `Runner` every handler goes through |
| `wake` | `Waker` and `GlibDispatcher`, the path from a worker to the main loop |
| `menus` | Menu bar, context menus, window actions, accelerators, table keys |
| `keys` | Window keys GTK's accelerators match wrongly: function keys, Shift with a key that is not a letter |
| `fieldmenu` | A text field's menu on Shift+F10 and the Menu key, at the caret |
| `focus` | The focus handoff when a render disables the focused control |
| `dialogs` | The dialog window helper, the `Ask` dialogs, Show Key, text windows |
| `manage` | File > Manage Profiles |
| `about` | About and the update dialog |
| `help`, `palette` | Show Log, Keyboard Shortcuts; the command palette |
| `keydrop` | The key field's drop target in both programs |
| `indicator` | The connection indicator: the dot and the state word |
| `theme` | Light, Dark and System at run time; the zoom |
| `icons` | UI icons inked for the theme; the program icons |
| `open` | Opening a URL, a folder or a file's folder without waiting |
| `lifecycle` | Stop signals, the close bound, the exit code, About's runtime facts |

## Build

- `gtk4` is built with the `v4_12` feature, so the code calls nothing above
  GTK 4.12; `run` exits 1 on a running GTK below 4.12.
- `build.rs` compiles the program icons in `assets/icons/app/` into a
  GResource with `glib-compile-resources` (package `libglib2.0-dev-bin`,
  pulled in by `libgtk-4-dev`).
- `scripts/install-gtk-deps.sh` installs the build and test packages on
  Debian or Ubuntu.
- `scripts/build.sh` links the release programs against glibc 2.35 and pinned
  Debian trixie GTK 4 libraries with no `pkg-config`
  ([Cross toolchain](../../docs/building.md#cross-toolchain)).

## Threading

The controller lives in `Shell` on the main thread. A signal handler reaches
it through `Shell::with`, which runs the call under a static label on the
event-loop watchdog's `Runner`: the call is timed against 100 ms, its label is
on the breadcrumb, and a panic is caught and logged. More than 10 panics
within 1 s close the window through the ordered quit, and the program exits 1.
A view method that sets a widget can emit that widget's signal while the
controller is borrowed; the handler's call is then skipped, since the change
came from the controller.

- `GlibDispatcher` queues worker messages under a mutex and wakes the main
  loop with one idle source per burst; the drain hands each message to the
  controller's `handle` through `Shell`.
- A drain stops after 30 ms (`DRAIN_BUDGET`) and continues on the next idle
  turn, so a burst of landed files yields to input and painting.
- The UI-thread callback sits in a thread-local table, so no closure that
  touches a widget crosses a thread.
- The watchdog thread starts one main-loop turn after the window's first frame
  (a tick callback), so realizing the window and loading the theme are not
  reported as a stall. Its probe posts through `glib::idle_add_once`.
- A request that ends the controller call (`CloseWindow`) and every dialog
  answer run from a later main-loop turn, never inside the controller call
  that caused them.

## Menus and keys

Every command is a window action from the keymap table: `win.<name>`, or for
the three theme commands the stateful `win.theme` with the target `light`,
`dark` or `system`.
`frame::handler` names how each runs: the focused field's own action (Cut,
Copy, Paste, Select All), a window the frame opens (palette, Keyboard
Shortcuts, Show Log, Command-Line Options), the user guide, the program's code
(Queue Text), or the controller's `command`. Its match lists every command, so
a new one does not build without a handler. A check item (Debug Log File,
Receive at Startup) is a stateful action whose state only the controller's
render sets. The Receive at Startup check box shows that action.

| Keys | Bound as |
|---|---|
| Window scope | Application accelerator, except the keys `keys` matches |
| Function keys; Shift with a key that is not a letter | `keys::bind`, a capture-phase key controller on the main window |
| Cut, Copy, Paste, Select All | Not bound: the focused field's `clipboard.*` and `selection.select-all` actions keep a text field's keys |
| Table scope (Delete, Shift+Delete, the Alt moves) | The table's own shortcut controller |
| Shift+F10, Menu key | Bound explicitly; GTK 4 delivers no context-menu key event |

The menu shows the keys GTK does not bind through each item's `accel`
attribute.

### Accelerator matching

GTK 4 matches an accelerator against the event's keysym with the modifiers the
keymap consumed removed (measured on GTK 4.14, X11 and Wayland):

| Keys | Event | GTK accelerator match |
|---|---|---|
| Ctrl+Shift+1 to 3 (theme) | keysym `exclam`, `at`, `numbersign`, Shift consumed | `<Control>at`; never `<Shift><Control>2` |
| Ctrl+F1 on Wayland (key type `CTRL+ALT`) | keysym `F1`, Ctrl consumed | `F1` and `<Control>F1` both; the first registered runs |

`keys::bind` requires the held Shift, Ctrl and Alt to equal the command's
exactly, Super and Meta up, and the keysym or the key's unshifted keysym to be
the command's key. A disabled action lets the key pass. GDK's X11 backend
does not report Ctrl consumed on F1 (measured under Xvfb), so the second row
is Wayland only.

### Context menus

- Send table and Received log: Shift+F10 and the Menu key open the row menu
  below the focused row at the left edge of its first text, or at the table's
  top left with no focused row. A right click selects the row under the
  pointer and opens the menu there.
- Text fields: `fieldmenu` binds Shift+F10 and the Menu key in the capture
  phase, since the text widget binds both to its own popup. It runs the
  widget's `menu.popup` and points the menu at the caret rectangle
  (`Text::compute_cursor_extents`, or the `TextView` insert mark).
- Menu items carry no icon: GTK 4's popover menus show none beside a labeled
  item.

### Menu bar focus

GTK leaves the focus on the menu bar after Escape and after a menu item runs.
`chrome::BarFocus` records the control focused before F10 or a mnemonic moved
the focus to the bar, and returns it:

- on Escape with no menu open;
- when an action runs from a bar menu, before the command, so an Edit command
  reaches that control, and again once the closing menu has moved the focus
  back to the bar.

A menu counts as open until the main-loop turn after it hides, since the
item's action runs in that turn. `BarFocus` does not use the window focus alone:
on X11 with no window manager GTK can leave the focus on a bar item while the
operator types an accelerator, and returning the focus then lost the next
accelerator typed after a file chooser closed (measured under Xvfb).

## Focus handoff

GTK clears the window's focus when the focused widget turns insensitive
(measured under Xvfb), so Space and Enter then press nothing.
`focus::Handoff::render` renders the enabled controls first and moves the
focus before it disables the focused one:

1. to the first enabled control `enablement::takeovers` lists (Receive and
   Stop, and Send and Cancel, to each other; Cancel to Test Connection when
   Send is off);
2. else forward, as Tab moves it, past the controls being disabled;
3. then to the first takeover at the first later render that enables it,
   while the focus has not moved.

The takeovers are found among all the window's controls, since a render
carries only the changed states. Manage Profiles and the staging clear button
move the focus forward with `focus::leave` before they disable a button.

## Dialogs

- Every dialog is built on `dialogs::window`: modal, transient for its owner,
  the program icon, Escape to close. Show Log and Keyboard Shortcuts then turn
  modality off. The file choosers are GTK `FileDialog`s.
- `Frame::owner` is Manage Profiles while it is open, else the main window, so
  a dialog opened from Manage Profiles stays above it.
- A search field (the palette, Keyboard Shortcuts) takes Escape for itself, so
  `dialogs::search_field` closes its window on the field's stop-search signal.
- Manage Profiles runs Rename, Delete, Export and Import on the selected row
  through the controller's `manage_profile`. Each button's state comes from
  `manage_state` on a later main-loop turn, since the controller is borrowed
  while it renders.
- Help > User Guide opens `guide.html` beside the binary; when it is missing
  the status line reads "The user guide is not installed: <path>".
- The command palette gives a disabled entry its reason as description and
  the disabled state. The state is set on the next main-loop turn: setting it
  during the bind fails GTK 4.14 assertions and ends the process (measured).

## Layout

The windows follow the "Layout rules" of the layout sketches: `widgets::UNIT`
(6 px) between controls and rows, `widgets::GROUP` (12 px) between groups and
as the window and dialog margins.

- Form rows are a `Grid`: labels right-aligned in column 0, fields in column 1
  ending at one edge, the Browse buttons, Receive at Startup and Send's Show
  Key and Enter Key starting column 2.
- Receive's Allow from error is a `Label` in column 2, hidden while there is
  no error, ellipsized at 24 characters so it never widens the column; the
  field then carries the `error` style class and the invalid state.
- The port field shares its address field's cell after a `:`
  (`widgets::port_separator`), with the name and placeholder "Port"; Sessions
  shares the fingerprint's cell with its label; both end at the cell's edge.
- The fingerprint is a read-only `Entry`, so Tab reaches it and its text can
  be copied.
- A vertical `SizeGroup` gives every field, drop-down and button of the form
  one height at every zoom; `widgets::square_later` makes the staging clear
  button that wide once allocated and after each zoom.
- Receive's log row is a `FlowBox` (`widgets::wrap_row`) of the log buttons
  and Receive with Stop; narrower than both, Receive and Stop wrap to their own
  row, right-aligned. Horizontal `SizeGroup`s give Receive and Stop one width,
  Send and Cancel another.
- Each table keeps at least `widgets::TABLE_MIN` of height.
  `table::fit_columns_later` sizes each column but the name column to the
  wider of its title and its `catalog::SAMPLE_*` cell, on a later main-loop
  turn and after each zoom.
- Dialog button rows put the default button last (Cancel OK, No Yes), per
  GNOME. The update dialog's Release channel takes the width of its widest
  item (`widgets::fit_widest`).
- The status row holds the indicator's dot, its word (as wide as the widest
  state word), the message and the new-warning marker. The dot is a 16 px
  `Image` of a `MemoryTexture` holding `assets/icons/ui/dot.svg`'s circle in
  the state's color, drawn again at a theme switch.

## Send table

The Send table is a `ColumnView` over a `selection::RowSelection` over a
`gio::ListStore` of `RowObject`s. `RowObject::new` sets its fields directly:
through the property setters a new row took about 10 us, directly about 1 us
(measured, debug build). `RowSelection` keeps the selection as one
bitset: `gtk4::MultiSelection` also keeps a hash entry per selected item, and
clearing 100,000 of them took 20 to 50 ms of a Remove of every row (measured,
debug build). A row removed and inserted again comes back unselected; the
controller renders the selection after each change. A store splice costs per
row removed and added, so a change splices only what it changed:

| Change | Splice |
|---|---|
| Insert | The new objects |
| Removal | The span from its first to its last range, once; idle UI tasks release the removed rows 2,000 at a time |
| Move | Only the blocks `change::blocks` returns, or the whole span past `change::MAX_RANGES` ranges |
| Removal of every row | A new empty store for the selection; idle UI tasks release the old rows 2,000 at a time |

GTK finalizes a row object in the task that drops its last reference, hence
the release in chunks: finalizing 99,999 rows took 21 ms of a 54 ms removal
on ubuntu-24.04 and 45 ms of 88 ms on ubuntu-24.04-arm (measured, release
build). Cells of both tables set no tooltip: a cut cell shows its text on hover
(`query-tooltip`), as the palette rows do.

### Row drag and drops

- Each text cell (name, size, status) has a `GtkDragSource`. A drag from a
  selected row carries the selection; from another row, that row alone, which
  it selects first. The value is a `RowDrag`, a boxed type that never leaves
  the process.
- One `GtkDropTarget` on the table's scrolled window takes a `RowDrag` (move)
  or a file list (copy). A drop passes the position to the controller: `drag`
  for rows, `add_paths` for files and folders. The order is the controller's.
- The drop line follows the pointer: the upper half of a row drops before it,
  the lower half after it, and each row spans half the padding to its
  neighbors. Within 24 px of the top or bottom edge the table scrolls.
- Key field (`keydrop`), both programs: the first local file of a dropped list
  goes to the controller's `set_key_file`, which reads it on a worker; an
  insensitive field takes no drop.

## Received log

- The Received log is a `ColumnView` over the controller's rows in id order,
  so a removal finds its rows by binary search.
- `GlibTime` formats landing times in local time.
- The staging field shows the default beside the landing folder as
  placeholder text. The square clear button, Delete and Backspace return a
  chosen folder to that default; the two keys are capture-phase shortcuts,
  since the field's text child takes them first.

## Long lists

The profile switcher is a `GtkDropDown` and the command palette a
`GtkListView`, each over a list model; the palette is filled through one
splice per keystroke. GTK 4.14 builds and binds a row for up to about 200
entries on each fill, visible or not (counted: 205 binds over 301 entries), so
a palette bind sets text, the accessible properties and the dim style only.
Each row and its Keys label set their tooltip on hover (`query-tooltip`):
setting tooltips in the bind took two thirds of each fill under X11. A debug
build under load took up to 85 ms to open the palette, so the display case
asserts the 100 ms bound in a release build only.

## Theme

- Light and Dark set `gtk-application-prefer-dark-theme`.
- System reads `org.freedesktop.appearance color-scheme` from the settings
  portal at start and on every `SettingChanged`, so an OS switch applies while
  running.
- The portal refuses a process that turned off core dumps (it reads
  `/proc/<pid>/root`), as both programs do at start; System then reads and
  follows GNOME's `org.gnome.desktop.interface color-scheme`. Where that
  schema is not installed, System is Light.
- A switch reinks every UI icon. The zoom is a CSS font size on the program's
  windows.

## Accessibility

- Each control has the accessible name and description of `labels::label`
  and the tooltip of `labels::tooltip` in GTK's key form; a disabled control's
  description and tooltip are its reason. A field is labeled by its visible
  label.
- The scrolled windows of the Send table and the Received log hold the Tab
  stop while the table has no row. They take the Group role and the table's
  name, since GTK 4.14 exposes no name for a scrolled window's default role.
  The Send notebook carries the name "What to send".
- Each Send table row has the label of `labels::send_row` ("report.pdf,
  Sending, 45%"), computed by the row factory for shown rows only. A sending
  row's bar carries its fraction from 0 to 1 as value and the percent as value
  text.
- The connection indicator's word has the label `catalog::connection_name`
  ("Receiver: Listening"); its dot has the Presentation role.

### Announcements

`gtk_accessible_announce` needs GTK 4.14, above the floor, so an announcement
("Moved to 3 of 12", "Received report.pdf") sets the status line. The status
line has the Label role and no accessible label of its own: its name is its
text, and each change reaches AT-SPI once as an `accessible-name` event. The
indicator word's changes reach AT-SPI the same way.

Measured on GTK 4.14 with AT-SPI events: the Label, Log, Alert and Text Box
roles carry the text, the Status role an empty name, and no label role emits a
text event. Orca 46 speaks a name change only for the focused object
(`default.onNameChanged`), so it speaks neither the status line nor the
indicator (measured against QConvoy Send, speech logged). Announcing through
the status line stays until the GTK floor reaches 4.14.

## Startup and ordered quit

`frame::run`, in order:

1. turns off core dumps (`qconvoy_sys::dump`; a dump would hold the key);
2. resolves the settings directory and points the shader caches into it
   ([Portable mode](#portable-mode));
3. installs the logger, loads the settings and profiles, and opens the debug
   log file when it is on;
4. runs a non-unique `GtkApplication`.

| Program | Application id | X11 `WM_CLASS` (measured under Xvfb) | Icon |
|---|---|---|---|
| `qconvoy-send` | `io.github.ajdailey.qconvoy.Send` | `qconvoy-send` | `qconvoy` |
| `qconvoy-receive` | `io.github.ajdailey.qconvoy.Receive` | `qconvoy-receive` | `qconvoy-receive` |

### Portable mode

`frame::run` calls `launch::confine_caches` before GTK starts
([qconvoy-app, Settings and profiles](../qconvoy-app/README.md#settings-and-profiles)).
Measured under Xvfb with an empty home directory, both programs and both
modes:

- without it, Mesa writes `~/.cache/mesa_shader_cache`;
- with it, nothing is written under the home directory except an empty
  `~/.config/ibus/bus` directory, which the IBus input method module creates;
  turning the module off would remove input methods;
- the dconf client touches `$XDG_RUNTIME_DIR/dconf/user` while System follows
  GNOME's color scheme.

Not measured: the NVIDIA shader cache, and a run under Wayland.

### Ordered quit

The window's close, File > Quit, SIGINT, SIGTERM and SIGHUP (GLib Unix signal
sources) and the application's `shutdown` all run `Frame::quit` once. It
publishes the window size, closes Manage Profiles and Show Log, hides the
window, removes the log listener, calls the controller's `close(10 s)` (which
stops a running receiver), disposes the dispatcher and stops the theme portal.
The exit code is 0 after a clean close; 1 when a thread outlived the bound, a
worker panicked, UI tasks panicked more than 10 times within 1 s or GTK
failed; and 2 for a rejected command line.

## Testing

The unit and display tests are in [TESTING.md](TESTING.md).
