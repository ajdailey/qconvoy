# packaging testing

Tests of the [packaging](README.md) scripts, and the CI checks of each
target's packages.

`scripts/nsis-files-test.py`, which `scripts/check.sh` runs, runs
`scripts/nsis-files.py` on a mock stage and checks `QCONVOY_INSTALL_FILES`, a
`File` per file under its folder; `QCONVOY_UNINSTALL_FILES`, a `Delete
/REBOOTOK` per file then an `RMDir /REBOOTOK` per folder, deepest first;
`QCONVOY_FIND_HELD`, one call per file by relative path; `QCONVOY_OWNED_NAME`,
one `${If}` per top-level entry; and `$` written `$$` and `"` written `$\"`. The
install, uninstall and held-file lists must name the same files, or the gate
fails with "the setup's uninstall list does not match its install list".

## Package upgrade

`scripts/package-upgrade.sh [TAG]` (default `v0.1.0-rc1`) upgrades the
receive service from that release's x86_64 `.deb` in Ubuntu 24.04 and `.rpm`
in Fedora 44, each a privileged container running systemd, to the
`dist/` packages `scripts/package.sh linux-x86_64` wrote. It needs Docker and
`gh`, and CI does not run it. Before the upgrade it runs `qconvoy service
install --generate-key --start`, lands a file and kills a 2 GiB send after
2 s; after it, it checks that the upgrade exits 0, `qconvoy.toml`,
`receive.key` and `sender.key` are unchanged, the service is the same process
(`prerm.sh` acts only on removal and there is no other package script), and
`qconvoy --version` prints the new version. It then restarts the service,
which must be running 5 s later, and sends a new file, which must land. It
prints the staging folder before the upgrade and after the restart, and the
outcome of resending the killed file.

## CI bundle check

The CI `bundle` job downloads `qconvoy-archives` and checks the target's
files on its own runner, with `EXPECT_SIGNED` true on a push to `main` or a
`v*` tag:

| Script | Checks |
|---|---|
| `check-linux-packages.sh` | Linux, on a runner of the target's architecture. The portable archive holds `portable.txt` and its three programs run (`run-programs.sh`); as root its `qconvoy service install --generate-key --start` writes the unit with `ExecStart` at a root-owned copy in `/usr/local/bin`, `receive.key` is qconvoy 0600, a file sent over loopback with `sender.key` lands, a stop exits 0 with the log ending in a clean stop, and `service remove` deletes the copy and the unit and keeps the key. Installs the `.deb` with `apt`: version `<version with ~>-1`, the three `/usr/bin` links to `/opt/qconvoy`, `package.txt` holding `apt`, no `portable.txt` or `qconvoy.toml`, `guide.html`; for each desktop entry `desktop-file-validate`, `Name`, `StartupWMClass`, `Icon`, no `StartupNotify`, and every icon size. Runs the programs through `/usr/bin`; the packaged unit is not enabled, and `service install` on it writes no unit of its own and passes the same loopback and stop round. Removes the package with the service running and checks the files are gone, the service stopped and `/etc/qconvoy` kept. Then, in `fedora:44` pinned by digest: `dnf install` of the `.rpm`, `rpm -V`, `package.txt` holding `yum`, `qconvoy --version`, no `portable.txt`, `dnf remove` |
| `run-programs.sh` | `qconvoy --version` prints a version, and `qconvoy-send` and `qconvoy-receive` each still run 5 s after starting with a fresh settings directory (under `xvfb-run` on Linux), which shows that their libraries resolve on the runner |
| `check-dmg.sh` | macOS. `hdiutil verify`, then `hdiutil attach -readonly -nobrowse`: the volume is named `QConvoy`, is `hfs` and passes `fsck_hfs -n`, and holds only `QConvoy Send.app`, `QConvoy Receive.app`, `Applications`, a link to `/Applications`, and `.VolumeIcon.icns`, identical to `QConvoy Send.app`'s `qconvoy.icns`; Finder flags (`xattr -px com.apple.FinderInfo`) `0x4000` (invisible) on `.VolumeIcon.icns` and `0x0400` (custom icon) on the root folder. Each bundle's `CFBundleName`, `CFBundleIdentifier`, `CFBundleExecutable` and `NSLocalNetworkUsageDescription`, its `guide.html`, and `codesign --verify --deep --strict`. Runs both programs from the volume, then `QConvoy Send.app/Contents/MacOS/qconvoy --version` directly and through a symlink, as the casks link it |
| `check-notarized.sh` | macOS, on a push to `main` or a `v*` tag; other runs print the skip reason. Each bundle: `codesign --verify --deep --strict`, authority a Developer ID Application certificate of team `66629G7K4U`, the hardened runtime, `spctl -a -vv -t exec` with source `Notarized Developer ID`, `xcrun stapler validate`; the disk image: `codesign --verify --strict`, `spctl -a -vv -t open --context context:primary-signature` with the same source, `xcrun stapler validate`; the `qconvoy` CLI in `QConvoy Send.app`: the same team and the hardened runtime. The log shows codesign's `TeamIdentifier`, `Timestamp` and `CodeDirectory` lines only and spctl without its `origin=` line |
| `check-signatures.ps1` | Windows. The setup, each `.exe` in the portable zip, and each `.exe` of a silent per-user install, `uninstall.exe` included: on a push to `main` or a `v*` tag Valid, signed by the certificate profile's subject ([Signing setup](../docs/ci.md#signing-setup)), with an RFC 3161 timestamp; otherwise `NotSigned` |
| `installer-screenshots.ps1` | Windows. Walks the setup's pages by window message (all-users install with the desktop shortcuts ticked and Run QConvoy Send left checked, its uninstaller, a portable install, then `/MACHINE /ELEVATED /SERVICE`, which must open on the folder page with Back disabled, show the service page, show the fingerprint and the sender key's folder on the finish page, and leave `QConvoyReceive` running, which its silent uninstall removes) and saves each with `PrintWindow` to `installer-screenshots\`, uploaded as `installer-screenshots-<target>`. After each install an `explorer.exe` must have started `qconvoy-send.exe` with the shell's token elevation, and QConvoy Send is then stopped; the all-users walk must write both common desktop shortcuts and its uninstaller remove them. Every page must show a bitmap, and every visible bitmap control must have `SS_CENTERIMAGE`; the log gives each control's size and the window DPI. A held-file or running-QConvoy box gets Retry, up to 10 times; a page that does not settle logs the setup's windows and saves each as `diag-*.png` |
| `check-installer.ps1` | Windows. The setup's bitmaps and manifest, install, upgrade and uninstall in each scope, the refusals and their exit codes, a portable install and the portable zip ([below](#check-installerps1)) |
| `check-service.ps1` | Windows. Silent `/USER /SERVICE` exits 2 and installs nothing; the portable zip's `qconvoy.exe` refuses `service install`. Silent `/MACHINE /SERVICE /PORT= /LANDING=` (a folder with a space) registers `QConvoyReceive` as `NT SERVICE\QConvoyReceive`, auto start, running; `receive.key` has a protected DACL of Administrators and the service only; the firewall rule is inbound, allow, scoped to the service and the port. A file sent over loopback with `sender.key` lands. Setup over the install keeps a stopped service stopped and starts a running one again. Stop ends the process with exit code 0, the log showing `SERVICE_CONTROL_STOP` and ending in a clean stop. The uninstaller removes the service and the rule and keeps the settings. A missing `/KEYFILE=` exits 2; `/KEYFILE=` installs that key, by fingerprint, without `sender.key`. A file as `/LANDING=` exits 6 with `qconvoy`'s message and registers nothing; with the port in use, setup exits 6 naming the service installed but not running, with its state and the bind error, and the service stays registered |

### check-installer.ps1

- Art and manifest: 7-Zip extracts one `welcome-<scale>.bmp` and one
  `header-<scale>.bmp` per scale from the setup, at the sizes `InstallerArt`
  renders. The setup and each installed `uninstall.exe` request `asInvoker`.
- Each scope, `/MACHINE` then `/USER`: the three programs and the notices, the
  Installed apps entry with its scope's key and DisplayName, both Start menu
  shortcuts and their targets, no desktop shortcut, `package.txt` or
  `portable.txt`, no QConvoy process from the folder after setup exits, a
  `.cmd` that ShellExecute still runs, and `qconvoy.exe --version`. An install
  over it with `/DESKTOP /WINGET` writes the shortcuts to that scope's desktop
  only, writes `package.txt` and keeps the per-user settings.
- Path: each scope's install appends its folder to that scope's `Path` and
  changes nothing else in the value or its type, an install over it keeps one
  entry, and the uninstall restores the value exactly. A user `Path` of 60
  `%SystemRoot%` entries, past NSIS's 1024-character string, keeps every entry
  and the `REG_EXPAND_SZ` type through install and uninstall.
- Running QConvoy: with `qconvoy-send.exe` started from the folder, `setup /S`
  with the scope's switch and `uninstall.exe /S _?=<folder>` each exit 7 with
  the message on standard error and leave the folder's files, the entry and
  the shortcuts unchanged.
- Held file: with `LICENSE` held open, both exit 8 the same way.
- Uninstall: `uninstall.exe /S _?=<folder>` exits 0 and leaves only
  `uninstall.exe`; the shortcuts, `package.txt` and the entry are gone, the
  settings stay, and a `.cmd` still runs.
- Side by side: both scopes installed give two entries, QConvoy and QConvoy
  (current user), and each uninstaller removes only its own folder and key.
- Standard user: installs for itself at medium integrity, unelevated;
  `/S /USER` with the caller's profile variables exits 3 and `/S /MACHINE`
  exits 5, each with its message.
- Portable, `/PORTABLE /DESKTOP /WINGET`: a one-line `portable.txt` and nothing
  else of setup's own, no registry entry, shortcut or `package.txt`, and
  `qconvoy.exe --version` runs; an install over it keeps `portable.txt` and
  `qconvoy.toml`.
- Refusals: exit 2 for a regular install into a folder holding `portable.txt`
  or `qconvoy.toml`, for a portable copy under Program Files or into a folder
  holding `uninstall.exe`.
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
