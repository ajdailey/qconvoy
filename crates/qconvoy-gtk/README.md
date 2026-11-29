# qconvoy-gtk

`qconvoy-gtk` holds the GTK 4 views of the QConvoy desktop programs on Linux
and builds `qconvoy-send`. The views implement `qconvoy-app`'s view traits and
forward every input to its controllers; they decide no enabled state and hold
no domain state. On Windows and macOS the crate and its binary are empty.

---

## Map

| Module | Responsibility |
|---|---|
| `send` | `qconvoy-send`: startup, the window over `SendController`, the ordered quit |
| `send::widgets` | The Send window's widgets and layout |
| `send::view` | `GtkSendView`, the `SendView` and `WindowView` implementation |
| `send::signals` | Field edits, buttons, table selection, keys, context menu, drops, window close |
| `send::commands` | Commands that act on the window itself; every other command goes to the controller |
| `send::row` | `RowObject`, a table row as a GObject with bound properties |
| `shell` | `Shell`: the controller slot and the watchdog `Runner` every handler goes through |
| `wake` | `Waker` and `GlibDispatcher`, the path from a worker to the main loop |
| `menus` | Menu bar, context menus, window actions, accelerators, table and text-field keys |
| `dialogs` | The dialog window helper, the `Ask` dialogs, Show Key, text windows |
| `about` | About and the update dialog |
| `help` | Show Log, Keyboard Shortcuts, the command palette |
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
packages on Debian or Ubuntu.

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
with one idle source per burst; the drain hands each message to
`SendController::handle` through `Shell`. The UI-thread callback sits in a
thread-local table, so no closure that touches a widget crosses a thread. The
watchdog thread starts one main-loop turn after the window's first frame (a
tick callback), so the one-time cost of realizing the window and loading the
theme is not reported as a stall; its probe posts through
`glib::idle_add_once`.

A request that ends the controller call (`CloseWindow`) and every dialog
answer runs from a later main-loop turn, never inside the controller call
that caused it.

## Menus and keys

Every command is the window action `win.<name>` from the keymap table. A
window-scope key is an application accelerator. Cut, Copy, Paste and Select
All act on the focused field through its own `clipboard.*` and
`selection.select-all` actions and are not bound, so a text field keeps its
keys; table-scope keys (Delete, Shift+Delete, the Alt moves) sit in the
table's own shortcut controller. The menu shows those keys through the item's
`accel` attribute. Shift+F10 and the Menu key are bound explicitly: on the
table they open the row menu at the focused row, on each text field GTK's
`menu.popup` at the caret. GTK 4 delivers no context-menu key event to rely
on.

Plan row "Icons and menus" takes this form on GTK: menu items carry no icon,
since GTK 4's popover menus show none beside a labeled item, and the UI icons
are on the buttons.

## Theme

Light and Dark set `gtk-application-prefer-dark-theme`. System reads
`org.freedesktop.appearance color-scheme` from the settings portal at start
and on every `SettingChanged`, so an OS switch applies while running. The
portal refuses a process that turned off core dumps (it reads
`/proc/<pid>/root`), as `qconvoy-send` does at start; System then reads and
follows GNOME's `org.gnome.desktop.interface color-scheme`. On a desktop
other than GNOME, System is Light. A switch reinks every UI icon. The zoom is a CSS
font size on the program's windows.

## Startup

`run` turns off core dumps first (`qconvoy_sys::dump`; a dump would hold the
key), resolves the settings directory, installs the logger, loads the
settings and profiles before the first window, opens the debug log file when
it is on, and runs a non-unique `GtkApplication` (`io.github.ajdailey.qconvoy.Send`).
On X11 the window's `WM_CLASS` is `qconvoy-send` (measured under Xvfb).

## Ordered quit

The window's close, File > Quit, SIGINT, SIGTERM and SIGHUP (GLib Unix signal
sources) and the application's `shutdown` all run `App::quit` once: it
publishes the window size, hides the window, calls the controller's
`close(10 s)`, disposes the dispatcher and the log listener and stops the
theme portal. The exit code is 0 after a clean close and 1 when a thread
outlived the bound, a worker panicked or GTK failed.

## Accessibility

Each control has the accessible name and description of `labels::label` and
the tooltip of `labels::tooltip` in GTK's key form. A field is labeled by its
visible label. `gtk_accessible_announce` needs GTK 4.14, above the floor, so
an announcement sets the status line, whose accessible role is Status, and its
accessible label (unverified with Orca).

## Testing

`cargo test -p qconvoy-gtk` runs the unit tests (menu model, accelerator and
mnemonic forms, icon inking, the portal's color-scheme value) without a
display. `tests/gui.rs` builds real windows on the main thread with its own
harness; `scripts/test.sh` runs it under `xvfb-run -a` with the X11 backend,
and without a display it prints the reason and passes.

| Case | Checks |
|---|---|
| `enablement_renders_from_the_controller` | Send's sensitivity and disabled-reason tooltip follow the controller as fields change; an enabled tooltip carries GTK keys |
| `menus_and_accelerators_cover_the_keymap` | Every keymap command has its action; every window-scope key is its accelerator; table and clipboard keys are not |
| `theme_switches_at_run_time_and_reinks_icons` | `win.theme` dark and light set GTK's dark preference, the icon ink and the radio state |
| `busy_cursor_follows_the_busy_count_and_rows_render` | A key read blocked on a FIFO shows the busy cursor with Cancel enabled; an add renders a row, the status line and the Details panel |
| `context_keys_are_bound_and_open_the_menu` | The table binds Shift+F10, Menu and the table keys, and the Menu shortcut opens the row menu; the text fields bind Shift+F10 and Menu |
| `about_opens_with_the_program_icon` | The window's icon name is `qconvoy`; About opens modal with the same icon and the program image from the GResource |
| `the_watchdog_starts_after_the_first_frame` | Runs first, since only the process's first window pays the one-time cost: a normal start logs no probe stall WARN; a 300 ms block of the main loop after start logs one. Fails when the watchdog starts with the window (measured) |
| `the_ordered_quit_leaves_no_worker` | Quit closes cleanly, hides the window, ends every QConvoy worker thread and is idempotent |
| `sigterm_closes_the_window_through_the_ordered_quit` | SIGTERM to the process runs the ordered quit |

The key cases call the bound shortcut's action; no test synthesizes a key
press, so key delivery is checked by hand.
