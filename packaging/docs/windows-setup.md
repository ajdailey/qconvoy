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

NSIS gives an uninstaller the version information of the setup it builds
with, so build 2 sets FileDescription "QConvoy <version> Uninstall" and build
3 "QConvoy <version> Setup". Build 3 writes no uninstaller (warning 6020 off).
The script reads `QCONVOY_VERSION_FULL`, `QCONVOY_PKGTOOLS` (makensis 3.09 in
`nsis/`), `QCONVOY_ART` (the bitmaps and `art.nsh` in `nsis/`),
`SOURCE_DATE_EPOCH` and, when signing, `QCONVOY_SIGN`; `scripts/package.sh`
calls it. Without `QCONVOY_SIGN` nothing is signed. Signing and reproducible
output are in the packaging README's [Signing](../README.md#signing) and
[Reproducible output](../README.md#reproducible-output).

Setup and its uninstaller run unelevated (`RequestExecutionLevel user`,
manifest `asInvoker`); per-user and portable installs never raise UAC.

- Elevation: when setup is not elevated, Next on the type page with All users
  selected starts setup again through `ExecShell` with the `runas` verb,
  which raises UAC, and exits. `ExecShell` is stock NSIS, so setup needs no
  UAC plugin.
  - The new instance gets `/MACHINE /ELEVATED`, plus `/DESKTOP` and
    `/D=<folder>` when given. `/ELEVATED` skips the welcome, license and
    type pages: setup opens on the folder page with Back disabled.
  - A declined prompt keeps the type page and says so.
  - An all-users uninstaller started unelevated starts `uninstall.exe` again
    the same way.
  - A silent all-users install (`/MACHINE`) or uninstall from an unelevated
    caller exits 5 and writes the reason to standard error (the inherited
    handle, else the calling console).
- Default choice: unelevated, an existing per-user install, then an existing
  all-users one (not for `/S`), then the current user; elevated, an existing
  all-users install, then a per-user one, then all users (the current user
  for `/S`).

| Choice | Folder | Writes |
|---|---|---|
| All users (`/MACHINE`) | `$PROGRAMFILES64\QConvoy`, or another folder under `$PROGRAMFILES64` | `uninstall.exe` and `uninstall-worker.exe`; the folder in the system `Path`; `HKLM` entry `...\Uninstall\QConvoy`, DisplayName "QConvoy"; Start menu shortcuts "QConvoy Send" and "QConvoy Receive" for all users |
| Current user (`/USER`) | `$LOCALAPPDATA\Programs\QConvoy` | The same under `HKCU` and the user's Start menu; the entry is `...\Uninstall\QConvoy.User`, DisplayName "QConvoy (current user)" (`UserEntryName`) |
| Portable (`/PORTABLE`) | `$DOCUMENTS\QConvoy` by default | `portable.txt`, the archives' marker, unless one exists; nothing else |

The Installed apps entry carries `DisplayIcon` `qconvoy-send.exe`, publisher
"QConvoy", the version and the size.

- Setup registers no file type and no Explorer verb.
- The license page shows `LICENSE` (Apache-2.0) with a Next button and asks
  for no acceptance; the line above the text reads "Press Page Down to see the
  rest of the license."
- Finish page:
  - Run QConvoy Send, checked, executes `explorer.exe
    <folder>\qconvoy-send.exe`. Explorer passes the file to the running
    shell, which starts it with the signed-in user's unelevated token, so an
    all-users install started as administrator does not run QConvoy Send
    elevated. A silent install starts nothing.
  - Create desktop shortcuts, unchecked and hidden for portable; `/DESKTOP`
    selects it in a silent install. The shortcuts go on the common desktop
    for all users and on the user's desktop for the current user. Setup never
    removes one; the uninstaller does, retrying each for up to 10 s while
    another process holds it open.

## Receive service

`service.nsh` adds the optional, unchecked section `SecService` on the
components page, after the folder page and skipped for portable.

- For the current user `ComponentsPre` greys it with the text "Receive
  service (requires an install for all users)": a service running a
  `qconvoy.exe` the user can replace runs that user's code with the service's
  rights.
- When the service is registered
  (`HKLM\SYSTEM\CurrentControlSet\Services\QConvoyReceive` has an
  `ImagePath`) the section shows selected and greyed, and its page is
  skipped.
- The page takes Port (7655), Landing folder
  (`C:\ProgramData\QConvoy\landing`), Use the existing key, Generate a new
  key or Import a key file, and Start the service now (checked). Use the
  existing key is selected when `C:\ProgramData\QConvoy\receive.key` exists
  and disabled otherwise. Generate a new key over an existing one passes
  `--new-key`, which replaces the key; otherwise Generate passes
  `--generate-key`. A trailing backslash is
  stripped from the landing folder, since it would escape the argument's
  closing quote.
- After the files, the section runs `"<folder>\qconvoy.exe" service install
  --port <n> --landing "<folder>" --generate-key|--new-key|--key-file "<file>"
  [--start]`. The finish page shows its output (the fingerprint, where
  `sender.key` is, a kept allow list, any replaced key's fingerprint) in a read-only box with a
  scroll bar between a one-line finish text and the check boxes.
- A failure shows the output in a message box, or the exit code when there is
  none. When the service is registered after a failure, the box names it
  installed but not running, and the finish page shows the output too.
- Setup has no allow list option. `service install` keeps the list of an
  existing `C:\ProgramData\QConvoy\qconvoy.toml`, and fails when it cannot
  read that file.
- `/SERVICE` selects the section for `/MACHINE`, with `/PORT=`, `/LANDING=`,
  `/KEYFILE=` (none keeps an existing `receive.key` or generates one) and
  Start the service now. The
  type page's elevated restart passes them on. Silent exits, each with the
  reason on standard error:
  - 2: `/SERVICE` for the current user or portable, a `/PORT=` outside 1 to
    65535, or a `/KEYFILE=` file that does not exist.
  - 6 (`SERVICE_EXIT`): `service install` failed, after the files are
    installed.
- Setup over an install with a registered service runs `sc.exe stop
  QConvoyReceive` before the running-program check, waits up to 30 s for
  `qconvoy.exe` to unload, and runs `sc.exe start QConvoyReceive` after the
  files when the stop succeeded.
- Every uninstaller first runs `qconvoy.exe service remove`, which removes the
  service only when this folder's `qconvoy.exe` registered it. An all-users
  uninstaller logs a failure, in a silent run writes it to standard error,
  and goes on.

## Existing installs and upgrades

- An existing install sets the default folder and the default choice. A
  regular install in another folder of the same scope is uninstalled first.
- Each scope reads only its own key (`UNINSTKEY`, `USER_UNINSTKEY`), and so
  does the uninstaller, which takes its scope from whether `HKLM` `QConvoy`
  names its folder. Windows merges two Installed apps entries with the same
  key name, DisplayName and version into one, which then runs only the
  all-users uninstaller.
- A per-user install needs `$LOCALAPPDATA`, which NSIS reads from the shell
  and which is empty when the profile variables name another user's profile.
  The type page refuses For me only with a message; silent setup exits 3 with
  the reason on standard error. `/D` does not lift the refusal.
- An upgrade overwrites the installed files. Settings in `%APPDATA%\QConvoy`,
  and `portable.txt` and `qconvoy.toml` in a portable folder, stay.

## Running QConvoy and held files

Before changing anything, setup checks the install folder and the folder of
an install it replaces, and the uninstaller its own folder:

| Check | Detects | Silent exit and standard error line |
|---|---|---|
| `IsRunning`, then `CloseRunning` | A program file opened for write fails with `ERROR_SHARING_VIOLATION` while a process has it loaded, whatever the sharing mode; a scanner's handle does not count | 7: `QConvoy setup: QConvoy is running from <folder>. Close QConvoy and run setup again.` |
| `CloseHeld`, in every scope | `HeldFile` opens each file with `CreateFileW` and full sharing; `ERROR_SHARING_VIOLATION` means held | 8: `QConvoy setup: another program has <file> open in <folder>. Close that program and run setup again.` |

- Interactively each asks the user to close the program, with Retry and
  Cancel; Cancel exits 1 and changes nothing. The uninstaller writes the
  same lines starting `QConvoy uninstall:`.
- `IsRunning` opens `qconvoy.exe`, `qconvoy-send.exe` and
  `qconvoy-receive.exe`. `HeldFile` requests `DELETE` for each file the
  uninstaller deletes, and `GENERIC_WRITE` and `DELETE` for each file setup
  writes (`QCONVOY_EACH_FILE` in `files.nsh`).
- Without the held-file check a silent setup exits 0 and leaves the file: NSIS
  skips a `File` it cannot write (silent default Ignore). A file held after
  the check fails the uninstall with exit 4 ([Uninstall](#uninstall)).

## Path

A regular install appends its folder to the `Path` of its scope, so `qconvoy`
runs from a new prompt, and broadcasts `WM_SETTINGCHANGE`; an upgrade leaves
the one entry, and the uninstaller removes only entries naming the folder.

- `packaging/windows/path.ps1`, extracted to `$PLUGINSDIR` and run with
  Windows PowerShell, edits the value: an NSIS string holds 1024 characters,
  so `ReadRegStr` would cut a longer `Path`.
- The script reads and writes the value through the registry API as stored,
  keeping its type (`REG_EXPAND_SZ`) and every other entry unexpanded and
  unchanged.
- A failure is logged on the progress page, and in a silent run written to
  standard error with the exit code and output; it does not stop setup or
  the uninstaller.

## Starting programs

`RunHidden` (`run.nsh`) runs every program setup and the uninstaller start
(`qconvoy.exe`, `sc.exe`, PowerShell) other than the `EndPlugins` PowerShell
([below](#plugin-folder)): `CreateProcessW` with no window,
standard output and error to a file in `$PLUGINSDIR`, a 5-minute deadline,
and the exit code and output returned.

- The output file is open for reading and writing, shared for reading only,
  until `RunHidden` has read it back, so no other process can change it.
- `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` limits what the program inherits to
  that file's handle; other inheritable handles of setup stay with setup.

Do not use `nsExec` for a native program: on arm64 Windows, an arm64 program
started through `nsExec` from the x64 setup exits `0xC0000017` before its
first line runs; the same launch with a file in place of `nsExec`'s pipes
runs it (measured on `windows-11-arm`).

## Plugin folder

On arm64 Windows, `EndPlugins` (`plugins.nsh`) ends every run of setup, the
uninstaller and `uninstall.exe` by handing `$PLUGINSDIR` to PowerShell, so no
run leaves the folder in `%TEMP%` or queues it for deletion at restart.

- Cause: the x64 programs run under emulation, and the XtaCache service holds
  each plugin DLL open while it is loaded and for under 30 ms after NSIS
  unloads it. NSIS unloads `System.dll` and `nsDialogs.dll` only in its exit
  clean-up, directly before it deletes `$PLUGINSDIR`, so that delete fails on
  them, and an elevated run queues the folder for deletion at restart
  (measured on `windows-11-arm`; with XtaCache stopped, nothing is left).
- `EndPlugins` starts `$SYSDIR\WindowsPowerShell\v1.0\powershell.exe` with no
  window and no inherited handle. PowerShell waits up to 60 s for the process
  to exit, then deletes the folder, retrying every 200 ms for up to 30 s; the
  process ID and the folder reach it in environment variables
  (`QCONVOY_PLUGINS_*`). `EndPlugins` then sets `$PLUGINSDIR` to "" with
  `UnsafeStrCpy`, so the exit clean-up deletes and queues nothing.
- `${QUIT}` calls `EndPlugins` before every `Quit`; `.onGUIEnd`, and
  `.onInstSuccess` and `.onInstFailed` in a silent run, call it at the other
  ends, as do their `un.` counterparts. No plugin call may follow it.
- On x64 Windows, or when PowerShell does not start, `EndPlugins` does
  nothing and NSIS deletes the folder at exit.

## Folder refusals

- The directory page refuses a regular install into a folder holding
  `portable.txt` or `qconvoy.toml`, which would run portable. It refuses a
  portable copy into a folder holding `uninstall.exe`, under
  `$PROGRAMFILES64`, `$PROGRAMFILES32` or `$WINDIR`, or one it cannot write.
  Silent setup exits 2 with the reason on standard error.
- `CheckProgramFiles` refuses an all-users install outside `$PROGRAMFILES64`,
  where a standard user could replace `qconvoy.exe`, a desktop program or
  `uninstall.exe` before an administrator runs it, or a program the system
  `Path` finds:
  - `NormalizePath` resolves `.` and `..` with `GetFullPathName`, then
    expands 8.3 names with `GetLongPathName`; a folder that does not exist
    yet keeps its short names and is refused.
  - The path must start with `$PROGRAMFILES64\`, compared without case, so
    the Program Files root and a sibling such as `C:\Program Files2` are
    refused.
  - Junctions and links are not resolved: only an administrator can create
    one under Program Files.
  - An existing all-users install outside Program Files (installed with `/D=`
    by an earlier setup) is refused and stays installed.
  - The directory page shows the refusal and stays; the elevated instance
    runs the same check, and the install section runs it again before
    writing anything. Silent setup exits 2 (`OUTSIDE_PROGRAM_FILES_EXIT`)
    with the standard error line below.

| Case | Dialog | Standard error |
|---|---|---|
| Folder outside Program Files | "An installation for all users must be in a folder under <Program Files>. Choose a folder there, or go back and install for the current user only." | `QConvoy setup: <folder> is not under <Program Files>. An installation for all users must be in a folder under <Program Files>; use /D= a folder there, or /USER.` |
| Existing all-users install outside Program Files | "QConvoy is installed for all users in <folder>, which is not under <Program Files>. Uninstall it, then run setup again." | `QConvoy setup: QConvoy is installed for all users in <folder>, which is not under <Program Files>. Uninstall it, then run setup again.` |

## Temporary folder

Setup, the uninstaller and `uninstall.exe` call `UseSafeTemp` (`temp.nsh`)
first in `.onInit` or `un.onInit`. In an elevated run it sets `$TEMP` to
Program Files, so `$PLUGINSDIR`, with the plugin DLLs and `path.ps1`, is
created there. An unelevated run uses `%TEMP%`.

- `%TEMP%` does not serve an elevated run: the user may rename any folder in
  it, whatever that folder's DACL, and put another in its place while no file
  in it is open.
- An elevated setup or `uninstall.exe` that cannot create a folder in Program
  Files exits 2 with a message.

## Programs in a current-user install

A current-user install is in a folder the user can write, so an elevated run
must not start a program there with administrator rights (`limited.nsh`).

- `NeedsLimited` applies when the process has the elevated half of a split
  token (`TokenElevationTypeFull`) and the folder is neither under Program
  Files nor the all-users install's.
- `uninstall.exe` then runs itself again with the same arguments and
  `LimitedToken`, before it copies or runs anything from the folder. It passes
  on its standard output and error and exits with the second run's exit code.
- Setup runs the uninstaller of a current-user install it replaces the same
  way (`RunOldUninstaller`). When that does not start, the old install stays
  and setup goes on.
- `LimitedToken` is a copy of the process's own token with Administrators for
  deny only, no administrator privilege and medium integrity
  (`CreateRestrictedToken`, `LUA_TOKEN`). It needs no signed-in shell, and the
  account, its profile and its `HKCU` stay the same.
- `uninstall.exe` exits 2 when it cannot start the second run, as from another
  administrator's account that cannot read the folder without elevation.
- An elevated account with no split token (UAC off, the built-in
  Administrator) uninstalls with its own token.
- `uninstall.exe` is in the same folder, so this does not cover a replaced
  `uninstall.exe` that an administrator starts.

## PowerShell environment

`ClearEnvironment` (`environment.nsh`) runs before each PowerShell start of
setup, the uninstaller and `uninstall.exe`. It removes every `COR_*`,
`CORECLR_*` and `COMPLUS_*` variable and sets `PSModulePath` to the Windows
folder's modules. An elevated run inherits the user's environment, where these
can name a DLL or a module folder that PowerShell loads.

## Uninstall

- `scripts/nsis-files.py` writes `files.nsh`, sorted by name: a `File` per
  stage file, a `Push`/`Call` per file for the uninstaller's delete and for
  the held-file and leftover checks, and an `RMDir` per folder
  ([testing](../TESTING.md)).
- `uninstall.exe` (`uninstall.nsi`) copies `uninstall-worker.exe`, the NSIS
  uninstaller, to a new `ns*.tmp` folder and runs the copy with
  its arguments, adding `_?=<its folder>` when they hold none. It waits and
  exits with the copy's exit code. NSIS's own uninstaller started without
  `_?=` copies itself to `%TEMP%`, starts the copy and exits 0 at once, so a
  caller never sees the result.
  - The copy inherits the standard output and error of `uninstall.exe`, or
    its caller's console, and no other handle.
  - An elevated `uninstall.exe` creates the folder in Program Files, with
    owner and DACL Administrators only, from creation. An unelevated one
    uses `%TEMP%`.
    - `MakeCopyDir` sets `TMP` and `TEMP` for the copy to Program Files too
      ([temporary folder](#temporary-folder)).
    - A name that exists, a link included, fails the folder's creation.
  - The folder is not `$PLUGINSDIR`: NSIS deletes that at exit and queues
    for deletion at restart what it cannot delete, which would be the copy
    the `/FINISH` run uses.
  - After a run without `_?=` that exited 0, `uninstall.exe` starts
    PowerShell (`$SYSDIR\WindowsPowerShell\v1.0\powershell.exe`, no window,
    no inherited handle) and exits. PowerShell runs the copy with `/FINISH`
    and waits for it. When every installed file and `uninstall-worker.exe`
    are gone, that run deletes `uninstall.exe` and then the folder, with the
    retries below. The entry is already gone, so a `uninstall.exe` it cannot
    delete stays without one. PowerShell then deletes the copy's folder,
    retrying every 200 ms for up to 10 s. The paths reach it in environment
    variables (`QCONVOY_FINISH_*`), never as script text.
  - After any other run, `uninstall.exe` deletes the copy's folder with the
    same retry before it exits.
  - Nothing queues a restart delete for the copy. When PowerShell does not
    start, `uninstall.exe` runs the `/FINISH` copy itself, and the copy
    stays in its folder.
  - Started unelevated for an all-users install, the copy starts
    `uninstall.exe` elevated and exits 0, so the unelevated `uninstall.exe`
    runs `/FINISH`, which deletes nothing while installed files remain, then
    removes its copy. The elevated `uninstall.exe` makes and removes its own
    copy.
- The uninstaller removes exactly the installed files,
  `uninstall-worker.exe`, the shortcuts, its `Path` entry and then the
  registry key; the settings under `%APPDATA%\QConvoy` stay.
- Every delete retries every 200 ms for up to 10 s. `DeleteInstalled`
  covers the installed files and queues no restart delete:
  a queued delete would remove the same file of a reinstall made before the
  restart, and a file left fails the uninstall instead (below).
  It covers `uninstall-worker.exe` and the `/FINISH` delete of
  `uninstall.exe` too. `DeleteWithRetry` covers the shortcuts and then
  queues one still held for deletion at the next restart
  (`PendingFileRenameOperations`, which needs an elevated uninstaller).
  Deleting the install folder retries the same way and stops at once when
  the folder holds an entry the install did not write, which stays.
- After the deletes, `LeftFile` checks each installed file, `CheckLauncher`
  opens `uninstall.exe` for `DELETE`, retrying for up to 10 s while it fails
  with `ERROR_ACCESS_DENIED`, and `uninstall-worker.exe` is deleted last.
  Any other failure passes: the running `uninstall.exe` always fails the open.
  When a file is still there or the open is denied, the uninstaller keeps `uninstall.exe`, `uninstall-worker.exe`
  and the Installed apps entry so it can run again, still removes the
  shortcuts and the `Path` entry, and exits 4 (`LEFT_FILES_EXIT`) with
  `QConvoy uninstall: could not delete <file> in <folder>. Close the program
  using it and run the uninstaller again.` on standard error; interactively
  it shows the same text in a message box. A file the user added does not
  count.
- Run in place (`_?=`), as setup runs the uninstaller of an install it
  replaces, the uninstaller leaves `uninstall.exe` and the folder to its
  caller.
- `uninstall.exe` exits 2 with a message when `uninstall-worker.exe` is
  missing, its copy cannot be made or started, or it cannot give up
  administrator rights ([current-user install](#programs-in-a-current-user-install)).

## Resources and bitmaps

- The file properties carry the version, `QConvoy` as company and the
  copyright. FileDescription is "QConvoy <version> Setup" for the setup and
  "QConvoy <version> Uninstall" for `uninstall.exe` and
  `uninstall-worker.exe`. The installer and uninstaller use
  `packaging/icons/qconvoy.ico`.
- Setup is DPI-aware (`ManifestDPIAware`), so the image controls grow with
  the display scale, and MUI stretches its 100% bitmap to fit, which blurs
  it. `SetWelcomeArt` and `SetHeaderArt` (`SCALED_ART`) replace it with the
  scale whose bitmap width is nearest the control's client width, a tie
  taking the larger, extracted to `$PLUGINSDIR` and loaded at its own size.
  They run from the welcome and finish show functions and from
  `HeaderArtGuiInit` (setup's and the uninstaller's GUI init).
- `SS_CENTERIMAGE` and the bitmap's background color on the control center a
  smaller or clip a larger bitmap without resizing the control.
