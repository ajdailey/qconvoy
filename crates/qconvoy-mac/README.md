# qconvoy-mac

`qconvoy-mac` holds the AppKit views of the QConvoy desktop programs on
macOS, through `objc2`, `objc2-app-kit` and `objc2-foundation`;
`qconvoy-gui`'s `qconvoy-receive` calls `receive::run`, and `qconvoy-send`
exits 1 until its window. The views implement `qconvoy-app`'s view traits and
forward every input to its controllers; they decide no enabled state and hold
no domain state. On Linux and Windows the crate holds only `svg`.

## Map

| Module | Responsibility |
|---|---|
| `sys` | Every Objective-C class the crate defines and every `unsafe` call: the action target, the delegates, the flipped content view, the dialog window, the table, announcements, the pasteboard, the test pump |
| `frame` | `Frame`: the window with its menu bar, profile switcher, fingerprint and status row, every `WindowView` call, the ordered quit |
| `frame::commands` | `handler`, the handler of every command; the palette's entries |
| `frame::startup` | The dispatcher, the controller's install, the watchdog start, `run` |
| `receive` | `qconvoy-receive`: `App` over `ReceiveController`, `MacTime`, its controls and layout, `MacReceiveView`, its input |
| `shell` | `Shell`: the controller slot and the watchdog `Runner` every callback goes through |
| `wake` | `Waker`, `MacDispatcher`, `later` and `after`: the path to the main thread |
| `menus` | The menu bar with the application menu, context menus, key equivalents |
| `dialogs` | `Sheet`, the helper every dialog is built on; the `Ask` dialogs, Show Key, text windows |
| `about`, `help`, `palette`, `manage`, `settings` | About and the update dialog; Show Log and Keyboard Shortcuts; the command palette; Manage Profiles; Settings |
| `table` | Cell-based text tables: the Received log and the dialog lists |
| `widgets` | Control builders, the zoomed fonts, accessible names, enabled-state rendering, frame placement |
| `icons`, `svg` | Images drawn from `assets/icons/`; the SVG subset reader |
| `indicator`, `focus`, `theme`, `open`, `lifecycle` | The connection indicator; the focus handoff; Light, Dark and System; opening URLs and folders; stop signals, exit code, About's runtime facts |

## Platform module

Every `unsafe` block is in `sys`, each with a `// SAFETY:` comment; the crate
denies `unsafe_code` elsewhere through the workspace lints. AppKit keeps
targets, delegates and data sources unretained, so each object holding a
callback is owned by the frame, the sheet, the table or `run`, or kept for
the process (`sys::keep`: the main window's field delegate).

## Threading

The controller lives in `Shell` on the main thread. An AppKit callback reaches
it through `Shell::with`, which runs the call under a static label on the
event-loop watchdog's `Runner`. A view method that changes a control can call
back (a table's selection) while the controller is borrowed; that call is
skipped, since the change came from the controller.

`MacDispatcher` queues worker messages under a mutex and posts one block per
burst to the main dispatch queue, which the main run loop drains in its common
modes: messages run while a menu tracks or a sheet is open. A drain stops after
30 ms (`DRAIN_BUDGET`) and continues from the next block. A queued block
carries only an id; the callback it runs sits in a thread-local table, so
nothing that touches a view crosses a thread. The watchdog thread starts two
run-loop turns after the window shows, so its first display is not reported as
a stall; its probe posts to the main queue.

A request that ends the controller call (`CloseWindow`), every dialog and every
dialog answer run from a later run-loop turn (`wake::later`), never inside the
controller call that caused them. No dialog runs a nested run loop (see
[Dialogs](#dialogs)), so no stall is hidden from the watchdog.

## Menus and keys

The application menu holds About, Settings (`Cmd+,`), Hide, Hide Others, Show
All and Quit, as macOS places them; File, Edit, View and Help follow the keymap
without About and Quit. A command item's tag is its position in
`keymap::commands` plus 1000, and its key equivalent is its window-scope keys
in the macOS form. Table-scope keys (Delete) carry no key equivalent: AppKit
matches a menu's keys before the focused control sees them, so Delete would
leave text fields. The table handles them. Cut, Copy, Paste and Select All send
AppKit's standard actions to the first responder, so a field or the Received
log runs them. Every item has an icon from `assets/icons/ui/`; check and radio
items show the checked and unchecked icons in place of the check mark.

Shift+F10, AppKit's Menu key and VoiceOver's show-menu action
(`AXShowMenu`) open the Received log's menu below the first selected row at
the left edge of its first cell, or at the table's top left without a
selection. AppKit shows a pop-up menu's top 6 pt above the requested point
(measured by QLogg on the macOS 15 runners), so the request is 6 pt lower
(`POPUP_RISE`). A right click selects the row under the pointer, unless it is
selected already, then opens the menu there. Text fields keep AppKit's own
menu.

## Dialogs

Every dialog is a sheet on the window that opened it: modal to that window,
with no nested run loop. A dialog opened from a sheet (a Rename from Manage
Profiles, Licenses from About) is a sheet on that sheet. `dialogs::Sheet` lays
out rows top to bottom with the dialog margins, puts the title in a bold first
row, since a sheet has no title bar, runs its last button on Enter and closes on
Escape: in a field through the field's `cancelOperation:` command, elsewhere
through the window's. Text prompts and questions are `NSAlert` sheets with the
default button last, and the choosers `NSOpenPanel` and `NSSavePanel` sheets,
which confirm a replacement; they carry no file-type filter. Settings holds
the commands that are settings: Theme, Receive at Startup and Debug Log File,
each run through its menu command and shown in its last check state.

## Layout

The window follows the "Layout rules" of the layout sketches with `u` = 8 pt at
100 % zoom. Frames are set on each control's alignment rectangle, the part
AppKit draws, so a push button's shadow margin does not count toward a row's
height or a column's edge. The content view is flipped (y down) and
`receive::widgets::Widgets::layout` sets every frame at each size change and
zoom: labels right-aligned in one column; fields from one edge to the button
column, the port field after a `:` and the square staging clear button inside
the field column; Browse, Receive at Startup and Generate Key starting the
button column; the table taking the rest of the height; Receive and Stop one
width at the right of the log buttons, on a row of their own below once both
groups do not fit; the status row last. The window's least size keeps every
control inside it and the table four rows high. Zoom sets the system font at
13 pt times the zoom on every control and scales `u`.

AppKit has no public wait cursor, so the busy display is a small spinning
indicator in the status row while the busy count is above zero or an open ran
in the last second.

## Received log

The Received log is a cell-based `NSTableView` over the view's copy of the rows
in id order, so a removal finds its rows by binary search and a landing appends
one row (`insertRowsAtIndexes:`). A cut cell shows its full text on hover
through AppKit's cell expansion. Landing times are formatted by `MacTime`:
Foundation's local offset for each date, so a daylight saving change applies to
the rows after it. The staging field shows the default beside the landing
folder as its placeholder; the clear button, Delete or Backspace in the field
(the field editor's `deleteBackward:` and `deleteForward:` commands) return a
chosen folder to it.

## Theme

Light and Dark set the application's appearance to Aqua and Dark Aqua; System
clears it, so the program follows a system switch while running. UI icons are
template images, which AppKit inks for the appearance and fades while
disabled. The connection dot is drawn again when the content view's effective
appearance changes.

## Startup and ordered quit

`frame::run` turns off core dumps, resolves the settings directory, installs
the logger, loads the settings and profiles, builds and shows the window and
runs `NSApplication`. The window's close button, Quit (`Cmd+Q`, a command like
any other) and SIGINT, SIGTERM and SIGHUP (flags the main thread reads every
100 ms) run `Frame::close_window`: the ordered quit (publish the window size,
end the sheets, hide the window, `close(10 s)` on the controller, dispose the
dispatcher), then the run loop ends and `run` returns the exit code, 0 after a
clean close and 1 when a thread outlived the bound or a worker panicked. A Quit
from the Dock, a logout or a shutdown runs the same ordered quit from
`applicationShouldTerminate:`, then AppKit ends the process with exit code 0;
canceling the termination would cancel the logout.

## Focus handoff

AppKit leaves a disabled control first responder, where Space and Enter press
nothing, so `focus::Handoff::render` moves the focus before a render disables
the focused control: to the control `enablement::takeover` names (Receive and
Stop, Send and Cancel) when that is enabled, else forward as Tab moves it, and
on to the takeover at the first later render that enables it while the focus
has not moved. The takeover is found among all the window's controls, since a
render carries only the changed states.

## Accessibility

Each control has the accessible name and help of `labels::label` and the
tooltip of `labels::tooltip` in the macOS key form; a disabled control's help
is its reason, as its tooltip. A field is titled by its visible label
(`accessibilityTitleUIElement`). An announcement (a new Received row) sets
the status line and posts `NSAccessibilityAnnouncementRequestedNotification`
at medium priority. The connection indicator's word has the name
`catalog::connection_name` ("Receiver: Listening"); a change the operator did
not start is announced the same way. The dot is not an accessibility element.

## Testing

`cargo test -p qconvoy-mac` runs `svg`'s tests and `tests/svg.rs`, which
reads every icon in `assets/icons/`, on every platform. On macOS
`tests/gui.rs` builds real windows on the test's main thread with its own
harness, pumping the run loop in its default mode; the `test` and `coverage`
jobs run it on the macOS runners, whose logged-in session draws windows. This
Linux host cannot run it. With `QCONVOY_SHOTS` naming a directory, the
screenshot case writes a PNG of each window and dialog in Light and Dark to
`<dir>/macos`; the `test` job uploads them.

| Case | Checks |
|---|---|
| `the_watchdog_starts_after_the_first_display` | Runs first: a normal start logs no probe stall WARN; a 600 ms block of the main thread logs one |
| `menus_cover_the_keymap` | Every keymap command has its item with its icon and its window-scope key equivalent, table-scope commands none; the application menu holds About, Settings and Quit; the bar reads File, Edit, View, Help |
| `theme_switches_at_run_time` | Dark and Light set the appearance and the radio state; System clears it |
| `a_busy_worker_shows_busy_with_receive_disabled` | A held update check shows the busy display and the Busy reason on Generate Key; the release ends it and opens the update dialog |
| `about_opens_with_the_program_icon` | About opens as a sheet with its title and the 48 pt icon; Copy Details fills the pasteboard; Escape closes it |
| `every_command_has_a_handler` | Every keymap command has its item; the frame's commands open their sheet or the status line; Copy reaches the focused field |
| `the_palette_filters_and_runs_a_command` | Typing in the filter and Enter run Keyboard Shortcuts from the palette |
| `settings_run_their_commands` | Settings' theme drop-down applies Dark; Debug Log File shows the command's state |
| `receive_fields_and_enablement_render_from_the_controller` | Fields, the staging placeholder and clear button, the disabled reasons, an edit through the field delegate, the key read enabling Receive, Receive at Startup shared by check box and menu item |
| `the_received_log_keeps_its_cap_and_its_menu` | 10,001 landings keep 10,000 rows with local time and sender; one row enables Show in Folder and Copy Path; the keyboard menu's point; Select All's longest turn, failed past 100 ms in a release build; Delete removes a row |
| `the_receiver_runs_and_the_indicator_follows` | Receive on loopback disables the fields and shows Listening with its tooltip and the dot's color in both themes; Stop returns to Stopped; the quit is clean |
| `manage_profiles_renders_its_buttons_from_the_controller` | Manage Profiles renders its buttons from `manage_state` and owns the Save As sheet |
| `receive_and_stop_hand_the_focus_to_each_other` | With Full Keyboard Access on, Receive's focus moves to Stop and back, also when the render that disables Stop leaves Receive out; otherwise prints that it is not checked |
| `the_ordered_quit_is_clean_and_idempotent` | Two quits close once and cleanly and hide the window |
| `sigterm_closes_the_window_through_the_ordered_quit` | SIGTERM to the process runs the ordered quit |
| `receive_rows_share_heights_columns_and_wrap` | At 100 % and 150 % zoom, at 1100 by 760 and at the least size: each form row one top and height, the clear button square, the fields ending at one edge, one button column, Receive and Stop one width with Stop at the right and on their own row exactly when needed, the table at least four rows, every control inside the window |
| `every_window_in_both_themes` | The main window and each dialog draw in Light and Dark |
