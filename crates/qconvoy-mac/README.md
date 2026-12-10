# qconvoy-mac

`qconvoy-mac` holds the AppKit views of the QConvoy desktop programs on
macOS, through `objc2`, `objc2-app-kit` and `objc2-foundation`;
`qconvoy-gui`'s `qconvoy-send` and `qconvoy-receive` call `send::run` and
`receive::run`. The views implement `qconvoy-app`'s view traits and
forward every input to its controllers; they decide no enabled state and hold
no domain state. On Linux and Windows the crate holds only `svg`.

## Map

| Module | Responsibility |
|---|---|
| `sys` | Every Objective-C class the crate defines and every `unsafe` call: the action target and delegates (`delegates`), the flipped content view and dialog window (`views`), the table with its row drag and file drops (`table`), a row read back through accessibility (`ax`), the key field's drop (`drop`), announcements, the pasteboard, the test pump, and `hover` (`pointer`), the pointer move the display tests post, built only with the `test-input` feature that the crate's own tests enable |
| `frame` | `Frame`: the window with its menu bar, profile switcher, fingerprint and status row, every `WindowView` call, the ordered quit |
| `frame::commands` | `handler`, the handler of every command; the palette's entries |
| `frame::startup` | The dispatcher, the controller's install, the watchdog start, `run` |
| `send` | `qconvoy-send`: `App` over `SendController`, its controls, layout, `MacSendView` and input |
| `receive` | `qconvoy-receive`: `App` over `ReceiveController`, `MacTime`, its controls and layout, `MacReceiveView`, its input |
| `shell` | `Shell`: the controller slot and the watchdog `Runner` every callback goes through |
| `wake` | `Waker`, `MacDispatcher`, `later` and `after`: the path to the main thread |
| `menus` | The menu bar with the application menu, context menus, key equivalents, the table-scope keys |
| `dialogs` | `Sheet`, the helper every dialog is built on; the `Ask` dialogs, Show Key, text windows |
| `keydrop` | The key field's drop handler in both programs |
| `about`, `help`, `palette`, `manage`, `settings` | About and the update dialog; Show Log and Keyboard Shortcuts; the command palette; Manage Profiles; Preferences |
| `table` | Cell-based tables: the Send table, the Received log and the dialog lists; the keyboard-opened row menu |
| `widgets` | Control builders, the zoomed fonts, accessible names, enabled-state rendering, frame placement |
| `icons`, `svg` | Images drawn from `assets/icons/`; the SVG subset reader, with the element outlines in `svg::outline` |
| `indicator`, `focus`, `theme`, `open`, `lifecycle` | The connection indicator; the focus handoff; Light, Dark and System; opening URLs and folders; stop signals, exit code, About's runtime facts |

## Platform module

Every `unsafe` block is in `sys`, each with a `// SAFETY:` comment; the crate
denies `unsafe_code` elsewhere through the workspace lints. AppKit keeps
targets, delegates and data sources unretained, so each object holding a
callback is owned by the frame, the sheet, the table or `run`, or kept for
the process (`sys::keep`: the main window's field and text delegates).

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

The application menu holds About, Preferences (`Cmd+,`, Receive only), Hide,
Hide Others, Show All and Quit, as macOS places them, with About, Hide and
Quit named for the program ("About QConvoy Send"); File, Edit, View and Help
follow the keymap without About and Quit. AppKit retitles the Preferences item
Settings on macOS 13 and later (measured on the macOS 15 runners). A command
item's tag is its position in `keymap::commands` plus 1000, and its key
equivalent is its window-scope keys in the macOS form. Table-scope keys
(Delete, Shift+Delete and the moves) carry no key equivalent: AppKit matches a
menu's keys before the focused control sees them, so Delete would leave text
fields. The table matches them against the keymap (`menus::table_command`).
Cut, Copy, Paste and Select All send AppKit's standard actions to the first
responder, so a field, the Text tab or a table runs them. Automatic window
tabbing is off, so View holds no Show Tab Bar or Show All Tabs. Every item has an icon from `assets/icons/ui/`; check and radio
items show the checked and unchecked icons in place of the check mark.

Shift+F10, AppKit's Menu key and VoiceOver's show-menu action
(`AXShowMenu`) open a table's row menu below the first selected row at
the left edge of its first cell, or at the table's top left without a
selection. AppKit shows a pop-up menu's top 6 pt above the requested point,
so the request is 6 pt lower (`POPUP_RISE`). A right click selects the row under the pointer, unless it is
selected already, then opens the menu there. Text fields keep AppKit's own
menu.

## Focus handoff

AppKit leaves a disabled control first responder, where Space and Enter press
nothing, so `focus::Handoff::render` moves the focus before a render disables
the focused control: to the first enabled control `enablement::takeovers`
lists (Receive and Stop, and Send and Cancel, to each other; Cancel to Test
Connection when Send is off), else forward as Tab moves it, and on to the
first takeover at the first later render that enables it while the focus has
not moved. The takeovers are found among all the window's controls, since a
render carries only the changed states.

## Dialogs

Every dialog is a sheet on the window that opened it: modal to that window,
with no nested run loop. A dialog opened from a sheet (a Rename from Manage
Profiles, Licenses from About) is a sheet on that sheet. `dialogs::Sheet` lays
out rows top to bottom with the dialog margins, puts the title in a bold first
row, since a sheet has no title bar (About draws its own beside the icon), runs its last button on Enter and closes on
Escape: in a field through the field's `cancelOperation:` command, elsewhere
through the window's. A text view takes Return as `insertNewline:` before the
key equivalent, so a text window's delegate runs the default button for it. Text prompts and questions are `NSAlert` sheets with the
default button last, and the choosers `NSOpenPanel` and `NSSavePanel` sheets,
which confirm a replacement; they carry no file-type filter. Preferences
holds the one setting no menu holds, Receive at Startup, run through its menu
command and shown in its last check state; Theme is in View and Debug Log File
in Help, so Send has no Preferences item.

## Layout

The window follows the "Layout rules" of the layout sketches with `u` = 8 pt at
100 % zoom. Frames are set on each control's alignment rectangle, the part
AppKit draws, so a push button's shadow margin does not count toward a row's
height or a column's edge. The content view is flipped (y down) and each
program's `Widgets::layout` sets every frame at each size change and zoom. On
Receive: labels right-aligned in one column; fields from one edge to the button
column, the port field after a `:` and the square staging clear button inside
the field column; Browse, Receive at Startup and Generate Key starting the
button column; the table taking the rest of the height; Receive and Stop one
width at the right of the log buttons, on a row of their own below once both
groups do not fit; the status row last. The window's least size keeps every
control inside it, the table four rows high and the Key fingerprint field wide
enough for a whole fingerprint (`catalog::SAMPLE_FINGERPRINT`). Zoom sets the system font at
13 pt times the zoom on every control and scales `u`, the button icons (16 pt
at 100 %), the table rows and the table headers (AppKit's header height and
font at 100 %); the window then grows to its least size, keeping its top
left. Text buttons and drop-downs draw the flexible push bezel, which spans
the row height: the push bezel keeps AppKit's fixed height inside a taller
frame. A button's icon stays beside its text when the button is wider than
the text (Receive and Stop, Send and Cancel are one width). The layout
runs once when the window shows, since at the default size no resize reaches
the content view after the program installs its layout.

On Send the form ends with the port field and Sessions at the field column's
edge and Show Key and Enter Key in the button column; Details, the action row
(Send and Cancel one width at the right) and the status row are laid from the
bottom, and the tabs take the rest. Each tab page is a flipped view that lays
out its own controls when the tab view sizes it.

AppKit has no public wait cursor, so the busy display is a small spinning
indicator in the status row while the busy count is above zero or an open ran
in the last second.

## Send table

The Send table is a cell-based `NSTableView` over the view's copy of the rows
in send order. An insert or a removal goes through `insertRowsAtIndexes:` and
`removeRowsAtIndexes:`, which keep the selection; a removal of more than
1,000 rows reloads the table instead, since `removeRowsAtIndexes:` also
unwinds the selection of each removed row, and the controller renders the
selection next. A move reorders the copy through `change::reorder` and
reloads only the span that moved; AppKit redraws only the rows of that span
on screen (0.1 ms at 100,000 rows, measured on `macos-15-intel`). A sending row's Progress cell is an `NSLevelIndicatorCell`
(the delegate's `tableView:dataCellForTableColumn:row:`); the other cells are
text, cut ones showing their full text on hover.

Rows drag within the table only: the drag source allows Move inside the
program and nothing outside, and the drag carries a private pasteboard type.
Every drop lands between rows (`setDropRow:dropOperation:` with Above), where
AppKit draws the drop line and scrolls near the edges. A drop of the table's
own rows moves them through the controller's `drag`; files and folders from
Finder queue at the drop position through `add_paths`. In both programs the
key field (`sys::DropField`) takes the first file dropped on it while it is
enabled and `keydrop` passes it to the controller's `set_key_file`.

## Received log

The Received log is a cell-based `NSTableView` over the view's copy of the rows
in id order, so a removal finds its rows by binary search and a landing appends
one row (`insertRowsAtIndexes:`). A cell's tooltip is its full text, as in
the Send table, and a cut cell also expands on hover. Landing times are
formatted by `MacTime`: Foundation's local offset for each date, so a daylight
saving change applies to the rows after it. The staging field shows the default beside the landing
folder as its placeholder; the clear button, Delete or Backspace in the field
(the field editor's `deleteBackward:` and `deleteForward:` commands) return a
chosen folder to it.

## Theme

Light and Dark set the application's appearance to Aqua and Dark Aqua; System
clears it, so the program follows a system switch while running. UI icons are
template images, which AppKit inks for the appearance and fades while
disabled. The connection dot is drawn again when the content view's effective
appearance changes.

## Accessibility

Each control has the accessible name and help of `labels::label` and the
tooltip of `labels::tooltip` in the macOS key form; a disabled control's help
is its reason, as its tooltip. AppKit shows no tooltip over a disabled
control, so a disabled control holds a plain subview covering it that carries
the reason, hidden while the control is enabled; it is not an accessibility
element. A field is titled by its visible label
(`accessibilityTitleUIElement`). An announcement (a new Received row) sets
the status line and posts `NSAccessibilityAnnouncementRequestedNotification`
at medium priority. The connection indicator's word has the name
`catalog::connection_name` ("Receiver: Listening"); a change the controller
announces is announced the same way. The dot is not an accessibility element.
A Send table row reads as its cells: file, size, state and, while sending, the
Progress level indicator with its value from 0 to 1. `Table::accessibility_row`
(`sys::ax`) reads a row back through the accessibility attributes for the
tests.

## Startup and ordered quit

`frame::run` turns off core dumps, resolves the settings directory, installs
the logger, loads the settings and profiles, builds and shows the window and
runs `NSApplication`. `applicationDidFinishLaunching:` activates the program
and makes the window key: an activation before the run loop starts leaves a
program a terminal started behind the terminal. When the program is still
not active 150 ms later (macOS 14 and later refuse it while the terminal is
active), it activates the Dock, then itself again. The window's close button, Quit (`Cmd+Q`, a command like
any other) and SIGINT, SIGTERM and SIGHUP (flags the main thread reads every
100 ms) run `Frame::close_window`: the ordered quit (publish the window size,
end the sheets, hide the window, `close(10 s)` on the controller, dispose the
dispatcher), then the run loop ends and `run` returns the exit code, 0 after a
clean close and 1 when a thread outlived the bound or a worker panicked. A Quit
from the Dock, a logout or a shutdown runs the same ordered quit from
`applicationShouldTerminate:`, then AppKit ends the process with exit code 0;
canceling the termination would cancel the logout.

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
| `menus_cover_the_keymap` | Every keymap command has its item with its icon and its window-scope key equivalent, table-scope commands none; the application menu holds About, Hide and Quit with the display name, and Settings; the bar reads File, Edit, View, Help |
| `theme_switches_at_run_time` | Dark and Light set the appearance and the radio state; System clears it |
| `a_busy_worker_shows_busy_with_receive_disabled` | A held update check shows the busy display and the Busy reason on Generate Key; the release ends it and opens the update dialog |
| `about_opens_with_the_program_icon` | About opens as a sheet with its title and the 48 pt icon; Copy Details fills the pasteboard; Escape closes it |
| `about_lays_out_the_icon_beside_its_column` | In Receive at 100 % and 150 % and in Send at 100 %: the icon at the content margin, the title top aligned with it, every text and the link at the title's left edge right of the icon, the title bold and 3 pt over the body |
| `licenses_open_inside_the_task_bound` | Opens Licenses, with the full `THIRD-PARTY.txt`, twice; prints the open time and the longest loop turn after it, each under 100 ms in a release build |
| `every_command_has_a_handler` | Every keymap command has its item; the frame's commands open their sheet or the status line; Copy reaches the focused field |
| `the_palette_filters_and_runs_a_command` | Typing in the filter and Enter run Keyboard Shortcuts from the palette |
| `preferences_run_their_commands` | Preferences holds Receive at Startup, shared with the check box and the menu item, and no theme; Debug Log File is in Help |
| `receive_fields_and_enablement_render_from_the_controller` | Fields, the staging placeholder and clear button, the disabled reasons, an edit through the field delegate, the key read enabling Receive, Receive at Startup shared by check box and menu item |
| `the_received_log_keeps_its_cap_and_its_menu` | 10,001 landings keep 10,000 rows with local time and sender; one row enables Show in Folder and Copy Path; the keyboard menu's point; Select All's longest turn, failed past 100 ms in a release build; Delete removes a row |
| `the_receiver_runs_and_the_indicator_follows` | Receive on loopback disables the fields and shows Listening with its tooltip and the dot's color in both themes; Stop returns to Stopped; the quit is clean |
| `manage_profiles_renders_its_buttons_from_the_controller` | Manage Profiles renders its buttons from `manage_state` and owns the Save As sheet |
| `receive_and_stop_hand_the_focus_to_each_other` | With Full Keyboard Access on, Receive's focus moves to Stop and back, also when the render that disables Stop leaves Receive out; otherwise prints that it is not checked |
| `the_ordered_quit_is_clean_and_idempotent` | Two quits close once and cleanly and hide the window |
| `sigterm_closes_the_window_through_the_ordered_quit` | SIGTERM to the process runs the ordered quit |
| `receive_rows_share_heights_columns_and_wrap` | At 100 % and 150 % zoom, at 1100 by 760 and at the least size: each form row one top and height, the clear button square, the fields ending at one edge, one button column, Receive and Stop one width with Stop at the right and on their own row exactly when needed, the table at least four rows, every control inside the window, the fingerprint field showing a whole fingerprint |
| `every_window_in_both_themes` | The Receive window and each dialog draw in Light and Dark |
| `send_fields_and_enablement_render_from_the_controller` | Send's disabled reasons, a host edit through the field delegate, Sessions, a key file dropped on the key field, a row enabling Send and filling Details |
| `menus_cover_the_send_keymap` | Every Send command has its item; no Preferences item; each table-scope command runs from its macOS keys |
| `rows_move_drop_and_remove_through_the_controller` | Cmd+Option+Down moves a row and announces it, a row drop and a file drop land at their position, the row menu and its keyboard point, a sending row's bar and its accessibility row (name, state, level indicator value and range), Delete removes |
| `the_text_tab_queues_its_text_as_a_row` | Typing enables Queue Text, which adds one row |
| `the_indicator_follows_test_connection` | Test Connection to a closed port shows Failed; to a silent listener Connecting, then Cancel returns to Not connected |
| `send_and_cancel_hand_the_focus_to_each_other` | With Full Keyboard Access on, Send's focus moves to Cancel, back to Send once Cancel leaves the row Canceled, and to Cancel again on the resend |
| `send_rows_share_heights_columns` | The Send form rows, field edge, button column, Send and Cancel, the table's least height, a whole fingerprint shown and every control inside, at 100 % and 150 % zoom, at 1100 by 760 and at the least size |
| `the_send_table_at_its_row_cap_keeps_the_task_bound` | At 100,000 rows: add, select, moves, a drag, theme switches and removals, each timed, and failed past 100 ms in the release build `scripts/slow-tests.sh` runs; of a selection change only the window's task is held to the bound, and AppKit's own part is printed |
| `the_send_window_in_both_themes` | The Send window's Files and Text tabs and Enter Key draw in Light and Dark |
| `the_first_display_is_laid_out` | Each window passes the layout checks at its default size, with no resize |
| `a_zoom_grows_the_window_to_its_least_size` | Zoom to 150 % at the default size grows each window to its least size, every control inside |
| `button_bezels_span_their_row_at_each_zoom` | At 100 % and 150 %, in Light, each Browse and Generate Key bezel spans its field's row within 1.5 pt (read from the button's pixels); button icons follow the zoom |
| `popup_text_centers_in_its_bezel` | At 100 % and 150 %, in Light, the Profile drop-down's text is centered in its bezel within 2 pt times the zoom (read from its pixels) |
| `table_rows_and_headers_follow_the_zoom` | At 150 % a Send row's cell font and row height, the header title's drawn height (read from its pixels in Light) and the header height scale |
| `return_closes_show_log_from_its_text` | `insertNewline:` in Show Log's text closes it |
| `window_tabbing_is_off` | Automatic window tabbing is off and View holds no tab item |
| `a_disabled_button_shows_its_reason_on_hover` | The view under the pointer at the disabled Queue Text carries its reason and is not a control; where the runner shows a tooltip over Browse, a pointer move over Queue Text shows one too, otherwise prints that it is not checked |
| `an_idle_window_runs_every_probe` | Prints the watchdog lines of an idle window, 5 s shown, then 15 s hidden |
