# Installing

Installed files, silent Windows setup and its exit statuses, the receive
service during setup, the package repository, Homebrew and package versions.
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
- While `portable.txt` is in the folder, QConvoy keeps its settings, logs and
  outbox there. Extracting a newer archive over the folder keeps them.
- Removing a package, uninstalling, or deleting the macOS apps keeps the
  settings: `%APPDATA%\QConvoy` (Windows), `~/.config/qconvoy` (Linux),
  `~/Library/Application Support/QConvoy` (macOS).

## Windows setup

- Setup starts without administrator rights. An install for you only or a
  portable copy never asks for them; an install for all users asks when
  **Next** leaves the **Installation Type** page.
- An install for all users or for you only adds Start menu shortcuts for
  QConvoy Send and QConvoy Receive, an Installed apps entry, desktop
  shortcuts when **Create desktop shortcuts** is selected, and its folder to
  the `Path` of its scope (the user's, or the system's for all users). It
  registers no file type and no Explorer menu entry.
- Installed apps lists an install for all users as QConvoy and one for you
  only as QConvoy (current user).
- A regular install refuses a folder holding `portable.txt` or
  `qconvoy.toml`.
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
| `/SERVICE` | With `/MACHINE`: install and start the receive service |
| `/PORT=<n>` | The service's port; 7655 by default |
| `/LANDING=<folder>` | The service's landing folder; `C:\ProgramData\QConvoy\landing` by default |
| `/KEYFILE=<file>` | Import this key for the service. Without it, setup keeps the key in `C:\ProgramData\QConvoy\receive.key`, or generates one when there is none. It also keeps the list of allowed senders (`allow`) in `qconvoy.toml` there |

`/S` alone installs for the current user, or upgrades the all-users install
when the caller is elevated and one exists. Silent setup never starts a
program.

Example, an all-users install with the receive service, from an
administrator command prompt:

```bat
qconvoy-0.1.1-windows-x86_64-setup.exe /S /MACHINE /SERVICE /PORT=7655 /LANDING=D:\inbound
```

### Silent uninstall

Run `"<folder>\uninstall.exe" /S`:

- An all-users install: from an administrator command prompt.
- A current-user install: from the account that installed it. Started from an
  administrator command prompt, the uninstaller continues without
  administrator rights.

The uninstaller exits when the uninstall ends. After exit 0 the files and the
Installed apps entry are removed, and `uninstall.exe` and the folder are
deleted right after the uninstaller exits.

### Exit statuses

Silent setup and the silent uninstaller exit with a status and write the
reason to standard error, without a UAC prompt:

| Exit | Cause | Action |
|---|---|---|
| 2 | The folder is not usable: an all-users folder outside Program Files, or an existing all-users install outside it | Correct the folder |
| 2 | A bad service switch: `/SERVICE` for the current user or portable, a bad `/PORT=`, or a `/KEYFILE=` file that does not exist | Correct the switches |
| 2 | Uninstall only: `uninstall-worker.exe` is missing from the folder | Run setup again into the folder, then the uninstaller |
| 2 | Uninstall only: the uninstaller could not continue without administrator rights | Run the uninstaller from the account that installed QConvoy, without administrator rights |
| 3 | Current user only: Windows gives the account no `%LOCALAPPDATA%` | Install for all users or portable |
| 4 | Uninstall only: a file stayed held for the 10 s delete retry. The uninstaller and its Installed apps entry stay | Close the program holding the file and run the uninstaller again |
| 5 | `/MACHINE`, or the uninstall of an all-users install, from a caller that is not elevated | Run from an administrator command prompt |
| 6 | The service install failed, or the service did not keep running after its start. The files are installed | Read the reason on standard error and correct the service switches |
| 7 | `qconvoy.exe`, `qconvoy-send.exe` or `qconvoy-receive.exe` runs from the folder. Nothing changed | Close every QConvoy window and command, and run setup again |
| 8 | Another program holds open a file setup or the uninstaller would change. Nothing changed | Close that program and run setup again |

## Receive service during setup

The receive service runs the receiver from startup with no one signed in. The
user guide's [Run the receive service](user-guide.md#run-the-receive-service)
installs it on Windows and Linux, and
[Receive service](command-line.md#receive-service) lists its options, folders
and refusals.

- Windows setup for all users has an optional **Receive service** component,
  not selected by default. Its page takes the port, the landing folder, the
  key, and **Start the service now**. For the key, **Use the existing key**
  is selected when an earlier service left one in `C:\ProgramData\QConvoy`;
  **Generate a new key** replaces it, and **Import a key file** installs the
  key in that file.
- The last page shows the key's fingerprint, where `sender.key` is, and the
  old fingerprint when a generated or imported key replaced an existing
  service key.
- For the current user the component is unavailable and reads "Receive
  service (requires an install for all users)": a service running a
  `qconvoy.exe` the user can replace would run that user's code with the
  service's rights.
- A setup over an install with the service keeps the service's settings. It
  stops the service while the files change and starts it again when it was
  running.
- Without administrator rights, QConvoy Receive's **File > Receive at
  Startup** starts the receiver at sign-in instead.

## Package repository

The repository's release and testing files are saved under the same local
name, so the install commands for one replace the other. After a switch back
to releases, an installed release candidate stays until the next release
upgrades it.

To remove the repository, remove `qconvoy`, then delete:

- Debian and Ubuntu: `/etc/apt/sources.list.d/ajdailey.sources` and
  `/etc/apt/keyrings/ajdailey-packages.asc`.
- Fedora and RHEL: `/etc/yum.repos.d/ajdailey.repo`.

## Homebrew

Releases:

```sh
brew tap ajdailey/tap && brew trust ajdailey/tap
brew install --cask ajdailey/tap/qconvoy
```

Release candidates and releases:

```sh
brew tap ajdailey/tap && brew trust ajdailey/tap
brew install --cask ajdailey/tap/qconvoy@beta
```

- Homebrew 7 loads a cask from a tap outside Homebrew only once it is
  trusted. `brew install --cask` with the full name trusts that one cask;
  `brew trust ajdailey/tap` trusts every cask in the tap.
- Each cask installs `QConvoy Send.app` and `QConvoy Receive.app` from the
  release's disk image and links the `qconvoy` command line onto the path.
- The two casks conflict.
- `brew uninstall --zap --cask qconvoy` (or `qconvoy@beta`) removes the apps,
  the link and the settings.

## Package versions

Package versions replace `-` with `~`, so `0.1.0-rc1` is `0.1.0~rc1` and sorts
before `0.1.0`. A `continuous` build is `<next version>~dev+<commit>`, for
example `0.1.1~dev+efcb5f4`, which sorts after `0.1.0` and before
`0.1.1~rc1`.
