# Windows setup

The NSIS setup and uninstaller of the Windows targets, built by
`scripts/windows-setup.sh` from `packaging/windows/qconvoy.nsi`
([installers and packages](../README.md#installers-and-packages)).

`qconvoy.nsi` builds an `amd64-unicode` installer for both Windows targets; on
arm64 it runs under x64 emulation and installs the arm64 programs.

`scripts/windows-setup.sh STAGE OUT.exe` builds one setup from the folder of
files it installs: `qconvoy.exe`, `qconvoy-send.exe`, `qconvoy-receive.exe`,
the notices and `guide.html`. It reads `QCONVOY_VERSION_FULL`,
`QCONVOY_PKGTOOLS` (makensis 3.09 in `nsis/`), `QCONVOY_ART` (the bitmaps and
`art.nsh` in `nsis/`), `SOURCE_DATE_EPOCH` and, when signing, `QCONVOY_SIGN`.
`scripts/package.sh` calls it.

Setup and its uninstaller run unelevated (`RequestExecutionLevel user`,
manifest `asInvoker`); per-user and portable installs never raise UAC. When
setup is not elevated, Next on the type page with All users selected starts
setup again through `ExecShell` with the `runas` verb, which raises UAC, and
exits. The new instance gets `/MACHINE /ELEVATED`, plus `/DESKTOP`, `/WINGET`
and `/D=<folder>` when given, and `/ELEVATED` skips the welcome, license and
type pages: it opens on the folder page with Back disabled. A declined prompt
keeps the type page and says so. `ExecShell` is stock NSIS, so setup needs no
UAC plugin. An all-users uninstaller started unelevated starts `uninstall.exe`
again the same way. A silent all-users install (`/MACHINE`) or uninstall from
an unelevated caller exits 5 and writes the reason to standard error (the
inherited handle, else the calling console). Without elevation the default
choice is an existing per-user install, then an existing all-users one (not
for `/S`), then the current user; elevated, an existing all-users install,
then a per-user one, then all users (the current user for `/S`).

| Choice | Folder | Writes |
|---|---|---|
| All users (`/MACHINE`) | `$PROGRAMFILES64\QConvoy`, or another folder under `$PROGRAMFILES64` | `uninstall.exe`; the folder in the system `Path`; `HKLM` Installed apps entry `...\Uninstall\QConvoy`, DisplayName "QConvoy" (`DisplayIcon` `qconvoy-send.exe`, publisher "QConvoy", version, size); Start menu shortcuts "QConvoy Send" and "QConvoy Receive" for all users |
| Current user (`/USER`) | `$LOCALAPPDATA\Programs\QConvoy` | The same under `HKCU` (the folder in `HKCU\Environment` `Path`) and the user's Start menu, except the Installed apps entry: `...\Uninstall\QConvoy.User`, DisplayName "QConvoy (current user)" (the `UserEntryName` string) |
| Portable (`/PORTABLE`) | `$DOCUMENTS\QConvoy` by default | `portable.txt`, the archives' marker, unless one exists; nothing else |

- Setup registers no file type and no Explorer verb.
- The license page shows `LICENSE` (Apache-2.0) with a Next button and asks
  for no acceptance; the line above the text reads "Press Page Down to see the
  rest of the license."
- The finish page has Run QConvoy Send, checked, and Create desktop shortcuts,
  unchecked and hidden for portable; `/DESKTOP` selects the shortcuts in a
  silent install. The shortcuts go on the common desktop for all users and on
  the user's desktop for the current user. Setup never removes one; the
  uninstaller does, retrying each shortcut for up to 10 s while another
  process holds it open. Run QConvoy Send executes
  `explorer.exe <folder>\qconvoy-send.exe`: Explorer hands the file to the
  running shell, which starts it with the signed-in user's unelevated token, so
  an all-users install started as administrator does not run QConvoy Send
  elevated. A silent install starts nothing.
- The WinGet manifests map setup's exit 2 to `invalidParameter`, exit 7 to
  `packageInUse` and exit 8 to `fileInUse`
  ([WinGet](../../docs/distribution.md#winget)); a winget uninstall gets no
  code.
- `/WINGET` makes a regular install write `package.txt`, one line `winget`,
  beside the programs; the update check then points the user at WinGet. A
  regular install without `/WINGET` keeps a `package.txt` already there, a
  portable copy ignores the switch, and the uninstaller deletes the file.
- Receive service (`service.nsh`): the components page, after the folder page and skipped
  for portable, holds the optional section `SecService`, unchecked. For the
  current user `ComponentsPre` greys it with the text "Receive service
  (requires an install for all users)": a service running a `qconvoy.exe` the
  user can replace runs that user's code with the service's rights. When the
  service is registered (`HKLM\SYSTEM\CurrentControlSet\Services\QConvoyReceive`
  has an `ImagePath`) the section shows selected and greyed, and its page is
  skipped. The page takes Port (7655), Landing folder
  (`C:\ProgramData\QConvoy\landing`), Generate a new key or Import a key
  file, and Start the service now (checked). The section runs `"<folder>\qconvoy.exe"
  service install --port <n> --landing "<folder>" --generate-key|--key-file
  "<file>" [--start]` after the files, and the finish page shows its
  output, with the fingerprint, where `sender.key` is and any replaced key's fingerprint, in a read-only box
  with a scroll bar between a one-line finish text and the check boxes. A
  failure shows the output in a message box, or the exit code when there is
  none; when the service is registered after a failure, the box names it
  installed but not running and the finish page shows the output too. A trailing
  backslash is stripped from the landing folder, since it would escape the
  argument's closing quote.
- `/SERVICE` selects the section for `/MACHINE`, with `/PORT=`, `/LANDING=`
  and `/KEYFILE=` (none means a generated key) and Start the service now. The
  type page's elevated restart passes them on. A silent `/SERVICE` for the
  current user or portable exits 2, as does a `/PORT=` outside 1 to 65535 or
  a `/KEYFILE=` file that does not exist; a failed `service install` exits 6
  (`SERVICE_EXIT`) after the files are installed. Each writes the reason to
  standard error.
- Setup over an install with a registered service runs `sc.exe stop
  QConvoyReceive` before the running-program check, waits up to 30 s for
  `qconvoy.exe` to unload, and runs `sc.exe start QConvoyReceive` after the
  files when the stop succeeded. Every uninstaller first runs `qconvoy.exe
  service remove`, which removes the service only when this folder's
  `qconvoy.exe` registered it; an all-users uninstaller logs a failure, and
  in a silent run writes it to standard error, and goes on.
- An existing install sets the default folder and the default choice. A
  regular install in another folder of the same scope is uninstalled first.
  Each scope reads only its own key (`UNINSTKEY`, `USER_UNINSTKEY`), and so
  does the uninstaller, which takes its scope from whether `HKLM` `QConvoy`
  names its folder. Windows merges two Installed apps entries with the same
  key name, DisplayName and version into one, which then runs only the
  all-users uninstaller.
- A per-user install needs `$LOCALAPPDATA`, which NSIS reads from the shell
  and which is empty when the profile variables name another user's profile.
  The type page refuses For me only with a message; silent setup exits 3 and
  writes the reason to standard error. `/D` does not lift the refusal.
- An upgrade overwrites the installed files. Settings in `%APPDATA%\QConvoy`,
  and `portable.txt` and `qconvoy.toml` in a portable folder, stay.
- Before changing anything, setup checks the install folder and the folder of
  an install it replaces, and the uninstaller its own folder, for a running
  QConvoy (`IsRunning`): opening `qconvoy.exe`, `qconvoy-send.exe` or
  `qconvoy-receive.exe` for write fails with `ERROR_SHARING_VIOLATION` while a
  process has it loaded, whatever the sharing mode, so a scanner's handle does
  not count. `CloseRunning` then asks the user to close QConvoy, with Retry and
  Cancel; Cancel exits 1 and changes nothing. A silent run exits 7 instead and
  writes `QConvoy setup: QConvoy is running from <folder>. Close QConvoy and
  run setup again.`, or the `QConvoy uninstall:` line, to standard error. An
  uninstaller started without `_?=<folder>` runs from a copy in `%TEMP%` and
  returns at once, so only `uninstall.exe /S _?=<folder>` returns the code.
- After the running check, `CloseHeld` checks the same folders, in every
  scope, for a file another program holds open: `HeldFile` opens the file
  through `CreateFileW` with full sharing and treats `ERROR_SHARING_VIOLATION`
  as held. The uninstaller requests `DELETE` for each file it deletes, setup
  `GENERIC_WRITE` and `DELETE` for each file it writes (`QCONVOY_FIND_HELD` in
  `files.nsh`). The prompt and Cancel are as for a running QConvoy; a silent
  run exits 8 and writes `QConvoy setup: another program has <file> open in
  <folder>. Close that program and run setup again.`, or the `QConvoy
  uninstall:` line. Without the check a silent run exits 0 and leaves the
  file: NSIS skips a `File` it cannot write (silent default Ignore), and an
  unelevated uninstaller cannot schedule a restart delete.
- A regular install appends its folder to the `Path` of its scope, so
  `qconvoy` runs from a new prompt, and broadcasts `WM_SETTINGCHANGE`; an
  upgrade leaves the one entry, and the uninstaller removes only entries
  naming the folder. `packaging/windows/path.ps1`, which setup extracts to
  `$PLUGINSDIR` and runs with Windows PowerShell, edits the value: an NSIS
  string holds 1024 characters, so `ReadRegStr` would cut a longer `Path`.
  The script reads and writes the value through the registry API as stored,
  keeping its type (`REG_EXPAND_SZ`) and every other entry unexpanded and
  unchanged. A failure is logged on the progress page, and in a silent run
  written to standard error with the exit code and output; it does not stop
  setup or the uninstaller.
- `RunHidden` (`run.nsh`) runs every program setup and the uninstaller start
  (`qconvoy.exe`, `sc.exe`, PowerShell): `CreateProcessW` with no window,
  standard output and error to a file in `$PLUGINSDIR`, a 5-minute deadline,
  and the exit code and output returned. Do not use `nsExec` for a native
  program: on arm64 Windows, an arm64 program started through `nsExec` from
  the x64 setup exits `0xC0000017` before its first line runs; the same
  launch with a file in place of `nsExec`'s pipes runs it (measured on
  `windows-11-arm`).
- The directory page refuses a regular install into a folder holding
  `portable.txt` or `qconvoy.toml`, which would run portable, and a portable
  copy into a folder holding `uninstall.exe`, under `$PROGRAMFILES64`,
  `$PROGRAMFILES32` or `$WINDIR`, or one it cannot write. Silent setup exits 2
  instead and writes the reason to standard error.
- `CheckProgramFiles` refuses an all-users install outside
  `$PROGRAMFILES64`, where a standard user could replace `qconvoy.exe`, a
  desktop program or `uninstall.exe` before an administrator runs it, or a
  program the system `Path` finds. `NormalizePath` resolves `.` and `..` with
  `GetFullPathName`, then expands 8.3 names with `GetLongPathName`; a folder
  that does not exist yet keeps its short names and is refused. The path must
  start with `$PROGRAMFILES64\`, compared without case, so the Program Files
  root and a sibling such as `C:\Program Files2` are refused. Junctions and
  links are not resolved: only an administrator can create one under Program
  Files. An existing all-users install outside Program Files (installed with
  `/D=` by an earlier setup) is refused and stays installed. The directory
  page shows the refusal and stays; the elevated instance runs the same
  check. The install section runs it again before writing anything. Silent
  setup exits 2 (`OUTSIDE_PROGRAM_FILES_EXIT`) and writes the standard error
  line instead.

| Case | Dialog | Standard error |
|---|---|---|
| Folder outside Program Files | "An installation for all users must be in a folder under <Program Files>. Choose a folder there, or go back and install for the current user only." | `QConvoy setup: <folder> is not under <Program Files>. An installation for all users must be in a folder under <Program Files>; use /D= a folder there, or /USER.` |
| Existing all-users install outside Program Files | "QConvoy is installed for all users in <folder>, which is not under <Program Files>. Uninstall it, then run setup again." | `QConvoy setup: QConvoy is installed for all users in <folder>, which is not under <Program Files>. Uninstall it, then run setup again.` |

- `scripts/nsis-files.py` writes `files.nsh`: a `File` per stage file, a
  `Delete /REBOOTOK` and `RMDir /REBOOTOK` per file and folder for the
  uninstaller, and a `Push`/`Call` per file for the held-file check, sorted by
  name; `scripts/nsis-files-test.py`, run by `scripts/check.sh`, checks that
  the three lists name the same files. The uninstaller removes exactly those,
  `package.txt`, `uninstall.exe`, the shortcuts and then the registry key; the
  settings under `%APPDATA%\QConvoy` stay. Deleting `uninstall.exe` and the
  install folder retries for up to 10 s, as shortcuts do; the folder retry
  stops at once when the folder holds an entry the install did not write,
  which stays. A file held open after the held-file check, or a held folder,
  which the check does not cover, is deleted at the next restart
  (`PendingFileRenameOperations`, which needs an elevated uninstaller; an
  unelevated one leaves it). Run in place (`_?=`), as setup runs the
  uninstaller of an install it replaces, the uninstaller leaves
  `uninstall.exe` and the folder to its caller.
- The file properties carry the version, `QConvoy` as company and the
  copyright. The installer and uninstaller use
  `packaging/icons/qconvoy.ico`. `qconvoy.exe` and `qconvoy-send.exe` carry
  `qconvoy.ico` and `qconvoy-receive.exe`
  `qconvoy-receive.ico` as icon resource 1, which the build scripts of
  `qconvoy-cli` and `qconvoy-gui` compile to a `.res` for the linker.
- Bitmaps: setup is DPI-aware (`ManifestDPIAware`), so the image controls
  grow with the display scale, and MUI stretches its 100% bitmap to fit, which
  blurs it. `SetWelcomeArt` and `SetHeaderArt` (`SCALED_ART`), called from the
  welcome and finish show functions and from `HeaderArtGuiInit` (setup's and
  the uninstaller's GUI init), replace it with the scale whose bitmap width is
  nearest the control's client width, a tie taking the larger, extracted to
  `$PLUGINSDIR` and loaded at its own size. `SS_CENTERIMAGE` and the bitmap's
  background color on the control center a smaller or clip a larger bitmap
  without resizing the control.
- Signing: with `QCONVOY_SIGN` set, `windows-setup.sh` passes the command as
  `-DSIGN_UNINSTALLER` and `-DSIGN_INSTALLER`, which turn on
  `!uninstfinalize` and `!finalize`: makensis runs it on the uninstaller
  before storing it in the setup, then on the finished setup. Without it
  neither is defined and the setup is unsigned.
- Reproducible output: `windows-setup.sh` copies the stage and the bitmaps,
  dates every copy `SOURCE_DATE_EPOCH` (makensis stores file times) and
  writes `LICENSE.txt` with CRLF line endings, so the same inputs give a
  byte-identical setup.
