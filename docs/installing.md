# Installing

Installed files, updating the receive service of an archive copy, silent
Windows setup and its exit statuses, the receive service during setup, the
package repository, Homebrew and package versions.
The install steps for each platform are in the user guide's
[Install QConvoy](user-guide.md#install-qconvoy).

## Installed files

| Download | Installs |
|---|---|
| `-setup.exe`, for all users | `C:\Program Files\QConvoy`, or another folder under Program Files |
| `-setup.exe`, for me only | `%LOCALAPPDATA%\Programs\QConvoy` |
| `-setup.exe`, portable | A folder you choose and can write to, outside Program Files and Windows, with `portable.txt` |
| `-portable.zip` (Windows), `-portable.tar.gz` (Linux) | A `qconvoy` folder with the three programs and `portable.txt` |
| `.deb` (Debian, Ubuntu), `.rpm` (Fedora, RHEL) | `/opt/qconvoy` with the three programs; links in `/usr/bin`; QConvoy Send and QConvoy Receive in the applications menu; the receive service's systemd unit, not enabled |
| `.dmg` (macOS) | `QConvoy Send.app` and `QConvoy Receive.app`; the `qconvoy` command line is `QConvoy Send.app/Contents/MacOS/qconvoy` |

- The `.deb` and `.rpm` recommend GTK 4.12 or later (`libgtk-4-1`, `gtk4`),
  which QConvoy Send and QConvoy Receive need. The command line runs without
  it.
- Removing a package, uninstalling, or deleting the macOS apps keeps the
  settings: `%APPDATA%\QConvoy` (Windows), `~/.config/qconvoy` (Linux),
  `~/Library/Application Support/QConvoy` (macOS). `brew uninstall --zap`
  deletes them.

### Update the receive service on Linux

With a `.deb` or `.rpm`, a package upgrade does not restart the receive service.
A running service stays on the old version until you restart it:

```sh
sudo systemctl restart qconvoy-receive
```

### Update the receive service of an archive copy

On Linux without a `.deb` or `.rpm`, the receive service runs its own copy of
`qconvoy`, which a newer archive does not replace. To update it:

1. Extract the newer `-portable.tar.gz` archive.
2. In its `qconvoy` folder, run:

   ```sh
   sudo ./qconvoy service install
   ```

The command prints the old and new version, updates the service's unit file,
keeps the settings and key, and restarts the service if it was running. If a
step fails, the old program and settings are put back. An older `qconvoy`
replaces a newer copy in the same way.

## Windows setup

- Setup starts without administrator rights. An install for you only or a
  portable copy never asks for them; an install for all users asks when
  **Next** leaves the **Installation Type** page.
- An install for all users or for you only adds Start menu shortcuts for
  QConvoy Send and QConvoy Receive, an Installed apps entry, desktop
  shortcuts when **Create desktop shortcuts** is selected, and its folder to
  the `Path` of its scope (the user's, or the system's for all users).
- Installed apps lists an install for all users as QConvoy and one for you
  only as QConvoy (current user).
- A regular install refuses a folder holding `portable.txt` or
  `qconvoy.toml`, and a folder with a `;` or `%` in its path, which Windows
  cannot use in `Path`. An install that is already in such a folder can be
  upgraded and uninstalled.
- Running setup again upgrades in place, release candidates included. Over a
  portable folder it keeps `portable.txt` and the settings.
- **Run QConvoy Send** on the last page starts it as the signed-in user,
  without administrator rights.
- Uninstalling removes the shortcuts, the Installed apps entry, the `Path`
  entry and the receive service, and keeps the settings.

## Silent install

Run setup with `/S` and these switches:

| Switch | Effect |
|---|---|
| `/MACHINE`, `/USER`, `/PORTABLE` | Install type. `/MACHINE` needs an elevated caller, such as an administrator command prompt, and a folder under Program Files |
| `/DESKTOP` | Desktop shortcuts; ignored for portable |
| `/D=<folder>` | Install folder; last on the command line and unquoted |
| `/SERVICE` | With `/MACHINE`: install and start the receive service, or change the installed one with the switches below. A switch you leave out keeps the installed value. An installed service that is stopped stays stopped |
| `/PORT=<n>` | The service's port; 7655 by default for a new service |
| `/LANDING=<folder>` | The service's landing folder; `C:\ProgramData\QConvoy\landing` by default for a new service |
| `/KEYFILE=<file>` | Import this key for the service. Without it, setup keeps the key in `C:\ProgramData\QConvoy\receive.key`, or generates one when there is none |
| `/ALLOW=<addresses>` | With `/SERVICE`: accept connections only from these addresses and prefixes, separated by commas. Without it, setup keeps the list (`allow`) in `C:\ProgramData\QConvoy\qconvoy.toml`, and a new service without one accepts any address that has the key |

Setup refuses a switch it does not know, and a value on a switch that takes
none, such as `/SERVICE=0`. It then installs nothing. To install without the
receive service, leave out `/SERVICE`.

`/D=` must be the last switch: setup reads the rest of the line as the
folder. Setup refuses a folder with a `/` or in quotation marks. Write it with
`\` and without quotation marks, also when it holds a space:
`/D=C:\Program Files\QConvoy`.

Put a value that holds a space in double quotation marks, for example
`/LANDING="D:\mock folder"`.

`/S` alone installs for the current user, or upgrades the all-users install
when the caller is elevated and one exists. Silent setup never starts a
program.

From an administrator command prompt, `/USER` and `/PORTABLE` install for the
account the prompt runs as, and setup continues without administrator rights.
The folder must be one that account can write without them. Setup keeps its
administrator rights where Windows gives the account no limited ones: with User
Account Control off, as the built-in Administrator account, or in a scheduled
task that runs with the highest privileges and a stored password.

Example, an all-users install with the receive service, from an
administrator command prompt:

```bat
qconvoy-0.1.1-windows-x86_64-setup.exe /S /MACHINE /SERVICE /PORT=7655 /LANDING=D:\inbound /ALLOW=192.0.2.10,198.51.100.0/24
```

### Silent uninstall

Run `"<folder>\uninstall.exe" /S`:

- An all-users install: from an administrator command prompt.
- A current-user install: from the account that installed it. Started from an
  administrator command prompt, the uninstaller continues without
  administrator rights. If another administrator's account uninstalls it, the
  files are removed, but the account that installed QConvoy keeps its entry in
  Installed apps and in `Path`, and the uninstaller says so. To clear them,
  install QConvoy in the same folder from that account, then uninstall it.

The uninstaller exits when the uninstall ends. After exit 0 the files and the
Installed apps entry are removed, and `uninstall.exe` and the folder are
deleted right after the uninstaller exits.

If a policy blocks the command prompt, the uninstaller leaves its folder with
`uninstall.exe` in it, and its message names the folder. Delete the folder.

### Exit statuses

Silent setup and the silent uninstaller exit with a status and write the
reason to standard error, without a UAC prompt:

| Exit | Cause | Action |
|---|---|---|
| 2 | An all-users folder outside Program Files, or an existing all-users install outside it | Correct the folder |
| 2 | An all-users or current-user folder with a `;` or `%` in its path. Nothing changed | Choose a folder without them |
| 2 | A current-user or portable folder that the account cannot write without administrator rights | Choose a folder the account can write |
| 2 | An unknown switch, a switch without its value, a value on a switch that takes none, a switch after `/D=`, a `/D=` folder in quotation marks, or a value with a space and no quotation marks. Nothing changed | Correct the switch the message names |
| 2 | A bad service switch: `/SERVICE` for the current user or portable, a bad `/PORT=`, a `/KEYFILE=` file that does not exist, or an `/ALLOW=` that is empty or without `/SERVICE` | Correct the switches |
| 2 | Uninstall only: the command line is too long. Nothing changed | Shorten it to the length the message names |
| 2 | Uninstall only: `uninstall-worker.exe` is missing from the folder | Run setup again into the folder, then the uninstaller |
| 2 | Setup or the uninstaller could not continue without administrator rights | Run it without administrator rights, from the account that uses QConvoy |
| 3 | Current user only: Windows gives the account no `%LOCALAPPDATA%` | Install for all users or portable |
| 2 | Setup could not remove QConvoy from the other folder that it is installed in. Nothing was installed in the new folder | Uninstall QConvoy, then run setup again |
| 4 | Setup moved QConvoy and its receive service to another folder, but could not remove all of the old folder. QConvoy works from the new folder | Close the program that uses a file in the old folder, then delete that folder |
| 4 | A file stayed held for the 10 s delete retry of the uninstaller, or of the uninstaller that setup runs for an install in another folder. The uninstaller and its Installed apps entry stay | Close the program holding the file and run the uninstaller or setup again |
| 5 | `/MACHINE`, or the uninstall of an all-users install, from a caller that is not elevated | Run from an administrator command prompt |
| 6 | The service install or change failed, for example because of a wrong address in `/ALLOW=`, or a new service did not keep running after its start. The files are installed. After a failed change, an installed service keeps its old settings. When you change no setting of an installed service and it stays as it was, setup exits 0 and writes the reason | Read the reason on standard error and correct the service switches |
| 6 | Setup could not move the receive service to another folder, for example because of an unknown setting in its `qconvoy.toml`. QConvoy and the service stay in the old folder, and the service keeps running if it was | Correct what the message names, then run setup again |
| 7 | `qconvoy.exe`, `qconvoy-send.exe` or `qconvoy-receive.exe` runs from the folder. Nothing changed, and the receive service keeps running if it was | Close every QConvoy window and command, and run setup again |
| 8 | Another program holds open a file setup or the uninstaller would change. Nothing changed, and the receive service keeps running if it was | Close that program and run setup again |

## Receive service during setup

The receive service runs the receiver from startup with no one signed in. The
user guide's [Run the receive service](user-guide.md#run-the-receive-service)
installs it on Windows and Linux, and
[Receive service](command-line.md#receive-service) lists its options, folders
and refusals.

- Windows setup for all users has an optional **Receive service** component,
  not selected by default. The user guide's
  [Install on Windows](user-guide.md#install-on-windows) describes its page
  and the key choices.
- For the current user the component is unavailable and reads "Receive
  service (requires an install for all users)": a service running a
  `qconvoy.exe` the user can replace would run that user's code with the
  service's rights.
- A setup over an install with the service also updates the service: it sets the
  permissions of the service's folder and finishes a service installation that
  was interrupted. If that fails, setup says why, and the service stays as it
  was.
- If the interrupted installation has no key yet, setup generates one on the
  service's page or with `/SERVICE`. A silent setup without `/SERVICE` leaves
  the service unfinished and names the command that finishes it.
- It keeps the service's settings, unless you edit them on its page, give
  `/SERVICE` with other switches or give `/ALLOW=`. The page has no field for
  the allowed addresses. A port or landing folder that setup cannot show is
  empty on the page. Leave the field empty to keep the setting.
- It stops the service while the files change and starts it again when it was running,
  also when setup stops with an error or you cancel it. If the service cannot
  start again, setup says so.
- A stopped service stays stopped. If a silent setup changes its settings, it
  writes the command that starts the service to standard error and exits 0.
- Setup into another folder moves the service too, with or without `/SERVICE`.
  The service keeps all its settings, its key, its firewall rule and its startup
  type. If setup cannot move the service, QConvoy stays in the old folder.
- If a move is interrupted, for example by a power loss, run setup again. It
  completes the move, or updates QConvoy in the old folder if the service had not
  moved yet. If both folders are there afterward, delete the one that QConvoy does
  not use.
- If the service runs from another folder than the one you install into, setup names
  that folder and does not update the service. To update it, run setup for that
  folder.
- Without administrator rights, QConvoy Receive's **File > Receive at
  Startup** starts the receiver at sign-in instead.

## Package repository

The commands that add the repository and switch between releases and release
candidates are in the user guide's
[Install on Linux from the package repository](user-guide.md#install-on-linux-from-the-package-repository).
[Uninstall QConvoy](user-guide.md#uninstall-qconvoy) lists the files to delete
to remove it.

## Homebrew

The install commands are in the user guide's
[Install on macOS](user-guide.md#install-on-macos).

Homebrew 7 loads a cask from a tap outside Homebrew only once it is trusted.
`brew install --cask` with the full name trusts that one cask; `brew trust
ajdailey/tap` trusts every cask in the tap.

## Package versions

Package versions replace `-` with `~`, so `0.1.0-rc1` is `0.1.0~rc1` and sorts
before `0.1.0`. A `continuous` build is `<next version>~dev+<commit>`, for
example `0.1.1~dev+efcb5f4`, which sorts after `0.1.0` and before
`0.1.1~rc1`.
