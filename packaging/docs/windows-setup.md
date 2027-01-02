# Windows setup

The NSIS setup and uninstaller of the Windows targets, built by
`scripts/windows-setup.sh` from `packaging/windows/qconvoy.nsi`
([installers and packages](../README.md#installers-and-packages)).

`qconvoy.nsi` builds an `amd64-unicode` installer for both Windows targets; on
arm64 it runs under x64 emulation and installs the arm64 programs.

`scripts/windows-setup.sh STAGE OUT.exe` builds one setup of the folder
`STAGE` (`qconvoy.exe`, `qconvoy-send.exe`, `qconvoy-receive.exe`, the
notices and `guide.html`) in three makensis runs:

| Build | Script and defines | Output | Signed by, with `QCONVOY_SIGN` |
|---|---|---|---|
| 1 | `uninstall.nsi` | `uninstall.exe` ([Uninstall](#uninstall)) | `!finalize` (`-DSIGN_INSTALLER`) |
| 2 | `qconvoy.nsi -DWORKER_OUT=<file>` | `uninstall-worker.exe`, the uninstaller, copied out by `!uninstfinalize`; the setup is discarded | `!uninstfinalize` (`-DSIGN_UNINSTALLER`), before the copy |
| 3 | `qconvoy.nsi -DWORKER_FILE=<file>` | The setup, which installs builds 1 and 2 with `File` | `!finalize` (`-DSIGN_INSTALLER`) |

Build 3 writes no uninstaller (warning 6020 off). The script reads
`QCONVOY_VERSION_FULL`, `QCONVOY_PKGTOOLS` (makensis 3.09 in `nsis/`),
`QCONVOY_ART` (the bitmaps and `art.nsh` in `nsis/`), `SOURCE_DATE_EPOCH` and,
when signing, `QCONVOY_SIGN`; `scripts/package.sh` calls it. Without
`QCONVOY_SIGN` nothing is signed. Signing and reproducible output are in the
packaging README's [Signing](../README.md#signing) and [Reproducible
output](../README.md#reproducible-output).

Setup and its uninstaller run unelevated (`RequestExecutionLevel user`,
manifest `asInvoker`); per-user and portable installs never raise UAC.

- When setup is not elevated, Next on the type page with All users selected
  starts setup again through `ExecShell` with the `runas` verb, which raises
  UAC, and exits.
  - The new instance gets `/MACHINE /ELEVATED`, plus the options given, and
    opens on the folder page with Back disabled.
  - A declined prompt keeps the type page and says so.
- An elevated setup for the current user or portable gives up its rights first
  ([without administrator rights](#without-administrator-rights)).
- An all-users uninstaller started unelevated starts `uninstall.exe` again the
  same way.
- A silent all-users install (`/MACHINE`) or uninstall from an unelevated
  caller exits 5 and writes the reason to standard error (the inherited
  handle, else the calling console).

| Choice | Folder | Writes |
|---|---|---|
| All users (`/MACHINE`) | `$PROGRAMFILES64\QConvoy`, or another folder under `$PROGRAMFILES64` | `uninstall.exe` and `uninstall-worker.exe`; the folder in the system `Path`; `HKLM` entry `...\Uninstall\QConvoy`, DisplayName "QConvoy"; Start menu shortcuts "QConvoy Send" and "QConvoy Receive" for all users |
| Current user (`/USER`) | `$LOCALAPPDATA\Programs\QConvoy` | The same under `HKCU` and the user's Start menu; the entry is `...\Uninstall\QConvoy.User`, DisplayName "QConvoy (current user)" (`UserEntryName`) |
| Portable (`/PORTABLE`) | `$DOCUMENTS\QConvoy` by default | `portable.txt`, the archives' marker, unless one exists; nothing else |

The Installed apps entry carries `DisplayIcon` `qconvoy-send.exe`, publisher
"QConvoy", the version and the size.

- Setup registers no file type and no Explorer verb.
- The license page shows `LICENSE` (Apache-2.0) and asks for no acceptance.
- Run QConvoy Send on the finish page starts it through `explorer.exe`, which
  uses the signed-in user's unelevated token, so an all-users install started
  as administrator does not run QConvoy Send elevated. A silent install starts
  nothing.
- Create desktop shortcuts is unchecked, and hidden for portable; `/DESKTOP`
  selects it in a silent install. The shortcuts go on the desktop of the
  install's scope. Setup never removes one; the uninstaller does.

## Receive service

`service.nsh` adds the optional, unchecked section `SecService` on the
components page, after the folder page and skipped for portable.

- For the current user `ComponentsPre` greys it with the text "Receive
  service (requires an install for all users)": a service running a
  `qconvoy.exe` the user can replace runs that user's code with the service's
  rights.
- The page takes Port (7655), Landing folder
  (`C:\ProgramData\QConvoy\landing`), the key choice and Start the service now
  (checked):

  | Key choice | `service install` option |
  |---|---|
  | Use the existing key, selected when `C:\ProgramData\QConvoy\receive.key` exists and disabled otherwise | `--generate-key`, which keeps it; none for a registered service |
  | Generate a new key | `--generate-key`; over an existing key `--new-key`, which replaces it |
  | Import a key file | `--key-file "<file>"` |

- After the files, the section runs `"<folder>\qconvoy.exe" service install
  --port <n> --landing "<folder>"` with that option and `--start`. The finish
  page shows its output: the fingerprint, where `sender.key` is, a kept allow
  list, any replaced key's fingerprint.
- With a service registered from this folder or from the install setup
  replaces, the section shows selected and greyed, and the page shows the port
  and landing folder of its `qconvoy.toml`. The section passes only the values
  that differ; when none does, `RefreshService` has run the command. Start the service now is
  checked and disabled for a running service, and unchecked for a stopped one.
  Another folder's service skips the page.
- `RefreshService` runs `service install` without options over a service that
  this folder's `qconvoy.exe` registered, in every all-users setup that changes
  no service value, with or without `/SERVICE`. The command sets the permissions
  of the service's folder and finishes an installation that was cut short.
  - It runs before `StartService`, so a service that ran starts afterward whatever
    the command returned, and a stopped one stays stopped.
  - A refusal is reported and setup exits 0: the files are installed and the
    service is as it was. Setup exits 6 when the service is gone.
  - `UnfinishedWithoutKey`: over an unfinished installation with no
    `receive.key`, the command would remove the service and then ask for a key
    option. Setup does not run it and names the command that finishes the
    installation.
  - With `/SERVICE` or the section selected on the pages, the section runs
    instead: `ServiceChanges` passes `--generate-key --start`, or the page's
    choices, as for a new service, and only the changed port and landing folder.
    Another folder's service is left alone.
- Setup must not compare or write the settings itself: it reads the port and the
  landing folder from `qconvoy.toml` only to fill the page and to find the values
  that the user changed.
- `ReadServiceFile` (`service-values.nsh`) reads the two lines as `qconvoy` writes
  them. In any other form, and in a file over 1 MiB or 2000 lines or with a line over
  about 1000 characters, a value is blank on the page, and the service keeps it.
- `CheckServiceOptions` checks a new or changed port and landing folder before
  anything changes: in a message box on the page, and with exit 2 in a silent
  `/SERVICE` run.
- A failure shows the output in a message box, which says when the service is
  installed but not running.
- The page has no allow list field. `/ALLOW=` becomes `--allow "<value>"`, for a
  registered service too; without it `service install` keeps the list of an
  existing `C:\ProgramData\QConvoy\qconvoy.toml`, and fails when it cannot read
  that file.
  - Setup must not parse the addresses: `qconvoy` refuses a bad one before it
    writes anything.
  - `Elevate` passes the switch on without `/SERVICE` too, since the components
    page can still select the service.
- `CheckSwitches` runs before the first page and before `Elevate`, and refuses a
  value that could end its argument on the command line it is passed on in.
- `/SERVICE` selects the section for `/MACHINE`, with `/PORT=`, `/LANDING=`,
  `/KEYFILE=` (none keeps an existing `receive.key` or generates one),
  `/ALLOW=` and Start the service now. For a registered service it changes the switches given
  and starts nothing that was stopped; `ReportStopped` then says on standard
  error that the changed service is stopped. Silent exits, each with the reason on standard error:
  - 2: `/SERVICE` for the current user or portable, a port outside 1 to 65535, a
    landing folder with a quotation mark, a `/KEYFILE=` file that does not
    exist, an `/ALLOW=` that is empty or without `/SERVICE`, or a
    `CheckSwitches` refusal, which an interactive setup shows in a message box.
    [Switches](#switches) has the others.
  - 6 (`SERVICE_EXIT`): `service install` failed, after the files are
    installed. A failed change leaves the old service, running if it ran.
    `RefreshService` has its own rule above, and a
    [move](#move-to-another-folder) its own results.
- Setup over an install with a registered service stops it before the
  running-program check (`StopService`, `service-control.nsh`) and starts it
  after the files (`StartService`) when it ran or was starting.
- The uninstaller stops the service only when this folder's `qconvoy.exe`
  registered it (`ServiceIsHere`), and runs `qconvoy.exe service remove` after
  its checks. A failure is reported. A service that ran then starts again, and
  the uninstaller refuses with exit 7; otherwise the uninstall goes on.
- Call `StartService` before every `${QUIT}` between `StopService` and the end of
  the section: a run that refuses or is canceled leaves the service registered,
  and running if it ran.
  - An `Abort`, such as the one in NSIS's box for a file it cannot write, reaches
    `.onInstFailed`, which does the same once the user closes the window. A `qconvoy.exe` that is not complete,
    so that its `--version` fails, is not started, and setup says so.
  - A start that fails is reported on standard error or in a message box, and
    the exit code stays.

### Move to another folder

Setup into another folder moves the service with the install
(`service-move.nsh`). The service is never removed, so its registration, start
type, permissions, firewall rule limits, `qconvoy.toml` and key stay.

1. `ServiceMoves` finds that the service runs the replaced install's `qconvoy.exe`,
   or already this folder's after a setup that ended early.
2. Setup writes the new files.
3. `MoveService` writes the new folder as `MovedTo` in the service's registry key
   and runs `"<new folder>\qconvoy.exe" service install --moved-from
   "<old folder>"` with the changed options. `qconvoy` checks the settings, the key
   and the options before it changes anything, then points the service and its
   firewall rule at the new program in one change that it can undo.
4. `RemoveOldInstall` runs the old uninstaller. Keep this order: an uninstaller of
   any version leaves a service alone that another folder's `qconvoy.exe` runs, and
   that of 0.1.0 removes its own before its checks.

| Result | Setup |
|---|---|
| `service install` refuses, or fails and undoes its change | Deletes the new files, starts the old service if it ran, exits 6 |
| The undo fails too | Completes in the new folder, where the service is, and exits 6 |
| The old uninstaller does not exit 0 | Completes, names the old folder, removes its `Path` entry and exits 4 |
| Setup ends before the service moves | The old install is as it was, and its service can be stopped. The next setup without `/D=` updates both there |
| Setup ends after the service moved | The next setup without `/D=` takes the new folder and completes the move |

`ReadMachineDir` gives the folder of the all-users install: `MovedTo` while the
service runs from there, else `InstallLocation`. Do not write `InstallLocation`
before the old uninstaller has run: with another folder there, that of 0.1.0 takes
its install for the current user's and deletes that entry and its shortcuts.

- `--moved-from` is for setup alone and is not in `qconvoy --help`. `service
  install` refuses a service of another folder without it, so that a second copy
  of `qconvoy.exe` cannot take the service over by mistake.
- An unfinished service without a key moves only with `/SERVICE` or the section
  selected. Otherwise the old uninstaller removes it, and setup names the command
  that installs it from the new folder.
- A service that runs from another folder than the install, for example after
  `/D=<old folder>`, is left alone. `ReportOtherService` names its folder and the
  `/D=` that updates it, and the exit code stays 0.

## Switches

`SETUP_SWITCHES` in `switches.nsh` lists every switch but NSIS's own `/S`,
`/NCRC` and `/D=`. A new switch goes there: `ReadSwitches` sets each one's
variable from the list and refuses everything else, before setup changes or
elevates anything. A refusal exits 2 and names the switch, on standard error in
a silent run and else in a message box.

- Names match in any case; `/S`, `/NCRC` and `/D=` in capitals only, as NSIS
  reads them.
- A `FLAG` with a value is refused: `/SERVICE=0` would otherwise install the
  service.
- `NextArgument` splits the command line, not `CommandLineToArgvW`: a `\` before
  a quotation mark is an ordinary character, so `/LANDING="D:\in\"` ends there.
- NSIS takes `/D=` and the rest of the line, spaces included, before setup's
  code runs. A `/D=` still there, in lower case or in quotation marks, is
  refused.
- A `/` in what NSIS took is refused: `/D=<folder> /ALLOW=<addresses>` would
  otherwise install without the list. So is a quotation mark: NSIS ignores a
  folder that starts with one, and setup would use the default folder.
  `CheckFolderSwitch` finds that text by length, as what `$CMDLINE` lacks of
  `GetCommandLineW`.
- Setup refuses a command line over 880 characters: NSIS cuts a string at 1023,
  and a cut `/ALLOW=` prefix can admit more addresses.
- The uninstaller must not refuse a switch. Setups of other versions run it
  with their own, and a refusal would block the upgrade or the removal. It
  refuses only a command line too long for it ([Uninstall](#uninstall)).

## Existing installs and upgrades

- An existing install sets the default folder and the default choice. A
  regular install in another folder of the same scope is uninstalled first, or
  last when its receive service [moves](#move-to-another-folder), and setup then
  deletes its `uninstall.exe` and the folder.
  - `DeleteInstalled` and `RMDirWithRetry` (`delete.nsh`) retry for up to 10 s:
    arm64 Windows holds `uninstall.exe` for a moment after it exits. Setup queues
    nothing for restart, because its last page would then ask for one.
  - When that uninstaller does not exit 0 and no service moved, setup installs
    nothing and exits 4, 7 or 8 as it did, or 2 (`QuitWhenNotRemoved`).
- Each scope reads only its own key (`UNINSTKEY`, `USER_UNINSTKEY`), and so
  does the uninstaller. The two key names and DisplayNames must differ:
  Windows merges two Installed apps entries that match into one, which runs
  only the all-users uninstaller.
- A per-user install needs `$LOCALAPPDATA`, which is empty when the profile
  variables name another user's profile. The type page then refuses For me only
  with a message; silent setup exits 3 with the reason on standard error, with
  `/D` too.
- Setup and the uninstaller replace `$INSTDIR` with its long name
  (`ResolveInstDir`, `longpath.nsh`) before they read, compare or delete
  anything, and `uninstall.exe` does so for its own folder. A lookup that fails
  keeps the name given.
  - Setup resolves again after it wrote the files: a new folder below an 8.3
    name has a long name only then.
  - An `InstallLocation` that names the folder in another spelling, as setup
    0.1.0 wrote it for a `/D=` with an 8.3 name, is the same install: setup
    does not uninstall it first, and setup and the uninstaller also remove that
    spelling from `Path`.
  - Whether an install is the all-users one is decided by the resolved names
    alone (`IsInstDir`, `NeedsLimited`), never by comparing files: a user can
    make a hard link to an installed file. A name that cannot be resolved is not
    under Program Files.
- An upgrade overwrites the installed files. Settings in `%APPDATA%\QConvoy`,
  and `portable.txt` and `qconvoy.toml` in a portable folder, stay.

## Running QConvoy and held files

Before changing anything, setup checks the install folder and the folder of
an install it replaces, and the uninstaller its own folder:

| Check | Detects | Silent exit and standard error line |
|---|---|---|
| `IsRunning`, then `CloseRunning` | A program file opened for write fails with `ERROR_SHARING_VIOLATION` while a process has it loaded; a scanner's handle does not count | 7: `QConvoy setup: QConvoy is running from <folder>. Close QConvoy and run setup again.` |
| `CloseHeld`, in every scope | `HeldFile` opens each file setup writes or the uninstaller deletes, with full sharing; `ERROR_SHARING_VIOLATION` means held | 8: `QConvoy setup: another program has <file> open in <folder>. Close that program and run setup again.` |

- Interactively each asks the user to close the program, with Retry and
  Cancel; Cancel exits 1 and changes nothing. The receive service is stopped
  while the box is open. The uninstaller writes the
  same lines starting `QConvoy uninstall:`.
- A silent run checks again every 250 ms, 20 times in one run, before it exits
  7 or 8 (`recheck.nsh`): Windows Explorer can hold a program just installed for
  a moment. After a wait the section repeats every check, so a QConvoy started
  meanwhile is found.
- Do not drop the held-file check: NSIS skips a `File` it cannot write, so a
  silent setup would exit 0 and leave the old file.

## Path

A regular install appends its folder to the `Path` of its scope, so `qconvoy`
runs from a new prompt, and broadcasts `WM_SETTINGCHANGE`; an upgrade leaves
the one entry, and the uninstaller removes only entries naming the folder.

- `EditPath` (`path.nsh`) edits the value through the registry API as stored,
  in buffers of its size, keeping its type (`REG_EXPAND_SZ`) and every other
  entry unexpanded and unchanged. Do not use `ReadRegStr`: an NSIS string holds
  1024 characters and would cut a longer `Path`.
- An entry is compared with the whole folder, not split at each `;`: an install
  of 0.1.0 can be in a folder that holds one.
- The broadcast waits at most 1 s for each window and passes over one that
  Windows counts as hung.
- The user's `Path` is that of the account setup runs as
  ([Without administrator rights](#without-administrator-rights)). The same
  holds for the uninstaller: run by another account, it leaves the `Path` entry
  of the account that installed ([Another account's
  install](#another-accounts-install)).
- A failure is logged on the progress page, and in a silent run written to
  standard error; it does not stop setup or the uninstaller.

## Starting programs

`RunHidden` (`run.nsh`) runs every program setup and the uninstaller start
(`qconvoy.exe`): `CreateProcessW` with no window, standard output and
error to a file in `$PLUGINSDIR`, a 5-minute deadline, and the exit code and
output returned. The `cmd.exe` of the [clean-up](#clean-up-commands) starts
without it.

- The output file is open for reading and writing, shared for reading only,
  until `RunHidden` has read it back, so no other process can change it.
- `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` limits what the program inherits to
  that file's handle; other inheritable handles of setup stay with setup.

Do not use `nsExec` for a native program: on arm64 Windows, an arm64 program
started through `nsExec` from the x64 setup exits `0xC0000017` before its
first line runs.

## Plugin folder

On arm64 Windows, `EndPlugins` (`plugins.nsh`) ends every run of setup, the
uninstaller and `uninstall.exe` by handing `$PLUGINSDIR` to a `cmd.exe` that
deletes it ([clean-up commands](#clean-up-commands)). Windows still holds a plugin DLL open just
after NSIS unloads it there, so NSIS's own clean-up would leave the folder and,
in an elevated run, queue it for deletion at restart.

- Use `${QUIT}`, not `Quit`: it calls `EndPlugins` first. The `.onGUIEnd`,
  `.onInstSuccess` and `.onInstFailed` callbacks and their `un.` counterparts
  call it at the other ends. No plugin call may follow it.
- `cmd.exe` starts with no window and no inherited handle.
- On x64 Windows, or when `cmd.exe` does not start, NSIS deletes the folder at
  exit.

## Folder refusals

- The directory page refuses a regular install into a folder holding
  `portable.txt` or `qconvoy.toml`, which would run portable. It refuses a
  portable copy into a folder holding `uninstall.exe`, or under
  `$PROGRAMFILES64`, `$PROGRAMFILES32` or `$WINDIR`. Silent setup exits 2 with
  the reason on standard error.
- `CheckFolderName` (`folder-name.nsh`) refuses a regular install, the same way,
  into a folder whose long path holds a `;`, which ends a `Path` entry, or a `%`,
  which can start a variable there. For a new folder it also checks the long name
  of the nearest folder that exists. It accepts the folder that the scope's
  Installed apps entry names, so an install made there by 0.1.0 can be upgraded.
  A portable copy has no `Path` entry and is not checked.
- `CheckWritable` refuses a current-user or portable folder setup cannot write,
  the same way. Do not drop it: NSIS skips a `File` it cannot write, so a silent
  setup would exit 0 with nothing installed.
- `CheckProgramFiles` refuses an all-users install outside `$PROGRAMFILES64`,
  where a standard user could replace `qconvoy.exe`, a desktop program or
  `uninstall.exe` before an administrator runs it, or a program the system
  `Path` finds:
  - `NormalizePath` resolves `.`, `..` and 8.3 names first; a folder that does
    not exist yet keeps its short names and is refused.
  - The path must start with `$PROGRAMFILES64\`, compared without case, so
    the Program Files root and a sibling such as `C:\Program Files2` are
    refused.
  - Junctions and links are not resolved: only an administrator can create
    one under Program Files.
  - An existing all-users install outside Program Files is refused and stays
    installed.
  - The directory page, the elevated instance and the install section, before
    it writes anything, each run the check. Silent setup exits 2
    (`OUTSIDE_PROGRAM_FILES_EXIT`) with the standard error line below.

| Case | Dialog | Standard error |
|---|---|---|
| Folder outside Program Files | "An installation for all users must be in a folder under <Program Files>. Choose a folder there, or go back and install for the current user only." | `QConvoy setup: <folder> is not under <Program Files>. An installation for all users must be in a folder under <Program Files>; use /D= a folder there, or /USER.` |
| Existing all-users install outside Program Files | "QConvoy is installed for all users in <folder>, which is not under <Program Files>. Uninstall it, then run setup again." | `QConvoy setup: QConvoy is installed for all users in <folder>, which is not under <Program Files>. Uninstall it, then run setup again.` |

## Temporary folder

Setup, the uninstaller and `uninstall.exe` call `UseSafeTemp` (`temp.nsh`)
first in `.onInit` or `un.onInit`. In an elevated run it sets `$TEMP` to
Program Files, so `$PLUGINSDIR`, with the plugin DLLs, is created
there. An unelevated run uses `%TEMP%`.

- `UseSafeTemp` must not call a plugin: the first plugin call loads a DLL from
  `$TEMP`. It learns whether the run is elevated by calling `IsUserAnAdmin` in
  `shell32.dll` through `RegDLL`.
- `%TEMP%` does not serve an elevated run: the user may rename any folder in
  it, whatever that folder's DACL, and put another in its place while no file
  in it is open.
- An elevated setup or `uninstall.exe` that cannot create a folder in Program
  Files exits 2 with a message, its `$PLUGINSDIR` in `$SYSDIR`. When it cannot
  create one there either, it exits 2 without a plugin, so a silent run writes
  no message.

## Without administrator rights

A current-user install or a portable copy is in a folder the user can write, so
an elevated run must not change it, or start a program there, with administrator
rights. A process with the elevated half of a split token (`HasSplitToken`,
`TokenElevationTypeFull`) runs itself again with `LimitedToken`, waits, and exits
with the second run's exit code.

| Program | When | Second run |
|---|---|---|
| Setup, silent | In `.onInit`, once the type is the current user or portable (`RunLimited`, `current-user.nsh`) | `/LIMITED` and the command line as given |
| Setup, interactive | When Next leaves the type page | `/LIMITED`, the type, `/DESKTOP` and `/D=` as chosen; it opens on the folder page with Back disabled, and the first window is hidden |
| `uninstall.exe` | Before it copies or runs anything from its folder, unless that is under Program Files or the all-users install's (`NeedsLimited`) | The same arguments |

- `LimitedToken` is a copy of the process's own token with Administrators for
  deny only, no administrator privilege and medium integrity
  (`CreateRestrictedToken`, `LUA_TOKEN`). The current user is therefore the
  account setup runs as: with another administrator's password in the UAC
  prompt, that administrator.
- The second run gets no handle to the caller's console. Its standard output and
  error are two anonymous pipes (`output.nsh`), which the first run reads while it
  waits (`StartProgram`, `start.nsh`) and writes to its own standard output and
  error, or to the calling console, once the second run has ended.
  - The first run must do nothing with the text but write it. It keeps the first
    16384 bytes of each stream and leaves out control characters other than line
    ends.
  - It must not wait for the end of a pipe: a program that the second run left
    running can hold one open.
  - It must not attach to a console while the second run is running.
- Setup must change nothing before `RunLimited`.
- Setup's second run is a copy in the first run's `$PLUGINSDIR`, readable by
  signed-in accounts and writable by administrators only: the limited token may
  not be able to read the setup file itself.
- Setup and `uninstall.exe` exit 2 when they cannot start the second run, and
  setup when a `/LIMITED` run still has the elevated half.
- An elevated process with no split token installs and uninstalls with its own
  token: UAC off, the built-in Administrator, or a scheduled task that logs on
  with a stored password and has the highest run level.
- `uninstall.exe` is in the install folder, so this does not cover a replaced
  `uninstall.exe` that an administrator starts.

## Clean-up commands

`cmd.exe` deletes what a program of setup cannot delete before it exits: the
[plugin folder](#plugin-folder) on arm64, and after an [uninstall](#uninstall) the
install folder and the uninstaller's copy. Do not use PowerShell: it starts slowly
on arm64.

Start `cmd.exe` after `PrepareCmd` and with a command line that the macro `CMD_LINE`
(`cmd.nsh`) makes. The macro stops the build for a command line with more than one
percent sign: `cmd.exe` takes the text between two for the name of a variable. Keep
values out of the command line too:

| Setting of the user | Why it changes nothing |
|---|---|
| `COMSPEC`, `Path`, `PATHEXT` | `cmd.exe` and each program it runs start by full path |
| `AutoRun`, `EnableExtensions`, `DelayedExpansion` of the Command Processor | `/d`, `/e:on` and `/v:on` |
| A folder name with `!`, `^`, `&` or `%` | It is in an environment variable, read as `!NAME!`, which `cmd.exe` does not parse |
| A variable with any name | The command line has one `%`, and a pair of `!` only around a name that setup sets |
| The `DisableCMD` policy | `PrepareCmd` reports it, and `cmd.exe` is not started: it would wait for a key |

`CMD_DELETE_DIR` tries to delete the folder 50 times as fast as `ping.exe` starts,
then once a second for 60 s. Windows holds a program or a DLL for a moment after
its process exits. `ping.exe` makes the pauses.

## Windows folders

`SetWindowsFolders` (`environment.nsh`) runs right after `UseSafeTemp` in setup,
the uninstaller and `uninstall.exe`. It sets `SystemRoot`, `windir`, `SystemDrive`,
`ProgramData`, `ALLUSERSPROFILE` and `PUBLIC` to the folders Windows reports, for
the program and every
program it starts. Windows loads COM classes and socket DLLs from registry paths
that start with these variables, and takes the landing folder and the all-users
shortcut folders from them. `qconvoy service` does not use the environment:
`windows_registry.rs` puts the folders Windows reports into what it reads, and
`netsh.exe` gets an environment that holds only `SystemRoot` and `windir`, set to
the folder Windows reports.

## Uninstall

- `scripts/nsis-files.py` writes `files.nsh`, the lists of installed files and
  folders that setup, the uninstaller and the held-file and leftover checks
  use ([testing](../TESTING.md)).
- `uninstall.exe` (`uninstall.nsi`) copies `uninstall-worker.exe`, the NSIS
  uninstaller, to a new `ns*.tmp` folder, runs the copy with its arguments and
  `/ENTRYNOTE _?=<its folder>`, waits and exits with the copy's exit code. When
  its own arguments hold `_?=`, it adds neither. NSIS's own uninstaller exits 0
  at once from a copy in `%TEMP%`, so a caller never sees the result.
  - The copy inherits the standard output and error of `uninstall.exe`, or
    its caller's console, and no other handle.
  - An elevated `uninstall.exe` creates the folder in Program Files, with
    owner and DACL Administrators only, from creation, and sets `TMP` and
    `TEMP` for the copy to Program Files too ([temporary
    folder](#temporary-folder)). An unelevated one uses `%TEMP%`.
  - A name that exists, a link included, fails the folder's creation.
  - The folder must not be `$PLUGINSDIR`, which NSIS deletes at exit while the
    `/FINISH` run still uses the copy.
  - After a run that exited 0, `uninstall.exe` starts
    [`cmd.exe`](#clean-up-commands) with no window and no inherited handle, and
    exits. `cmd.exe` runs the copy with `/FINISH`, which deletes `uninstall.exe`
    and the folder once every installed file and `uninstall-worker.exe` are gone,
    then deletes the copy's folder.
  - When `cmd.exe` does not start, `uninstall.exe` deletes the copy's folder and
    names itself, the one file left, in a message; the exit code stays 0.
  - `/FINISH` must delete nothing while installed files remain: an unelevated
    `uninstall.exe` runs it while the elevated one it started still works.
- The uninstaller removes exactly the installed files,
  `uninstall-worker.exe`, the shortcuts, its `Path` entry and then the
  registry key ([another account's install](#another-accounts-install) differs);
  the settings under `%APPDATA%\QConvoy` stay, and so does an
  install folder holding an entry the install did not write.
- Every delete retries for up to 10 s. Only a shortcut still held is queued for
  deletion at restart. Do not queue an installed file: the queued delete would
  remove the same file of a reinstall made before the restart.
- When an installed file or `uninstall.exe` cannot be deleted, the uninstaller
  keeps `uninstall.exe`, `uninstall-worker.exe` and the Installed apps entry so
  it can run again, still removes the shortcuts and the `Path` entry, and exits
  4 (`LEFT_FILES_EXIT`) with `QConvoy uninstall: could not delete <file> in
  <folder>. Close the program using it and run the uninstaller again.` on
  standard error; interactively it shows the same text in a message box.
- Run in place (`_?=`), as setup runs the uninstaller of an install it
  replaces, the uninstaller leaves `uninstall.exe` and the folder to its
  caller.
- `uninstall.exe` exits 2 with a message when `uninstall-worker.exe` is
  missing, its copy cannot be made or started, it cannot give up
  administrator rights ([above](#without-administrator-rights)), or its
  arguments are too long.
- `CheckLength` finds how many characters of arguments fit in an NSIS string of
  1023 beside the copy's path and `/ENTRYNOTE _?=<folder>`, before
  `uninstall.exe` starts or copies anything. Do not replace it with a fixed
  limit: setup's own `/S _?=<folder>` must pass for every folder it can install
  in.

### Another account's install

`FindEntry` (`entry.nsh`) reads the Installed apps entry of the account that
runs the uninstaller, for a folder that is not the all-users install's. It does
not read another account's registry.

| The account's entry | Entry and shortcuts | Message |
|---|---|---|
| Names this folder | Removed | None |
| Names another folder | Kept: they belong to that install | Yes |
| None | None to remove | Yes |

- The message says that the files are removed, that the account that installed
  keeps its entry in Installed apps and in `Path`, and how to clear them. It
  goes to standard error in a silent run and on the finish page otherwise; the
  exit code is 0.
- Two folders are the same when their text matches or when
  `uninstall-worker.exe` in both is the same file, by volume serial number and
  file index. Case, 8.3 names, junctions and mapped drives therefore do not
  matter.
- There is no message after exit 4, for a folder with `portable.txt`, for an
  all-users install, or without `/ENTRYNOTE`: a caller that gives `_?=`, as
  setup does for the install it replaces, gets none.
- The advice works because setup without `/D=` installs in the folder the
  account's entry names, even when that folder is gone. In another folder, the
  old `Path` entry would stay.

## Resources and bitmaps

- The file properties carry the version as the programs do, such as
  `0.1.1+1a2b3c4`, `QConvoy` as company and the copyright. FileDescription is "QConvoy <version> Setup" for the setup and
  "QConvoy <version> Uninstall" for `uninstall.exe` and
  `uninstall-worker.exe`. The installer and uninstaller use
  `packaging/icons/qconvoy.ico`.
- Setup is DPI-aware (`ManifestDPIAware`). MUI would stretch its 100% bitmap,
  which blurs it, so `SetWelcomeArt` and `SetHeaderArt` load the bitmap of the
  nearest scale at its own size.
