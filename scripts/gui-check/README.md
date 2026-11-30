# gui-check

`run.sh` drives the built `qconvoy-send` and `qconvoy-receive` through real
key and pointer input on a private X server and a private headless sway,
reads them through AT-SPI and screenshots, and writes a report. It covers
what the in-process display tests (`crates/qconvoy-gtk/tests/gui/`) cannot:
input delivered by the display server, the system clipboard, drag and drop
between processes, the accessibility tree a screen reader reads, and pixels.
It is not part of `scripts/check.sh` or CI.

```sh
cargo build -p qconvoy-gui -p qconvoy-cli
scripts/gui-check/run.sh [x11|wayland|all] [OUT_DIR]
```

`OUT_DIR` (default `target/gui-check/<time>`) receives `report.md`,
`results.tsv`, `timing.txt` and, per display server, the screenshots, the
AT-SPI event log `events.jsonl` and the program logs. `GC_CASES=REGEX` runs
only the matching cases; the receive and send setup steps always run.
`QCONVOY_BIN` names another binary directory. `GC_GROUPS` lists the case
groups to run (default `receive send lifecycle long`); `GC_GROUPS=layout`
takes the layout screenshots instead, on X11 only: every window and dialog of
each program at `GDK_SCALE` 1 and 2, at the least window size and at the
screen size, in Light and Dark, the main window also zoomed in and out, into
`layout/` as `PROGRAM-WINDOW-THEME-sSCALE-SIZE.png`. `GC_W` and `GC_H` set
the screen size (default 1280 by 900; 2560 by 1600 fits scale 2). The exit code is 1 when any
case fails. A full debug-build run took 482 s on X11 and 426 s on Wayland
(measured 2026-11-29, 314 results).

## Packages

Debian or Ubuntu: `dbus`, `at-spi2-core`, `dconf-service`,
`libglib2.0-bin`, `gir1.2-atspi-2.0`, `gir1.2-gdkpixbuf-2.0`,
`python3-pil`; for X11 `xvfb`, `xdotool`, `xclip`, `imagemagick`; for
Wayland `sway`, `grim`, `wl-clipboard`. `nautilus` is optional: without it
the drags from a file manager report N/A. `run.sh` names each missing
package before it starts.

## Isolation

Each display server runs in its own temp tree with a private `HOME`,
`XDG_*` directories and session bus. The bus activates only the
accessibility bus and dconf, so no portal, keyring or gvfs starts, the
color-scheme change goes to a private dconf database, and opening a folder
or a URL runs a recorder that logs the URI instead of a file manager or a
browser. `DISPLAY` and `WAYLAND_DISPLAY` of the desktop session are unset;
the run sends nothing to it. Ports come from a bind to port 0, keys are
generated per run, and an exit trap stops every process the run started
and removes the tree.

## Input

| Server | Keys | Pointer | Clipboard | Screenshot |
|---|---|---|---|---|
| X11 (Xvfb, no window manager) | `xdotool` (XTEST, server keymap) | `xdotool` | `xclip` | ImageMagick `import` |
| Wayland (sway, headless backend) | `vinput.py` virtual keyboard | `vinput.py` virtual pointer | `wl-clipboard` | `grim` |

`vinput.py` speaks the Wayland protocol directly and uploads the US keymap
from libxkbcommon, so Shift+P arrives as the keysym `P` with Shift consumed,
as from a real keyboard. `wtype` sends every key at one level, so GTK never
matches a Shift accelerator from it, and `wlrctl` has no button press and
release, so it cannot drag. A headless sway seat has no input device of its
own; while `vinput.py` runs, the seat offers a keyboard and a pointer.

Xvfb runs without a window manager: X11 keyboard focus follows the pointer
once a popup returns it, so the harness parks the pointer on the main
window's status bar. Window close on X11 sends `WM_DELETE_WINDOW`, on
Wayland `swaymsg kill`.

## Cases

Both programs, on each server: F10, the Alt mnemonics and an item mnemonic;
the focus back in the field after a menu item run by Alt+V and by F10;
every window-scope accelerator observed by its effect (a window title, the
status line, a launched URI, the window luminance, the label width for the
zoom, a check box, the debug log file); the clipboard keys in a field
against the system clipboard; the field menu by right click, Shift+F10 and
the Menu key (the menu follows the caret); the table row menu below the
focused row with the pointer parked away, and at the pointer by right
click; Tab and Shift+Tab order with every stop named and enabled; every
control's name and role; Keyboard Shortcuts and the palette filters, and
Escape in their filter fields; Command Line Options; a FIFO key file
refused at once and the New warning marker the refusal leaves; Light,
Dark and System, the System follow on a color-scheme change, label contrast
from the pixels, and the About icon variant; window close, SIGINT and
Ctrl+Q exit 0 with no process left. Last, each program restarts over 256
profiles written to its profile file: typing in the palette finds the last
one, hovering a disabled entry shows its reason, and the program logs no
stall WARN.

Receive: Generate Key (owner-only file), landing Browse, the staging
placeholder, clear button and Backspace, Receive, a file from `qconvoy send`
with local time and sender, its announcement, Show in Folder (recorded
URI), Copy Path, Remove from Log by key, button and menu, the question on a
profile switch mid-transfer, Stop, and no key text in the accessibility
tree.

Send: the busy cursor, Cancel enabled and Ctrl+. during Test Connection to
a listener that never answers; Add Files and Add Folder through the chooser
by keyboard, Move
Up/Down/Top/Bottom and their announcement, row drag of one row and of a
selection with the drop line in a mid-drag screenshot, edge scroll, drags
from Nautilus to a row position and to the key field, Enter Key and Show
Key, a send that lands and its announcement, Cancel mid-transfer, Delete and
Shift+Delete, Save Profile As, switching, Export CLI Configuration, and
Manage Profiles rename, export, delete and import.

## Limits

- Announcements are read as AT-SPI `accessible-name` events; what a screen
  reader speaks is not checked.
- The GTK file chooser's location field completes inline; `gc_choose`
  presses Delete before Enter so a folder path is not extended.
- Contrast takes the commonest color in a label's box as its background
  and the pixel farthest from it in luminance as its text color. The 4.5:1
  target applies to normal-weight text: labels of disabled controls, text
  of another weight (column headers) and the labels styled `dim-label`
  (listed by text in `cc_contrast`, since AT-SPI does not expose a style
  class) keep GTK's styling and are skipped.
- The status line is found as the label described "What the program is
  doing"; its name is its text.
- The busy cursor is read by name on X11 (XFixes) and compared by pixels
  with the idle cursor on Wayland.
- Not checked: the Receive busy cursor (no Receive operation can be held
  busy from outside the process), look and feel, Check for Updates (it
  connects to GitHub),
  taskbar grouping, and anything a window manager decorates on X11.
