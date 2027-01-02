# packaging testing

Tests of the [packaging](README.md) scripts, and the CI checks of each
target's packages.

`scripts/nsis-files-test.py`, which `scripts/check.sh` runs, runs
`scripts/nsis-files.py` on a mock stage and checks each list it writes and its
escaping. The install, uninstall and per-file lists must name the same files,
or the gate fails with "the setup's uninstall list does not match its install
list".

## Package upgrade

`scripts/package-upgrade.sh [TAG]` (default `v0.1.0`) upgrades the
receive service from that release's x86_64 `.deb` in Ubuntu 24.04 and `.rpm`
in Fedora 44, each a privileged container running systemd, to the `dist/`
packages `scripts/package.sh linux-x86_64` wrote. It needs Docker and `gh`;
CI does not run it.

The upgrade must exit 0 and keep `qconvoy.toml`, both key files and the running
service process. After a restart the service must run and a new file must land.
The run also prints the outcome of resending a file whose send was killed before
the upgrade.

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
| `check-version-info.ps1` | Windows | The three programs in the portable zip, the setup, `uninstall.exe` and `uninstall-worker.exe`: company and product `QConvoy`, the description and original file name, the copyright, and the version in the package names as file and product version |
| `installer-screenshots.ps1` | Windows | Walks and screenshots the setup's pages ([below](#installer-screenshotsps1)), uploaded as `installer-screenshots-<target>` |
| `check-installer.ps1` | Windows | The setup's bitmaps and manifest, install, upgrade and uninstall in each scope, the refusals and their exit codes, a portable install and the portable zip ([below](#check-installerps1)) |
| `check-service.ps1` | Windows | The Receive service component of the setup ([below](#check-serviceps1)) |
| `check-service-change.ps1`, `check-service-change.sh` | Windows; Linux, from `check-linux-packages.sh` | Changes to an installed receive service ([below](#check-service-changeps1-and-check-service-changesh)) |
| `check-service-folder.ps1` | Windows | The receive service's folder made by a standard user and its permissions, a landing folder below a junction, a second command at the same time, installs and changes that are ended early, also with release 0.1.0 installed into the same folder since then, and the service of release 0.1.0 upgraded and changed |
| `check-service-files.ps1` | Windows | Which settings, key and landing folder the service commands use ([below](#check-service-filesps1)) |
| `check-service-refused.ps1` | Windows | The receive service after a setup or an uninstall that refuses or is canceled ([below](#check-service-refusedps1)) |
| `check-service-upgrade.ps1` | Windows | The receive service after a setup that changes no service value ([below](#check-service-upgradeps1)) |
| `check-service-move.ps1` | Windows | The receive service after setup into another folder ([below](#check-service-moveps1)) |
| `check-service-update.sh` | Linux, from `check-linux-packages.sh` | Updates of an earlier release's receive service ([below](#check-service-updatesh)) |
| `setup-pages.ps1` | Windows | None: finds and presses the buttons of setup's pages, for `installer-split-token.ps1`, `check-service-refused.ps1`, `check-service-upgrade.ps1` and `check-service-move.ps1` |
| `progress-bar.ps1` | Windows | None: reads the progress bar of setup, for `installer-screenshots.ps1` and `check-service-move.ps1` |
| `service-helpers.ps1`, `service-helpers.sh` | Windows; Linux | None: the functions the service checks share |

### check-linux-packages.sh

- Portable archive: the programs run, and as root `qconvoy service install`
  copies the binary to `/usr/local/bin`. `service remove` keeps the key; a
  reinstall keeps the key and the `allow` list.
- Service round, on the archive's install and on the package's: a file sent
  over loopback with `sender.key` lands, and a stop exits 0.
- `.deb`, installed with `apt`: version, links, package marker, desktop
  entries, icons, and `service install` on the packaged unit. Removal with the
  service running stops it, removes the files and keeps `/etc/qconvoy`.
  Another `qconvoy` cannot change the package's service.
- `.rpm`, in `fedora:44` pinned by digest: install, `rpm -V`, package marker,
  version and removal.

### check-dmg.sh

- The volume's name, file system, contents and Finder icon flags.
- Each bundle's `Info.plist` values, `guide.html` and `codesign --verify
  --deep --strict`.
- Both programs run from the volume, and the `qconvoy` CLI in
  `QConvoy Send.app` runs directly and through a symlink, as the casks link it.

### check-notarized.sh

- Each bundle and the disk image: a Developer ID signature of team
  `66629G7K4U`, Gatekeeper's source `Notarized Developer ID` and the staple;
  the hardened runtime for each bundle.
- The `qconvoy` CLI in `QConvoy Send.app`: the same team and the hardened
  runtime.
- The log must show only codesign's `TeamIdentifier`, `Timestamp` and
  `CodeDirectory` lines, and spctl without its `origin=` line.

### installer-screenshots.ps1

The script walks the setup's pages by window message and saves each with
`PrintWindow` to `installer-screenshots\`:

- The walks: an all-users install and its uninstaller, a portable install,
  `/MACHINE /ELEVATED /SERVICE`, then `/MACHINE /ELEVATED` twice over that
  service.
- The `/SERVICE` walk must open on the folder page, show the fingerprint on the
  finish page and leave `QConvoyReceive` running.
- Over the service, its page must show the installed port and landing folder.
  Unedited it must leave `qconvoy.toml` as it was; a new port is all the second
  walk may change.
- QConvoy Send started from the finish page must run with the shell's token
  elevation.
- The uninstaller must remove the desktop shortcuts and leave no temporary
  copy.
- Setup's progress bar must be full when its page is complete, in every walk of
  setup.
- Every page must show a bitmap at its own size.
- A page that does not settle logs the setup's windows and saves each as
  `diag-*.png`.

### check-installer.ps1

It checks the art and the manifest, then dot-sources the other cases in this
order, each against no installed QConvoy:

| File | Cases |
|---|---|
| `installer-helpers.ps1` | None: the functions the cases share |
| `installer-switches.ps1` | The switches setup refuses and takes |
| `installer-scopes.ps1` | Each scope, Path, side by side, running and held-file refusals |
| `installer-path.ps1` | User `Path` values, one that is no text, the environment broadcast |
| `installer-uninstall.ps1` | Inherited handles, undeletable files, the uninstaller not in place |
| `installer-recheck.ps1` | A file held for a moment, also during a move to another folder |
| `installer-short-names.ps1` | Folders given by their 8.3 name |
| `installer-length.ps1` | An install folder of 200 characters, and the longest command line of `uninstall.exe` |
| `installer-elevated.ps1` | Elevated setup and uninstall beside `rename-copies.ps1` |
| `installer-no-folder.ps1` | An elevated setup and `uninstall.exe` that cannot create a folder in Program Files |
| `installer-cleanup.ps1` | The folders `cmd.exe` deletes after setup and the uninstaller exit, and an uninstall when it cannot start |
| `installer-environment.ps1` | The programs setup and the uninstall start, and their environment |
| `installer-outside-program-files.ps1` | All-users installs outside Program Files |
| `installer-standard-user.ps1` | A standard user |
| `installer-split-token.ps1` | An administrator account with a split token |
| `installer-output.ps1` | What the start without administrator rights writes, run by `installer-split-token.ps1` with its account |
| `installer-current-user.ps1` | Elevated setup for the current user and portable, run by `installer-split-token.ps1` with its account |
| `installer-portable.ps1` | Portable installs, their refusals, the portable zip |
| `installer-release.ps1` | Upgrades from and back to release 0.1.0 |
| `installer-folder-name.ps1` | Folders with a `;` or `%`, with an install of release 0.1.0 in them |

What they prove:

| Case | Proves |
|---|---|
| Art and manifest | One bitmap per scale at the sizes `InstallerArt` renders; the setup and both uninstaller files request `asInvoker` |
| Switches | An unknown switch, a stray word, a missing value, a value on a switch that takes none, a misplaced `/D=`, a switch after `/D=` and a `/D=` folder in quotation marks exit 2 with the name and install nothing, in a message box without `/S`; every spelling of a known one works |
| Release 0.1.0 | Its setup and this one replace each other's install in both scopes, running the other's uninstaller, and the Installed apps command uninstalls |
| Each scope | The files, entry, shortcuts and package marker of `/MACHINE` and `/USER`; an install over it keeps the settings; `/DESKTOP` writes to that scope's desktop only |
| Path | Install adds one entry and uninstall restores the value and its type exactly, for a `Path` past NSIS's 1024 characters too; every other entry stays, unexpanded; a value that is no text stays, with a message |
| Environment broadcast | Another program gets `WM_SETTINGCHANGE`; 20 windows that do not answer do not hold setup for 5 s each |
| Running QConvoy, held file | Setup and `uninstall.exe` exit 7 and 8 with the message, no sooner than after 5 s, and change nothing. With a file held for about 2 s they succeed; a QConvoy started while they wait is found |
| Move to another folder | Setup deletes the old folder, also with its `uninstall.exe` held until 2 s after it ended |
| Uninstall | Exit 0 removes the files, shortcuts and entry and keeps the settings |
| Temporary copy | No run, a refusal included, leaves a temporary folder or a delete queued for restart (`temp-copies.ps1`) |
| 8.3 names | In both scopes, an uninstall started by the folder's 8.3 name, or with it after `_?=`, removes the entry, the `Path` entry and the shortcuts; setup writes the long name for a `/D=` that is or is below an 8.3 name, and handles an entry with an 8.3 name, as 0.1.0 wrote it, as the same install. With a split token such an uninstall gives up administrator rights as for the long name, and a standard user's of an all-users install exits 5. Skipped with a line in the log where the volume makes no 8.3 names |
| `;` or `%` in a folder | Setup exits 2 in both scopes and writes nothing, also for a new folder below an 8.3 name that hides the character. An install of 0.1.0 there is upgraded, moved and uninstalled, and its `Path` entry is added once and removed whole. A portable copy is made |
| Command line length | `uninstall.exe` exits 2 for one character more than the message names, changes nothing, and uninstalls with exactly as many; a `/S` after the cut still counts. Setup upgrades and moves an install in a folder of 200 characters |
| Side by side | Both scopes give two entries, and each uninstaller removes only its own |
| Inherited handles | A program setup or `uninstall.exe` starts holds no handle but its output file (`child-handles.cs`, under the debugger API) |
| File left, `uninstall.exe` left | With a deny ACE on the file, the uninstaller exits 4, keeps itself and its entry, queues no delete, and finishes once the ACE is gone |
| Not in place | `uninstall.exe` returns the real exit code: 7 with QConvoy Send running, then 0 with the folder removed |
| Elevated setup and uninstall | A process of the same user without administrator rights (`rename-copies.ps1`) can neither rename a temporary folder nor write into it |
| No folder | With a deny ACE on Program Files (`folder-access.cs`), setup and `uninstall.exe` exit 2 with their message and load plugin DLLs from System32 alone; with one on System32 too, they load none |
| Clean-up | With PowerShell blocked, another `COMSPEC`, `PATHEXT`, `Path` and `SystemRoot`, and `AutoRun` and the other Command Processor values set, setup and the uninstall exit 0, every folder goes within 60 s, and no window of a program that the script started, directly or not, shows. Folders with `!`, `^`, `&` and brackets in their names go too, as the install folder and as `%TEMP%` |
| `cmd.exe` blocked | Blocked, or switched off by the `DisableCMD` policy: the uninstall deletes its copy and names the `uninstall.exe` that stays |
| Programs started | Setup and the uninstall start no PowerShell, and exactly the `cmd.exe` and `qconvoy.exe` runs expected on their architecture; `cmd.exe` by full path and with its switches, both with the system's Windows folders. The landing folder and the shortcuts are in the system's folders too. With a variable for every text in the `cmd.exe` command lines that `cmd.exe` could take for a name, every folder goes. A program that writes its command line and environment to a file runs in place of each, and a start by another program of the host does not count |
| Split token | A program in a current-user install, a replaced one included, runs without administrator rights; an all-users one runs with them. The elevated setup that the type page starts gets `/ALLOW=` whole |
| Elevated setup for the current user | The account, not Administrators, owns every file, shortcut and the registry key, for a silent run and the pages; a folder only administrators can write exits 2; exit code 8 and its message come through; a setup file only administrators can read installs; a scheduled task with a stored password, whose token is not split, installs with administrator rights; the `Path` changed is that of the account setup runs as; a quoted `/D=` exits 2 before setup starts again |
| Output without administrator rights | What the second start of setup or `uninstall.exe` writes reaches the elevated caller once, on the same stream, through pipes and on a console, with the exit code. The second start holds two pipes and no other handle, and is not attached to the caller's console. The first start ends, and keeps the exit code, when the second writes nothing, more than the limit or control characters, or leaves a program running that holds the pipe |
| Uninstall by another administrator | It removes the files, exits 0, changes no `Path` and names the entries that stay, on standard error and on its finish page, but not with `_?=`; the account that installed clears them with an install without `/D=` and an uninstall, also after an install with `/D=`; the uninstalling account's own install elsewhere keeps its entry and shortcuts, and its own uninstall says nothing, also when started by its short name |
| Standard user | Installs for itself unelevated; `/USER` with another user's profile variables exits 3 and `/MACHINE` exits 5 |
| Portable | `/PORTABLE` writes no registry entry or shortcut, and an install over it keeps `portable.txt` and `qconvoy.toml` |
| Refusals | Exit 2 for a regular install into a portable folder, and for a portable copy under Program Files or into a regular install |
| Outside Program Files | `/MACHINE` with `/D=` a temp folder, a `..` path, `Program Files2` or the root exits 2 and writes nothing; an existing all-users install outside Program Files blocks setup and stays |
| Portable zip | Unpacks to `qconvoy\` with `portable.txt`, and its programs run |

- The inherited-handles case counts a process as exited at its exit debug event
  or once its handle is signaled, since a process can exit without that event.
- Do not use a mapped view to make a file undeletable: Windows deletes a mapped
  file.
- The split-token case signs in an administrator account of its own: the
  runner's account has no split token.

### check-service.ps1

- Refusals: `/USER /SERVICE` exits 2 and installs nothing; so does a switch that
  is empty, too long or holds a quotation mark. The portable zip's
  `qconvoy.exe` refuses `service install`.
- Install: `QConvoyReceive` runs as `NT SERVICE\QConvoyReceive`, `receive.key`
  is readable by Administrators and the service only, the firewall rule is
  scoped to the service and the port, and a file sent with `sender.key` lands.
- Upgrade: setup over the install keeps a stopped service stopped and starts
  a running one again.
- Stop: the process exits 0 with a clean stop in the log.
- Unknown setting in `qconvoy.toml`: the service stops with error 1610 after
  two restarts, its log names the setting, the file is unchanged and the
  newest event does not name a missing file. The service runs again on the
  corrected file.
- Malformed `qconvoy.toml`: the service stops, and `qconvoy.log` names the file
  and the line.
- Uninstall removes the service and the rule and keeps the settings. A
  reinstall keeps the key and the `allow` list; a kept `qconvoy.toml` with an
  unknown setting exits 6 and registers nothing.
- Keys: a missing `/KEYFILE=` exits 2; one over the kept key replaces
  `receive.key` and `sender.key`.
- `/ALLOW=`: a new service gets the list, prefixes and a repeated or quoted
  switch included; an address `qconvoy` refuses exits 6 and registers nothing.
- Failures: a file as `/LANDING=` exits 6 and registers nothing; a port in use
  exits 6 with exit code 1 in the message and leaves the service registered,
  not running.

### check-service-change.ps1 and check-service-change.sh

Each installs a service, changes it with `qconvoy service install`, and
removes it. The Linux script runs once with the portable archive's `qconvoy`
and once with the package's.

- The port, the allow list, the landing folder and the key change one at a
  time. Every other setting stays, and a file sent with `sender.key` lands after
  each change.
- The same values and a refused landing folder keep the service's process id.
- A port in use exits 1. `qconvoy.toml`, both keys, their permissions and the
  firewall rule or drop-in are as before, and the old service accepts a send.
- A stopped service stays stopped, and `--start` starts it.
- A saved folder left as by a crash after the stop is restored by the next run.
- Windows: `service install` names a firewall rule that does not allow the port
  in `qconvoy.toml`, and gives no note for a range or a list that does.
- Windows: the restart actions stay. `/SERVICE` with `/PORT=`, `/ALLOW=`,
  `/LANDING=` or `/KEYFILE=` changes that setting only, and a port in use or a bad
  address exits 6 with the old service running.
- Windows: silent setup that changes a stopped service leaves it stopped, writes
  the command that starts it and exits 0. With the installed values it writes
  nothing.

### check-service-files.ps1

- A `qconvoy.toml` that the service's account wrote after an interrupted change,
  or a folder of that name: the next command puts the old settings back.
- A `qconvoy.toml` and `receive.key` of that account after an interrupted
  installation: the install exits 2 and installs nothing. With `--allow` it uses
  neither.
- Over an installed service, a change exits 2 and changes nothing until the
  commands in `docs/command-line.md` were run.
- `service install` and `service remove` use the system's folders with another
  `SystemRoot`, `windir`, `SystemDrive`, `ProgramData`, `ALLUSERSPROFILE`,
  `PUBLIC` and `ProgramFiles`. The `netsh.exe` they start gets the system's
  `SystemRoot` and `windir` and no variable of the caller.
- Folders of the service's account with the names `qconvoy.toml.new`,
  `receive.key.new` and `sender.key.new` do not stop an install or a change. One
  that denies Administrators access exits 1 with its name, until the commands in
  `docs/command-line.md` were run.
- The folders that an interrupted change created or opened to the service stay
  when the installed service uses them, and an unused one goes.
- The settings folder, a folder above it, a drive root, a staging folder and every
  name of the service in the settings folder are refused as landing folder, by an
  8.3 name and in other case too. The script also tries each name that it finds
  there after an install and a change.
- Another folder in the settings folder is accepted, has the permissions of the
  default landing folder, and leaves those of the settings folder and its files as
  they are. It is refused when it holds a settings or key file that did not land
  there.
- The clean-up of an interrupted command deletes the folder that the command
  created in the settings folder, and no other.
- A service that has a landing folder in its settings folder runs on, and its
  port and landing folder can change.

### check-service-refused.ps1

After each case the settings, keys, firewall rule, start type, installed files
and state of the service must be as before, and a service that ran must land a
file.

- Setup and the uninstaller exit 7 and 8, and 1 after Cancel in each message
  box, with a running and with a stopped service.
- Setup refuses a folder with a `;` or `%`, silent and on the folder page, and the
  uninstaller a command line that is too long: the service's process stays.
- A service that does not start again is reported, and the exit code stays 8.
- Abort in NSIS's box for a file it cannot write: the service runs again. With a
  `qconvoy.exe` cut in half meanwhile, it stays stopped and a box says so.
- A service that `service remove` may not delete: the uninstaller exits 7.
- A current-user setup and uninstall keep the service's process id. Setup into
  another folder, over an uninstaller that has no worker, exits 2 and installs
  nothing.

### check-service-upgrade.ps1

- With equal values, with and without `/SERVICE`, setup sets the permissions of
  the service's folder. Settings, keys, rule, start type and state stay, for a
  running and a stopped service.
- The service of another folder's `qconvoy.exe` is left alone and its folder named,
  an unfinished one without a key too.
- An unfinished installation is finished with the key and settings that are
  there.
- One without a key gets a new key with `/SERVICE`, with and without `/PORT=`,
  and on the pages, and receives. Without `/SERVICE` it stays as it was, and the
  command that setup names finishes it. With an address that `qconvoy` refuses,
  setup exits 6 and it stays as it was.
- Over a `qconvoy.toml` that `service install` refuses, and beside another service
  command, setup exits 0 with the reason and the service stays as it was.
- `check-service-folder.ps1` checks the folder's permissions after an upgrade of
  the 0.1.0 service.

### check-service-move.ps1

Moves one install between two folders. The service has every setting of
`qconvoy.toml` at another value than the default, its own key file, and a firewall
rule with a limit on the addresses. After a move the whole file, both keys, the
landing folder's permissions, the rule, the registration, the start type and the
state must be as before, apart from the folder of `qconvoy.exe`.

- A running and a stopped service, with and without `/SERVICE`, also with dotted
  keys, escapes and a string over two lines. Setup over the install then keeps
  them too. With `/PORT=` the port alone changes, and setup says that a stopped
  service stays stopped.
- An unknown setting, a bad address, and another service command at the same time:
  setup exits 6, and the install and the service stay in the old folder.
- Setup ended early: during the change of the service, before the old uninstaller
  and after it. The next setup without `/D=` takes the folder of the service and
  completes the move. Setup into the old folder names the folder of the service.
- An old uninstaller that refuses: setup exits 4 and names the old folder, and the
  service runs from the new one.
- An unfinished service without a key: removed without `/SERVICE`, with the command
  that installs it named, and finished with `/SERVICE`.
- With a `qconvoy.toml` over 1 MiB, one over 2000 lines, one with a line over 1023
  characters and one whose only port is in a comment, that command names no value
  of the file.
- The service of a third folder stays as it is, and setup names the folder. Setup
  into that folder takes the service along.
- The service page shows a value that setup does not read blank, and keeps it.
  The progress bar ends full.
- Release 0.1.0 as the install that moves, also when its uninstaller refuses.

### check-service-update.sh

Installs the service of release 0.1.0, downloaded and checked against its
SHA-256, adds a line to its unit files, and runs `service install` with the
archive's `qconvoy`. A `systemctl` on `PATH` sends signals to that `qconvoy` at
a named call.

- The program, unit files and the running process are the new ones; an
  administrator's drop-in and `qconvoy.toml` stay, and a file lands. The same
  program again, and the installed copy itself, change nothing.
- With `/usr/local/bin` group-writable, a mock program there is replaced and not
  run, and the old version is unknown.
- A port in use exits 1 with the old program, unit files, settings and key back
  and the old service receiving.
- SIGKILL after the stop and after the unit reload leaves no `qconvoy.toml` to
  start on, and the next run brings the old service back. After the settings
  are written, the next run keeps the new service.
- SIGTERM and SIGINT do not cut an update short. The updated service then
  refuses an address outside its new `--allow` list.
