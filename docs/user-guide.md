# QConvoy User Guide

QConvoy moves files between two computers on Windows, Linux and macOS. QConvoy
Send sends files, QConvoy Receive saves them in a landing folder, and the
`qconvoy` command line does both without a window. Each file is delivered
once, the receiver confirms a file only after it is saved to disk, and both
sides must hold the same key file before anything is sent.

- [Network use and privacy](#network-use-and-privacy)
- [Install QConvoy](#install-qconvoy)
- [Start QConvoy](#start-qconvoy)
- [Create and share a key](#create-and-share-a-key)
- [Send files](#send-files)
- [Receive files](#receive-files)
- [Delivery and the landing folder](#delivery-and-the-landing-folder)
- [Save connections as profiles](#save-connections-as-profiles)
- [Send from a watched folder](#send-from-a-watched-folder)
- [Customize QConvoy](#customize-qconvoy)
- [Settings folder](#settings-folder)
- [Command line](#command-line)
- [Logs and troubleshooting](#logs-and-troubleshooting)
- [Uninstall QConvoy](#uninstall-qconvoy)
- [Menus](#menus)

## Network use and privacy

QConvoy has no account, no telemetry and no crash upload. It makes these
connections only:

| Connection | When | What is sent |
|---|---|---|
| Transfer | QConvoy Send or `qconvoy send` connects to the receiver address you enter | The files you choose, encrypted, to that receiver only |
| Update check | **Help > Check for Updates...**, or at program start when **Check for updates at startup** is on (off by default) | One HTTPS request to the GitHub releases API (`api.github.com`). Nothing is downloaded |
| Report an Issue, Open Release Page | You select the item | Your browser opens the GitHub page; QConvoy sends nothing |

The `qconvoy` command line makes no update check. QConvoy needs no internet
access: a transfer needs only a network path from the sender to the
receiver's port. Every download in [Downloads](#downloads) can be copied to a
computer without network access and installed there; the package repository
and Homebrew need network access.

The privacy policy is `PRIVACY.md` at `github.com/ajdailey/qconvoy`.

### Check for updates

1. In QConvoy Send or QConvoy Receive, select **Help > Check for Updates...**.
2. Optional: select **Check for updates at startup** to check at each start.
   A startup check opens the dialog only when a newer release exists.
3. Optional: under **Release channel**, select **Stable (final releases)** or
   **Testing (release candidates too)**.

The dialog shows the newest version and its notes, with **Open Release
Page**. A copy installed by apt or dnf names the package manager to update
with instead.

![Check for Updates on a computer with no network: the error, Check for updates at startup and Release channel](images/guide/update-check.png)

## Install QConvoy

### Downloads

Each release on the GitHub releases page offers these files. `<arch>` is
`x86_64` or `aarch64`.

| File | Platform | Install type |
|---|---|---|
| `qconvoy-<version>-windows-<arch>-setup.exe` | Windows 10 or later | For all users, for you only, or portable |
| `qconvoy-<version>-windows-<arch>-portable.zip` | Windows 10 or later | Portable |
| `qconvoy-<version>-linux-<arch>.deb` | Debian, Ubuntu | System package |
| `qconvoy-<version>-linux-<arch>.rpm` | Fedora, RHEL | System package |
| `qconvoy-<version>-linux-<arch>-portable.tar.gz` | Linux | Portable |
| `qconvoy-<version>-macos-<arch>.dmg` | macOS 11 or later | Applications folder |

QConvoy Send and QConvoy Receive need Windows 10 version 1709 or later.

### Install on Windows

1. Run `qconvoy-<version>-windows-<arch>-setup.exe`.
2. On the **Installation Type** page, select one:
   - **For all users (administrator rights required)**: installs in
     `C:\Program Files\QConvoy`. Windows asks for administrator approval when
     you select **Next**.
   - **For me only**: installs in `%LOCALAPPDATA%\Programs\QConvoy`, without
     administrator rights.
   - **Portable**: copies QConvoy into a folder you choose and keeps its
     settings there. Nothing is registered with Windows.

   ![Windows setup: the Installation Type page](images/guide/installer-type.png)

3. On the **Choose Install Location** page, keep the folder or select
   **Browse...**. An install for all users must be under Program Files; a
   portable folder must be outside Program Files and Windows.

   ![Windows setup: the Choose Install Location page](images/guide/installer-folder.png)

4. On the **Choose Components** page, select **Receive service** to run
   QConvoy Receive's receiver as a Windows service from startup, with no one
   signed in. The component is available only for all users; see
   [Run the receive service](#run-the-receive-service). Portable setup skips
   this page.
5. If you selected **Receive service**, set the **Port**, the **Landing
   folder** and the **Key**, and keep **Start the service now** selected.
   For the key, select one:
   - **Use the existing key**: keeps the key an earlier receive service left
     in `C:\ProgramData\QConvoy`, so senders keep working. Selected when
     that key exists.
   - **Generate a new key**: replaces any existing key. Copy the new
     `sender.key` to every sender.
   - **Import a key file**: installs the key in the file you select.

   With the receive service already installed, the page shows its port and
   landing folder. Keep them, or edit the ones to change.

   A new service accepts connections from any address that has the key. To
   limit the addresses, see [Change the service](#change-the-service).

   ![Windows setup: the Receive Service page with port 7655, the landing folder and a new key](images/guide/installer-service.png)

6. On the last page, optionally select **Create desktop shortcuts** and
   **Run QConvoy Send**, then select **Finish**. With the receive service,
   this page shows the key's fingerprint, where `sender.key` is, and the old
   fingerprint when a new key replaced an existing one.

   ![Windows setup: the last page with Run QConvoy Send and Create desktop shortcuts](images/guide/installer-finish.png)

An install for all users or for you only adds QConvoy Send and QConvoy
Receive to the Start menu, adds an entry to Installed apps, and adds its
folder to the `Path`, so `qconvoy` runs from a new command prompt.

Setup's command-line switches for an unattended install, and its exit
statuses, are in `docs/installing.md` at `github.com/ajdailey/qconvoy`.

### Install on Linux from the package repository

QConvoy Send and QConvoy Receive need GTK 4.12 or later. Below it they exit
with status 1, and the computer runs the `qconvoy` command line only.

| Distribution | Oldest release with GTK 4.12 or later | Supported releases with the command line only |
|---|---|---|
| Debian | 13 trixie | 12 bookworm |
| Ubuntu LTS | 24.04 | 22.04 |
| Fedora | 43, every supported release | none |
| RHEL, Rocky Linux, AlmaLinux | 9 | 8 |
| openSUSE Leap | 16.0 | none |
| Linux Mint | 22, LMDE 7 | 21.x |

The signed package repository serves amd64 and arm64 packages, and the
system's updates then upgrade QConvoy. On Debian and Ubuntu, apt must be
version 2.0 or later (Debian 11, Ubuntu 20.04).

Debian and Ubuntu, releases:

```sh
sudo mkdir -p /etc/apt/keyrings
sudo curl -fsSLo /etc/apt/keyrings/ajdailey-packages.asc https://ajdailey.github.io/packages/ajdailey-packages.asc
sudo curl -fsSLo /etc/apt/sources.list.d/ajdailey.sources https://ajdailey.github.io/packages/ajdailey.sources
sudo apt update && sudo apt install qconvoy
```

Fedora and RHEL, releases:

```sh
sudo curl -fsSLo /etc/yum.repos.d/ajdailey.repo https://ajdailey.github.io/packages/ajdailey.repo && sudo dnf install qconvoy
```

Debian and Ubuntu, release candidates and releases:

```sh
sudo mkdir -p /etc/apt/keyrings
sudo curl -fsSLo /etc/apt/keyrings/ajdailey-packages.asc https://ajdailey.github.io/packages/ajdailey-packages.asc
sudo curl -fsSLo /etc/apt/sources.list.d/ajdailey.sources https://ajdailey.github.io/packages/ajdailey-testing.sources
sudo apt update && sudo apt install qconvoy
```

Fedora and RHEL, release candidates and releases:

```sh
sudo curl -fsSLo /etc/yum.repos.d/ajdailey.repo https://ajdailey.github.io/packages/ajdailey-testing.repo && sudo dnf install qconvoy
```

Running one set of commands replaces the other. After a switch back to
releases, an installed release candidate stays until the next release
upgrades it.

The package installs QConvoy in `/opt/qconvoy`, puts `qconvoy`,
`qconvoy-send` and `qconvoy-receive` on the path, and adds QConvoy Send and
QConvoy Receive to the applications menu.

### Install a downloaded Linux package

Run the command for the downloaded file:

```sh
sudo apt install ./qconvoy-<version>-linux-<arch>.deb
sudo dnf install ./qconvoy-<version>-linux-<arch>.rpm
```

The GTK 4.12 requirement and the installed files are the same as for the
package repository. A downloaded package is not upgraded by the system's
updates.

### Install on macOS

With Homebrew:

```sh
brew tap ajdailey/tap && brew trust ajdailey/tap
brew install --cask ajdailey/tap/qconvoy
```

The cask installs QConvoy Send and QConvoy Receive in Applications and puts
`qconvoy` on the path; `brew upgrade` upgrades them. For release candidates
as well as releases, install `ajdailey/tap/qconvoy@beta` instead. The two
casks cannot be installed together.

With the disk image:

1. Open `qconvoy-<version>-macos-<arch>.dmg`.
2. Drag **QConvoy Send** and **QConvoy Receive** onto the **Applications**
   folder beside them.
3. Optional: to run `qconvoy` by name, link it onto the path:

   ```sh
   sudo mkdir -p /usr/local/bin
   sudo ln -s "/Applications/QConvoy Send.app/Contents/MacOS/qconvoy" /usr/local/bin/qconvoy
   ```

### Use a portable copy

A portable copy keeps its settings, logs and outbox in its own folder and
registers nothing with the system.

1. Extract `qconvoy-<version>-windows-<arch>-portable.zip` or
   `qconvoy-<version>-linux-<arch>-portable.tar.gz`. Either creates a
   `qconvoy` folder holding the three programs and `portable.txt`.
2. Run `qconvoy-send`, `qconvoy-receive` or `qconvoy` from that folder.

The Windows setup's **Portable** type creates the same layout.

### Upgrade QConvoy

| Install | Upgrade |
|---|---|
| Windows setup | Run the newer setup |
| Package repository | The system's updates, or `sudo apt upgrade` or `sudo dnf upgrade` |
| Downloaded `.deb` or `.rpm` | Install the newer package as in [Install a downloaded Linux package](#install-a-downloaded-linux-package) |
| Homebrew | `brew upgrade` |
| Disk image | Drag the newer apps onto Applications and replace the old ones |
| Portable copy | Extract the newer archive over the folder |
| Receive service on Linux, with a `.deb` or `.rpm` | After the upgrade, run `sudo systemctl restart qconvoy-receive`. Until then, a running service stays on the old version |
| Receive service on Linux, installed with a portable copy's `qconvoy` | Extract the newer archive, then run `sudo ./qconvoy service install` in its `qconvoy` folder |

An upgrade keeps the settings. Windows setup stops while a file it must
replace is in use:

| Setup shows | Cause | Action |
|---|---|---|
| `QConvoy is running from <folder>` | A QConvoy program runs from the install folder | Close every QConvoy window and command, then select **Retry** |
| The name of a file in the folder | Another program holds the file open | Close that program, then select **Retry** |

**Cancel** leaves QConvoy as it is.

## Start QConvoy

### Start QConvoy for the first time

1. Start QConvoy Send or QConvoy Receive:
   - Windows: from the Start menu, or `qconvoy-send.exe` or
     `qconvoy-receive.exe` in a portable folder.
   - Linux: from the applications menu, or run `qconvoy-send` or
     `qconvoy-receive`.
   - macOS: from Applications.
2. If Windows shows `Windows protected your PC`, select **More info**, then
   **Run anyway**. If macOS asks whether to open an app downloaded from the
   Internet, select **Open**.

Releases, release candidates and the `continuous` build are signed:
Authenticode on Windows, Developer ID and notarization on macOS.

### Main window

QConvoy Send and QConvoy Receive share these parts:

- **Profile**: switches between saved connections
  ([Save connections as profiles](#save-connections-as-profiles)).
- **Key file** and **Key fingerprint**: the key in use and its fingerprint.
- The status row: a connection indicator, then the current message.
- **New warning** in the status row after a warning is logged;
  **Help > Show Log** shows the warning and clears the marker.

| Indicator | QConvoy Send | QConvoy Receive |
|---|---|---|
| Gray | Not connected | Stopped |
| Amber | Connecting | Starting |
| Green | Connected | Listening |
| Red | Failed: the message says why | Failed: the message says why |

### Find a command or key

- **View > Command Palette** (`Ctrl+Shift+P` (macOS: `Cmd+Shift+P`)) lists
  every command with its menu and keys, and each profile. Type letters of a
  name to filter, then press `Enter` to run the command or switch to the
  profile.
- **Help > Keyboard Shortcuts** (`Ctrl+/` (macOS: `Cmd+/`)) lists every
  command with its menu and keys for your platform, with a filter and
  **Copy**.
- **Help > User Guide** (`F1`) opens this guide in your browser.
- **Help > Command-Line Options** (`Ctrl+F1` (macOS: `Cmd+F1`)) shows the
  program's options.

![Command Palette filtered by prof: the profile commands and a Connect entry for each profile](images/guide/palette.png)

### Use QConvoy with the keyboard or a screen reader

- `Tab` and `Shift+Tab` reach every control.
- `Left` and `Right` switch between the **Files** and **Text** tabs in QConvoy
  Send.
- `Shift+F10` or the Menu key opens a table's context menu at the focused
  row. On Windows and Linux they also open a text field's menu at the caret.
- Each control has a name for screen readers. Orca on Linux does not speak
  changes of the status message or the indicator
  ([Known issues](#known-issues)).

## Create and share a key

The sender and the receiver must use the same key file. Anyone holding the
key file or its text can send to or receive from this pair.

**Warning:** Copy the key only to the other side of the transfer. Give each
receiver and its senders their own key.

1. In QConvoy Receive, select **File > Generate Key...** (`Ctrl+G` (macOS:
   `Cmd+G`)) and choose a new file name. On the command line, run:

   ```sh
   qconvoy keygen receive.key
   ```

   The key file is readable by your account only. QConvoy never replaces an
   existing file.

2. Copy the key file to the sending computer. **File > Export Key...**
   (`Ctrl+Shift+G` (macOS: `Cmd+Shift+G`)) in QConvoy Receive writes a copy.
3. On each side, select the key file with **Browse...** beside **Key file**,
   or drop it on the field.
4. Compare **Key fingerprint** on both sides. The fingerprints must match.
   `qconvoy fingerprint --key-file receive.key` prints it on the command line.

To move the key as text instead of a file, use QConvoy Send:

- **File > Show Key...** (`Ctrl+K` (macOS: `Cmd+K`)) shows the key text, with
  **Copy Key**.
- **File > Enter Key...** (`Ctrl+Shift+K` (macOS: `Cmd+Shift+K`)) saves pasted
  key text as a key file.

![Enter Key, waiting for the key text from the receiver](images/guide/enter-key.png)

QConvoy logs and shows the fingerprint, never the key.

## Send files

Start the receiver first ([Receive files](#receive-files)).

![QConvoy Send part way through a run: three rows Landed, two Sending with their progress, two Queued](images/guide/send.png)

### Add files and folders

1. In QConvoy Send, enter **Receiver host** and its port (7655 by default),
   and select the **Key file**.
2. Add files to the **Files** tab:
   - **File > Add Files...** (`Ctrl+O` (macOS: `Cmd+O`)).
   - **File > Add Folder...** (`Ctrl+Shift+O` (macOS: `Cmd+Shift+O`)). A folder
     adds every file under it and skips symbolic links.
   - Drop files and folders on the table.

The table holds at most 100,000 rows. Each file lands under its own name.

### Send text

1. Type or paste up to 1 MiB of text in the **Text** tab.
2. Select **File > Queue Text** (`Ctrl+T` (macOS: `Cmd+T`)).

The text is added as a row named `text-YYYYMMDD-HHMMSS.txt`, in UTC.

### Change the send order

The table order is the send order. These keys act while the table has focus:

| Edit menu item | Windows and Linux | macOS |
|---|---|---|
| **Move Up** | `Alt+Up` | `Cmd+Option+Up` |
| **Move Down** | `Alt+Down` | `Cmd+Option+Down` |
| **Move to Top** | `Alt+Home` | `Cmd+Option+Home` |
| **Move to Bottom** | `Alt+End` | `Cmd+Option+End` |
| **Remove Selected**: removes rows that are not sending | `Delete` | `Delete` or `Fn+Delete` |
| **Delete**: removes rows and cancels their transfers | `Shift+Delete` | `Shift+Delete` |

You can also drag rows. Removing a row never deletes the file.

### Start and cancel a send

1. Select **File > Send** (`Ctrl+Enter` (macOS: `Cmd+Enter`)). QConvoy Send
   sends the Queued and Canceled rows from the top, over **Sessions**
   connections at once (1 to 4, 2 by default).
2. To stop, select **File > Cancel** (`Ctrl+.` (macOS: `Cmd+.`)). **File >
   Send** then sends the Canceled rows again, each from its last confirmed
   part.

The status message shows the counts, for example `Sending 2 of 7 - 3 landed,
0 failed`, and ends with `Done - <n> landed, <n> failed, <n> canceled, <n>
outcome unknown`.

**File > Test Connection** (`Ctrl+Shift+T` (macOS: `Cmd+Shift+T`)) checks
that the receiver answers and holds the same key, and sends nothing. On
success the message reads `Connected to <receiver>; the key matches`.

### File status

| Status | Meaning |
|---|---|
| Queued | Waiting to send |
| Connecting | Connecting, or waiting to retry after a lost connection or a file it could not read; the status message names the file |
| Sending | Sending; **Progress** shows the percent sent |
| Awaiting acknowledgement | Sent; waiting for the receiver to confirm the file is saved |
| Landed | Saved by the receiver, under the name in **Details** |
| Failed | Refused by the receiver, or retried without progress for an hour; **Details** says why |
| Canceled | Stopped by **Cancel**; **Send** sends it again |
| Outcome unknown | The connection ended, or **Cancel** stopped the send, before the receiver confirmed the file; **Details** says why |

QConvoy Send retries a lost connection. Landed, Failed and Outcome unknown
rows are not sent again.

**Details** shows the selected row. **Copy** there, or **Edit > Copy
Details** (`Ctrl+Shift+C` (macOS: `Cmd+Shift+C`)), copies it with the last 20
log lines naming the file. **Edit > Show in Folder** (`Ctrl+Shift+F` (macOS:
`Cmd+Shift+F`)) shows the file in the file manager.

## Receive files

![QConvoy Receive listening on 127.0.0.1 and receiving two files, with three in the Received log](images/guide/receive.png)

### Start the receiver

**Note:** On Windows, the first time QConvoy Receive listens on an address
other than `127.0.0.1`, Windows Defender Firewall prompts for it; see
[Known issues](#known-issues).

1. In QConvoy Receive, enter **Listen address** (`0.0.0.0`, every interface,
   by default) and its port (7655 by default).
2. Optional: in **Allow from**, enter the sender addresses and prefixes that
   may connect, separated by commas, such as `192.0.2.10, 198.51.100.0/24,
   2001:db8::/32`. Leave it empty to allow any address. Write a prefix with its
   first address: `192.0.2.0/24`, not `192.0.2.7/24`. An entry that is not an
   address or such a prefix is named beside the field, and **File > Receive** is
   unavailable until you correct it.
3. Select **Landing folder**, where received files are saved.
4. Optional: select **Staging folder**, which holds files while they arrive.
   It must be on the same disk as the landing folder. Without one, QConvoy
   Receive uses `<landing>.staging` beside the landing folder; the clear
   button, `Delete` or `Backspace` in the field restores that default. Use one
   receiver per disk: two receivers that store files on the same disk can fill
   it, and a transfer then fails partway and is sent again.
5. Select the **Key file**.
6. Select **File > Receive** (`Ctrl+R` (macOS: `Cmd+R`)).

**Verification:** the indicator reads **Listening** and the message reads
`Receiving on <address> - <n> connections`.

The receiver closes a connection from an address outside **Allow from**
without a reply, and the log reads `<address>: not admitted: the address is
not in the allow list`. An IPv4 entry also matches the same sender connecting
over IPv6 as `::ffff:<IPv4 address>`.

The fields are disabled while the receiver runs. **File > Stop** (`Ctrl+.`
(macOS: `Cmd+.`)) stops it after the file being saved.

### Find received files

A file whose name is already in the landing folder lands as `name (1).ext`.
The **Received** log keeps the newest 10,000 files with the local time, the
landed name, the size and the sender's address.

| Edit menu item | Windows and Linux | macOS | Action |
|---|---|---|---|
| **Show in Folder** | `Ctrl+Shift+F` | `Cmd+Shift+F` | Shows the selected file in the file manager |
| **Copy Path** | `Ctrl+Shift+C` | `Cmd+Shift+C` | Copies the selected file's path |
| **Remove from Log** | `Delete` | `Delete` or `Fn+Delete` | Removes the selected rows; the files stay |

QConvoy Receive never opens a received file.

### Receive at startup

**File > Receive at Startup** (`Ctrl+Shift+R` (macOS: `Cmd+Shift+R`)), or
the **Receive at Startup** check box, starts the receiver each time QConvoy
Receive starts. On macOS it is also in **QConvoy Receive > Preferences...**
(**Settings...** on macOS 13 and later).

### Run the receive service

The receive service runs the receiver from startup with no one signed in. It
needs administrator rights.

- Windows, during setup: select the **Receive service** component of an
  install for all users ([Install on Windows](#install-on-windows)).
- Windows, after setup: from an administrator command prompt, run
  `qconvoy service install --generate-key --start`. `qconvoy.exe` must be
  under Program Files.
- Linux: run `sudo qconvoy service install --generate-key --start`.

These options set up the service:

| Option | Effect |
|---|---|
| `--port <n>` | Port to listen on; 7655 by default |
| `--landing <dir>` | Landing folder |
| `--allow <addr[/len]>` | Limits the senders to these addresses and prefixes, as **Allow from** does; repeat it, or separate entries with commas. Without it, the command keeps the list in the service's `qconvoy.toml` when one is there |
| `--generate-key` | Keeps the key in the service's settings folder when one is there, and prints its fingerprint; otherwise generates a key |
| `--new-key`, in place of `--generate-key` | Generates a key and replaces the existing one; the output names the old fingerprint. Copy the new key to every sender |
| `--key-file <file>`, in place of `--generate-key` | Installs the key in that file |

The command prints the key's fingerprint and the file to copy to the senders:

| | Windows | Linux |
|---|---|---|
| Key for senders | `C:\ProgramData\QConvoy\sender.key` | `/etc/qconvoy/sender.key` |
| Default landing folder | `C:\ProgramData\QConvoy\landing` | `/var/lib/qconvoy/landing` |
| Log | `C:\ProgramData\QConvoy\qconvoy.log` | `/var/log/qconvoy/qconvoy.log` |
| Service | `QConvoyReceive` (QConvoy Receive) | `qconvoy-receive.service` |

**Verification:** `sc query QConvoyReceive` (Windows) or `systemctl status
qconvoy-receive` (Linux) shows the service running.

#### Change the service

Run `qconvoy service install` again with only the options to change, as
administrator (Windows) or with `sudo` (Linux). The other settings and the key
stay. For example:

| To change | Command |
|---|---|
| The port | `qconvoy service install --port 7700` |
| The landing folder | `qconvoy service install --landing <dir>` |
| The allowed senders | `qconvoy service install --allow 192.0.2.10` |
| To accept any address again | `qconvoy service install --allow ::/0` |
| The key | `qconvoy service install --new-key`, then copy the new `sender.key` to every sender |

The command prints each old and new value and restarts the service if it was
running. If the change fails, the old settings and key are put back and the
service runs again with them.

On Linux without a `.deb` or `.rpm`, the service runs its own copy of
`qconvoy`. The command also updates that copy when you run it from a newer
`qconvoy` ([Upgrade QConvoy](#upgrade-qconvoy)).

**Note:** After a change of landing folder, QConvoy does not know which files
landed in the old one. A file sent again lands again in the new folder.

`qconvoy service remove` stops and removes the service and keeps its settings,
key and landing folder. The service's options, folders and refusals are in
`docs/command-line.md` at `github.com/ajdailey/qconvoy`.

## Delivery and the landing folder

### Delivery guarantees

QConvoy Receive lands each file once, and QConvoy Send reports a file Landed
only after the receiver confirms that the saved file matches the file sent.
This holds while:

- the receiver keeps its staging folder, which holds its records, and the
  sender keeps its outbox ([Files in the settings folder](#files-in-the-settings-folder));
- the sender names the receiver the same way on every run. The outbox is kept
  per receiver address, so `receiver.example.test` and `192.0.2.10` are two
  receivers;
- the two clocks differ by less than 24 hours, and a file with outcome
  unknown is sent again within 7 days of its first attempt. After 7 days the
  receiver refuses the file and the sender reports it Failed, although it may
  have landed.

Once covers saving the file in the landing folder. A file you send again on
purpose lands again, under a new name. A program that processes landed files
and must handle each file once keeps its own record.

A file that changes on the sender before it is confirmed is sent as a new
file.

### Programs that read the landing folder

- A program may move or delete landed files. The receiver keeps its own
  record of each landed file for 7 days.
- Do not write in the staging folder.
- On Linux, a receive service whose landing folder is outside
  `/var/lib/qconvoy` stages files in a hidden `.qconvoy-staging` folder
  inside the landing folder. A program that reads that landing folder must
  skip `.qconvoy-staging`.

The receiver does not start when it cannot save files in the landing folder
without replacing an existing file, or cannot sync the landing or staging folder
to disk. The status message or the log says why.

### Back up and restore the receiver

1. Stop the receiver.
2. Back up or restore the staging folder.
3. Start the receiver.

A receiver restored from an older backup, or one that lost its records, lands
again each file a sender still holds as unconfirmed. Files already confirmed
are not sent again.

## Save connections as profiles

A profile stores the window's fields under a name: host or address, port,
folders, sessions and the key file's path. It never stores the key. Each
program keeps its own list of up to 256 profiles.

1. Fill in the fields.
2. Select **File > Save Profile** (`Ctrl+S` (macOS: `Cmd+S`)). With no
   profile selected, enter a name.
3. To switch, select a profile in **Profile** or in the Command Palette.

| File menu item | Windows and Linux | macOS | Action |
|---|---|---|---|
| **Save Profile As...** | `Ctrl+Shift+S` | `Cmd+Shift+S` | Saves the fields as a new profile |
| **Rename Profile...** | `F2` | `F2` | Renames the selected profile |
| **Delete Profile...** | `Ctrl+Shift+D` | `Cmd+Shift+D` | Deletes the selected profile |
| **Manage Profiles...** | `Ctrl+Shift+M` | `Cmd+Shift+M` | Lists the profiles, with **Rename...**, **Delete...**, **Export...** and **Import...** |
| **Import Profile...** | `Ctrl+I` | `Cmd+I` | Reads one profile from a `.toml` file; a name already in the list gets ` (2)`, ` (3)` and so on |
| **Export Profile...** | `Ctrl+Shift+E` | `Cmd+Shift+E` | Writes the selected profile to a `.toml` file |

![Manage Profiles with three profiles](images/guide/manage-profiles.png)

- The fields at quit return at the next start, saved to a profile or not.
- In QConvoy Receive, switching profiles stops the receiver, and asks first
  while files are arriving.
- In QConvoy Send, a profile without a key file asks for the key text when
  selected and keeps it in memory only.

### Export a command-line configuration

In QConvoy Send, **File > Export CLI Configuration...** (`Ctrl+E` (macOS:
`Cmd+E`)) writes the host, port, sessions and key file path as a
`qconvoy.toml` for `qconvoy send --config`. The key itself is not written.

## Send from a watched folder

`qconvoy send --watch <dir>` sends each file that appears in the folder and
deletes it after it lands.

**Caution:** A program writing into the watched folder must write each file
elsewhere on the same disk, or under a name starting with `.`, then rename it
into the folder. A file written in place can stay unchanged for 2 seconds
part way through and be sent incomplete.

1. Run the sender:

   ```sh
   qconvoy send --peer receiver.example.test --key-file send.key --watch outgoing
   ```

2. Rename each finished file into `outgoing`.

The sender handles the files in the folder as follows:

- A file is sent once its size and modification time are the same in two
  scans 2 seconds apart. Names starting with `.` are skipped.
- A file that changes after it was offered does not land; the sender retries
  it from the start until it stops changing.
- A landed file is deleted only while its size and modification time match
  the file sent; otherwise it stays and is skipped until it changes.
- When the delete fails, the next `send --watch` with the same outbox deletes
  the file without sending it again.

## Customize QConvoy

### Change preferences

| Setting | Where | Default | Effect |
|---|---|---|---|
| Theme | **View > Theme** | System | See [Change the theme](#change-the-theme) |
| Zoom | **View > Zoom In** (`Ctrl+=`), **Zoom Out** (`Ctrl+-`), **Reset Zoom** (`Ctrl+0`); macOS `Cmd` | 100% | 50% to 200%; not saved |
| Receive at Startup | **File** in QConvoy Receive; macOS also **QConvoy Receive > Preferences...** | Off | Starts the receiver when QConvoy Receive starts |
| Debug Log File | **Help** | Off | See [Write a debug log file](#write-a-debug-log-file) |
| Check for updates at startup, Release channel | **Help > Check for Updates...** | Off, Stable | See [Check for updates](#check-for-updates) |

### Change the theme

Select **View > Theme**, then **Light** (`Ctrl+Shift+1`), **Dark**
(`Ctrl+Shift+2`) or **System** (`Ctrl+Shift+3`); on macOS use `Cmd` in place
of `Ctrl`. **System** follows the operating system's light or dark setting
while the program runs. The theme applies at once.

On Windows, the file choosers follow the Windows app mode, not the QConvoy
theme.

![QConvoy Send in the Dark theme](images/guide/send-dark.png)

## Settings folder

### Find the settings folder

**Help > Open Settings Folder** (`Ctrl+Shift+J` (macOS: `Cmd+Shift+J`))
opens it, and **Help > About** shows its path and mode. QConvoy uses the
first mode that applies:

| Mode | When | Settings folder |
|---|---|---|
| Explicit | The program starts with `--settings <dir>` | `<dir>`; a relative path is taken from the working folder |
| Portable | `portable.txt` or `qconvoy.toml` is beside the program | The program's folder |
| Per-user | Otherwise | Windows `%APPDATA%\QConvoy`; Linux `$XDG_CONFIG_HOME/qconvoy`, by default `~/.config/qconvoy`; macOS `~/Library/Application Support/QConvoy` |

Two running copies of one program write the same files, and the last write
wins.

### Files in the settings folder

| File | Contents |
|---|---|
| `qconvoy-send.toml`, `qconvoy-receive.toml` | Each program's settings and the fields at the last quit |
| `qconvoy-send-profiles.toml`, `qconvoy-receive-profiles.toml` | Each program's profiles and the selected one |
| `qconvoy.toml` | The command line's configuration |
| `outbox/` | Files not yet confirmed, one folder per receiver, shared by QConvoy Send and `qconvoy send`. Back it up with the settings |
| `text/` | Text tab files waiting to send |
| `logs/` | Debug log files |
| `cache/shaders` | Linux, explicit and portable mode: the graphics driver's shader cache |

A settings or profiles file that cannot be read, is from another version or
is larger than 1 MiB is renamed to `<name>.invalid`. The defaults load and a
warning is logged. `qconvoy.toml` is the exception and stays in place: see
[Configuration file](#configuration-file).

QConvoy Receive keeps an **Allow from** list it cannot read in the field, where
you correct it. When a profile or the fields at the last quit hold a setting
QConvoy Receive does not know and no list, the field shows
`unknown-setting:<name>`. Enter the addresses, or clear the field to allow any
address.

### Move a portable installation

In explicit and portable mode, a path inside the settings folder is saved
relative to it, so the folder can be moved or copied as a whole. Other paths
are saved in full. **Export Profile...** and **Export CLI Configuration...**
always write full paths.

## Command line

### Command syntax

```text
qconvoy send [options] <file-or-folder>...
qconvoy send [options] --watch <dir>
qconvoy send [options] --save
qconvoy receive [options] --landing <dir>
qconvoy keygen <key-file>
qconvoy fingerprint [--key-file <file>]
qconvoy service install [options] [--key-file <file> | --generate-key | --new-key]
qconvoy service remove
qconvoy-send [--settings <dir>]
qconvoy-receive [--settings <dir>]
```

Options follow the command, in any order with its files, as `--opt value` or
`--opt=value`. `--` ends the options.

```sh
qconvoy keygen receive.key
qconvoy receive --landing /srv/in --key-file receive.key
qconvoy send --peer receiver.example.test --key-file send.key report.pdf photos/
```

### Options

| Option | Effect |
|---|---|
| `-h`, `--help` | Print usage and the installed path of this guide, and exit 0 |
| `-V`, `--version` | Print the version and exit 0 |
| `send --peer <host[:port]>` | Receiver address; port 7655 when none is given |
| `send --sessions <n>` | Files sent at once, 1 to 16; 2 by default |
| `send --retry-for <seconds>` | How long one file is retried without progress; 3600 by default |
| `send --outbox <dir>` | Folder for files not yet confirmed; `<settings>/outbox/<receiver>` by default |
| `send --watch <dir>` | Send from a watched folder instead of named files ([Send from a watched folder](#send-from-a-watched-folder)) |
| `<file-or-folder>` | Sent under its own name; a folder sends every file under it and skips symbolic links |
| `receive --listen <addr[:port]>` | Address to listen on; `0.0.0.0:7655` by default |
| `receive --landing <dir>` | Folder files land in |
| `receive --staging <dir>` | Folder for files while they arrive, on the landing folder's disk; `<landing>.staging` by default |
| `receive --max-file-size <bytes>` | Largest file accepted; 0, the default, for no limit |
| `receive --sessions <n>` | Connections received at once; 16 by default |
| `receive --allow <addr[/len]>` | Accept connections only from this IPv4 or IPv6 address or prefix; repeat it, or separate entries with commas. Any address by default; `::/0` allows any address over a saved list |
| `keygen <key-file>` | Write a new key file, readable by your account only |
| `fingerprint` | Print the key's fingerprint |
| `service install` | Install the receive service, or change the installed one ([Run the receive service](#run-the-receive-service)): `--port <n>` (7655 by default), `--landing <dir>`, `--allow <addr[/len]>`, `--key-file <file>`, `--generate-key` or `--new-key`, `--start`. With `--start`, exits 1 with the service's state and last error line when it is not running about 5 seconds later |
| `service remove` | Stop and remove the receive service; its settings, key and landing folder stay |
| `--settings <dir>` | Settings folder ([Find the settings folder](#find-the-settings-folder)); the only option of `qconvoy-send` and `qconvoy-receive` |
| `--config <file>` | Configuration file; `qconvoy.toml` in the settings folder by default |
| `--key-file <file>` | Key file |
| `--log <file>` | Also write the log to `<file>` at INFO |
| `--debug` | Log at DEBUG, to `logs/qconvoy-<pid>.log` in the settings folder unless `--log` is given |
| `--save` | `send` and `receive`: write the options given to the configuration file. `send --save` with no files and no `--watch` exits 0 after the write, without connecting |
| `--` | End of options; the remaining arguments are files |

- The key comes from `--key-file` or the configuration file, then the
  `QCONVOY_KEY` environment variable, then a prompt with echo off. It is
  never read from the command line.
- Without `--log` or `--debug`, only warnings and errors are logged, to
  standard error.
- `qconvoy send` prints a line for each file.
- `qconvoy receive` prints a line for each landed file and runs until it is
  stopped, for example with `Ctrl+C`. A stop finishes saving the file in
  progress.
- `service install` and `service remove` exit 2 with `--settings`, `--config`,
  `--log` or `--debug`: the service uses its own folders.
- `qconvoy service install --help`, `service remove --help` and `service run
  --help` print that command's help.

`qconvoy send`'s output lines and the exit statuses of every program are in
`docs/command-line.md` at `github.com/ajdailey/qconvoy`.

### Configuration file

Each setting has a command-line option, which wins when given:

| Section | Settings and their options |
|---|---|
| `[send]` | `peer` (`--peer`), `sessions` (`--sessions`), `retry_for_secs` (`--retry-for`), `key_file` (`--key-file`), `outbox_dir` (`--outbox`), `watch_dir` (`--watch`) |
| `[receive]` | `address` (`--listen`), `landing_dir` (`--landing`), `staging_dir` (`--staging`), `max_file_size` (`--max-file-size`), `sessions` (`--sessions`), `key_file` (`--key-file`), `allow` (`--allow`) |
| `[log]` | `file` (`--log`), `debug` (`--debug`) |

A relative path is taken from the settings folder with `--settings`, otherwise
from the program's folder. Only `--save` writes the file, and `service install`
the receive service's own file. Both keep every setting and not your comments.

```toml
[receive]
address = "0.0.0.0:7655"
landing_dir = "/srv/in"
key_file = "receive.key"
allow = ["192.0.2.10", "198.51.100.0/24"]
```

`allow` is a list, and `--allow` on the command line replaces it. `--allow
::/0` allows any address; `--allow` with an empty value or an entry that `allow`
does not accept exits 2.

An error in `qconvoy.toml` never changes or renames the file:

| Error | `qconvoy receive`, the receive service | `qconvoy send`, `qconvoy fingerprint` |
|---|---|---|
| The file cannot be read or is malformed | Exits 2 | Logs a warning and uses the defaults |
| An `allow` entry is not an address, or not a prefix with its first address, such as `192.0.2.0/24` | Exits 2 | Logs a warning and uses the other values |
| A section or setting has a name QConvoy does not know, such as `alow` | Exits 2 | Ignores it |

The message names the file and the error. Correct the file and start again.
Until then, `send --save` exits 1 and leaves the file unchanged. `service
install` exits 2 and changes nothing; for a new service, `--allow` replaces the
file.

## Logs and troubleshooting

### Show the log

**Help > Show Log** (`Ctrl+L` (macOS: `Cmd+L`)) shows the last 500 log lines
at INFO and above, with **Copy**, and clears the **New warning** marker.

### Write a debug log file

1. Select **Help > Debug Log File** (`Ctrl+Shift+L` (macOS: `Cmd+Shift+L`)).
2. Repeat the problem.
3. Select **Help > Open Log Folder** (`Ctrl+J` (macOS: `Cmd+J`)).

The log is `qconvoy-send-<pid>.log` or `qconvoy-receive-<pid>.log` in the
`logs` folder of the settings folder, at DEBUG. The setting is saved; select
the item again to turn it off. Each start deletes `qconvoy-*.log` files in
`logs` older than 7 days.

### Report an issue

**Note:** Report a security problem privately, as `SECURITY.md` in the
repository describes, not through **Report an Issue**.

1. Select **Help > About** (`Shift+F1`), then **Copy Details**. The details
   hold the version, the system and the settings folder, and no key.
2. Select **Help > Report an Issue** (`Ctrl+Shift+B` (macOS: `Cmd+Shift+B`)),
   which opens the project's issue page in your browser.
3. Paste the details into the report.

![About QConvoy Send](images/guide/about.png)

### Troubleshooting

| Problem | Action |
|---|---|
| **Details** reads `refused: the receiver holds a different key (AUTH_FAILED)` | The key files differ. Compare **Key fingerprint** on both sides and copy the receiver's key again |
| **Details** reads `refused: this computer's clock and the receiver's differ by more than 10 minutes (CLOCK_SKEW)` | The two clocks differ by more than 10 minutes. Set both from a time server and send again |
| A send reports `the receiver does not have enough disk space (INSUFFICIENT_SPACE)` | The receiver sets aside the space that files still arriving need. The sender tries again for one hour. Free space on the receiver's disk, or send the file again after the other files land |
| A row stays Connecting and the status message names a file | Another program holds the file open. Close that program; QConvoy Send retries |
| A row reads Outcome unknown | Remove the row, add the same file again and select **File > Send**. The receiver lands the file once; if it had already landed, **Details** reads `Landed as <name> (earlier)` |
| A sender cannot connect and the receiver's log reads `not admitted: the address is not in the allow list` | Add the address the log names to **Allow from**, or to `--allow` |
| Senders cannot connect to the receive service on Windows and its log reads `the firewall rule QConvoyReceive allows` with another port | The port in `qconvoy.toml` changed and the firewall rule did not. Run the `netsh` command from that log line as administrator |
| QConvoy Receive shows Failed at start | Read the status message. Check that the port is free, and that the staging folder is on the landing folder's disk |
| The receive service does not start, or stops soon after | Read the last lines of its log ([Run the receive service](#run-the-receive-service)), which name the cause. On Linux, an error in the service's `qconvoy.toml` can be in the journal only: run `journalctl -u qconvoy-receive`. Correct the cause, then run `sc start QConvoyReceive` (Windows, as administrator) or `sudo systemctl start qconvoy-receive` (Linux) |
| The receiver or the receive service fails to start on Windows with `os error 10013` | Windows reserves the port. Run `netsh interface ipv4 show excludedportrange protocol=tcp` and choose a port outside every listed range |
| **Help > User Guide** reports `The user guide is not installed` | The message names the missing `guide.html`; reinstall QConvoy |
| QConvoy Send or QConvoy Receive exits at start on Linux | GTK is older than 4.12; use the `qconvoy` command line |

### Known issues

| Platform | Problem | Action |
|---|---|---|
| Windows | The first time `qconvoy.exe` or QConvoy Receive listens on an address other than `127.0.0.1`, Windows Defender Firewall prompts for that program. Allowing it adds broad TCP and UDP inbound rules for the program. The receive service adds its own rule, `QConvoyReceive`, for its port only | QConvoy uses TCP only: in **Windows Defender Firewall with Advanced Security > Inbound Rules**, limit the TCP rules to the listening port and the senders' addresses and delete the UDP rules. A standard user needs an administrator to allow the prompt |
| macOS | `qconvoy`, QConvoy Send and QConvoy Receive started from a terminal app reach other computers on the local network only while that app has Local Network permission. Without it, a connection to a local address fails with `No route to host`, and the error names that setting | Allow the terminal app in **System Settings > Privacy & Security > Local Network** |
| Linux | Orca does not speak changes of the status message or the connection indicator | None |

## Uninstall QConvoy

| Install | Uninstall |
|---|---|
| Windows setup | In Windows Settings, open **Installed apps**, select **QConvoy** (all users) or **QConvoy (current user)**, then **Uninstall**. Each entry removes only its own install; the all-users entry also removes the receive service |
| `.deb` | `sudo apt remove qconvoy` |
| `.rpm` | `sudo dnf remove qconvoy` |
| Homebrew | `brew uninstall --zap --cask qconvoy` (or `qconvoy@beta`), which also removes the settings |
| Disk image | Delete QConvoy Send and QConvoy Receive from Applications |
| Portable copy | Delete its folder |

Removing a Linux package also removes the receive service. To remove the
package repository, delete `/etc/apt/sources.list.d/ajdailey.sources` and
`/etc/apt/keyrings/ajdailey-packages.asc`, or `/etc/yum.repos.d/ajdailey.repo`.

Uninstalling keeps the settings folder, and the receive service's settings,
key and landing folder. Installing the receive service again keeps that key,
so senders keep working, and the list of allowed senders. The port and landing
folder are the ones you give, or the defaults.

**Warning:** The landing folder holds the files you received. Copy the ones you
need before you delete it.

To remove every file QConvoy wrote, delete:

- the settings folder ([Find the settings folder](#find-the-settings-folder));
- the landing and staging folders;
- for the receive service, `C:\ProgramData\QConvoy` on Windows, or
  `/etc/qconvoy`, `/var/lib/qconvoy` and `/var/log/qconvoy` on Linux.

## Menus

Groups within a menu are separated by `;`. A cascade's items are in
parentheses.

| Menu | Items |
|---|---|
| File (QConvoy Send) | Add Files, Add Folder, Queue Text; Send, Test Connection, Cancel; Show Key, Enter Key; Save Profile, Save Profile As, Rename Profile, Delete Profile, Manage Profiles; Import Profile, Export Profile, Export CLI Configuration; Quit |
| File (QConvoy Receive) | Receive, Stop; Generate Key, Export Key, Receive at Startup; Save Profile, Save Profile As, Rename Profile, Delete Profile, Manage Profiles; Import Profile, Export Profile; Quit |
| Edit (QConvoy Send) | Cut, Copy, Paste, Select All; Remove Selected, Delete; Move Up, Move Down, Move to Top, Move to Bottom; Copy Details, Show in Folder |
| Edit (QConvoy Receive) | Cut, Copy, Paste, Select All; Show in Folder, Copy Path, Remove from Log |
| View | Theme (Light, Dark, System); Zoom In, Zoom Out, Reset Zoom; Command Palette |
| Help | User Guide, Keyboard Shortcuts, Command-Line Options; Show Log, Debug Log File, Open Log Folder, Open Settings Folder; Report an Issue, Check for Updates; About |
| Application menu (macOS) | About, Preferences (QConvoy Receive), Hide, Hide Others, Show All, Quit. File holds no Quit and Help no About |

![Keyboard Shortcuts](images/guide/shortcuts.png)
