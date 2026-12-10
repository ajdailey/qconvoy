# QConvoy User Guide

QConvoy moves files from a sender to a receiver: QConvoy Send and QConvoy
Receive are the desktop programs, and `qconvoy` the command line. Each file is
delivered exactly once, under the conditions in
[Delivery guarantees](#delivery-guarantees), and acknowledged only after it is
on the receiver's disk. Both ends hold the same key file, and a transfer
starts only when each proves it holds that key. QConvoy has no telemetry or account; its only
connections are the transfers and Check for Updates. On macOS, `Ctrl` in
this guide is `Cmd` and `Alt` is `Option`; Help > Keyboard Shortcuts lists
every key for your platform. Menus on Linux show modifiers in GTK's order,
`Shift+Ctrl+T` for `Ctrl+Shift+T`.

- [Installing](#installing)
- [Keys](#keys)
- [Sending files](#sending-files)
- [Receiving files](#receiving-files)
- [Delivery guarantees](#delivery-guarantees)
- [Profiles](#profiles)
- [Menus](#menus)
- [Preferences](#preferences)
- [Help menu and logs](#help-menu-and-logs)
- [Command line](#command-line)
- [Known issues](#known-issues)

## Installing

| System | Download | Result |
|---|---|---|
| Windows | `qconvoy-<version>-windows-<arch>-setup.exe` | Setup asks for all users (Program Files; Windows then asks for administrator approval), for you only (your profile), or portable (a folder you choose, with the settings kept in it). The first two add Start menu shortcuts for QConvoy Send and QConvoy Receive, an Installed apps entry, and desktop shortcuts when you tick them on the last page; a portable copy registers nothing, and deleting its folder removes it. Run QConvoy Send on the last page starts it without administrator rights |
| Debian, Ubuntu | `qconvoy-<version>-linux-<arch>.deb` | `sudo apt install ./<file>.deb`: `qconvoy`, `qconvoy-send` and `qconvoy-receive` on the path, QConvoy Send and QConvoy Receive in the applications menu |
| Fedora, RHEL | `qconvoy-<version>-linux-<arch>.rpm` | `sudo dnf install ./<file>.rpm`, the same |
| Windows, Linux, no install | `qconvoy-<version>-windows-<arch>-portable.zip`, `qconvoy-<version>-linux-<arch>-portable.tar.gz` | Extract it and run the programs in it. The folder holds `portable.txt`, so QConvoy keeps its settings, logs and outbox there; extracting a newer version over it keeps the settings |
| macOS | `qconvoy-<version>-macos-<arch>.dmg` | Open it and drag QConvoy Send and QConvoy Receive onto the Applications folder beside them; settings are per user. The `qconvoy` command line is inside QConvoy Send, at `QConvoy Send.app/Contents/MacOS/qconvoy`. Delete them from Applications to remove them |

On Debian, Ubuntu, Fedora and RHEL, QConvoy also installs from a signed
package repository, which the system's updates then keep current. On macOS,
`brew install --cask ajdailey/tap/qconvoy` installs QConvoy Send and QConvoy
Receive from Homebrew and puts the `qconvoy` command line on the path, and `brew upgrade` upgrades them once `brew trust ajdailey/tap` has
trusted the tap; the `qconvoy@beta` cask adds the release candidates. The
commands are under Installing in the README, and setup's command-line switches
and exit codes in `docs/installing.md`, at `github.com/ajdailey/qconvoy`.

Running a newer setup or package upgrades QConvoy in place. On Windows, setup
and the uninstaller ask you to close QConvoy when a QConvoy program is running
from the install folder: close it and click Retry, or click Cancel to leave
QConvoy as it is. They ask the same, naming the file, when another program has
a file in the install folder open. Installed apps lists an install for all
users as QConvoy and one for you only as QConvoy (current user); each
uninstalls only itself. Uninstalling keeps your settings, and an upgrade of a
portable copy keeps the settings in its folder.

![Windows setup: installation type](images/guide/installer-type.png)

![Windows setup: install folder](images/guide/installer-folder.png)

![Windows setup: last page with Run QConvoy Send and the desktop shortcuts box](images/guide/installer-finish.png)

![Windows setup for all users: the Receive service page with port, landing folder and key](images/guide/installer-service.png)

QConvoy Send and QConvoy Receive on Linux need GTK 4.12 or later and exit
with status 1 below it; a host with an older GTK runs the command line only.
The oldest release of each distribution whose packaged GTK 4 meets the floor:

| Distribution | Oldest release with GTK 4.12 or later | Supported releases below it (command line only) |
|---|---|---|
| Debian | 13 trixie (4.18.6) | 12 bookworm (4.8.3) |
| Ubuntu LTS | 24.04 (4.14.5) | 22.04 (4.6.9) |
| Fedora | 43 (4.20.4), every supported release | none |
| RHEL, Rocky Linux, AlmaLinux | 9 (4.12.3) | 8 (no GTK 4 package) |
| openSUSE Leap | 16.0 (4.18.6) | none |
| Linux Mint | 22 (4.14.5), LMDE 7 (4.18.6) | 21.x (4.6.9) |

## Keys

The sender and the receiver use the same key file. Make one with File >
Generate Key (`Ctrl+G`) in QConvoy Receive or `qconvoy keygen <file>`, then
copy it to the other host. In either program, choose the key file with Browse
or drop it on the Key file field.

| Item | Action |
|---|---|
| Export Key (QConvoy Receive, `Ctrl+Shift+G`) | Writes a copy of the key file; enabled while a valid key is loaded |
| Show Key (QConvoy Send, `Ctrl+K`) | Shows the key text, with Copy Key |
| Enter Key (QConvoy Send, `Ctrl+Shift+K`) | Saves pasted key text as a key file |

Key files are written readable by your account only and never replace an
existing file. Anyone holding the key file or its text can send to or receive
as this pair, so copy it only to the other side. Each window shows the key's
fingerprint; compare it on both sides. QConvoy logs and shows the
fingerprint, never the key.

![Enter Key, waiting for the key text from the receiver](images/guide/enter-key.png)

## Sending files

Enter the receiver's host and port (7655 by default), choose the key file
and add files: File > Add Files (`Ctrl+O`), File > Add Folder
(`Ctrl+Shift+O`), or a drop of files and folders on the table. A folder adds
every file under it, without following symbolic links. The table holds at most
100,000 rows.

![QConvoy Send part way through a run: three rows Landed, two Sending with their progress, two Queued](images/guide/send.png)

The table order is the send order. Move rows with Edit > Move Up
(`Alt+Up`), Move Down (`Alt+Down`), Move to Top (`Alt+Home`), Move to Bottom
(`Alt+End`) or by dragging them; a drop line shows where they land, and a
file dropped from outside queues at the line. These keys, Delete and
Shift+Delete act while the table has focus. Edit > Remove Selected
(`Delete`) removes rows that are not sending, and Edit > Delete
(`Shift+Delete`) removes the sending ones too and cancels their transfers.
Neither deletes a file.

The Text tab sends up to 1 MiB of text as one file named
`text-YYYYMMDD-HHMMSS.txt` (UTC time): File > Queue Text (`Ctrl+T`) adds it
as a row.

File > Send (`Ctrl+Enter`) sends the Queued and Canceled rows, from the top,
over 1 to 4 connections at once (Sessions, 2 by default). File > Cancel
(`Ctrl+.`) stops the run; Send then sends the Canceled rows again, each from
its last confirmed chunk. File > Test Connection (`Ctrl+Shift+T`) connects
and checks that both ends hold the same key, and sends nothing.

| Row status | Meaning |
|---|---|
| Queued | Waiting to send |
| Connecting | Connecting, or waiting to retry after a lost connection or a file it could not read, such as one another program holds open (the status line then names the file) |
| Sending | Sending, with the percent sent |
| Awaiting acknowledgement | Sent; waiting for the receiver to confirm the file is on its disk |
| Landed | On the receiver's disk, under the name in Details |
| Failed | Refused by the receiver, or retried without progress for an hour; Details says why |
| Canceled | Stopped by Cancel; Send sends it again |
| Outcome unknown | The connection ended before the receiver confirmed the file, so whether it landed is not known; Details says why |

A sender connects only while its clock and the receiver's agree within 10
minutes. Otherwise Details reads `refused: CLOCK_SKEW`: set both clocks from a
time server and send again. `refused: AUTH_FAILED` means the two key files
differ: compare the fingerprints. Neither is retried.

A lost connection is retried. Landed, Failed and Outcome unknown rows are not
sent again. Details shows the selected row, and its Copy, or Edit > Copy
Details (`Ctrl+Shift+C`), copies it with the last 20 log lines naming the
file. Edit > Show in Folder (`Ctrl+Shift+F`)
shows the selected file in the file manager.

The indicator at the left of the status row reads Not connected (grey),
Connecting (amber), Connected (green) or Failed (red), and the message after
it the run's counts or the last error. Test Connection reports in that message
and leaves the indicator unchanged.

## Receiving files

Enter the address to listen on (`0.0.0.0`, every interface, by default) and
the port (7655 by default), choose the landing folder, where files land, and
the key file, then File > Receive (`Ctrl+R`). The staging folder holds files
while they arrive and must be on the landing folder's disk; without one it is
`<landing>.staging` beside the landing folder. The clear button, Delete or Backspace
in the staging field return it to that default. File > Stop (`Ctrl+.`) stops
after the landing in progress. The fields are disabled while the receiver
runs.

![QConvoy Receive listening on 127.0.0.1 and receiving two files, with three in the Received log](images/guide/receive.png)

A file whose name is already in the landing folder lands as `name (1).ext`.
The Received log keeps the newest 10,000 files with their local time, landed
name, size and the sender's address. Edit > Show in Folder (`Ctrl+Shift+F`)
and Copy Path (`Ctrl+Shift+C`) act on the selected file, and Remove from Log
(`Delete`) removes rows; the files stay. QConvoy Receive never opens a
received file.

File > Receive at Startup (`Ctrl+Shift+R`) starts the receiver when the
program starts. To receive with no one signed in, an administrator installs
the receive service instead: the Receive service component of the Windows
setup for all users, or `qconvoy service install`
([Command line](#command-line)). The indicator reads Stopped (grey), Starting (amber),
Listening (green) or Failed (red), and the message after it the address and
the number of transfers in progress.

## Delivery guarantees

The receiver lands each file once, by its message id, and the sender reports a
file landed only when the receiver's hash of it matches its own. This holds
while:

- the receiver keeps its staging folder, which holds its records, and the
  sender keeps its outbox ([Settings directory](#settings-directory));
- the sender names the receiver the same way on every run: the outbox is kept
  per receiver address, so `host.example` and `192.0.2.10` are two receivers;
- the two clocks differ by less than 24 hours, and a file whose outcome is
  unknown is sent again within 7 days of its first attempt. After 7 days the
  receiver refuses the id and the sender reports the file failed, although it
  may have landed.

Exactly once covers placing the file in the landing folder. A program that
processes landed files and must handle each once keeps its own record: a file
sent again on purpose lands again, under a new name.

### Landing folder

A program may move or delete landed files: the receiver keeps its own record
of each landed id for 7 days. Do not write in the staging folder.

The receiver places each file with a rename that never replaces an existing
file. Where the file system has no such rename (some network file systems), it
uses a hard link. It logs the method at start, and does not start where
neither works or where the landing, staging or records folder cannot be synced
to disk. Tests cover the default file systems of Linux, Windows and macOS
only.

### Backup and restore

Back up and restore the staging folder with the receiver stopped. The
receiver rebuilds `records/landed-*.index` at each start, so a backup can
leave those files out. A receiver that lost its records, or runs on an older
copy of them, lands again each file a sender still holds as unconfirmed; confirmed files are not offered again.
The sender's outbox records each file's identity, size and modification time,
so a different file at a pending path gets a new id instead of being reported
as landed earlier.

## Profiles

A profile is a named set of the window's fields: host or address, port,
folders, sessions and the key file's path, never the key. Each program has
its own list, up to 256 profiles, and the Profile drop-down switches between
them. The fields as they stand at quit return at the next start, whether or
not they were saved to a profile, and a saved value that does not read takes
its default. The profile selected at quit stays selected when its fields match
them; otherwise the drop-down shows no profile until you choose one.

| Item | Action |
|---|---|
| Save Profile (`Ctrl+S`) | Stores the fields in the selected profile, or asks for a name when none is selected |
| Save Profile As (`Ctrl+Shift+S`) | Stores the fields as a new profile |
| Rename Profile (`F2`), Delete Profile (`Ctrl+Shift+D`) | Act on the selected profile |
| Manage Profiles (`Ctrl+Shift+M`) | Lists the profiles, with Rename, Delete, Export and Import |
| Import Profile (`Ctrl+I`), Export Profile (`Ctrl+Shift+E`) | Reads or writes one profile as a `.toml` file; an imported name already in the list gets ` (2)`, ` (3)` and so on |

![Manage Profiles with three profiles](images/guide/manage-profiles.png)

Switching profiles in QConvoy Receive stops the receiver, and asks first
while files are arriving. In QConvoy Send a profile without a key file asks
for the key text when selected and keeps it in memory only.

In QConvoy Send, File > Export CLI Configuration (`Ctrl+E`) writes the host,
port, sessions and key file as a `qconvoy.toml` that `qconvoy send --config`
reads; the key itself is not written.

## Menus

Each menu in order; `;` separates the groups and a cascade's items are in
parentheses.

| Menu | Items |
|---|---|
| File (QConvoy Send) | Add Files, Add Folder, Queue Text; Send, Test Connection, Cancel; Show Key, Enter Key; Save Profile, Save Profile As, Rename Profile, Delete Profile, Manage Profiles; Import Profile, Export Profile, Export CLI Configuration; Quit |
| File (QConvoy Receive) | Receive, Stop; Generate Key, Export Key, Receive at Startup; Save Profile, Save Profile As, Rename Profile, Delete Profile, Manage Profiles; Import Profile, Export Profile; Quit |
| Edit (QConvoy Send) | Cut, Copy, Paste, Select All; Remove Selected, Delete; Move Up, Move Down, Move to Top, Move to Bottom; Copy Details, Show in Folder |
| Edit (QConvoy Receive) | Cut, Copy, Paste, Select All; Show in Folder, Copy Path, Remove from Log |
| View | Theme (Light, Dark, System); Zoom In, Zoom Out, Reset Zoom; Command Palette |
| Help | User Guide, Keyboard Shortcuts, Command-Line Options; Show Log, Debug Log File, Open Log Folder, Open Settings Folder; Report an Issue, Check for Updates; About |

On macOS the application menu holds About, Hide and Quit, named for the
program (About QConvoy Send), with Preferences in QConvoy Receive. The table keys (Delete, Shift+Delete and the moves) are not
shown on the macOS menu items and act while the table has focus.

View > Command Palette (`Ctrl+Shift+P`) lists every command with its menu
and keys, and each profile; type letters of a name to filter, and Enter runs
the selected entry or switches to the profile. Shift+F10 or the Menu key
opens a table's right-click menu at the focused row and, on Linux and
Windows, a field's at the caret.

![Command Palette filtered by prof: the profile commands and a Connect entry per profile](images/guide/palette.png)

## Preferences

| Setting | Where | Default | Effect |
|---|---|---|---|
| Theme | View > Theme (`Ctrl+Shift+1` to `3`) | System | Light or Dark, or System, which follows the operating system while running; applies at once |
| Zoom | View > Zoom In (`Ctrl+=`), Zoom Out (`Ctrl+-`), Reset Zoom (`Ctrl+0`) | 100 % | 50 % to 200 %; not saved |
| Debug Log File | Help | Off | See [Help menu and logs](#help-menu-and-logs) |
| Check for updates at startup, Release channel | Help > Check for Updates | Off, Stable | See [Help menu and logs](#help-menu-and-logs) |
| Receive at Startup | File in QConvoy Receive; on macOS the application menu's Preferences | Off | Starts the receiver when the program starts |

Each program also saves its window size. On macOS the Preferences item reads
Settings on macOS 13 and later.

![QConvoy Send in the Dark theme](images/guide/send-dark.png)

### Settings directory

QConvoy keeps its files in the first of these that applies:

| Mode | When | Directory |
|---|---|---|
| Explicit | `--settings <dir>` | `<dir>`, a relative one against the working directory |
| Portable | `portable.txt` or `qconvoy.toml` exists beside the program | The program's folder |
| Per-user | Otherwise | Linux `$XDG_CONFIG_HOME/qconvoy` (default `~/.config/qconvoy`, also when the variable is relative), Windows `%APPDATA%\QConvoy`, macOS `~/Library/Application Support/QConvoy` |

Either file selects portable mode whatever it holds; `qconvoy-send.toml` or
`qconvoy-receive.toml` beside the program does not. About shows the
directory in use and its mode. Each start of QConvoy Send or QConvoy Receive
is its own process: two copies of one program write the same files, and the
last write wins.

| File | Contents |
|---|---|
| `qconvoy-send.toml`, `qconvoy-receive.toml` | Each program's settings and the fields at the last quit |
| `qconvoy-send-profiles.toml`, `qconvoy-receive-profiles.toml` | Each program's profiles and the selected one |
| `qconvoy.toml` | The command line's configuration |
| `outbox/` | Message ids of files not yet confirmed, one folder per receiver, shared by QConvoy Send and `qconvoy send` |
| `text/` | Text tab files waiting to send |
| `logs/` | Debug log files |
| `cache/shaders` | On Linux in explicit and portable mode, the graphics driver's shader cache |

A settings or profiles file that does not parse, is of another version or
holds more than 1 MiB is renamed to `<name>.invalid`, the defaults load and a
warning is logged.

In explicit and portable mode a path under the settings directory (explicit)
or the program's folder (portable) is saved relative to it, so a moved
folder keeps working; other paths are saved in full. Export Profile and
Export CLI Configuration write full paths.

On Linux in explicit and portable mode, QConvoy Send and QConvoy Receive set
`MESA_SHADER_CACHE_DIR` and `__GL_SHADER_DISK_CACHE_PATH` to `cache/shaders`
in the settings directory, unless either is already set, even empty, so the
graphics driver's shader cache lands there. Under the home folder they then
write only an empty `~/.config/ibus/bus` directory.

## Help menu and logs

| Item | Action |
|---|---|
| User Guide (`F1`) | This guide in the browser: `guide.html` beside the programs, on macOS in the app's `Contents/Resources`; the status line names the file when it is missing |
| Keyboard Shortcuts (`Ctrl+/`) | Every command with its menu and keys, with a filter and Copy |
| Command-Line Options (`Ctrl+F1`) | The program's options |
| Show Log (`Ctrl+L`) | The last 500 log lines at INFO and above, with Copy; hides the New warning marker the status row shows after a warning |
| Debug Log File (`Ctrl+Shift+L`) | Writes the log at DEBUG to `logs/qconvoy-send-<pid>.log` or `logs/qconvoy-receive-<pid>.log` in the settings directory until turned off; saved |
| Open Log Folder (`Ctrl+J`), Open Settings Folder (`Ctrl+Shift+J`) | The folder in the file manager |
| Report an Issue (`Ctrl+Shift+B`) | Opens the project's issue page in the browser; paste About > Copy Details into the report: the version, the system and the settings folder, and no key material |
| Check for Updates | Reads the newest release from GitHub and shows its version and notes, with Open Release Page; nothing is downloaded |
| About (`Shift+F1`) | Version, runtime and settings directory; Licenses shows the license notices and Copy Details copies the details |

![Keyboard Shortcuts](images/guide/shortcuts.png)

![About QConvoy Send](images/guide/about.png)

Each start deletes the `qconvoy-*.log` files in `logs/` older than 7 days.

The Check for Updates dialog holds two settings. Check for updates at
startup, off by default, checks at each start and opens the dialog only for a
newer release. Release channel Stable offers final releases, and Testing
release candidates too; changing it closes the dialog and checks the new
channel. Check for Updates stays disabled while a check runs; a check ends
within 8 seconds. In a copy installed by apt, yum or WinGet, the
dialog names the package manager to update with and offers no release page.
Check for Updates and the check at startup are the
only connections QConvoy Send and QConvoy Receive make other than the one to
the receiver.

![Check for Updates on a host with no network: the error, then the two settings](images/guide/update-check.png)

## Command line

```text
qconvoy send [options] <file-or-folder>...
qconvoy send [options] --watch <dir>
qconvoy send [options] --save
qconvoy receive [options] --landing <dir>
qconvoy keygen <key-file>
qconvoy fingerprint [--key-file <file>]
qconvoy service install [options] (--key-file <file> | --generate-key)
qconvoy service remove
qconvoy-send [--settings <dir>]
qconvoy-receive [--settings <dir>]
```

| Option | Effect |
|---|---|
| `-h`, `--help` | Print usage and the installed path of this guide, and exit 0 |
| `-V`, `--version` | Print the version and exit 0 |
| `send --peer <host[:port]>` | Receiver address; port 7655 when none is given |
| `send --sessions <n>` | Files sent at once, 1 to 16; 2 by default |
| `send --retry-for <seconds>` | How long one file is retried without progress; 3600 by default |
| `send --outbox <dir>` | Message ids of files not yet confirmed; `<settings>/outbox/<receiver>` by default |
| `send --watch <dir>` | Send each file that appears in `<dir>` once it is unchanged for 2 s, and delete it after it lands; instead of files ([Watched folder](#watched-folder)) |
| `<file-or-folder>` | Sent under its own name; a folder sends every file under it, without following symbolic links |
| `receive --listen <addr[:port]>` | Address to listen on; `0.0.0.0:7655` by default |
| `receive --landing <dir>` | Folder files land in |
| `receive --staging <dir>` | Folder for files while they arrive, on the landing folder's disk; `<landing>.staging` by default |
| `receive --max-file-size <bytes>` | Largest file accepted; 0, the default, for no limit |
| `receive --sessions <n>` | Senders received from at once; 16 by default |
| `keygen <key-file>` | Write a new key file, readable by your account only |
| `fingerprint` | Print the key's fingerprint |
| `service install` | Run the receiver as a system service from startup, with no one signed in: `--port <n>` (7655 by default), `--landing <dir>`, `--key-file <file>` or `--generate-key`, `--start`. Needs `sudo` or an administrator command prompt; prints the key's fingerprint, for a generated key where the copy for senders is, and the old fingerprint when it replaces a service key. `service install --help` prints this command's help, as do `service remove` and `service run`. With `--start`, exits 1 with the service's state and last error line when it is not running about 5 s later |
| `service remove` | Stop and remove the service; its settings, key and landing folder stay |
| `--settings <dir>` | [Settings directory](#settings-directory); the only option of `qconvoy-send` and `qconvoy-receive`; any other option exits 2 with the reason and usage line on stderr and, on Windows, in an error box |
| `--config <file>` | Configuration file; `qconvoy.toml` in the settings directory by default |
| `--key-file <file>` | Key file |
| `--log <file>` | Also write the log to `<file>` at INFO |
| `--debug` | Log at DEBUG, to `logs/qconvoy-<pid>.log` in the settings directory unless `--log` is given |
| `--save` | `send` and `receive`: write the options given to the configuration file; `send --save` with no files or `--watch` exits 0 after the write, without connecting |
| `--` | End of options; the remaining arguments are files |

The key comes from `--key-file` or the configuration file, then the
`QCONVOY_KEY` environment variable, then a prompt with echo off; never from
the command line. Without `--log` or `--debug` only warnings and errors are
logged, to stderr. `qconvoy send` prints a line for each file. `qconvoy receive` prints a line
for each landed file and runs until it is stopped; a stop finishes the
landing in progress.

The configuration file's `[send]`, `[receive]` and `[log]` keys match the
long options, and an option given on the command line wins. A relative path
in it resolves against the settings directory with `--settings`, else
against the program's folder. `--save` is the only thing that writes it.

```toml
[receive]
address = "0.0.0.0:7655"
landing_dir = "/srv/in"
key_file = "receive.key"
```

Send's output lines and the exit statuses are in `docs/command-line.md`, at
`github.com/ajdailey/qconvoy`.

### Watched folder

`send --watch` sends a file once its size and modification time are the same
in two scans 2 s apart, and skips names that start with `.`. A program writing
into the folder must write each file elsewhere on the same disk, or under a
name starting with `.`, then rename it into place: a file written in place can
stay unchanged for 2 s part way through.

A file that changes after it was offered is not landed; the sender retries it
from the start until it stops changing. A landed file is removed only while its size and modification time
match the file sent; otherwise it stays, skipped until it changes. When the
removal fails, the next `send --watch` with the same outbox removes the file
without sending it again.

## Known issues

- Windows: the first `qconvoy receive` listening on an address other than
  loopback raises the Windows Defender Firewall prompt; one on `127.0.0.1`
  raises none. Allowing it adds broad TCP and UDP inbound allow rules for
  `qconvoy.exe`. QConvoy uses TCP only: in Windows Defender Firewall with
  Advanced Security, under Inbound Rules, limit the TCP rules to the
  `--listen` port and the senders' addresses and delete the UDP rules, or
  delete every `qconvoy.exe` rule to block the receiver.
- macOS: `qconvoy`, QConvoy Send and QConvoy Receive started from a terminal
  app reach other hosts on the local network only while that app has Local
  Network permission (System Settings > Privacy & Security > Local Network);
  without it a connection to a LAN address fails with "No route to host",
  and the error names that setting.
- Windows: the file choosers follow the Windows app mode, not the QConvoy
  theme.
- Linux: Orca does not speak changes of the status line or the connection
  indicator.
