# qconvoy-win

`qconvoy-win` holds the Win32 views of the QConvoy desktop programs on
Windows, over the `windows` crate; `qconvoy-gui`'s `qconvoy-send` and
`qconvoy-receive` call `send::run` and `receive::run`. The views implement
`qconvoy-app`'s view traits and forward every input to its controllers; they
decide no enabled state and hold no domain state. On Linux and macOS the
crate is empty.

## Map

| Module | Responsibility |
|---|---|
| `sys` | Every Win32 call and every `unsafe` block: windows, the window procedure, controls, menus, GDI objects, SVG rendering, choosers and the shell, theme, the announcing UI Automation provider, process setup, the error box |
| `sys::droptarget`, `sys::rows` | The OLE drop target; list view row geometry, the mouse capture, the tab control |
| `sys::dark` | Dark header text and tab strip; owned tooltips and combo lists; the tests' pixel read |
| `sys::buttons`, `sys::checks` | A push button's icon; disabled button text and check box text under Dark |
| `sys::menubar` | The dark menu bar and the pop-up menu side, through undocumented Windows interfaces |
| `sys::edits` | Edit text past the 32,767-character default limit; an append that keeps the selection and top line; edit margins held at 0 |
| `frame` | `Frame`: what both windows share, every `WindowView` call, deferred UI work, shared window messages, the ordered quit |
| `frame::commands` | `handler`, the handler of every command |
| `frame::run` | `run`: settings, logger, process setup, message loop, exit code; `start`, which reports a rejected command line through a `Notice` |
| `send` | `qconvoy-send`: `App` over `SendController`, `widgets`, `layout`, `WinSendView`, `input`, `drag` |
| `receive` | `qconvoy-receive`: `App` over `ReceiveController`, its controls, layout and `WinReceiveView` |
| `shell` | `Shell`: the controller slot and the watchdog `Runner` every handler goes through |
| `dispatch` | `WinDispatcher`, the path from a worker to the UI thread |
| `menus` | The menu bar, context menus and accelerators from the keymap |
| `focus` | The focus handoff when a render disables the focused control |
| `form` | `Dialog`, the helper every dialog is built on |
| `textfill` | `TextFill`: a text window's text put into its edit 16 KiB per timer tick, so no UI task wraps all of it |
| `dialogs`, `about`, `help`, `palette`, `manage`, `fieldmenu` | The `Ask` dialogs, Show Key, text windows; About and the update dialog; Show Log and Keyboard Shortcuts; the palette; Manage Profiles; a text field's menu |
| `layout` | Row layout sized from the font |
| `keydrop` | The key field's drop target in both programs |
| `indicator` | The connection indicator: the dot and the state word |
| `theme` | Light, Dark and System: colors, control themes, the live switch |
| `icons` | UI icons inked for the theme; the program icons |
| `announce` | Screen reader announcements waiting for a loop turn |

## Platform module

- Every `unsafe` block is in `sys` with a `// SAFETY:` comment; the workspace
  lints deny `unsafe_code` elsewhere in the crate.
- `sys` exposes handles as values (`Hwnd` is a number, so it crosses threads
  for a post) and decodes the messages the frontend handles into `sys::Event`.
- Edit and list controls are subclassed; their keys and context menu reach the
  top-level window's handler as `Event::Key` and `Event::ContextMenu`.
- A panic in a handler is caught in the window procedure and logged.

## Threading

The controller lives in `Shell` on the UI thread. A handled message reaches it
through `Shell::with`, which runs the call under a static label on the
event-loop watchdog's `Runner`. A view method that sets a control can make the
control notify its parent (`EN_CHANGE` on `SetWindowTextW`) while the
controller is borrowed; that call is skipped, since the change came from the
controller. The crate starts no thread.

| `dispatch::Wake` | Posted by | Runs |
|---|---|---|
| `WM_APP + 1` | `WinDispatcher::post` | Drains worker messages for at most 30 ms (`DRAIN_BUDGET`), then posts another wake for the rest |
| `WM_APP + 2` | The watchdog's probe | The probe |
| `WM_APP + 3` | The log listener | The log line |
| `WM_APP + 4` | `Frame::defer` | Work a controller call starts on the window (a dialog, a selection report, a worker start) and dialog answers, never inside the controller call |
| `WM_APP + 5` | The icon worker, on every exit | Puts the worker's pixels into the icon cache and applies the icons waiting for them |

- The watchdog starts after the first `WM_PAINT`.
- A file chooser, a popup menu and the menu bar run their own modal loops
  outside the `Runner`, so an open one is not a stall; those loops still
  dispatch posted wakes.
- Opening a URL or a folder runs under the `Runner`, so a slow shell call logs
  its stall.
- A drop reaches the controller through `Shell::with`; a drop target call on
  another thread refuses the drop.

## Menus and keys

- Window-scope keys are one accelerator table, except Cut, Copy, Paste and
  Select All, which the focused edit handles; Select All on the Received log
  selects every row.
- Table-scope keys act in the table's key handler.
- `IsDialogMessageW` runs for every top-level window. Tab and Shift+Tab move
  in creation order, which `sys::window::order` sets to reading order with
  each field's label right before it.
- Shift+F10 and the Menu key open the Received log's menu below the focused
  row and an edit's below the caret; a right click opens it at the pointer.

A multi-line edit must not claim Tab, Escape or, while read-only, Enter
(`WM_GETDLGCODE`): an edit that takes every key drops Tab's focus move and posts
`WM_CLOSE` on Escape, which would quit the main window.

## Focus handoff

`EnableWindow` clears the focus when it disables the focused control, which
leaves Tab with nothing to move from, so `focus::Handoff` moves it after each
render ([qconvoy-app, Focus handoff](../qconvoy-app/README.md#focus-handoff)).
Manage Profiles and the staging reset button hand off the same way.

## Dialogs

Every dialog is a `form::Dialog`:

- owned by the window that opened it (Manage Profiles while it is open, else
  the main window), with the owner disabled while it is open;
- the owner's window icons, zoom, palette and UI icons (`theme::Current`, so a
  switch reaches the dialog);
- Enter for the default button (`IDOK`), Escape and the close box for Cancel
  (`IDCANCEL`), and the focus returned to the control that had it.

An `Ask` dialog answers once; a dialog closed any other way answers Cancel.
Key text is read with `controls::secret_text`, whose buffers are zeroized, and
the field is cleared. The ordered quit destroys every open dialog.

- A context menu item and its icon take one state: a row menu reports a
  pending selection change to the controller before it reads the command
  states, and a field's menu focuses the field first.
- A context menu renders no icon (`Icons::with_held_menu`); an item whose icon
  the cache lacks shows none.
- Manage Profiles keeps a button disabled while the controller cannot be read
  and reads it again on a later turn.
- `Request::CloseUpdate` posts `WM_CLOSE` only to the update dialog handle the
  frame holds until its `WM_DESTROY`, never to a reused handle.

## Layout

Both programs follow the layout rules of the GTK frontend, in units of the
gap `u`, half the text height: `u` between controls and between a group's
rows, `2u` between groups and as window and dialog margins.

- A row is the natural height of a single-line edit, which every button, edit
  and drop-down list takes, so labels and button text centered in the row sit
  on the edit's text line.
- Edit margins stay 0 through every font and theme change
  (`sys::edits::zero_margins`): `WM_SETFONT` derives margins from the font, so
  a zoom would otherwise move the text right.
- Form labels are right-aligned in one column. Fields end at one column edge
  and the buttons after them start there.
- The port field follows its address field after a `:`
  (`catalog::PORT_SEPARATOR`), named "Port" through `IAccPropServices`.
- A table's name column takes the width the others leave; each other column
  fits its title or its `catalog::SAMPLE_*` cell (`layout::fit_columns`).
- In Receive's log row, narrower than both button groups, Receive and Stop
  take their own row. Receive and Stop, and Send and Cancel, are one width.
- The status row (`Frame::place_status_row`) holds the indicator, the message
  and the new-warning marker; the state word is as wide as the widest one, so
  the message does not move.
- After a zoom or DPI change the window grows to its minimum size, which
  never exceeds its monitor's work area.

`form::Dialog::lay` places a dialog's rows:

- A row with a spacer is the button row, `2u` below the content,
  right-aligned, affirmative button first (OK Cancel, Yes No).
- Prompts and questions are wrapped statics measured with `DrawText`
  (`DT_CALCRECT | DT_WORDBREAK`), so a long question does not clip.
- The update dialog's Release channel is as wide as its widest item at the
  dialog's DPI and zoom (`Metrics::combo`).
- A text button's icon carries half its side of transparent space on its
  right (`Icons::with_button`); an icon-only button takes the icon alone.

## Send window

- The Files and Text tabs are a tab control; `Widgets::show_tab` hides the
  other page's controls, so the hidden page leaves the Tab order.
- The sessions field is a drop-down list of 1 to 4.
- The Text tab is a multi-line edit limited to `MAX_TEXT` characters.
  `EN_CHANGE` passes its UTF-8 length to the controller, which enables Queue
  Text. A multi-line `WM_SETTEXT` sends no `EN_CHANGE`, and the controller
  never sets that text.

## Send table

The Send table is a virtual list view over the view's copy of the controller's
`RowView`s in send order:

- `rows_inserted`, `rows_removed` and `rows_moved` apply each change to the
  copy (`qconvoy_app::send::change`) and set the row count or repaint;
  `set_row` repaints one row.
- A removal of more than 1,000 rows frees them on a worker, started from
  `Frame::defer` because the controller is borrowed while it renders the
  removal.
- A cell's text is formatted when the list asks for it, so only rows on screen
  cost a format.
- `set_selection` returns early when the list already shows that selection,
  and selects every row with one call when all are selected.

### Row drag and drops

- A drag from a selected row carries the selection; from another row, that row
  alone, which it selects first. A release over the table moves the rows
  through the controller's `drag`; a release outside it, Escape or a lost
  capture ends the drag with no move.
- A drag from another program reaches the table's OLE drop target, which
  accepts a copy of a file list while Add Files is enabled and passes at most
  100,000 paths to `add_paths`.
- Key field (`keydrop::KeyDrop`), both programs: the first file dropped while
  the field is enabled goes to the controller's `set_key_file`.
- The drop targets are revoked at the main window's `WM_DESTROY`.

## Theme

A View > Theme switch restyles the main window and every open dialog in place,
so each keeps its position, size, selection, scroll and typed text.

- The title bars change in the switch's task; the icons and the rest of each
  open dialog follow in two later tasks (`theme-icons`, `theme-dialogs`), each
  timed as its own UI task.
- A switch closes an open pop-up menu: Windows has no documented call that
  redraws one with a new theme.
- System follows Windows' app mode (`AppsUseLightTheme`), read at start and at
  each `WM_SETTINGCHANGE`.

The themes and colors of each part under Dark and Light, and the undocumented
interfaces the menu bar and scroll bars use, are in
[docs/win32-dark.md](docs/win32-dark.md).

## DPI and zoom

- The process is per-monitor DPI aware (v2). Fonts are the system message font
  at the window's DPI, scaled by the zoom; the layout is in multiples of the
  font height.
- `WM_DPICHANGED` rebuilds fonts and window icons and reapplies the theme. A
  zoom keeps the window icons and control themes, which depend on the DPI only.
  A dialog moved to another monitor keeps its font.
- Each main window and dialog is shrunk to its monitor's work area and moved
  inside it when it opens, and the main window again after `WM_DPICHANGED`.

## Icons

The SVGs are compiled in and rendered by Direct2D's SVG renderer on a WIC
bitmap (Windows 10 1703 or later) at the system's small icon size for the DPI.

Each main window keeps one cache of UI icons at its icon size
(`icons::Icons`), shared by its dialogs:

- After the first paint, a worker (`Site::ViewRender`) renders every icon in
  both inks and posts the pixels back, so a switch only makes handles from
  cached pixels. Do not render every icon on the UI thread: it passes the
  100 ms bound on a loaded host.
- A DPI change that gives another icon size makes a new, empty cache; a zoom
  keeps the cache.
- A switch or a new icon size while the cache lacks its icons keeps the old
  icons and waits for the worker, starting one when none runs.
- The old cache stays alive while a new size waits, since the menus and
  buttons hold its handles.
- The worker posts its wake from a `Drop` guard, so a panic also ends the
  render. The next switch or new icon size then starts another.

After the first paint the same worker site creates and destroys a hidden
password edit (`sys::controls::warm_password_edit`): the first one on a host
can take over 100 ms, which the first Enter Key dialog would otherwise spend on
the UI thread.

## Accessibility

- A field's accessible name is the label right before it in z-order; buttons
  and check boxes are named by their text, the icon-only staging reset button
  by its window text.
- Each Browse button, table and table header carries its name through dynamic
  annotation (`IAccPropServices`), since its own text does not identify it.
- The fingerprint is a read-only field, so Tab reaches it.
- Tooltips come from `labels::tooltip` with Windows keys. Each control has a
  tool on itself and a rectangle tool on its parent, which receives the pointer
  over a disabled control. Every layout must move every rectangle tool, or a
  stale one shows a neighbor's tip.

### Announcements

Announcements are UI Automation notifications (`UiaRaiseNotificationEvent`) on
the status line, whose element `sys::announcer` serves from its own provider.
The event carries the text, so a screen reader speaks the text of the moment it
was raised, once.

| Source | Text | Processing |
|---|---|---|
| A connection change the controller announces | `catalog::connection_name` ("Receiver: Listening"), also the indicator word's name | `NotificationProcessing_All`: every one is spoken |
| `Request::Announce` ("one.txt: Landed", "Moved to 3 of 12") | Also set on the status line | `NotificationProcessing_MostRecent`: replaces those of its kind still waiting |

`announce::Queue` raises them on the next loop turn, after the focus move the
same render makes, since Narrator drops speech a later focus change
interrupts. Until `announce::OPEN_DELAY` (500 ms, assumed, not measured) after
the first paint it holds them, at most 32, since Narrator also drops speech
raised while it reads a window that has just opened.

- Do not announce through a live region (`EVENT_OBJECT_LIVEREGIONCHANGED`):
  Narrator reads the region's name when it handles the event, so it can skip a
  state and speak its successor twice.
- Do not raise them on the host provider `UiaHostProviderFromHwnd` returns:
  the call succeeds and no client receives the event.

## Ordered quit

The window's close, File > Quit, `WM_ENDSESSION` (logoff and shutdown) and a
console close all run `Frame::quit` once. It destroys the open dialogs, hides
the window, drops deferred work, calls the controller's `close(10 s)` and
disposes the dispatcher.

- File > Quit posts `WM_CLOSE`, so its quit runs outside every `Runner` task:
  the wait for the workers is not a UI task.
- A console event posts `WM_CLOSE`. For a close, logoff or shutdown its
  handler must wait until `run` has written its last log line and called
  `process::stop_finished`, since Windows ends the process when the handler
  returns.

The exit code is 0 after a clean close; 1 when a thread outlived the bound, a
worker panicked or more than 10 UI-task panics came within 1 s; and 2 when
`start` rejected the command line.

## Testing

The display tests are in [TESTING.md](TESTING.md).
