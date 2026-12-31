# packaging testing

Tests of the [packaging](README.md) scripts, and the CI checks of each
target's packages.

`scripts/nsis-files-test.py`, which `scripts/check.sh` runs, runs
`scripts/nsis-files.py` on a mock stage and checks each list it writes:

| List | Expected |
|---|---|
| `QCONVOY_INSTALL_FILES` | a `File` per file under its folder |
| `QCONVOY_UNINSTALL_FILES` | one call per file by installed path, then an `RMDir` per folder, deepest first |
| `QCONVOY_EACH_FILE` | one call per file by relative path |
| `QCONVOY_OWNED_NAME` | one `${If}` per top-level entry |

It also checks that `$` is written `$$` and `"` written `$\"`. The install,
uninstall and per-file lists must name the same files, or the gate fails with
"the setup's uninstall list does not match its install list".

## Package upgrade

`scripts/package-upgrade.sh [TAG]` (default `v0.1.0`) upgrades the
receive service from that release's x86_64 `.deb` in Ubuntu 24.04 and `.rpm`
in Fedora 44, each a privileged container running systemd, to the `dist/`
packages `scripts/package.sh linux-x86_64` wrote. It needs Docker and `gh`;
CI does not run it.

- Before the upgrade: `qconvoy service install --generate-key --start`, a
  file landed, and a 2 GiB send killed after 2 s.
- After it: the upgrade exits 0; `qconvoy.toml`, `receive.key` and
  `sender.key` are unchanged; the service is the same process (`prerm.sh`
  acts only on removal); `qconvoy --version` prints the new version.
- Then the service is restarted and must be running 5 s later, and a new file
  must land. The run prints the staging folder before the upgrade and after
  the restart, and the outcome of resending the killed file.

## CI bundle check

The CI `bundle` job downloads `qconvoy-archives` and checks the target's
files on its own runner, with `EXPECT_SIGNED` true on a push to `main` or a
`v*` tag:

| Script | Runner | Checks |
|---|---|---|
| `check-linux-packages.sh` | Linux, the target's architecture | The portable archive, the `.deb` and the `.rpm`, each with the receive service ([below](#check-linux-packagessh)) |
| `run-programs.sh` | Linux, macOS, from `check-linux-packages.sh` and `check-dmg.sh` | `qconvoy --version` prints a version; `qconvoy-send` and `qconvoy-receive` still run 5 s after start with a fresh settings directory (`xvfb-run` on Linux), so their libraries resolve |
| `check-dmg.sh` | macOS | The disk image's volume, its bundles, and both programs run from it ([below](#check-dmgsh)) |
| `check-notarized.sh` | macOS | On a push to `main` or a `v*` tag, the Developer ID signature, notarization and staple ([below](#check-notarizedsh)); other runs print the skip reason |
| `check-signatures.ps1` | Windows | The setup, each `.exe` in the portable zip and of a silent per-user install, `uninstall.exe` and `uninstall-worker.exe` included: Valid, signed by the certificate profile's subject ([Signing setup](../docs/ci.md#signing-setup)) with an RFC 3161 timestamp when `EXPECT_SIGNED`, else `NotSigned`. FileDescription "QConvoy <version> Setup" for the setup, "QConvoy <version> Uninstall" for both uninstaller files |
| `check-version-info.ps1` | Windows | Each program in the portable zip: company and product `QConvoy`, its description and original file name, the copyright, and the workspace version as file and product version |
| `installer-screenshots.ps1` | Windows | Walks and screenshots the setup's pages ([below](#installer-screenshotsps1)), uploaded as `installer-screenshots-<target>` |
| `check-installer.ps1` | Windows | The setup's bitmaps and manifest, install, upgrade and uninstall in each scope, the refusals and their exit codes, a portable install and the portable zip ([below](#check-installerps1)) |
| `check-service.ps1` | Windows | The Receive service component of the setup ([below](#check-serviceps1)) |

### check-linux-packages.sh

- Portable archive: holds `portable.txt` and its three programs run
  (`run-programs.sh`). As root, `qconvoy service install --generate-key
  --start` writes the unit with `ExecStart` at a root-owned copy in
  `/usr/local/bin`, and `receive.key` is qconvoy 0600. After the service
  round, `service remove` deletes the copy and the unit and keeps the key,
  and a second `service install --generate-key` keeps that key in
  `receive.key` and `sender.key`, checked by fingerprint. A reinstall without
  `--allow` keeps the `allow` list of `qconvoy.toml` and says so.
- Service round, run on the archive's install and again on the package's: a
  file sent over loopback with `sender.key` lands, and a stop exits 0 with
  the log ending in a clean stop.
- `.deb`, installed with `apt`: version `<version with ~>-1`, the three
  `/usr/bin` links to `/opt/qconvoy`, `package.txt` holding `apt`, no
  `portable.txt` or `qconvoy.toml`, `guide.html`. For each desktop entry
  `desktop-file-validate`, `Name`, `StartupWMClass`, `Icon`, no
  `StartupNotify`, and every icon size. The programs run through
  `/usr/bin`. The packaged unit is not enabled, and `service install` on it
  writes no unit of its own.
- Removal with the service running: the files are gone, the service stopped,
  `/etc/qconvoy` kept.
- `.rpm`, in `fedora:44` pinned by digest: `dnf install`, `rpm -V`,
  `package.txt` holding `yum`, `qconvoy --version`, no `portable.txt`, `dnf
  remove`.

### check-dmg.sh

- `hdiutil verify`, then `hdiutil attach -readonly -nobrowse`: the volume is
  named `QConvoy`, is `hfs` and passes `fsck_hfs -n`.
- It holds only `QConvoy Send.app`, `QConvoy Receive.app`, `Applications` (a
  link to `/Applications`) and `.VolumeIcon.icns`, identical to `QConvoy
  Send.app`'s `qconvoy.icns`.
- Finder flags (`xattr -px com.apple.FinderInfo`): `0x4000` (invisible) on
  `.VolumeIcon.icns` and `0x0400` (custom icon) on the root folder.
- Each bundle's `CFBundleName`, `CFBundleIdentifier`, `CFBundleExecutable`,
  `NSLocalNetworkUsageDescription` and `guide.html`, and `codesign --verify
  --deep --strict`.
- Both programs run from the volume, and `QConvoy
  Send.app/Contents/MacOS/qconvoy --version` runs directly and through a
  symlink, as the casks link it.

### check-notarized.sh

- Each bundle: `codesign --verify --deep --strict`, authority a Developer ID
  Application certificate of team `66629G7K4U`, the hardened runtime, `spctl
  -a -vv -t exec` with source `Notarized Developer ID`, `xcrun stapler
  validate`.
- The disk image: `codesign --verify --strict`, `spctl -a -vv -t open
  --context context:primary-signature` with the same source, `xcrun stapler
  validate`.
- The `qconvoy` CLI in `QConvoy Send.app`: the same team and the hardened
  runtime.
- The log shows only codesign's `TeamIdentifier`, `Timestamp` and
  `CodeDirectory` lines, and spctl without its `origin=` line.

### installer-screenshots.ps1

The script walks the setup's pages by window message and saves each with
`PrintWindow` to `installer-screenshots\`:

- The walks: an all-users install with the desktop shortcuts ticked and Run
  QConvoy Send left checked, its uninstaller, a portable install, then
  `/MACHINE /ELEVATED /SERVICE`.
- The `/SERVICE` walk must open on the folder page with Back disabled, show
  the service page, show the fingerprint and the sender key's folder on the
  finish page, and leave `QConvoyReceive` running; its silent uninstall
  removes it.
- After each install an `explorer.exe` must have started `qconvoy-send.exe`
  with the shell's token elevation; QConvoy Send is then stopped.
- The all-users walk must write both common desktop shortcuts, and its
  uninstaller remove them. After the uninstaller walk, a bounded poll must
  see `%TEMP%` and Program Files without a temporary copy the walk added
  (`temp-copies.ps1`, below).
- Every page must show a bitmap, and every visible bitmap control must have
  `SS_CENTERIMAGE`; the log gives each control's size and the window DPI.
- A held-file or running-QConvoy box gets Retry, up to 10 times. A page that
  does not settle logs the setup's windows and saves each as `diag-*.png`.

### check-installer.ps1

It checks the art and the manifest, then dot-sources the other cases in this
order, each against no installed QConvoy:

| File | Cases |
|---|---|
| `installer-helpers.ps1` | None: the functions the cases share |
| `installer-scopes.ps1` | Each scope, Path, side by side, running and held-file refusals |
| `installer-uninstall.ps1` | Inherited handles, undeletable files, the uninstaller not in place |
| `installer-elevated.ps1` | Elevated setup and uninstall beside `rename-copies.ps1` |
| `installer-outside-program-files.ps1` | All-users installs outside Program Files |
| `installer-standard-user.ps1` | A standard user |
| `installer-split-token.ps1` | An administrator account with a split token |
| `installer-portable.ps1` | Portable installs, their refusals, the portable zip |

- Art and manifest: 7-Zip extracts one `welcome-<scale>.bmp` and one
  `header-<scale>.bmp` per scale from the setup, at the sizes `InstallerArt`
  renders. The setup and each installed `uninstall.exe` and
  `uninstall-worker.exe` request `asInvoker`.
- Each scope, `/MACHINE` then `/USER`: the three programs, the notices and
  both uninstaller files, the Installed apps entry with its scope's key and DisplayName, both Start menu
  shortcuts and their targets, no desktop shortcut, `package.txt` or
  `portable.txt`, no QConvoy process from the folder after setup exits, a
  `.cmd` that ShellExecute still runs, and `qconvoy.exe --version`. An install
  over it with `/DESKTOP` writes the shortcuts to that scope's desktop only
  and keeps the per-user settings.
- Path: each scope's install appends its folder to that scope's `Path` and
  changes nothing else in the value or its type, an install over it keeps one
  entry, and the uninstall restores the value exactly. A user `Path` of 60
  `%SystemRoot%` entries, past NSIS's 1024-character string, keeps every entry
  and the `REG_EXPAND_SZ` type through install and uninstall.
- Running QConvoy: with `qconvoy-send.exe` started from the folder, `setup /S`
  with the scope's switch and `uninstall.exe /S _?=<folder>` each exit 7 with
  the message on standard error and leave the files, the entry and the
  shortcuts unchanged.
- Held file: with `LICENSE` held open, both exit 8 the same way.
- Uninstall: `uninstall.exe /S _?=<folder>` exits 0 and leaves only
  `uninstall.exe`; the shortcuts and the entry are gone, the
  settings stay, and a `.cmd` still runs. A failed uninstall logs the
  processes Restart Manager reports holding each file left.
- Temporary copy (`temp-copies.ps1`): after each uninstaller run of the
  cases here, and each setup refusal, a bounded poll of up to 120 s must
  see no `~nsu*` or `ns*.tmp` entry in `%TEMP%` or Program Files, no
  `uninstall-worker.exe` one folder down in `%TEMP%`, and no `PendingFileRenameOperations` entry naming one,
  other than those listed before the run. The not-in-place exit 0 case
  and the interactive uninstall failed this at `043331c`: the `/FINISH` run
  kept its copy in `%TEMP%`, and NSIS queued it for deletion at restart.
  Every case failed it on `windows-11-arm` at `21a7194`: NSIS's exit
  clean-up left `$PLUGINSDIR` with its plugin DLLs and queued it.
- Side by side: both scopes installed give two entries, QConvoy and QConvoy
  (current user), and each uninstaller removes only its own folder and key.
- Inherited handles: setup `/S /USER` and then
  `uninstall.exe /S _?=<folder>` run under the debugger API
  (`child-handles.cs`), holding an inheritable marker file handle. Each
  program they start (PowerShell, `qconvoy.exe service remove`) must hold,
  at its process-creation event, at most one disk-file handle, its output
  file `run.out`, and no handle of a type other than File (a console
  reference is a File handle without a path). The temporary
  `uninstall-worker.exe` that `uninstall.exe` starts, and on arm64 the
  `EndPlugins` PowerShell, hold no disk-file handle. A process counts as
  exited at its exit debug event or once its process handle is signaled:
  at `4453b7a` on `windows-11-arm`, a process that exited as another
  started (setup or `uninstall.exe` starting the `EndPlugins` PowerShell)
  at times got no exit debug event, and the run hit its 300 s bound. The
  handle count comes from the snapshot's length: for a process with no
  handle, Windows writes no count, and a count read from the buffer listed
  `duplicate error 6` entries.
- File left: deny ACEs for Everyone on deleting `LICENSE` and on deleting
  entries of the folder. The held-file check counts only a sharing violation
  and passes; every delete of `LICENSE` fails. The per-user uninstaller exits
  `$leftFilesExit` (4) after the 10 s retry naming `LICENSE` on standard
  error, leaves `LICENSE`, `uninstall.exe`, `uninstall-worker.exe` and the
  entry, and queues no
  `PendingFileRenameOperations` entry for `LICENSE`. With the ACEs
  removed, a second uninstall exits 0 and removes the entry. A mapped view
  does not serve as the holder: Windows deletes a mapped file (measured on
  `windows-2025`).
- `uninstall.exe` left: the same deny ACEs on `uninstall.exe`, and the
  uninstaller run not in place, as Installed apps runs it. It exits 4 naming
  `uninstall.exe` on standard error, leaves only `uninstall.exe`,
  `uninstall-worker.exe` and the entry, and queues no
  `PendingFileRenameOperations` entry for `uninstall.exe`; with the ACEs
  removed, the kept uninstaller removes the rest.
- Not in place: with `qconvoy-send.exe` running, `uninstall.exe /S` exits 7
  with its message and changes neither the files nor the entry, where NSIS's
  own uninstaller exits 0 and removes nothing. After the program stops,
  it exits 0 with the entry gone, and a bounded poll sees the folder
  removed with no `PendingFileRenameOperations` entry for `uninstall.exe`.
- Elevated setup and uninstall: `/S /MACHINE`, then `uninstall.exe /S`, each
  run beside `rename-copies.ps1`, which `limited-user.cs` starts as the same user
  without administrator rights (a LUA token at medium integrity).
  - That process tries, until the run has ended, to rename every
    `ns*.tmp` folder in `%TEMP%` and Program Files and to write
    `uninstall-worker.exe` into it. No try may succeed, and it must have
    tried a folder in Program Files in each run and each folder in which the
    check saw the uninstaller's copy.
  - Both exit 0 and leave no temporary entry.
  - Setup and the uninstall run with `COR_ENABLE_PROFILING` and a missing
    `COR_PROFILER_PATH`. No `.NET Runtime` event may name that profiler; a
    PowerShell started directly before and after must log one.
- Split token (`installer-split-token.ps1`): an administrator account signs in
  and the `RunAs` verb gives it the elevated half of its token
  (`TokenElevationTypeFull`, checked). The runner's own account has none.
  - A mock `qconvoy.exe` in a current-user install, which the uninstaller
    starts, and a mock `uninstall.exe` in one that setup replaces each log
    that they run without administrator rights.
  - The uninstall exits 0, or 8 with its message with `LICENSE` held open.
  - The mock `qconvoy.exe` of an all-users install logs administrator rights.
- Standard user: installs for itself at medium integrity, unelevated;
  `/S /USER` with the caller's profile variables exits 3 and `/S /MACHINE`
  exits 5, each with its message.
- Portable, `/PORTABLE /DESKTOP`: a one-line `portable.txt` and nothing
  else of setup's own, no registry entry, shortcut or `package.txt`, and
  `qconvoy.exe --version` runs; an install over it keeps `portable.txt` and
  `qconvoy.toml`.
- Refusals: exit 2 for a regular install into a folder holding `portable.txt`
  or `qconvoy.toml`, and for a portable copy under Program Files or into a
  folder holding `uninstall.exe`.
- Outside Program Files (`Assert-OutsideProgramFiles`): `/S /MACHINE /D=` a
  temp folder, `Program Files\..\<name>`, `Program Files2\QConvoy` and the
  Program Files root each exit `$outsideProgramFilesExit` (2) with the reason
  on standard error, and write no folder, Installed apps key or system `Path`
  entry; the log names setup's `$PROGRAMFILES64`, which must equal
  `%ProgramFiles%`. A mock all-users install outside Program Files blocks
  `/S /MACHINE` with and without `/D=`, with the "installed for all users"
  reason, and stays as it was.
- Portable zip: unpacks to `qconvoy\` with the programs and `portable.txt`,
  and `qconvoy.exe --version` runs.

### check-service.ps1

- Refusals: silent `/USER /SERVICE` exits 2 and installs nothing; the
  portable zip's `qconvoy.exe` refuses `service install`.
- Install: silent `/MACHINE /SERVICE /PORT= /LANDING=` (a folder with a
  space) registers `QConvoyReceive` as `NT SERVICE\QConvoyReceive`, auto
  start, running. `receive.key` has a protected DACL of Administrators and
  the service only. The firewall rule is inbound, allow, scoped to the
  service and the port. A file sent over loopback with `sender.key` lands.
- Upgrade: setup over the install keeps a stopped service stopped and starts
  a running one again.
- Stop: the process ends with exit code 0, the log showing
  `SERVICE_CONTROL_STOP` and ending in a clean stop.
- Uninstall removes the service and the rule and keeps the settings. A
  silent reinstall with `/SERVICE` keeps the key: `receive.key` and
  `sender.key` match its fingerprint. It keeps the `allow` list of
  `qconvoy.toml`; a kept file with an unknown setting exits 6 with a message
  naming the file and registers nothing.
- Keys: a missing `/KEYFILE=` exits 2; `/KEYFILE=` over the kept key writes
  that key to `receive.key` and `sender.key`, checked by fingerprint.
- Failures: a file as `/LANDING=` exits 6 with `qconvoy`'s message and
  registers nothing. With the port in use, setup exits 6 naming the service
  installed but not running, with its state and the bind error, and the
  service stays registered.
