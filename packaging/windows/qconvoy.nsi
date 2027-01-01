; QConvoy setup for one Windows target. scripts/windows-setup.sh runs makensis
; with:
;   VERSION     the version text (0.1.0-rc1)
;   VI_VERSION  four numbers for the file properties (0.1.0.0)
;   FILES       files.nsh, which scripts/nsis-files.py writes for the stage
;   ART         the folder holding the welcome and header bitmaps and art.nsh
;   LAUNCHER    uninstall.exe, built from uninstall.nsi
;   ICON, LICENSE, OUTFILE
; and one of:
;   WORKER_OUT  where to copy the uninstaller, which then carries the file
;               description "Uninstall"; OUTFILE is discarded
;   WORKER_FILE the uninstaller a WORKER_OUT build wrote, which setup installs
; NSIS gives the uninstaller the setup's version information, hence the two
; builds. Optional SIGN_INSTALLER and SIGN_UNINSTALLER name a command makensis
; runs on the build host with the file as its argument.
;
; Silent use: /S plus /MACHINE, /USER or /PORTABLE, optionally /DESKTOP, and
; optionally /D=<folder> as the last argument. /S alone installs for the
; current user, or upgrades the all-users install when the caller is elevated
; and one exists. /DESKTOP adds the desktop shortcuts to a regular install.
; A silent install never starts QConvoy; /MACHINE needs an elevated
; caller and otherwise exits 5 with a message on standard error. A per-user
; install exits 3 with a message when Windows gives no $LOCALAPPDATA. A folder
; CheckDir refuses exits 2, with the reason on standard error. /MACHINE
; outside $PROGRAMFILES64, or over an all-users install outside it, exits
; ${OUTSIDE_PROGRAM_FILES_EXIT} the same way. Setup and the
; uninstaller exit 7 with a message,
; changing nothing, while a QConvoy program runs from a folder they would
; change, and exit 8 the same way while another program holds a file there
; open. The uninstaller exits ${LEFT_FILES_EXIT} with a message when an
; installed file is still there after the deletes.
;
; Setup runs unelevated. Choosing all users on the type page starts setup
; again through ShellExecute's runas verb with /MACHINE /ELEVATED and the
; switches given, and this instance exits; /ELEVATED starts the elevated one
; at the folder page. An elevated setup for the current user or portable runs
; itself again without administrator rights, with /LIMITED, and exits with that
; run's exit code (current-user.nsh). portable.txt or qconvoy.toml in the folder
; selects portable mode, so a per-machine or per-user install refuses a folder
; holding either; only /PORTABLE writes portable.txt, and keeps an existing one.
;
; /SERVICE (all users only) selects the Receive service component: setup runs
; "qconvoy service install" with /PORT=<n> (default 7655), /LANDING=<folder>,
; /KEYFILE=<file> (none keeps an existing service key or generates one) and
; /ALLOW=<addresses> (none keeps an existing list), then starts the service.
; With a service registered, setup changes the ones given and keeps the rest;
; with none given it keeps them all. qconvoy checks the addresses.
; A silent /SERVICE for the current user or portable, and an /ALLOW= that is
; empty or that no service would get, exit 2 with a message. So does a switch
; or an argument setup does not know, before anything is changed or elevated;
; a failed service install exits 6 the same way after the files are in place.
; A registered service that runs is stopped while the files change and started
; again, also when setup refuses or the user cancels. Every uninstaller stops
; the service of its folder, and runs "qconvoy service remove" once its checks
; pass (service-control.nsh). When the uninstaller of an install that setup
; replaces fails, setup installs nothing and exits 4, 7 or 8 as it did, else 2.
;
; A regular install adds its folder to the Path of its scope (HKCU\Environment
; for the current user, the system Path for all users) and the uninstaller
; removes that entry (path.nsh).

Unicode true
Target amd64-unicode
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!ifdef WORKER_OUT
  !ifdef SIGN_UNINSTALLER
    !uninstfinalize '${SIGN_UNINSTALLER} "%1"' = 0
  !endif
  !uninstfinalize 'cp "%1" "${WORKER_OUT}"' = 0
!else ifdef WORKER_FILE
  ; The uninstall code builds nothing here: setup installs WORKER_FILE.
  !pragma warning disable 6020
!else
  !error "define WORKER_OUT or WORKER_FILE"
!endif
!ifdef SIGN_INSTALLER
  !finalize '${SIGN_INSTALLER} "%1"' = 0
!endif

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include nsDialogs.nsh
!include Sections.nsh
!include "${FILES}"
!include "${ART}/art.nsh"

; The Installed apps keys: HKLM QConvoy for all users, HKCU QConvoy.User for
; the current user. Windows merges two entries with the same key name,
; DisplayName and version into one.
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy"
!define USER_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy.User"
!define SEND_LINK "QConvoy Send.lnk"
!define RECEIVE_LINK "QConvoy Receive.lnk"
; The exit code of a silent all-users install refused outside $PROGRAMFILES64.
!define OUTSIDE_PROGRAM_FILES_EXIT 2
; The longest command line setup takes (ReadSwitches).
!define MAX_COMMAND_LINE 880
; The exit code of a silent setup whose service install failed.
!define SERVICE_EXIT 6
; The exit code of an uninstall that could not delete an installed file.
!define LEFT_FILES_EXIT 4
; The uninstaller this script writes. uninstall.exe (uninstall.nsi) runs it
; from a copy and returns its exit code.
!define WORKER "uninstall-worker.exe"
!define SERVICE_NAME "QConvoyReceive"
; Its display name until "qconvoy service install" ends (windows_scm.rs).
!define SERVICE_UNFINISHED "QConvoy Receive (installation not finished)"
!define SERVICE_KEY "SYSTEM\CurrentControlSet\Services\QConvoyReceive"

Name "QConvoy"
OutFile "${OUTFILE}"
BrandingText "QConvoy ${VERSION}"
; The English defaults end the captions with a space.
Caption "QConvoy Setup"
UninstallCaption "QConvoy Uninstall"
InstallDir ""
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${VI_VERSION}"
VIFileVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "QConvoy"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "QConvoy"
VIAddVersionKey "LegalCopyright" "Copyright 2026 Adam Dailey"
!ifdef WORKER_OUT
  VIAddVersionKey "FileDescription" "QConvoy ${VERSION} Uninstall"
  VIAddVersionKey "OriginalFilename" "${WORKER}"
!else
  VIAddVersionKey "FileDescription" "QConvoy ${VERSION} Setup"
  VIAddVersionKey "OriginalFilename" "qconvoy-setup.exe"
!endif

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
; MUI loads the 100% bitmaps; HeaderArtGuiInit and the welcome and finish show
; functions replace them with the display scale's.
!define MUI_WELCOMEFINISHPAGE_BITMAP "${ART}/welcome-100.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${ART}/welcome-100.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${ART}/header-100.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "${ART}/header-100.bmp"
!define MUI_CUSTOMFUNCTION_GUIINIT HeaderArtGuiInit
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.HeaderArtGuiInit
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_NOAUTOCLOSE
!define MUI_UNFINISHPAGE_NOAUTOCLOSE
; Apache-2.0 asks nothing of the user, so the license page asks for no
; acceptance.
!define MUI_LICENSEPAGE_BUTTON "$(^NextBtn)"
!define MUI_LICENSEPAGE_TEXT_TOP "Press Page Down to see the rest of the license."
!define MUI_LICENSEPAGE_TEXT_BOTTOM "QConvoy is distributed under the Apache License 2.0. Click Next to continue."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "&Run QConvoy Send"
!define MUI_FINISHPAGE_RUN_FUNCTION RunSend
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Create &desktop shortcuts"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcuts

Var Mode ; machine, user or portable
Var DirGiven
Var IsAdmin
Var ScopeMachine
Var ScopeUser
Var ScopePortable
Var MachineSwitch ; 1 when /MACHINE was given, and so on for the next ones
Var UserSwitch
Var PortableSwitch
Var DesktopSwitch ; 1 when /DESKTOP was given
Var SecondStart ; 1 in the instance the type page started, which opens on the folder page
Var LimitedSwitch ; 1 when /LIMITED was given
Var UninstKey ; UNINSTKEY or USER_UNINSTKEY, for $Mode or the uninstaller's scope
Var OutsidePF ; 1 when CheckDir refused an all-users folder outside $PROGRAMFILES64
Var SvcSwitch ; 1 when /SERVICE was given
Var SvcPort
Var SvcLanding
Var SvcAllow ; the addresses of /ALLOW=, joined by commas; "" without one
Var SvcKeyFile ; "" for the existing key, or a generated one when none exists
Var SvcHasKey ; 1 when ProgramData\QConvoy holds a receive.key at startup
Var SvcNewKey ; 1 when the page chose a new key over the existing one
Var SvcStart ; 1 for a service that runs at the end of setup
Var SvcIsRunning ; 1 when a registered service ran before setup did
Var SvcOldPort ; the registered service's port and landing folder, "" when unread
Var SvcOldLanding
Var SvcExists ; 1 when the service was registered before setup ran
Var SvcWasRunning ; 1 from StopService, which found the service running, until StartService
Var SvcRefreshed ; 1 when RefreshService dealt with the service
Var FilesChanged ; 1 once setup writes files
Var SvcDesc ; the component's description for $Mode
Var SvcOutput ; what "qconvoy service install" printed, for the finish page
Var OldSpelling ; how the Installed apps entry or Path spells $INSTDIR when not by its long name, else ""
Var LeftFile ; the first installed file the uninstall could not delete, else ""
Var SvcPortField
Var SvcLandingField
Var SvcReuse
Var SvcGenerate
Var SvcImport
Var SvcKeyField
Var SvcStartBox

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipOnSecondStart
!define MUI_PAGE_CUSTOMFUNCTION_SHOW WelcomeShow
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipOnSecondStart
!define MUI_PAGE_HEADER_TEXT "License"
!define MUI_PAGE_HEADER_SUBTEXT "The terms under which QConvoy is distributed."
!insertmacro MUI_PAGE_LICENSE "${LICENSE}"
Page custom ScopePage ScopePageLeave
!define MUI_PAGE_CUSTOMFUNCTION_SHOW DirectoryShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE DirectoryLeave
!insertmacro MUI_PAGE_DIRECTORY
!define MUI_PAGE_CUSTOMFUNCTION_PRE ComponentsPre
!define MUI_COMPONENTSPAGE_SMALLDESC
!insertmacro MUI_PAGE_COMPONENTS
Page custom ServicePage ServicePageLeave
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
!insertmacro MUI_PAGE_FINISH

!include "entry.nsh"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.FinishShow
; NSIS's English default ends with "Click Finish to close Setup."
!define MUI_FINISHPAGE_TEXT "QConvoy has been uninstalled from your computer.$EntryNote$\r$\n$\r$\nClick Finish to close the uninstaller."
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"

LangString UserEntryName ${LANG_ENGLISH} "QConvoy (current user)"
LangString EntryNoteText ${LANG_ENGLISH} "The files in $INSTDIR are removed. The account that installed QConvoy there keeps its entry in Installed apps and in Path. To clear them, install QConvoy in the same folder from that account, then uninstall it."

!include "stderr.nsh"
!insertmacro WRITE_STDERR ""
!insertmacro WRITE_STDERR "un."

!include "environment.nsh"
!insertmacro CLEAR_ENVIRONMENT ""
!insertmacro CLEAR_ENVIRONMENT "un."
!include "temp.nsh"
!insertmacro USE_SAFE_TEMP ""
!insertmacro USE_SAFE_TEMP "un."
!include "limited.nsh"
!include "start.nsh"
!include "plugins.nsh"
!insertmacro END_PLUGINS ""
!insertmacro END_PLUGINS "un."

; With ${QUIT}, these end every run with EndPlugins: the end of the wizard, or
; of a silent install or uninstall.
Function .onGUIEnd
  Call EndPlugins
FunctionEnd

Function .onInstSuccess
  ${If} ${Silent}
    Call EndPlugins
  ${EndIf}
FunctionEnd

; After an Abort in a section, the one in NSIS's box for a file it cannot write
; included. With pages, NSIS calls it when the user closes the window.
Function .onInstFailed
  Call RestoreService
  ${If} ${Silent}
    Call EndPlugins
  ${EndIf}
FunctionEnd

Function un.onGUIEnd
  Call un.EndPlugins
FunctionEnd

Function un.onUninstSuccess
  ${If} ${Silent}
    Call un.EndPlugins
  ${EndIf}
FunctionEnd

Function un.onUninstFailed
  ${If} ${Silent}
    Call un.EndPlugins
  ${EndIf}
FunctionEnd

!include "run.nsh"
!include "path.nsh"
!include "longpath.nsh"
!insertmacro NORMALIZE_PATH ""
!insertmacro NORMALIZE_PATH "un."
!insertmacro INSTALL_FOLDER ""
!insertmacro INSTALL_FOLDER "un."

!include "folder-name.nsh"
!include "recheck.nsh"

; Pushes 1 when a process has loaded qconvoy.exe, qconvoy-send.exe or
; qconvoy-receive.exe from the folder on the stack, else 0. Windows refuses
; write access to a loaded image with ERROR_SHARING_VIOLATION whatever the
; sharing mode, so a scanner's open handle does not count.
!macro IS_RUNNING UN
Function ${UN}IsRunning
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $3 0
  ${ForEach} $2 0 2 + 1
    ${If} $2 == 0
      StrCpy $1 "$0\qconvoy.exe"
    ${ElseIf} $2 == 1
      StrCpy $1 "$0\qconvoy-send.exe"
    ${Else}
      StrCpy $1 "$0\qconvoy-receive.exe"
    ${EndIf}
    ; GENERIC_WRITE, FILE_SHARE_READ|WRITE|DELETE, OPEN_EXISTING
    System::Call 'kernel32::CreateFileW(w r1, i 0x40000000, i 7, p 0, i 3, i 0, p 0) p .r1 ?e'
    Pop $4
    ${If} $1 == -1
      ${If} $4 == 32
        StrCpy $3 1
      ${EndIf}
    ${Else}
      System::Call 'kernel32::CloseHandle(p r1)'
    ${EndIf}
  ${Next}
  StrCpy $0 $3
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd
!macroend
!insertmacro IS_RUNNING ""
!insertmacro IS_RUNNING "un."

; Returns once no QConvoy program runs from the folder on the stack. Until
; then a silent run checks again (recheck.nsh), then writes the reason to
; standard error and exits 7, and an interactive one asks the user to close
; QConvoy: Retry checks again, Cancel exits 1.
!macro CLOSE_RUNNING UN WHO AGAIN
Function ${UN}CloseRunning
  Exch $0
  Push $1
  ${Do}
    Push $0
    Call ${UN}IsRunning
    Pop $1
    ${If} $1 == 0
      ${Break}
    ${EndIf}
    Call ${UN}Recheck
    Pop $1
    ${If} $1 == 1
      ${Continue}
    ${EndIf}
    ${If} ${Silent}
      Push "${WHO}: QConvoy is running from $0. Close QConvoy and run ${AGAIN} again."
      Call ${UN}WriteStderr
      Call ${UN}StartService
      SetErrorLevel 7
      ${QUIT}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "QConvoy is running from $0. Close every QConvoy window and command and click Retry, or click Cancel to leave QConvoy as it is." IDRETRY retry
    Call ${UN}StartService
    SetErrorLevel 1
    ${QUIT}
    retry:
  ${Loop}
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro CLOSE_RUNNING "" "QConvoy setup" "setup"
!insertmacro CLOSE_RUNNING "un." "QConvoy uninstall" "the uninstaller"

; Sets $R1 to the file on the stack, a path relative to the folder in $R0, when
; opening it for ACCESS fails with ERROR_SHARING_VIOLATION: another process
; holds it open without the sharing that access needs. Does nothing while $R1
; names a file.
!macro HELD_FILE UN ACCESS
Function ${UN}HeldFile
  Exch $0
  Push $1
  Push $2
  ${If} $R1 == ""
    StrCpy $1 "$R0\$0"
    ; FILE_SHARE_READ|WRITE|DELETE, OPEN_EXISTING
    System::Call 'kernel32::CreateFileW(w r1, i ${ACCESS}, i 7, p 0, i 3, i 0, p 0) p .r1 ?e'
    Pop $2
    ${If} $1 == -1
      ${If} $2 == 32
        StrCpy $R1 $0
      ${EndIf}
    ${Else}
      System::Call 'kernel32::CloseHandle(p r1)'
    ${EndIf}
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
; Setup overwrites a file (GENERIC_WRITE | DELETE); the uninstaller deletes it
; (DELETE).
!insertmacro HELD_FILE "" 0x40010000
!insertmacro HELD_FILE "un." 0x00010000

; Sets $R1 to the first file the run would change in the folder in $R0 that
; another program holds open, else "".
!macro FIND_HELD UN
Function ${UN}FindHeld
  StrCpy $R1 ""
  !insertmacro QCONVOY_EACH_FILE ${UN}HeldFile
FunctionEnd
!macroend
!insertmacro FIND_HELD ""
!insertmacro FIND_HELD "un."

; Returns once no other program holds open a file in the folder on the stack
; that the run would change. Until then a silent run checks again
; (recheck.nsh), then writes the reason to standard error and exits 8, and an
; interactive one asks the user to close that program: Retry checks again,
; Cancel exits 1.
!macro CLOSE_HELD UN WHO AGAIN
Function ${UN}CloseHeld
  Exch $R0
  Push $R1
  ${Do}
    Call ${UN}FindHeld
    ${If} $R1 == ""
      ${Break}
    ${EndIf}
    Push $R1
    Call ${UN}Recheck
    Pop $R1
    ${If} $R1 == 1
      Pop $R1
      ${Continue}
    ${EndIf}
    Pop $R1
    ${If} ${Silent}
      Push "${WHO}: another program has $R1 open in $R0. Close that program and run ${AGAIN} again."
      Call ${UN}WriteStderr
      Call ${UN}StartService
      SetErrorLevel 8
      ${QUIT}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Another program has $R1 open in $R0. Close that program and click Retry, or click Cancel to leave QConvoy as it is." IDRETRY retry
    Call ${UN}StartService
    SetErrorLevel 1
    ${QUIT}
    retry:
  ${Loop}
  Pop $R1
  Pop $R0
FunctionEnd
!macroend
!insertmacro CLOSE_HELD "" "QConvoy setup" "setup"
!insertmacro CLOSE_HELD "un." "QConvoy uninstall" "the uninstaller"

; SCALED_ART defines ${UN}${FUNC}: sets the static control on the stack to
; FILE-<scale>.bmp unstretched, for the scale whose width (WIDTH at 100%) is
; nearest the control's client width, deletes the control's previous bitmap
; and pushes the new one. SS_CENTERIMAGE keeps the control's size and centers
; the bitmap; BACKGROUND, the bitmap's own, fills any margin.
!macro ART_NEAREST width scale
  IntOp $4 ${width} * ${scale}
  IntOp $4 $4 + 50
  IntOp $4 $4 / 100
  IntOp $4 $4 - $2
  ${If} $4 < 0
    IntOp $4 0 - $4
  ${EndIf}
  ; Ascending scales: a tie takes the larger bitmap.
  ${If} $4 <= $5
    StrCpy $5 $4
    StrCpy $3 ${scale}
  ${EndIf}
!macroend

!macro ART_EXTRACT file scale
  ${If} $3 == ${scale}
    File "/oname=$PLUGINSDIR\${file}-${scale}.bmp" "${ART}/${file}-${scale}.bmp"
  ${EndIf}
!macroend

!macro SCALED_ART UN FUNC FILE WIDTH BACKGROUND
Function ${UN}${FUNC}
  System::Store "S"
  Pop $0
  System::Call 'user32::GetClientRect(pr0,@r1)'
  System::Call '*$1(i,i,i.r2,i)'
  StrCpy $3 100
  StrCpy $5 999999
  !insertmacro ART_FOR_EACH_SCALE ART_NEAREST ${WIDTH}
  InitPluginsDir
  !insertmacro ART_FOR_EACH_SCALE ART_EXTRACT ${FILE}
  ${NSD_AddStyle} $0 ${SS_CENTERIMAGE}
  SetCtlColors $0 "" ${BACKGROUND}
  System::Call 'user32::LoadImageW(p 0, w "$PLUGINSDIR\${FILE}-$3.bmp", i ${IMAGE_BITMAP}, i 0, i 0, i ${LR_LOADFROMFILE}) p .r1'
  SendMessage $0 ${STM_SETIMAGE} ${IMAGE_BITMAP} $1 $2
  ${If} $2 P<> 0
    System::Call 'gdi32::DeleteObject(p r2)'
  ${EndIf}
  Push $1
  System::Store "L"
FunctionEnd
!macroend
!insertmacro SCALED_ART "" SetWelcomeArt welcome ${ART_WELCOME_WIDTH} ${ART_WELCOME_BACKGROUND}
!insertmacro SCALED_ART "un." SetWelcomeArt welcome ${ART_WELCOME_WIDTH} ${ART_WELCOME_BACKGROUND}
!insertmacro SCALED_ART "" SetHeaderArt header ${ART_HEADER_WIDTH} ${ART_HEADER_BACKGROUND}
!insertmacro SCALED_ART "un." SetHeaderArt header ${ART_HEADER_WIDTH} ${ART_HEADER_BACKGROUND}

; The header bitmap (control 1046) lasts as long as the window, as MUI's does.
!macro HEADER_ART_GUIINIT UN
Function ${UN}HeaderArtGuiInit
  Push $0
  GetDlgItem $0 $HWNDPARENT 1046
  Push $0
  Call ${UN}SetHeaderArt
  Pop $0
  Pop $0
FunctionEnd
!macroend
!insertmacro HEADER_ART_GUIINIT ""
!insertmacro HEADER_ART_GUIINIT "un."

; MUI deletes the page's bitmap variable when the page closes.
Function WelcomeShow
  Push $mui.WelcomePage.Image
  Call SetWelcomeArt
  Pop $mui.WelcomePage.Image.Bitmap
FunctionEnd

Function un.FinishShow
  Push $mui.FinishPage.Image
  Call un.SetWelcomeArt
  Pop $mui.FinishPage.Image.Bitmap
FunctionEnd

; Pushes 1 when $INSTDIR is $0 or under it, else 0.
Function IsUnder
  StrLen $1 $0
  StrCpy $2 $INSTDIR $1
  ${If} $2 != $0
    Push 0
    Return
  ${EndIf}
  StrCpy $2 $INSTDIR 1 $1
  ${If} $2 == ""
  ${OrIf} $2 == "\"
    Push 1
  ${Else}
    Push 0
  ${EndIf}
FunctionEnd

; Pushes 1 when $R7 is a folder under "$PROGRAMFILES64\", else 0: the root
; itself and a sibling such as "Program Files2" are not. == compares without
; case.
Function UnderProgramFiles
  Push $0
  Push $1
  Push $2
  StrCpy $0 "$PROGRAMFILES64\"
  StrLen $1 $0
  StrCpy $2 $R7 $1
  StrLen $R6 $R7
  ${If} $2 == $0
  ${AndIf} $R6 > $1
    StrCpy $R6 1
  ${Else}
    StrCpy $R6 0
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
  Push $R6
FunctionEnd

; For an all-users install: normalizes $INSTDIR, then sets $R9 to the refusal
; when $INSTDIR or the existing all-users install is outside $PROGRAMFILES64,
; and $R8 to the standard error line; else $R9 to "". Standard users can write
; outside Program Files, and could replace a QConvoy program or uninstall.exe
; that an administrator runs next, or a program the system Path finds.
Function CheckProgramFiles
  StrCpy $R9 ""
  StrCpy $R8 ""
  StrCpy $R7 $INSTDIR
  Call NormalizePath
  ${If} $R7 != ""
    StrCpy $INSTDIR $R7
  ${EndIf}
  Call UnderProgramFiles
  Pop $0
  ${If} $0 != 1
    StrCpy $R8 "QConvoy setup: $INSTDIR is not under $PROGRAMFILES64. An installation for all users must be in a folder under $PROGRAMFILES64; use /D= a folder there, or /USER."
    StrCpy $R9 "An installation for all users must be in a folder under $PROGRAMFILES64.$\r$\n$\r$\nChoose a folder there, or go back and install for the current user only."
  ${EndIf}
  ; No folder choice clears an existing install outside Program Files, so it
  ; has its own text.
  ReadRegStr $R7 HKLM "${UNINSTKEY}" "InstallLocation"
  ${If} $R7 != ""
    StrCpy $1 $R7
    Call NormalizePath
    Call UnderProgramFiles
    Pop $0
    ${If} $0 != 1
      StrCpy $R8 "QConvoy setup: QConvoy is installed for all users in $1, which is not under $PROGRAMFILES64. Uninstall it, then run setup again."
      StrCpy $R9 "QConvoy is installed for all users in $1, which is not under $PROGRAMFILES64.$\r$\n$\r$\nUninstall it, then run setup again."
    ${EndIf}
  ${EndIf}
FunctionEnd

; Sets $R9 to why $INSTDIR cannot take the $Mode install, or to "", and
; $OutsidePF to 1 for a CheckProgramFiles refusal, whose standard error line
; is then in $R8.
Function CheckDir
  StrCpy $OutsidePF 0
  StrCpy $R8 ""
  StrCpy $R9 ""
  ${If} $Mode == machine
    Call CheckProgramFiles
    ${If} $R9 != ""
      StrCpy $OutsidePF 1
      Return
    ${EndIf}
  ${EndIf}
  ${If} $Mode != portable
    Call CheckFolderName
    ${If} $R9 != ""
      Return
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\portable.txt"
      StrCpy $R9 "$INSTDIR holds a portable QConvoy (portable.txt). Choose another folder, or install as portable."
    ${ElseIf} ${FileExists} "$INSTDIR\qconvoy.toml"
      StrCpy $R9 "$INSTDIR holds a portable QConvoy (qconvoy.toml). Choose another folder, or install as portable."
    ${EndIf}
    ${If} $R9 == ""
    ${AndIf} $Mode == user
      Call CheckWritable
    ${EndIf}
    Return
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\uninstall.exe"
    StrCpy $R9 "$INSTDIR holds an installed QConvoy. Choose another folder for the portable copy."
    Return
  ${EndIf}
  ${ForEach} $3 0 2 + 1
    ${If} $3 == 0
      StrCpy $0 $PROGRAMFILES64
    ${ElseIf} $3 == 1
      StrCpy $0 $PROGRAMFILES32
    ${Else}
      StrCpy $0 $WINDIR
    ${EndIf}
    Call IsUnder
    Pop $1
    ${If} $1 == 1
      StrCpy $R9 "A portable copy cannot go under $0: QConvoy could not save its settings there."
      Return
    ${EndIf}
  ${Next}
  Call CheckWritable
FunctionEnd

; Sets $R9 to a refusal when setup cannot write a file in $INSTDIR. NSIS skips a
; file it cannot write, and setup would then succeed without it.
Function CheckWritable
  StrCpy $4 0
  ${IfNot} ${FileExists} "$INSTDIR\*.*"
    StrCpy $4 1
  ${EndIf}
  ClearErrors
  CreateDirectory "$INSTDIR"
  FileOpen $5 "$INSTDIR\qconvoy-setup.tmp" w
  ${If} ${Errors}
    StrCpy $R9 "You cannot write to $INSTDIR. Choose a folder you can write to."
    ${If} $4 == 1
      RMDir "$INSTDIR"
    ${EndIf}
    Return
  ${EndIf}
  FileClose $5
  Delete "$INSTDIR\qconvoy-setup.tmp"
  ${If} $4 == 1
    RMDir "$INSTDIR"
  ${EndIf}
FunctionEnd

; Sets $INSTDIR to the folder for $Mode unless /D gave one: the existing
; install's folder, else the default.
Function ApplyModeDir
  ${If} $DirGiven == 1
    Return
  ${EndIf}
  ${If} $Mode == machine
    ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
    ${If} $0 == ""
      StrCpy $0 "$PROGRAMFILES64\QConvoy"
    ${EndIf}
  ${ElseIf} $Mode == user
    ReadRegStr $0 HKCU "${USER_UNINSTKEY}" "InstallLocation"
    ${If} $0 == ""
      StrCpy $0 "$LOCALAPPDATA\Programs\QConvoy"
    ${EndIf}
  ${Else}
    StrCpy $0 "$DOCUMENTS\QConvoy"
  ${EndIf}
  StrCpy $INSTDIR $0
FunctionEnd

Function .onInit
  Call UseSafeTemp
  StrCpy $IsAdmin 0
  UserInfo::GetAccountType
  Pop $0
  ${If} $0 == "Admin"
    StrCpy $IsAdmin 1
    ${If} $TEMP != $PROGRAMFILES64
      StrCpy $0 "Setup could not create a folder in $PROGRAMFILES64."
      ${If} ${Silent}
        Push "QConvoy setup: $0"
        Call WriteStderr
      ${Else}
        MessageBox MB_OK|MB_ICONSTOP "$0"
      ${EndIf}
      SetErrorLevel 2
      ${QUIT}
    ${EndIf}
  ${EndIf}
  StrCpy $DirGiven 0
  ${If} $INSTDIR != ""
    StrCpy $DirGiven 1
  ${EndIf}

  Call ReadSwitches
  Call RefuseSwitches
  StrCpy $Mode ""
  ${If} $MachineSwitch == 1
    StrCpy $Mode machine
  ${EndIf}
  ${If} $UserSwitch == 1
    StrCpy $Mode user
  ${EndIf}
  ${If} $PortableSwitch == 1
    StrCpy $Mode portable
  ${EndIf}
  Call ServiceOptions
  ${If} $Mode != machine
  ${OrIf} $IsAdmin != 1
  ${OrIf} ${Silent}
    StrCpy $SecondStart 0
  ${EndIf}

  ; The default choice: an existing install, the all-users one first when
  ; elevated and the per-user one first otherwise; with neither, all users
  ; when elevated, else the current user. Silent and unelevated, always the
  ; current user.
  ${If} $Mode == ""
    ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
    ReadRegStr $1 HKCU "${USER_UNINSTKEY}" "InstallLocation"
    ${If} $0 != ""
    ${AndIf} $IsAdmin == 1
      StrCpy $Mode machine
    ${ElseIf} $1 != ""
      StrCpy $Mode user
    ${ElseIf} ${Silent}
      StrCpy $Mode user
    ${ElseIf} $0 != ""
    ${OrIf} $IsAdmin == 1
      StrCpy $Mode machine
    ${Else}
      StrCpy $Mode user
    ${EndIf}
  ${EndIf}

  ${If} $Mode != machine
    ${If} ${Silent}
      Call SwitchText
      StrCpy $0 $1
      Call RunLimited
    ${ElseIf} $LimitedSwitch == 1
      StrCpy $SecondStart 1
    ${EndIf}
  ${EndIf}

  ${If} $Mode == machine
  ${AndIf} $IsAdmin != 1
  ${AndIf} ${Silent}
    Push "QConvoy setup: /MACHINE needs an elevated caller. Run setup from an elevated prompt, or use /USER."
    Call WriteStderr
    SetErrorLevel 5
    ${QUIT}
  ${EndIf}
  ${If} $Mode == user
  ${AndIf} $LOCALAPPDATA == ""
  ${AndIf} ${Silent}
    Push "QConvoy setup: This account has no local application data folder (LOCALAPPDATA), so QConvoy cannot be installed for the current user. Run setup from the account's own sign-in, or use /MACHINE or /PORTABLE."
    Call WriteStderr
    SetErrorLevel 3
    ${QUIT}
  ${EndIf}

  ${If} $SvcSwitch == 1
  ${AndIf} $Mode != machine
  ${AndIf} ${Silent}
    Push "QConvoy setup: /SERVICE needs an install for all users (/MACHINE)."
    Call WriteStderr
    SetErrorLevel 2
    ${QUIT}
  ${EndIf}

  Call CheckSwitches
  Call RefuseSwitches

  Call ApplyModeDir
  Call ApplyServiceSwitch
  ${If} ${Silent}
    Call CheckDir
    Call QuitWhenRefused
    ${If} $SvcSwitch == 1
      Call CheckServiceOptions
      ${If} $R9 != ""
        Push "QConvoy setup: $R9"
        Call WriteStderr
        SetErrorLevel 2
        ${QUIT}
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd


; After CheckDir in silent setup: when $R9 holds a refusal, writes it to
; standard error and exits 2, or ${OUTSIDE_PROGRAM_FILES_EXIT} for a
; CheckProgramFiles refusal.
Function QuitWhenRefused
  ${If} $R9 == ""
    Return
  ${EndIf}
  ${If} $OutsidePF == 1
    Push $R8
    Call WriteStderr
    SetErrorLevel ${OUTSIDE_PROGRAM_FILES_EXIT}
  ${Else}
    Push "QConvoy setup: $R9"
    Call WriteStderr
    SetErrorLevel 2
  ${EndIf}
  ${QUIT}
FunctionEnd

Function SkipOnSecondStart
  ${If} $SecondStart == 1
    Abort
  ${EndIf}
FunctionEnd

Function ScopePage
  ${If} $SecondStart == 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Installation Type" "Choose who uses QConvoy on this computer, or make a portable copy."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateRadioButton} 0 0 100% 12u "For &all users (administrator rights required)"
  Pop $ScopeMachine
  ${NSD_CreateLabel} 12u 13u -12u 18u "Installs into Program Files with Start menu shortcuts for QConvoy Send and QConvoy Receive and an entry in Installed apps."
  Pop $0
  ${NSD_CreateRadioButton} 0 38u 100% 12u "For &me only"
  Pop $ScopeUser
  ${NSD_CreateLabel} 12u 51u -12u 18u "Installs into your user profile with the same shortcuts and Installed apps entry. No administrator rights needed."
  Pop $0
  ${NSD_CreateRadioButton} 0 76u 100% 12u "&Portable"
  Pop $ScopePortable
  ${NSD_CreateLabel} 12u 89u -12u 26u "Copies QConvoy into a folder you choose and keeps its settings there. Nothing is registered with Windows: delete the folder to remove it."
  Pop $0
  ${If} $Mode == machine
    ${NSD_Check} $ScopeMachine
  ${ElseIf} $Mode == user
    ${NSD_Check} $ScopeUser
  ${Else}
    ${NSD_Check} $ScopePortable
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function ScopePageLeave
  ${NSD_GetState} $ScopeMachine $0
  ${NSD_GetState} $ScopePortable $1
  ${If} $0 == ${BST_CHECKED}
    StrCpy $Mode machine
  ${ElseIf} $1 == ${BST_CHECKED}
    StrCpy $Mode portable
  ${Else}
    StrCpy $Mode user
  ${EndIf}
  ${If} $Mode == user
  ${AndIf} $LOCALAPPDATA == ""
    MessageBox MB_OK|MB_ICONEXCLAMATION "This account has no local application data folder, so QConvoy cannot be installed for you only. Choose For all users or Portable, or run setup from the account's own sign-in."
    Abort
  ${EndIf}
  Call ApplyModeDir
  ${If} $Mode == machine
  ${AndIf} $IsAdmin != 1
    Call Elevate
    ${If} $0 == 1
      SetErrorLevel 0
      ${QUIT}
    ${EndIf}
    MessageBox MB_OK|MB_ICONEXCLAMATION "Installing for all users requires administrator rights, which were not granted. Choose For me only or Portable, or choose For all users again."
    Abort
  ${EndIf}
  ${If} $Mode != machine
    StrCpy $0 "/$Mode"
    ${If} $DesktopSwitch == 1
      StrCpy $0 "$0 /DESKTOP"
    ${EndIf}
    ${If} $DirGiven == 1
      StrCpy $0 "$0 /D=$INSTDIR"
    ${EndIf}
    Call RunLimited
  ${EndIf}
FunctionEnd

; The second start skips the pages before this one, so Back would leave
; setup.
Function DirectoryShow
  ${If} $SecondStart == 1
    GetDlgItem $0 $HWNDPARENT 3
    EnableWindow $0 0
  ${EndIf}
FunctionEnd

Function DirectoryLeave
  Call CheckDir
  ${If} $OutsidePF == 1
    MessageBox MB_OK|MB_ICONSTOP "$R9"
    Abort
  ${ElseIf} $R9 != ""
    MessageBox MB_OK|MB_ICONEXCLAMATION "$R9"
    Abort
  ${EndIf}
FunctionEnd

; Moves control HWND to X Y with size W H, in dialog units. Uses $5 to $9.
!macro PLACE_UNITS HWND X Y W H
  System::Call "*(i ${X}, i ${Y}, i ${W}, i ${H}) p .r9"
  System::Call "user32::MapDialogRect(p $HWNDPARENT, p r9)"
  System::Call "*$9(i .r5, i .r6, i .r7, i .r8)"
  System::Free $9
  ; SWP_NOZORDER | SWP_NOACTIVATE
  System::Call "user32::SetWindowPos(p ${HWND}, p 0, i r5, i r6, i r7, i r8, i 0x14)"
!macroend

; A portable copy gets no desktop shortcuts. A service install's output, with
; the fingerprint and where the key for senders is, goes in a read-only box
; with a scroll bar below a one-line finish text, and the check boxes move
; below the box: the finish text holds four lines.
Function FinishShow
  Push $mui.FinishPage.Image
  Call SetWelcomeArt
  Pop $mui.FinishPage.Image.Bitmap
  ${If} $Mode == portable
    ShowWindow $mui.FinishPage.ShowReadme ${SW_HIDE}
  ${EndIf}
  ${If} $SvcOutput != ""
    Push $0
    Push $1
    Push $2
    Push $5
    Push $6
    Push $7
    Push $8
    Push $9
    SendMessage $mui.FinishPage.Text ${WM_SETTEXT} 0 "STR:QConvoy has been installed on your computer."
    !insertmacro PLACE_UNITS $mui.FinishPage.Text 120 45 195 20
    ; An edit control breaks lines only at CR LF.
    StrCpy $0 ""
    StrCpy $1 0
    ${Do}
      StrCpy $2 $SvcOutput 1 $1
      ${IfThen} $2 == "" ${|} ${Break} ${|}
      ${If} $2 == "$\n"
        StrCpy $0 "$0$\r$\n"
      ${ElseIf} $2 != "$\r"
        StrCpy $0 "$0$2"
      ${EndIf}
      IntOp $1 $1 + 1
    ${Loop}
    nsDialogs::CreateControl EDIT ${DEFAULT_STYLES}|${WS_TABSTOP}|${WS_VSCROLL}|${ES_MULTILINE}|${ES_READONLY}|${ES_AUTOVSCROLL} 0 120u 65u 195u 85u $0
    Pop $0
    SetCtlColors $0 "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
    !insertmacro PLACE_UNITS $mui.FinishPage.Run 120 155 195 10
    !insertmacro PLACE_UNITS $mui.FinishPage.ShowReadme 120 170 195 10
    Pop $9
    Pop $8
    Pop $7
    Pop $6
    Pop $5
    Pop $2
    Pop $1
    Pop $0
  ${EndIf}
FunctionEnd

; Explorer starts the file through the running shell, so QConvoy Send runs as
; the signed-in user without elevation even when setup is elevated.
Function RunSend
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\qconvoy-send.exe"'
FunctionEnd

; $DESKTOP is the common desktop for an all-users install (SetShellVarContext
; all) and the user's desktop otherwise.
Function CreateDesktopShortcuts
  CreateShortcut "$DESKTOP\${SEND_LINK}" "$INSTDIR\qconvoy-send.exe" "" "$INSTDIR\qconvoy-send.exe" 0
  CreateShortcut "$DESKTOP\${RECEIVE_LINK}" "$INSTDIR\qconvoy-receive.exe" "" "$INSTDIR\qconvoy-receive.exe" 0
FunctionEnd

; Starts this setup elevated for all users with the choices made so far as
; switches, which CheckSwitches found free of quotes and short enough. Sets $0
; to 1 when it started, 0 when Windows refused or the user declined the UAC
; prompt.
Function Elevate
  StrCpy $0 "/MACHINE /ELEVATED"
  ; Without /SERVICE too: the components page can still select the service.
  ${If} $SvcAllow != ""
    StrCpy $0 '$0 /ALLOW="$SvcAllow"'
  ${EndIf}
  ${If} $DesktopSwitch == 1
    StrCpy $0 "$0 /DESKTOP"
  ${EndIf}
  ${If} $SvcSwitch == 1
    StrCpy $0 "$0 /SERVICE"
    ${If} $SvcPort != $SvcOldPort
      StrCpy $0 '$0 /PORT="$SvcPort"'
    ${EndIf}
    ${If} $SvcLanding != $SvcOldLanding
      StrCpy $0 '$0 /LANDING="$SvcLanding"'
    ${EndIf}
    ${If} $SvcKeyFile != ""
      StrCpy $0 '$0 /KEYFILE="$SvcKeyFile"'
    ${EndIf}
  ${EndIf}
  ${If} $DirGiven == 1
    StrCpy $0 "$0 /D=$INSTDIR"
  ${EndIf}
  StrCpy $OUTDIR $EXEDIR
  ClearErrors
  ExecShell "runas" "$EXEPATH" "$0"
  ${If} ${Errors}
    StrCpy $0 0
  ${Else}
    StrCpy $0 1
  ${EndIf}
FunctionEnd

Section "-QConvoy"
  ; Again before anything is written, whichever way the folder was chosen.
  ${If} $Mode == machine
    Call CheckProgramFiles
    ${If} $R9 != ""
      StrCpy $OutsidePF 1
      ${If} ${Silent}
        Call QuitWhenRefused
      ${EndIf}
      MessageBox MB_OK|MB_ICONSTOP "$R9"
      SetErrorLevel ${OUTSIDE_PROGRAM_FILES_EXIT}
      ${QUIT}
    ${EndIf}
  ${EndIf}
  ${If} $Mode == machine
    SetShellVarContext all
    StrCpy $UninstKey "${UNINSTKEY}"
  ${Else}
    SetShellVarContext current
    StrCpy $UninstKey "${USER_UNINSTKEY}"
  ${EndIf}

  ; A regular install elsewhere in the same scope is removed first, so the
  ; registry names one folder. Neither folder changes while QConvoy runs from
  ; it or another program holds a file in it open.
  Call ResolveInstDir
  StrCpy $0 ""
  ${If} $Mode == machine
    ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
  ${ElseIf} $Mode == user
    ReadRegStr $0 HKCU "${USER_UNINSTKEY}" "InstallLocation"
  ${EndIf}
  Call IsInstDir
  ${If} $1 == 1
  ${OrIfNot} ${FileExists} "$0\uninstall.exe"
    StrCpy $0 ""
  ${EndIf}
  StrCpy $SvcWasRunning 0
  ${If} $Mode == machine
  ${AndIf} $SvcExists == 1
    Call StopService
  ${EndIf}
  ${Do}
    StrCpy $Rechecked 0
    Push $INSTDIR
    Call CloseRunning
    ${If} $0 != ""
      Push $0
      Call CloseRunning
    ${EndIf}
    Push $INSTDIR
    Call CloseHeld
    ${If} $0 != ""
      Push $0
      Call CloseHeld
    ${EndIf}
  ${LoopWhile} $Rechecked == 1
  ${If} $0 != ""
    DetailPrint "Removing QConvoy from $0"
    ; Stays "error" when the uninstaller does not start.
    StrCpy $1 error
    ExecWait '"$0\uninstall.exe" /S _?=$0' $1
    Call QuitWhenNotRemoved
    Delete "$0\uninstall.exe"
    RMDir "$0"
  ${EndIf}

  StrCpy $FilesChanged 1
  !insertmacro QCONVOY_INSTALL_FILES

  ${If} $Mode == portable
    ${IfNot} ${FileExists} "$INSTDIR\portable.txt"
      FileOpen $1 "$INSTDIR\portable.txt" w
      FileWrite $1 "While this file is here, QConvoy keeps its settings, logs and outbox in this folder.$\r$\n"
      FileClose $1
    ${EndIf}
    Return
  ${EndIf}

  ; A new folder has a long name only now.
  Call ResolveInstDir
  ReadRegStr $0 SHCTX $UninstKey "InstallLocation"
  Call IsInstDir

!ifdef WORKER_FILE
  File "/oname=${WORKER}" "${WORKER_FILE}"
!else
  WriteUninstaller "$INSTDIR\${WORKER}"
!endif
  File "/oname=uninstall.exe" "${LAUNCHER}"
  CreateShortcut "$SMPROGRAMS\${SEND_LINK}" "$INSTDIR\qconvoy-send.exe" "" "$INSTDIR\qconvoy-send.exe" 0
  CreateShortcut "$SMPROGRAMS\${RECEIVE_LINK}" "$INSTDIR\qconvoy-receive.exe" "" "$INSTDIR\qconvoy-receive.exe" 0
  ${If} $DesktopSwitch == 1
    Call CreateDesktopShortcuts
  ${EndIf}

  ${If} $Mode == machine
    WriteRegStr SHCTX $UninstKey "DisplayName" "QConvoy"
  ${Else}
    WriteRegStr SHCTX $UninstKey "DisplayName" "$(UserEntryName)"
  ${EndIf}
  WriteRegStr SHCTX $UninstKey "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX $UninstKey "Publisher" "QConvoy"
  WriteRegStr SHCTX $UninstKey "DisplayIcon" "$INSTDIR\qconvoy-send.exe,0"
  WriteRegStr SHCTX $UninstKey "InstallLocation" "$INSTDIR"
  WriteRegStr SHCTX $UninstKey "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr SHCTX $UninstKey "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr SHCTX $UninstKey "URLInfoAbout" "https://github.com/ajdailey/qconvoy"
  WriteRegDWORD SHCTX $UninstKey "NoModify" 1
  WriteRegDWORD SHCTX $UninstKey "NoRepair" 1
  SetDetailsPrint none
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  SetDetailsPrint lastused
  WriteRegDWORD SHCTX $UninstKey "EstimatedSize" $0
  Call RemoveOldSpelling
  StrCpy $0 add
  Call EditPath
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  Call RefreshService
  Call StartService
SectionEnd

!include "current-user.nsh"
!include "switches.nsh"
!include "service-control.nsh"
!include "service.nsh"

; /FINISH: deletes uninstall.exe and the folder once every installed file and
; ${WORKER} are gone, and exits 0; uninstall.exe starts it before it exits.
; Otherwise an all-users install's uninstaller starts itself elevated from the
; folder when it runs unelevated; a silent one exits 5 instead.
Function un.onInit
  Call un.UseSafeTemp
  Call un.ResolveInstDir
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/FINISH" $1
  ${IfNot} ${Errors}
    StrCpy $R1 ""
    !insertmacro QCONVOY_EACH_FILE un.LeftFile
    ${If} $R1 == ""
    ${AndIfNot} ${FileExists} "$INSTDIR\${WORKER}"
      Push "$INSTDIR\uninstall.exe"
      Call un.DeleteInstalled
      ${IfNot} ${FileExists} "$INSTDIR\uninstall.exe"
        Push "$INSTDIR"
        Call un.RMDirWithRetry
      ${EndIf}
    ${EndIf}
    SetErrorLevel 0
    ${QUIT}
  ${EndIf}
  ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
  Call un.IsInstDir
  ${If} $1 == 1
    StrCpy $UninstKey "${UNINSTKEY}"
    UserInfo::GetAccountType
    Pop $1
    ${If} $1 != "Admin"
      ${If} ${Silent}
        Push "QConvoy uninstall: removing QConvoy for all users needs an elevated caller."
        Call un.WriteStderr
        SetErrorLevel 5
        ${QUIT}
      ${EndIf}
      StrCpy $OUTDIR $INSTDIR
      ClearErrors
      ExecShell "runas" "$INSTDIR\uninstall.exe"
      ${If} ${Errors}
        MessageBox MB_OK|MB_ICONSTOP "Removing QConvoy for all users requires administrator rights, which were not granted."
        SetErrorLevel 5
      ${Else}
        SetErrorLevel 0
      ${EndIf}
      ${QUIT}
    ${EndIf}
    SetShellVarContext all
  ${Else}
    SetShellVarContext current
    StrCpy $UninstKey "${USER_UNINSTKEY}"
    Call un.FindEntry
  ${EndIf}
FunctionEnd

; Deletes the file named on the stack, retrying every 200 ms for up to 10 s: a
; shortcut or a program can be open for a moment without delete sharing after
; the held-file check. A file still held after that stays; the uninstall then
; keeps its entry and exits ${LEFT_FILES_EXIT}. Installed files queue no
; restart delete, which would remove the file of a reinstall made before the
; restart.
Function un.DeleteInstalled
  Exch $0
  Push $1
  StrCpy $1 0
  ${Do}
    Delete "$0"
    ${IfNot} ${FileExists} "$0"
    ${OrIf} $1 >= 50
      ${Break}
    ${EndIf}
    IntOp $1 $1 + 1
    Sleep 200
  ${Loop}
  Pop $1
  Pop $0
FunctionEnd

; un.DeleteInstalled, then a shortcut still held is queued for deletion at the
; next restart, which needs an elevated caller.
Function un.DeleteWithRetry
  Exch $0
  Push $0
  Call un.DeleteInstalled
  Delete /REBOOTOK "$0"
  Pop $0
FunctionEnd

; Removes the folder named on the stack, retrying for up to 10 s while a
; deleted file in it is still held open, then leaves it to the next restart.
; It stops at once when the folder holds an entry the install did not write
; (portable.txt, qconvoy.toml, the user's files), which the uninstall keeps.
Function un.RMDirWithRetry
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $R0
  Push $R1
  StrCpy $1 0
  ${Do}
    RMDir "$0"
    ${IfNot} ${FileExists} "$0\*.*"
      ${Break}
    ${EndIf}
    StrCpy $3 0
    FindFirst $2 $R0 "$0\*.*"
    ${DoWhile} $R0 != ""
      ${If} $R0 != "."
      ${AndIf} $R0 != ".."
      ${AndIf} $R0 != "uninstall.exe"
        !insertmacro QCONVOY_OWNED_NAME
        ${If} $R1 == 0
          StrCpy $3 1
        ${EndIf}
      ${EndIf}
      FindNext $2 $R0
    ${Loop}
    FindClose $2
    ${If} $3 == 1
      ${Break}
    ${EndIf}
    ${If} $1 >= 50
      RMDir /REBOOTOK "$0"
      ${Break}
    ${EndIf}
    IntOp $1 $1 + 1
    Sleep 200
  ${Loop}
  Pop $R1
  Pop $R0
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Sets $LeftFile to uninstall.exe when opening it for DELETE fails with
; ERROR_ACCESS_DENIED for 10 s. uninstall.exe runs until this copy exits, so
; only the /FINISH run deletes it; the check keeps the entry for one that run
; could not delete. Any other failure passes: the running image always fails
; the open.
Function un.CheckLauncher
  Push $0
  Push $1
  Push $2
  StrCpy $1 0
  ${Do}
    StrCpy $0 "$INSTDIR\uninstall.exe"
    ; FILE_SHARE_READ|WRITE|DELETE, OPEN_EXISTING
    System::Call 'kernel32::CreateFileW(w r0, i 0x00010000, i 7, p 0, i 3, i 0, p 0) p .r0 ?e'
    Pop $2
    ${If} $0 != -1
      System::Call 'kernel32::CloseHandle(p r0)'
      ${Break}
    ${EndIf}
    ; ERROR_ACCESS_DENIED
    ${If} $2 != 5
      ${Break}
    ${EndIf}
    ${If} $1 >= 50
      StrCpy $LeftFile uninstall.exe
      ${Break}
    ${EndIf}
    IntOp $1 $1 + 1
    Sleep 200
  ${Loop}
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Callback for QCONVOY_EACH_FILE: sets $R1 to the file on the stack, a path
; relative to $INSTDIR, when it still exists. Does nothing while $R1 names a
; file.
Function un.LeftFile
  Exch $0
  ${If} $R1 == ""
  ${AndIf} ${FileExists} "$INSTDIR\$0"
    StrCpy $R1 $0
  ${EndIf}
  Pop $0
FunctionEnd

; Removes what the install wrote and ${WORKER}, then the shortcuts, the Path
; entry and the registry key. Settings live outside $INSTDIR and stay.
; uninstall.exe and the folder are left to the /FINISH run, or to the caller
; of a run with _?=.
;
; When an installed file is still there after its delete retry, or
; uninstall.exe cannot be deleted, the uninstall keeps uninstall.exe,
; ${WORKER} and the Installed apps entry so it can run again, reports the
; file, and exits ${LEFT_FILES_EXIT}. A file the user added does not count.
;
; When this account's entry names another folder (entry.nsh), that entry and the
; shortcuts stay.

Section "Uninstall"
  Call un.ServiceIsHere
  Pop $0
  ${If} $0 == 1
    Call un.StopService
  ${EndIf}
  ${Do}
    StrCpy $Rechecked 0
    Push $INSTDIR
    Call un.CloseRunning
    Push $INSTDIR
    Call un.CloseHeld
  ${LoopWhile} $Rechecked == 1
  Call un.RemoveService
  ${If} $0 != 0
  ${AndIf} $SvcWasRunning == 1
    ; The service stays registered, so it runs again and keeps its program.
    Call un.StartService
    Push $INSTDIR
    Call un.CloseRunning
  ${EndIf}
  !insertmacro QCONVOY_UNINSTALL_FILES un.DeleteInstalled
  StrCpy $R1 ""
  !insertmacro QCONVOY_EACH_FILE un.LeftFile
  StrCpy $LeftFile $R1
  ${If} $LeftFile == ""
    Call un.CheckLauncher
  ${EndIf}
  ; No restart delete: a file left keeps the entry, which needs a working
  ; uninstaller.
  ${If} $LeftFile == ""
    Push "$INSTDIR\${WORKER}"
    Call un.DeleteInstalled
    ${If} ${FileExists} "$INSTDIR\${WORKER}"
      StrCpy $LeftFile "${WORKER}"
    ${EndIf}
  ${EndIf}
  ; They belong to this account's install in another folder, if it has one.
  ${If} $OtherEntry != 1
    Push "$SMPROGRAMS\${SEND_LINK}"
    Call un.DeleteWithRetry
    Push "$SMPROGRAMS\${RECEIVE_LINK}"
    Call un.DeleteWithRetry
    Push "$DESKTOP\${SEND_LINK}"
    Call un.DeleteWithRetry
    Push "$DESKTOP\${RECEIVE_LINK}"
    Call un.DeleteWithRetry
  ${EndIf}

  StrCpy $0 remove
  Call un.EditPath
  Call un.RemoveOldSpelling
  ${If} $LeftFile == ""
  ${AndIf} $OtherEntry != 1
    DeleteRegKey SHCTX $UninstKey
  ${EndIf}
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${If} $LeftFile != ""
    StrCpy $0 "could not delete $LeftFile in $INSTDIR. Close the program using it and run the uninstaller again."
    ${If} ${Silent}
      Push "QConvoy uninstall: $0"
      Call un.WriteStderr
    ${Else}
      MessageBox MB_OK|MB_ICONEXCLAMATION "QConvoy was not removed completely: $0"
    ${EndIf}
    SetErrorLevel ${LEFT_FILES_EXIT}
    StrCpy $EntryNote ""
  ${ElseIf} $EntryNote != ""
    ${If} ${Silent}
      Push "QConvoy uninstall: $EntryNote"
      Call un.WriteStderr
    ${EndIf}
    ; For the finish page.
    StrCpy $EntryNote "$\r$\n$\r$\n$EntryNote"
  ${EndIf}
SectionEnd
