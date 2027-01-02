# qconvoy-mac

`qconvoy-mac` holds the AppKit views of the QConvoy desktop programs on
macOS, through `objc2`, `objc2-app-kit`, `objc2-foundation` and
`objc2-core-foundation`; `qconvoy-gui`'s `qconvoy-send` and `qconvoy-receive` call `send::run` and
`receive::run`. The views implement `qconvoy-app`'s view traits and forward
every input to its controllers; they decide no enabled state and hold no
domain state. On Linux and Windows the crate holds only `svg`.

## Map

| Module | Responsibility |
|---|---|
| `sys` | Every Objective-C class the crate defines and every `unsafe` call (submodules below), the pasteboard, announcements, the test pump |
| `sys::delegates`, `sys::views` | The action target and delegates; the flipped content view and dialog window |
| `sys::table`, `sys::ax`, `sys::drop` | The table with its row drag and file drops; a row read back through accessibility; the key field's drop |
| `sys::runloop` | The main run loop's wait state and wake observer for the watchdog probe; `wait_in_own_mode`, built with `test-input`, for the display tests |
| `sys::pointer` | `hover`, the pointer move the display tests post; built only with the `test-input` feature the crate's own tests enable |
| `sys::icon_cell` | `icon_button`, a button whose cell keeps the icon as visible as the text while disabled |
| `sys::contrast` | `set_increase_contrast`, which turns the system's Increase Contrast on or off through a private call; built only with `test-input` |
| `sys::exceptions` | `print_exceptions`, which prints every Objective-C exception with its throwing stack as it is thrown; built only with `test-input` |
| `frame` | `Frame`: the window with its menu bar, profile switcher, fingerprint and status row, every `WindowView` call, the ordered quit |
| `frame::commands` | `handler`, the handler of every command; the palette's entries |
| `frame::startup` | The dispatcher, the controller's install, the watchdog start, `run` |
| `send` | `qconvoy-send`: `App` over `SendController`, its controls, layout, `MacSendView` and input |
| `receive` | `qconvoy-receive`: `App` over `ReceiveController`, `MacTime`, its controls, layout, `MacReceiveView` and input |
| `table` | Cell-based tables: the Send table, the Received log and the dialog lists; the keyboard-opened row menu |
| `shell` | `Shell`: the controller slot and the watchdog `Runner` every callback goes through |
| `wake` | `Waker`, `MacDispatcher`, `later` and `after`: the path to the main thread |
| `menus` | The menu bar with the application menu, context menus, key equivalents, the table-scope keys |
| `dialogs` | `Sheet`, the helper every dialog is built on; the `Ask` dialogs, Show Key, text windows |
| `about`, `help`, `palette`, `manage`, `settings` | About and the update dialog; Show Log and Keyboard Shortcuts; the palette; Manage Profiles; Preferences |
| `keydrop` | The key field's drop handler in both programs |
| `widgets` | Control builders, zoomed fonts, accessible names, enabled-state rendering, frame placement |
| `icons`, `svg` | Images drawn from `assets/icons/`; the SVG subset reader, with the element outlines in `svg::outline` |
| `indicator`, `focus`, `theme`, `open`, `lifecycle` | The connection indicator; the focus handoff; Light, Dark and System; opening URLs and folders; stop signals, exit code, About's runtime facts |

## Platform module

Every `unsafe` block is in `sys`, each with a `// SAFETY:` comment; the
workspace lints deny `unsafe_code` elsewhere in the crate. AppKit keeps
targets, delegates and data sources unretained, so each object holding a
callback is owned by the frame, the sheet, the table or `run`, or kept for the
process (`sys::keep`: the main window's field and text delegates).

## Threading

The controller lives in `Shell` on the main thread. An AppKit callback reaches
it through `Shell::with`, which runs the call under a static label on the
event-loop watchdog's `Runner`. A view method that changes a control can call
back (a table's selection) while the controller is borrowed; that call is
skipped, since the change came from the controller.

- `MacDispatcher` posts worker messages to the main dispatch queue, which runs
  while a menu tracks or a sheet is open. A drain stops after 30 ms
  (`DRAIN_BUDGET`) and continues from the next block.
- No callback that touches a view crosses a thread: a queued block carries only
  an id into a thread-local table.
- The watchdog starts two run-loop turns after the window shows, so its first
  display is not reported as a stall. `sys::WakeObserver` reports each wake to
  the probe, so a late wake from the OS, or a mode that does not drain the main
  queue, logs no stall.
- A request that ends the controller call (`CloseWindow`), every dialog a
  controller request opens and every dialog answer must run from a later
  run-loop turn (`wake::later`), never inside the controller call that caused
  them.

## Menus and keys

- The application menu holds About, Preferences (`Cmd+,`, Receive only), Hide,
  Hide Others, Show All and Quit; File, Edit, View and Help follow the keymap
  without About and Quit. AppKit retitles Preferences to Settings on macOS 13
  and later.
- Table-scope keys (Delete, Shift+Delete, the moves) must carry no key
  equivalent: AppKit matches a menu's keys before the focused control sees
  them, so Delete would leave text fields. The table matches them against the
  keymap (`menus::table_command`).
- Cut, Copy, Paste and Select All send AppKit's standard actions to the first
  responder.
- Automatic window tabbing is off, so View holds no tab items.

### Context menus

Shift+F10, the Menu key and VoiceOver's show-menu action open a table's row
menu below the first selected row, a right click at the pointer. AppKit shows a
pop-up menu above the requested point, so the request is lowered by
`POPUP_RISE`. Text fields keep AppKit's own menu.

## Focus handoff

AppKit leaves a disabled control first responder, where Space and Enter press
nothing, so `focus::Handoff::render` moves the focus before a render disables
the focused control
([qconvoy-app, Focus handoff](../qconvoy-app/README.md#focus-handoff)).

## Dialogs

Every dialog is a sheet on the window that opened it: modal to that window,
with no nested run loop. A dialog opened from a sheet (a Rename from Manage
Profiles, Licenses from About) is a sheet on that sheet.

- `dialogs::Sheet` lays out the rows and puts the title in a bold first row,
  since a sheet has no title bar.
- Enter runs the last button and Escape closes the sheet. A text view takes
  Return before the key equivalent, so a text window's delegate runs the
  default button for it.
- Text prompts and questions are `NSAlert` sheets; the choosers are
  `NSOpenPanel` and `NSSavePanel` sheets, which confirm a replacement.
- Preferences holds Receive at Startup only, so Send has no Preferences item.

## Layout

The window follows the "Layout rules" of the layout sketches with `u` = 8 pt at
100 % zoom.

- Set frames on a control's alignment rectangle, the part AppKit draws, so a
  push button's shadow margin does not count toward a row's height or a
  column's edge.
- The content view is flipped (y down); each program's `Widgets::layout` sets
  every frame at each size change and zoom, and once when the window shows.
- Receive: labels right-aligned in one column; fields to the button column, the
  port field after a `:`; Browse, Receive at Startup, Generate Key and the
  Allow from error in the button column; Receive and Stop at the right of the
  log buttons, on their own row once both groups do not fit.
- Send: the port field and Sessions end at the field column's edge, Show Key
  and Enter Key sit in the button column; Details, the action row and the
  status row are laid from the bottom, and the tabs take the rest.
- The least window size keeps every control inside, the table four rows high
  and the fingerprint field wide enough for `catalog::SAMPLE_FINGERPRINT`.
- `widgets` holds every zoomed control weakly in a list a zoom walks. A sheet's
  end and the ordered quit call `widgets::forget` on their window.
- Text buttons and drop-downs draw the flexible push bezel, which spans the
  row height; the push bezel keeps AppKit's fixed height.
- AppKit has no public wait cursor, so the busy display is a small spinning
  indicator in the status row.

## Send table

The Send table is a cell-based `NSTableView` over the view's copy of the rows
in send order.

| Change | Table call |
|---|---|
| Insert, removal | `insertRowsAtIndexes:`, `removeRowsAtIndexes:`, which keep the selection |
| Removal of more than 1,000 rows | `change::take` on the copy, then a reload; the removed rows are freed on a worker, since freeing 100,000 on the UI thread took up to 83 ms (measured) |
| Move | `change::reorder` on the copy, then a reload of the moved span only |

A sending row's Progress cell is an `NSLevelIndicatorCell`; the other cells are
text.

### Row drag and drops

- Rows drag within the table only: the drag source allows Move inside the
  program and nothing outside, and the drag carries a private pasteboard type.
- Every drop lands between rows and goes to the controller: the table's own
  rows through `drag`, files and folders from Finder through `add_paths`.
- Key field (`sys::DropField`), both programs: the first file dropped while
  the field is enabled goes to the controller's `set_key_file`.

## Received log

The Received log is a cell-based `NSTableView` over the view's copy of the rows
in id order. `MacTime` uses the local offset of each date, so a daylight saving
change applies to the rows after it. The clear button, Delete and Backspace
return the staging field to its default.

## Theme

- Light and Dark set the application's appearance to Aqua and Dark Aqua;
  System clears it, so the program follows a system switch while running.
- UI icons are template images, which AppKit inks for the appearance. In Dark,
  `sys::icon_button`'s cell draws the icon of a disabled button itself, in
  `disabledControlTextColor`: with Increase Contrast, AppKit draws it almost
  black.
- The connection dot is drawn again when the appearance changes.
- The Dock shows the bundle's icon. Only a program started outside a bundle sets
  one: macOS gives that icon no margin, so it looks larger than its neighbors.
- A field's placeholder is an attributed string (`sys::placeholder`), set again
  in the new font at each zoom, with its own paragraph style for the ellipsis.
- `sys::ink` holds the text colors that read at 4.5:1 or more on a field, the
  window and a tab page, one opaque shade per appearance, Increase Contrast
  included. AppKit's own colors for these texts read less.

  | Color | Used by |
  |---|---|
  | `color(Ink::Hint)` | Placeholders and the hint labels: `cap` and `no_open` in Receive, `hint` in Send |
  | `color(Ink::Error)` | The Allow from error |
  | `color(Ink::Link)` | The project link in About |

## Accessibility

- Each control has the accessible name and help of `labels::label` and the
  tooltip of `labels::tooltip` in the macOS key form; a disabled control's
  help and tooltip are its reason.
- AppKit shows no tooltip over a disabled control, so a disabled control holds
  a plain subview covering it that carries the reason; it is not an
  accessibility element.
- A field is titled by its visible label (`accessibilityTitleUIElement`).
- An announcement (a new Received row) sets the status line and posts
  `NSAccessibilityAnnouncementRequestedNotification` at medium priority.
- The connection indicator's word has the name `catalog::connection_name`
  ("Receiver: Listening"), and its changes are announced the same way.
- A Send table row reads as its cells: file, size, state and, while sending,
  the Progress level indicator.

## Startup and ordered quit

`frame::run` turns off core dumps, resolves the settings directory, installs
the logger, loads the settings and profiles, builds and shows the window and
runs `NSApplication`.

- Activate the program in `applicationDidFinishLaunching:`, not before: an
  earlier activation leaves a program started from a terminal behind the
  terminal. When macOS 14 or later refuses it, the program activates the Dock,
  then itself again.

| Stop path | Runs | Exit code |
|---|---|---|
| Close button, Quit (`Cmd+Q`, a command like any other), SIGINT, SIGTERM, SIGHUP (flags the main thread reads every 100 ms) | `Frame::close_window`: the ordered quit, then the run loop ends and `run` returns | 0 after a clean close; 1 when a thread outlived the bound, a worker panicked or more than 10 UI-task panics came within 1 s |
| Quit from the Dock, logout, shutdown | The same ordered quit from `applicationShouldTerminate:`, then AppKit ends the process | 0 |

The ordered quit publishes the window size, ends the sheets, hides the window,
calls the controller's `close(10 s)` and disposes the dispatcher.
`applicationShouldTerminate:` does not cancel the termination: that would
cancel the logout.

## Testing

The icon and display tests are in [TESTING.md](TESTING.md).
