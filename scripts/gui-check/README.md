# gui-check

`run.sh` drives the built `qconvoy-send` and `qconvoy-receive` through real
key and pointer input on a private X server and a private headless sway,
reads them through AT-SPI and screenshots, and writes a report. It covers what
the in-process display tests (`crates/qconvoy-gtk/tests/gui/`) cannot: input
delivered by the display server, the system clipboard, drag and drop between
processes, the accessibility tree a screen reader reads, and pixels. It is not
part of `scripts/check.sh` or CI.

```sh
cargo build -p qconvoy-gui -p qconvoy-cli
scripts/gui-check/run.sh [x11|wayland|all] [OUT_DIR]
```

| Option | Default | Effect |
|---|---|---|
| First argument | `all` | The display servers to run |
| `OUT_DIR` | `target/gui-check/<time>` | Receives `report.md`, `results.tsv`, `timing.txt` and, per display server, the screenshots, the AT-SPI event log `events.jsonl` and the program logs |
| `GC_CASES=REGEX` | every case | Runs only the matching cases; the receive and send setup steps always run |
| `GC_GROUPS` | `receive send lifecycle long` | The case groups to run; `layout` takes the layout screenshots instead |
| `QCONVOY_BIN` | `target/debug` | The directory holding the binaries |
| `GC_W`, `GC_H` | 1280, 900 | The screen size; 2560 by 1600 fits scale 2 |

The exit code is 1 when any case fails. A full debug-build run takes about 8
minutes per display server.

`GC_GROUPS=layout` runs on X11 only. It captures every window and dialog of
each program at scale 1 and 2, two window sizes and both themes into `layout/`.

## Packages

| Display server | Debian or Ubuntu packages |
|---|---|
| Both | `dbus`, `at-spi2-core`, `dconf-service`, `libglib2.0-bin`, `gir1.2-atspi-2.0`, `gir1.2-gdkpixbuf-2.0`, `python3-pil` |
| X11 | `xvfb`, `xdotool`, `xclip`, `imagemagick` |
| Wayland | `sway`, `grim`, `wl-clipboard` |

`nautilus` is optional: without it the drags from a file manager report N/A.
`run.sh` names each missing package before it starts.

## Isolation

- Each display server runs in its own temp tree with a private `HOME`,
  `XDG_*` directories and session bus.
- The bus activates only the accessibility bus and dconf, so no portal,
  keyring or gvfs starts, and the color-scheme change goes to a private dconf
  database.
- Opening a folder or a URL runs a recorder that logs the URI instead of a
  file manager or a browser.
- `DISPLAY` and `WAYLAND_DISPLAY` of the desktop session are unset; the run
  sends nothing to it.
- Ports come from a bind to port 0 and keys are generated per run.
- An exit trap stops every process the run started and removes the tree.

## Input

| Server | Keys | Pointer | Clipboard | Screenshot |
|---|---|---|---|---|
| X11 (Xvfb, no window manager) | `xdotool` (XTEST, server keymap) | `xdotool` | `xclip` | ImageMagick `import` |
| Wayland (sway, headless backend) | `vinput.py` virtual keyboard | `vinput.py` virtual pointer | `wl-clipboard` | `grim` |

- `vinput.py` speaks the Wayland protocol directly and uploads the US keymap,
  so Shift is consumed as from a real keyboard. Do not substitute `wtype`,
  whose keys never match a GTK Shift accelerator, or `wlrctl`, which cannot
  drag.
- On X11 without a window manager, keyboard focus follows the pointer once a
  popup returns it, so the harness parks the pointer on the main window's
  status bar.

## Cases

Both programs, on each server:

- Menu keys and mnemonics, and the focus back in the field after a menu item.
- Every window-scope accelerator, observed by its effect.
- The clipboard keys in a field against the system clipboard.
- The field menu and the table row menu, by key and by pointer.
- Tab order, and every control's name and role.
- Keyboard Shortcuts, the palette and Command-Line Options.
- A FIFO key file refused at once, and the New warning marker it leaves.
- Light, Dark and System, and label contrast from the pixels.
- Window close, SIGINT and Ctrl+Q exit 0 with no process left.
- Last, a restart over 256 profiles that logs no stall WARN.

Receive:

- Generate Key (owner-only file), landing Browse, the staging field.
- A file from `qconvoy send` landing, and its announcement.
- Show in Folder, Copy Path and Remove from Log.
- The question on a profile switch mid-transfer, Stop, and no key text in the
  accessibility tree.

Send:

- The busy cursor and Cancel during Test Connection to a listener that never
  answers.
- Add Files and Add Folder through the chooser by keyboard.
- The moves and their announcement; row drags with the drop line and edge
  scroll; drags from Nautilus to a row position and to the key field.
- Enter Key and Show Key; a send that lands; Cancel mid-transfer; Delete and
  Shift+Delete.
- Save Profile As, switching, Export CLI Configuration, and Manage Profiles.

## Limits

- Announcements are read as AT-SPI `accessible-name` events; what a screen
  reader speaks is not checked.
- Contrast is estimated from the pixels of a label's box against 4.5:1. Labels
  of disabled controls, column headers and labels styled `dim-label` (listed by
  text in `cc_contrast`) are skipped.
- Not checked: the Receive busy cursor (no Receive operation can be held busy
  from outside the process), look and feel, Check for Updates (it connects to
  GitHub), taskbar grouping, and anything a window manager decorates on X11.
