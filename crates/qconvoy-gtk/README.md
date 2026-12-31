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
event-loop watchdog's `Runner`. A view method that sets a widget can emit that
widget's signal while the controller is borrowed; the handler's call is then
skipped, since the change came from the controller.

- A drain of worker messages stops after 30 ms (`DRAIN_BUDGET`) and continues
  on the next idle turn, so a burst of landed files yields to input and
  painting.
- No closure that touches a widget crosses a thread: the UI-thread callback
  sits in a thread-local table.
- The watchdog starts after the window's first frame, so realizing the window
  and loading the theme are not reported as a stall.
- A request that ends the controller call (`CloseWindow`) and every dialog
  answer must run from a later main-loop turn, never inside the controller call
  that caused them.

## Menus and keys

Every command is a window action from the keymap table: `win.<name>`, or for
the three theme commands the stateful `win.theme`. The match in
`frame::handler` lists every command, so a new one does not build without a
handler. Only the controller's render sets the state of a check item (Debug Log
File, Receive at Startup).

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
keymap consumed removed, so it never matches Ctrl+Shift+1 to 3, and on Wayland
Ctrl+F1 matches both `F1` and `<Control>F1` (measured on GTK 4.14).
`keys::bind` instead requires the held modifiers to equal the command's exactly
and the keysym, or the key's unshifted keysym, to be the command's key. A
disabled action lets the key pass.

### Context menus

- Send table and Received log: Shift+F10 and the Menu key open the row menu
  below the focused row, a right click at the pointer.
- Text fields: `fieldmenu` binds both keys in the capture phase, since the text
  widget binds them to its own popup, and opens the menu at the caret.
- Menu items carry no icon: GTK 4's popover menus show none beside a labeled
  item.

### Menu bar focus

GTK leaves the focus on the menu bar after Escape and after a menu item runs.
`chrome::BarFocus` records the control focused before F10 or a mnemonic moved
the focus to the bar, and returns it on Escape and before a bar menu's action
runs, so an Edit command reaches that control. Do not use the window focus
alone: on X11 with no window manager GTK can leave the focus on a bar item
while the operator types an accelerator.

## Focus handoff

GTK clears the window's focus when the focused widget turns insensitive, so
`focus::Handoff::render` renders the enabled controls first and moves the focus
before it disables the focused one
([qconvoy-app, Focus handoff](../qconvoy-app/README.md#focus-handoff)). Manage
Profiles and the staging clear button use `focus::leave` before they disable a
button.

## Dialogs

- Every dialog is built on `dialogs::window`: modal, transient for its owner,
  the program icon, Escape to close. Show Log and Keyboard Shortcuts then turn
  modality off. The file choosers are GTK `FileDialog`s.
- `Frame::owner` is Manage Profiles while it is open, else the main window, so
  a dialog opened from Manage Profiles stays above it.
- A dialog with a search field needs `dialogs::search_field`: the field takes
  Escape for itself.
- Read `manage_state` on a later main-loop turn, since the controller is
  borrowed while it renders.
- Help > User Guide opens `guide.html` beside the binary.
- Set a palette entry's disabled state on the main-loop turn after the bind:
  setting it during the bind fails GTK 4.14 assertions and ends the process
  (measured).

## Layout

The windows follow the "Layout rules" of the layout sketches: `widgets::UNIT`
(6 px) between controls and rows, `widgets::GROUP` (12 px) between groups and
as the window and dialog margins.

- Form rows are a `Grid`: labels right-aligned in column 0, fields in column 1
  ending at one edge, buttons starting column 2.
- Receive's Allow from error, in column 2, is ellipsized so it never widens the
  column.
- The port field shares its address field's cell after a `:`; Sessions shares
  the fingerprint's cell.
- The fingerprint is a read-only `Entry`, so Tab reaches it and its text can
  be copied.
- `SizeGroup`s give the form's controls one height at every zoom, and Receive
  and Stop, and Send and Cancel, one width.
- Receive's log row wraps (`widgets::wrap_row`): narrower than both button
  groups, Receive and Stop take their own row.
- `table::fit_columns_later` sizes each column but the name column to the wider
  of its title and its `catalog::SAMPLE_*` cell.
- Dialog button rows put the default button last (Cancel OK, No Yes), per
  GNOME.

## Send table

The Send table is a `ColumnView` over a `selection::RowSelection` over a
`gio::ListStore` of `RowObject`s. These choices keep a change of 100,000 rows
inside the 100 ms bound:

- `RowObject::new` sets its fields directly; the property setters are about ten
  times slower.
- `RowSelection` keeps the selection as one bitset. Do not use
  `gtk4::MultiSelection`, whose per-item hash entries are slow to clear.
- A change splices only what it changed. A row removed and inserted again comes
  back unselected; the controller renders the selection after each change.
- Idle UI tasks release removed rows 2,000 at a time, since GTK finalizes a row
  object in the task that drops its last reference.
- Cells of both tables set no tooltip: a cut cell shows its text on hover
  (`query-tooltip`).

### Row drag and drops

- A drag from a selected row carries the selection; from another row, that row
  alone, which it selects first. The value is a `RowDrag`, a boxed type that
  never leaves the process.
- One `GtkDropTarget` on the table takes a `RowDrag` (move) or a file list
  (copy) and passes the position to the controller. The order is the
  controller's.
- Key field (`keydrop`), both programs: the first local file of a dropped list
  goes to the controller's `set_key_file`; an insensitive field takes no drop.

## Received log

The Received log is a `ColumnView` over the controller's rows in id order. The
clear button, Delete and Backspace return the staging field to its default;
the two keys are capture-phase shortcuts, since the field's text child takes
them first.

## Long lists

The profile switcher is a `GtkDropDown` and the command palette a
`GtkListView`. GTK 4.14 binds up to about 200 rows on each fill, visible or
not, so a palette bind must stay cheap: set text, the accessible properties and
the dim style only, and tooltips on hover (`query-tooltip`).

## Theme

- Light and Dark set `gtk-application-prefer-dark-theme`.
- System reads `org.freedesktop.appearance color-scheme` from the settings
  portal at start and on every `SettingChanged`, so an OS switch applies while
  running.
- The portal refuses a process that turned off core dumps (it reads
  `/proc/<pid>/root`), as both programs do at start; System then reads and
  follows GNOME's `org.gnome.desktop.interface color-scheme`. Where that
  schema is not installed, System is Light.
- `qconvoy_app::ink` colors the error texts, the project link, every `dim-label`
  and the table column headers through CSS: the theme's own read under 4.5:1 in
  Light, Dark or both. On a selected row the theme's text color stays, and a
  header under the pointer or pressed takes the full text color.
- A switch reinks every UI icon. The zoom is a CSS font size on the program's
  windows.

## Accessibility

- Each control has the accessible name and description of `labels::label`
  and the tooltip of `labels::tooltip` in GTK's key form; a disabled control's
  description and tooltip are its reason. A field is labeled by its visible
  label.
- The scrolled windows of the two tables take the Group role and the table's
  name, since GTK 4.14 exposes no name for their default role.
- Each Send table row has the label of `labels::send_row` ("report.pdf,
  Sending, 45%"), computed for shown rows only.
- The connection indicator's word has the label `catalog::connection_name`
  ("Receiver: Listening"); its dot has the Presentation role.

### Announcements

`gtk_accessible_announce` needs GTK 4.14, above the floor, so an announcement
("Moved to 3 of 12", "Received report.pdf") sets the status line. The status
line has the Label role and no accessible label of its own: its name is its
text, and each change reaches AT-SPI once as an `accessible-name` event. The
indicator word's changes reach AT-SPI the same way.

Do not use the Status role: on GTK 4.14 its name is empty. Orca 46 speaks a
name change only for the focused object, so it speaks neither the status line
nor the indicator (measured). Announcing through the status line stays until
the GTK floor reaches 4.14.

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
  turning the module off would remove input methods.

Not measured: the NVIDIA shader cache, and a run under Wayland.

### Ordered quit

The window's close, File > Quit, SIGINT, SIGTERM and SIGHUP and the
application's `shutdown` all run `Frame::quit` once, which hides the window,
calls the controller's `close(10 s)` and disposes the dispatcher. The exit code
is 0 after a clean close; 1 when a thread outlived the bound, a worker
panicked, UI tasks panicked more than 10 times within 1 s or GTK failed; and 2
for a rejected command line.

## Testing

The unit and display tests are in [TESTING.md](TESTING.md).
