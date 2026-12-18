# Installing

Install detail behind the commands in the [README](../README.md#installing):
each download, the Windows setup, silent setup and its exit codes, the
receive service, the Homebrew trust and switching package repositories.

## Downloads

| Download | Installs |
|---|---|
| `.deb` (Debian, Ubuntu), `.rpm` (Fedora, RHEL) | `/opt/qconvoy` with the three programs, `/usr/bin` links to them, desktop entries for QConvoy Send and QConvoy Receive with their icons at every size, and the receive service's systemd unit, not enabled. Recommends GTK 4.12 or later (`libgtk-4-1`, `gtk4`), which the desktop programs need; the command line runs without it. Removing the package removes them and keeps the settings in `~/.config/qconvoy` |
| `-setup.exe`, for all users | `C:\Program Files\QConvoy`, or another folder under Program Files; Windows asks for administrator approval when Next leaves the type page |
| `-setup.exe`, for me only | `%LOCALAPPDATA%\Programs\QConvoy` |
| `-setup.exe`, portable | A folder you choose and can write to, outside Program Files and Windows, with `portable.txt`, so the settings stay in that folder. Nothing is registered with Windows; delete the folder to remove it |
| `-portable.zip` (Windows), `-portable.tar.gz` (Linux) | `qconvoy/` with the three programs and `portable.txt`; extract it anywhere. Extracting a newer version over it keeps the settings |
| `.dmg` (macOS) | Open it and drag `QConvoy Send.app` and `QConvoy Receive.app` onto the `Applications` link beside them. The `qconvoy` command line is `QConvoy Send.app/Contents/MacOS/qconvoy`; link it into a folder on your path to run it by name. Delete the apps from `/Applications` to remove them; the settings stay in `~/Library/Application Support/QConvoy` |

## Windows setup

- The all-users and current-user installs add Start menu shortcuts for
  QConvoy Send and QConvoy Receive, an Installed apps entry, and desktop
  shortcuts when chosen on the finish page; they register no file type and no
  Explorer menu entry. Installed apps lists an all-users install as QConvoy
  and a current-user install as QConvoy (current user).
- A regular install adds its folder to the `Path` of its scope (the user's,
  or the system's for all users), so `qconvoy` runs from a new command
  prompt. It refuses a folder holding `portable.txt` or `qconvoy.toml`.
- Uninstalling removes the shortcuts, the entry and the `Path` entry, and
  keeps the settings in `%APPDATA%\QConvoy`.
- Running setup again upgrades in place, release candidates included; over a
  portable folder it keeps `portable.txt` and the settings.
- Setup starts without administrator rights, and per-user and portable
  installs never ask for them. The finish page starts QConvoy Send as the
  signed-in user, without administrator rights.

How setup works is in [Windows setup](../packaging/docs/windows-setup.md).

## Silent setup

Silent setup takes `/S` and these switches:

| Switch | Effect |
|---|---|
| `/MACHINE`, `/USER`, `/PORTABLE` | Install type. `/MACHINE` needs an elevated caller, such as an administrator command prompt, and a folder under Program Files |
| `/DESKTOP` | Desktop shortcuts; ignored for portable |
| `/WINGET` | Writes the `package.txt` marker that points Check for Updates at WinGet; ignored for portable |
| `/D=<folder>` | Install folder; last and unquoted |

`/S` alone installs for the current user, or upgrades the all-users install
when the caller is elevated and one exists. Silent setup never starts a
program. `"<folder>\uninstall.exe" /S` uninstalls silently, with the same
rule for an all-users install.

Silent setup and the silent uninstaller exit with a status and the reason on
standard error, without a UAC prompt:

| Exit | Cause |
|---|---|
| 2 | The folder, including an all-users folder outside Program Files or an existing all-users install outside it; a bad service switch ([Receive service](#receive-service)) |
| 3 | Current user only: Windows gives the account no `%LOCALAPPDATA%` |
| 4 | Uninstall only: a file stayed held for the 10 s delete retry; the uninstaller and its Installed apps entry stay, so run it again once the program holding the file has closed |
| 5 | `/MACHINE` from a caller that is not elevated |
| 6 | The service install failed, or the service did not keep running after its start; the files are installed |
| 7 | `qconvoy.exe`, `qconvoy-send.exe` or `qconvoy-receive.exe` runs from the folder; nothing changed |
| 8 | Another program holds open a file setup or the uninstaller would change; nothing changed |

`uninstall.exe` returns 4, 7 or 8 only when run as
`"<folder>\uninstall.exe" /S _?=<folder>`.

## Receive service

The receive service runs the receiver from startup with no user signed in.
`qconvoy service install` sets it up; its options, folders and refusals are in
[Receive service](command-line.md#receive-service).

On Linux, after the `.deb` or `.rpm`, or from the extracted `.tar.gz`:

```sh
sudo qconvoy service install --generate-key --start
```

It prints the key's fingerprint; copy `/etc/qconvoy/sender.key` to the
senders. A program that reads a landing folder outside `/var/lib/qconvoy`
must skip the hidden `.qconvoy-staging` folder in it. Removing the package
removes the service and keeps `/etc/qconvoy` and `/var/lib/qconvoy`.

On Windows the all-users setup has an optional Receive service component,
unchecked:

- Its page takes the port, the landing folder, a new key or a key file to
  import, and Start the service now. The finish page shows the fingerprint,
  where `sender.key` is, and the old fingerprint when setup replaced an
  existing service key.
- For the current user the component is greyed with "Requires an install for
  all users": a service running a `qconvoy.exe` that the user can replace
  would run that user's code with the service's rights.
- Silent setup takes `/SERVICE` with `/MACHINE`, plus `/PORT=<n>`,
  `/LANDING=<folder>` and `/KEYFILE=<file>`; without `/KEYFILE=` it generates
  a key. It starts the service. A silent `/SERVICE` for the current user or
  portable, a bad `/PORT=` or a `/KEYFILE=` file that does not exist exits 2.
- A setup over an install with the service keeps the service's settings,
  stopping it while the files change and starting it again when it was
  running. Every uninstall runs `qconvoy service remove`.

Without administrator rights, QConvoy Receive's File > Receive at Startup
starts the receiver at sign-in instead. Windows Defender Firewall prompts the
first time it listens on an address other than loopback, and a standard user
needs an administrator to allow it once
([Known issues](user-guide.md#known-issues)).

## Package repository

Each testing file is saved under the release file's local name, so running
one command replaces the other's repository. After a switch back to
releases, an installed release candidate stays until the next release
upgrades it. To remove the repository, remove `qconvoy`, then delete
`/etc/apt/sources.list.d/ajdailey.sources` and
`/etc/apt/keyrings/ajdailey-packages.asc`, or `/etc/yum.repos.d/ajdailey.repo`.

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

Homebrew 7 loads a cask from a tap outside Homebrew only once it is trusted:
`brew install --cask` with the full name trusts that one cask, and `brew trust
ajdailey/tap` trusts every cask in the tap. Each cask installs `QConvoy
Send.app` and `QConvoy Receive.app` from the release's disk image and links
the `qconvoy` command line inside `QConvoy Send.app` onto the path. The two
casks conflict, and `brew uninstall --zap --cask qconvoy` (or `qconvoy@beta`)
removes the apps, the link and their settings.

## Package versions

Package versions replace `-` with `~`, so `0.1.0-rc1` is `0.1.0~rc1` and sorts
before `0.1.0`. A `continuous` build is `<next version>~dev+<commit>`
(`0.1.1~dev+efcb5f4`), which sorts after `0.1.0` and before `0.1.1~rc1`.
