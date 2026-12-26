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

- `MacDispatcher` queues worker messages under a mutex and posts one block per
  burst to the main dispatch queue. The main run loop drains it in its common
  modes, so messages run while a menu tracks or a sheet is open.
- A drain stops after 30 ms (`DRAIN_BUDGET`) and continues from the next
  block.
- A queued block carries only an id; the callback it runs sits in a
  thread-local table, so nothing that touches a view crosses a thread.
- The watchdog thread starts two run-loop turns after the window shows, so its
  first display is not reported as a stall; its probe posts to the main queue.
  The probe reads `CFRunLoopIsWaiting` on the main run loop, and a run-loop
  observer in the common modes reports each wake (`sys::WakeObserver`), so a
  probe outstanding while the loop waits (a late wake from the OS, or a mode
  that does not drain the main queue) logs no stall.
- A request that ends the controller call (`CloseWindow`), every dialog a
  controller request opens and every dialog answer run from a later run-loop
  turn (`wake::later`), never inside the controller call that caused them. No
  dialog runs a nested run loop ([Dialogs](#dialogs)), so no stall is hidden
  from the watchdog.

## Menus and keys

- The application menu holds About, Preferences (`Cmd+,`, Receive only), Hide,
  Hide Others, Show All and Quit, with About, Hide and Quit named for the
  program ("About QConvoy Send"). AppKit retitles Preferences to Settings on
  macOS 13 and later (measured on the macOS 15 runners).
- File, Edit, View and Help follow the keymap without About and Quit.
- A command item's tag is its position in `keymap::commands` plus 1000; its
  key equivalent is its window-scope keys in the macOS form.
- Table-scope keys (Delete, Shift+Delete, the moves) carry no key equivalent:
  AppKit matches a menu's keys before the focused control sees them, so Delete
  would leave text fields. The table matches them against the keymap
  (`menus::table_command`).
- Cut, Copy, Paste and Select All send AppKit's standard actions to the first
  responder, so a field, the Text tab or a table runs them.
- Automatic window tabbing is off, so View holds no Show Tab Bar or Show All
  Tabs.
- Every command item and Preferences has an icon from `assets/icons/ui/`;
  check and radio items show the checked and unchecked icons in place of the
  check mark. Hide, Hide Others and Show All carry none.

### Context menus

- Shift+F10, AppKit's Menu key and VoiceOver's show-menu action
  (`AXShowMenu`) open a table's row menu below the first selected row at the
  left edge of its first cell, or at the table's top left with no selection.
  AppKit shows a pop-up menu's top 6 pt above the requested point, so the
  request is 6 pt lower (`POPUP_RISE`).
- A right click selects the row under the pointer, unless it is selected
  already, then opens the menu there.
- Text fields keep AppKit's own menu.

## Focus handoff

AppKit leaves a disabled control first responder, where Space and Enter press
nothing. `focus::Handoff::render` moves the focus before a render disables the
focused control:

1. to the first enabled control `enablement::takeovers` lists (Receive and
   Stop, and Send and Cancel, to each other; Cancel to Test Connection when
   Send is off);
2. else forward, as Tab moves it;
3. then to the first takeover at the first later render that enables it,
   while the focus has not moved.

The takeovers are found among all the window's controls, since a render
carries only the changed states.

## Dialogs

Every dialog is a sheet on the window that opened it: modal to that window,
with no nested run loop. A dialog opened from a sheet (a Rename from Manage
Profiles, Licenses from About) is a sheet on that sheet.

- `dialogs::Sheet` lays out rows top to bottom with the dialog margins and
  puts the title in a bold first row, since a sheet has no title bar (About
  draws its own beside the icon).
- Enter runs the last button. Escape closes the sheet: in a field through the
  field's `cancelOperation:` command, elsewhere through the window's.
- A text view takes Return as `insertNewline:` before the key equivalent, so a
  text window's delegate runs the default button for it.
- Text prompts and questions are `NSAlert` sheets with the default button
  last.
- The choosers are `NSOpenPanel` and `NSSavePanel` sheets, which confirm a
  replacement; they carry no file-type filter.
- Preferences holds Receive at Startup, the one setting no menu holds, run
  through its menu command. Theme is in View and Debug Log File in Help, so
  Send has no Preferences item.

## Layout

The window follows the "Layout rules" of the layout sketches with `u` = 8 pt at
100 % zoom.

- Frames are set on each control's alignment rectangle, the part AppKit draws,
  so a push button's shadow margin does not count toward a row's height or a
  column's edge.
- The content view is flipped (y down); each program's `Widgets::layout` sets
  every frame at each size change and zoom. The layout also runs once when the
  window shows, since at the default size no resize reaches the content view
  after the layout is installed.
- Receive: labels right-aligned in one column; fields from one edge to the
  button column, the port field after a `:` and the square staging clear
  button inside the field column; Browse, Receive at Startup, Generate Key
  and the Allow from error (system red, hidden while there is none) starting
  the button column; the table taking the rest of the height; Receive
  and Stop one width at the right of the log buttons, on their own row once
  both groups do not fit; the status row last.
- Send: the port field and Sessions end at the field column's edge, Show Key
  and Enter Key sit in the button column. Details, the action row (Send and
  Cancel one width at the right) and the status row are laid from the bottom,
  and the tabs take the rest. Each tab page is a flipped view that lays out
  its own controls when the tab view sizes it.
- The least window size keeps every control inside, the table four rows high
  and the fingerprint field wide enough for `catalog::SAMPLE_FINGERPRINT`.
- Zoom sets the system font at 13 pt times the zoom on every control and
  scales `u`, the button icons (16 pt at 100 %), the table rows and the table
  headers; the window then lays out once and grows to its least size,
  keeping its top left.
- `widgets` keeps every zoomed control and button icon in a list a zoom
  walks. The lists hold each control weakly, so they keep nothing alive,
  and a zoom sets the font of every live control, including one out of its
  view at that moment. A sheet's end and the ordered quit call
  `widgets::forget` on their window, so a later zoom skips its controls
  while the window outlives its owner. A label built to measure text
  (`widgets::probe`) never enters the list.
- Text buttons and drop-downs draw the flexible push bezel, which spans the
  row height; the push bezel keeps AppKit's fixed height inside a taller
  frame. A button's icon stays beside its text when the button is wider than
  the text.
- AppKit has no public wait cursor, so the busy display is a small spinning
  indicator in the status row while the busy count is above zero or an open
  ran in the last second.

## Send table

The Send table is a cell-based `NSTableView` over the view's copy of the rows
in send order.

| Change | Table call |
|---|---|
| Insert, removal | `insertRowsAtIndexes:`, `removeRowsAtIndexes:`, which keep the selection |
| Removal of more than 1,000 rows | `change::take` on the copy, then a reload: `removeRowsAtIndexes:` also unwinds the selection of each removed row, and the controller renders the selection next. The removed rows are freed on a `Site::ViewRender` worker, started on a later turn: freeing 100,000 on the UI thread measured 17 to 83 ms (release build, `macos-15-intel`) |
| Move | `change::reorder` on the copy, then a reload of the moved span only; AppKit redraws only that span's rows on screen (0.1 ms at 100,000 rows, measured on `macos-15-intel`) |

A sending row's Progress cell is an `NSLevelIndicatorCell` (the delegate's
`tableView:dataCellForTableColumn:row:`); the other cells are text, and a cut
one shows its full text on hover.

### Row drag and drops

- Rows drag within the table only: the drag source allows Move inside the
  program and nothing outside, and the drag carries a private pasteboard type.
- Every drop lands between rows (`setDropRow:dropOperation:` with Above),
  where AppKit draws the drop line and scrolls near the edges.
- A drop of the table's own rows moves them through the controller's `drag`;
  files and folders from Finder queue at the drop position through
  `add_paths`.
- Key field (`sys::DropField`), both programs: the first file dropped while
  the field is enabled goes through `keydrop` to the controller's
  `set_key_file`.

## Received log

- The Received log is a cell-based `NSTableView` over the view's copy of the
  rows in id order, so a removal finds its rows by binary search and a landing
  appends one row (`insertRowsAtIndexes:`).
- A cell's tooltip is its full text, and a cut cell also expands on hover.
- `MacTime` formats landing times with Foundation's local offset for each
  date, so a daylight saving change applies to the rows after it.
- The staging field shows the default beside the landing folder as its
  placeholder. The clear button, and Delete or Backspace in the field (the
  field editor's `deleteBackward:` and `deleteForward:`), return a chosen
  folder to it.

## Theme

- Light and Dark set the application's appearance to Aqua and Dark Aqua;
  System clears it, so the program follows a system switch while running.
- UI icons are template images, which AppKit inks for the appearance and fades
  while disabled.
- The connection dot is drawn again when the content view's effective
  appearance changes.
- A field's placeholder is an attributed string in `secondaryLabelColor`
  (`sys::placeholder`), set again in the new font at each zoom. Its own
  paragraph style cuts it at the end with an ellipsis: the field's line
  break mode does not reach an attributed placeholder. On the field
  in Dark it reads 4.6:1, `placeholderTextColor` 2.1:1 (measured on the
  macOS 15 runners).

## Accessibility

- Each control has the accessible name and help of `labels::label` and the
  tooltip of `labels::tooltip` in the macOS key form; a disabled control's
  help and tooltip are its reason.
- AppKit shows no tooltip over a disabled control, so a disabled control holds
  a plain subview covering it that carries the reason, hidden while the
  control is enabled; it is not an accessibility element.
- A field is titled by its visible label (`accessibilityTitleUIElement`).
- An announcement (a new Received row) sets the status line and posts
  `NSAccessibilityAnnouncementRequestedNotification` at medium priority.
- The connection indicator's word has the name `catalog::connection_name`
  ("Receiver: Listening"); a change the controller announces is announced the
  same way. The dot is not an accessibility element.
- A Send table row reads as its cells: file, size, state and, while sending,
  the Progress level indicator with its value from 0 to 1.
  `Table::accessibility_row` (`sys::ax`) reads a row back for the tests.

## Startup and ordered quit

`frame::run` turns off core dumps, resolves the settings directory, installs
the logger, loads the settings and profiles, builds and shows the window and
runs `NSApplication`.

- `applicationDidFinishLaunching:` activates the program and makes the window
  key: an activation before the run loop starts leaves a program started from
  a terminal behind the terminal.
- When the program is still not active 150 ms later (macOS 14 and later refuse
  it while the terminal is active), it activates the Dock, then itself again.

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
