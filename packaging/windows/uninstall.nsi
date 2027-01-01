; uninstall.exe of a regular install. scripts/windows-setup.sh builds it with
; VERSION, VI_VERSION, ICON, OUTFILE and optionally SIGN_INSTALLER, and
; qconvoy.nsi installs it beside WORKER, its own uninstaller.
;
; An NSIS uninstaller started without _?= copies itself to %TEMP%, starts the
; copy and exits 0 at once, so its caller never sees the result. This program
; copies WORKER to a new folder, runs the copy with the arguments
; given, adding /ENTRYNOTE _?=<this folder> when they hold no _?=, waits for it
; and exits with its exit code. The copy inherits this program's standard output and
; error and no other handle.
;
; After a run without _?= that exited 0, PowerShell runs the copy again with
; /FINISH, which deletes uninstall.exe and the folder once this program has
; exited, then deletes the copy's folder; cmd.exe does so when PowerShell does
; not start. Otherwise this program deletes that folder before it exits. None
; queues a restart delete. The folder is not $PLUGINSDIR: NSIS deletes that at
; exit and queues what it cannot delete, the running copy, for deletion at
; restart.
;
; The copy's folder and both programs' $PLUGINSDIR are in %TEMP%, or in
; Program Files in an elevated run (temp.nsh).
;
; An elevated run for a current-user install runs this program again without
; administrator rights (limited.nsh).
;
; Exits 2 with a message when WORKER is missing or the copy cannot be made or
; started, when administrator rights cannot be given up, or when the arguments
; are too long.

Unicode true
Target amd64-unicode
RequestExecutionLevel user
SilentInstall silent
SetCompressor /SOLID lzma

!ifdef SIGN_INSTALLER
  !finalize '${SIGN_INSTALLER} "%1"' = 0
!endif

!include LogicLib.nsh
!include FileFunc.nsh

!define WORKER "uninstall-worker.exe"

; The folder in $TEMP, from UseSafeTemp on, holding the copy of WORKER, else "".
Var CopyDir
Var Dir ; this program's folder by its long name, or $EXEDIR when the lookup fails

Name "QConvoy"
OutFile "${OUTFILE}"
Icon "${ICON}"
BrandingText "QConvoy ${VERSION}"

VIProductVersion "${VI_VERSION}"
VIFileVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "QConvoy"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "QConvoy ${VERSION} Uninstall"
VIAddVersionKey "CompanyName" "QConvoy"
VIAddVersionKey "LegalCopyright" "Copyright 2026 Adam Dailey"
VIAddVersionKey "OriginalFilename" "uninstall.exe"

!include "stderr.nsh"
!insertmacro WRITE_STDERR ""
!include "environment.nsh"
!insertmacro CLEAR_ENVIRONMENT ""
!include "temp.nsh"
!insertmacro USE_SAFE_TEMP ""
!include "longpath.nsh"
!insertmacro NORMALIZE_PATH ""
!include "limited.nsh"
!insertmacro NEEDS_LIMITED
!include "start.nsh"
!include "plugins.nsh"
!insertmacro END_PLUGINS ""

; Writes the message on the stack to standard error after a /S run, else shows
; it in a message box.
Function Report
  Exch $0
  Push $1
  ClearErrors
  ${GetOptions} $R0 "/S" $1
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "QConvoy uninstall: $0"
  ${Else}
    Push "QConvoy uninstall: $0"
    Call WriteStderr
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; Reports the message on the stack, then exits 2.
Function Fail
  Call DeleteCopy
  Call Report
  SetErrorLevel 2
  ${QUIT}
FunctionEnd

; Creates a new folder in $TEMP and sets $CopyDir to it. In an elevated run
; $TEMP must be Program Files, where an unelevated program can neither create,
; rename nor delete an entry, and the folder gets an owner and DACL of
; Administrators alone, as NSIS gives $PLUGINSDIR: owned by the user, the
; user's unelevated programs could change its DACL. The programs this one
; starts then get the same folder as TMP and TEMP, so the copy's $PLUGINSDIR
; is there too.
Function MakeCopyDir
  System::Call 'shell32::IsUserAnAdmin() i .r5'
  ${If} $5 != 0
    ${If} $TEMP != $PROGRAMFILES64
      Push "could not create a folder in $PROGRAMFILES64."
      Call Fail
    ${EndIf}
    System::Call 'kernel32::SetEnvironmentVariableW(w "TMP", w "$TEMP")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "TEMP", w "$TEMP")'
  ${EndIf}
  ClearErrors
  GetTempFileName $0
  ${If} ${Errors}
    Push "could not create a temporary file in $TEMP."
    Call Fail
  ${EndIf}
  Delete $0
  StrCpy $2 0
  StrCpy $3 0
  ${If} $5 != 0
    System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w "O:BAD:P(A;OICI;FA;;;BA)", i 1, *p .r3, p 0) i .r1 ?e'
    Pop $4
    ${If} $1 == 0
      Push "could not build the security descriptor for $0 (error $4)."
      Call Fail
    ${EndIf}
    ; SECURITY_ATTRIBUTES: nLength, the descriptor at 8, bInheritHandle at 16.
    System::Call '*(i 24, i 0, p r3, i 0, i 0) p .r2'
  ${EndIf}
  ; Fails when the name exists, a link included, so the folder is always a
  ; new one.
  System::Call 'kernel32::CreateDirectoryW(w r0, p r2) i .r1 ?e'
  Pop $4
  ${If} $2 != 0
    System::Free $2
    System::Call 'kernel32::LocalFree(p r3)'
  ${EndIf}
  ${If} $1 == 0
    Push "could not create $0 (error $4)."
    Call Fail
  ${EndIf}
  StrCpy $CopyDir $0
FunctionEnd

; Deletes the copy and $CopyDir, retrying every 200 ms for up to 10 s while
; the copy's image is still held after its process exits.
Function DeleteCopy
  Push $0
  ${If} $CopyDir != ""
    StrCpy $0 0
    ${Do}
      Delete "$CopyDir\${WORKER}"
      RMDir $CopyDir
      ${IfNot} ${FileExists} "$CopyDir\*.*"
      ${OrIf} $0 >= 50
        ${Break}
      ${EndIf}
      IntOp $0 $0 + 1
      Sleep 200
    ${Loop}
    StrCpy $CopyDir ""
  ${EndIf}
  Pop $0
FunctionEnd

; Starts PowerShell, which runs the copy with /FINISH, waits for it, then
; deletes $CopyDir, retrying every 200 ms for up to 10 s. The paths reach it
; in environment variables, never as script text. When PowerShell does not
; start, cmd.exe does the same. When neither starts, this program deletes
; $CopyDir, and reports that uninstall.exe, which cannot delete itself, stays.
Function Finish
  System::Call 'kernel32::SetEnvironmentVariableW(w "QCONVOY_FINISH_COPY", w "$CopyDir\${WORKER}")'
  System::Call 'kernel32::SetEnvironmentVariableW(w "QCONVOY_FINISH_ARGS", w "/S /FINISH _?=$Dir")'
  System::Call 'kernel32::SetEnvironmentVariableW(w "QCONVOY_DELETE_DIR", w "$CopyDir")'
  Call ClearEnvironment
  StrCpy $0 `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "${IMPORT_MODULES}; Start-Process -FilePath $$env:QCONVOY_FINISH_COPY -ArgumentList $$env:QCONVOY_FINISH_ARGS -NoNewWindow -Wait; foreach ($$i in 1..50) { Remove-Item -LiteralPath $$env:QCONVOY_DELETE_DIR -Recurse -Force -ErrorAction SilentlyContinue; if (-not (Test-Path -LiteralPath $$env:QCONVOY_DELETE_DIR)) { break }; Start-Sleep -Milliseconds 200 }"`
  StrCpy $1 0
  Call StartProgram
  ${If} $1 == error
    ; Delayed expansion: cmd.exe does not parse the values. A space before the
    ; "&" would become part of the folder after _?=.
    StrCpy $0 `"$SYSDIR\cmd.exe" /d /e:on /v:on /s /c "start "" /b /wait "!QCONVOY_FINISH_COPY!" !QCONVOY_FINISH_ARGS!& ${CMD_DELETE_DIR}"`
    StrCpy $1 0
    Call StartProgram
  ${EndIf}
  ${If} $1 == error
    Call DeleteCopy
    ; An uninstall that goes on elevated still has its files.
    ${IfNot} ${FileExists} "$Dir\${WORKER}"
      Push "QConvoy is removed, but $EXEPATH could not be deleted (error $2). Delete the folder $Dir."
      Call Report
    ${EndIf}
  ${EndIf}
FunctionEnd

; When this folder's programs must start without administrator rights, runs
; this program again without them, with the same arguments, and exits with its
; exit code. Before that it runs nothing from the folder.
Function RunAgainLimited
  StrCpy $0 $Dir
  Call NeedsLimited
  ${If} $1 != 1
    Return
  ${EndIf}
  Call LimitedToken
  ${If} $1 == 0
    Push "could not give up administrator rights (error $2). Start the uninstaller without administrator rights."
    Call Fail
  ${EndIf}
  StrCpy $Token $1
  StrCpy $0 '"$EXEPATH" $R0'
  StrCpy $1 1
  Call StartProgram
  System::Call 'kernel32::CloseHandle(p $Token)'
  ${If} $1 == error
    Push "could not start $EXEPATH without administrator rights (error $2). Start it without administrator rights from the account that installed QConvoy."
    Call Fail
  ${EndIf}
  SetErrorLevel $1
  ${QUIT}
FunctionEnd

; Fails when the arguments in $R0 are too long: NSIS cuts a string at
; ${NSIS_MAX_STRLEN} - 1 characters, and the folder is the last thing on the
; copy's command line.
Function CheckLength
  ; $1: how many characters fit beside the longest text added to them, in
  ; .onInit or in RunAgainLimited. The first name is one GetTempFileName makes.
  StrLen $1 '"$TEMP\nsa0000.tmp\${WORKER}"  /ENTRYNOTE _?=$Dir'
  StrLen $2 '"$EXEPATH" '
  ${If} $1 < $2
    StrCpy $1 $2
  ${EndIf}
  IntOp $1 ${NSIS_MAX_STRLEN} - $1
  IntOp $1 $1 - 1
  ; $2: the length of the arguments. $CMDLINE and $R0 can be cut already.
  System::Call 'kernel32::GetCommandLineW() p .r3'
  System::Call 'kernel32::lstrlenW(p r3) i .r2'
  StrLen $4 $CMDLINE
  IntOp $2 $2 - $4
  StrLen $4 $R0
  IntOp $2 $2 + $4
  ${If} $2 > $1
    ; For Report, which a cut /S would leave waiting for a click.
    System::Call 'shlwapi::StrStrIW(p r3, w " /S") p .r4'
    ${If} $4 != 0
      StrCpy $R0 "/S"
    ${EndIf}
    Push "the command line is too long. Give at most $1 characters after uninstall.exe."
    Call Fail
  ${EndIf}
FunctionEnd

Function .onInit
  Call UseSafeTemp
  StrCpy $Token 0
  StrCpy $R7 $EXEDIR
  Call NormalizePath
  StrCpy $Dir $R7
  ${If} $Dir == ""
    StrCpy $Dir $EXEDIR
  ${EndIf}
  ${GetParameters} $R0
  Call CheckLength
  Call RunAgainLimited
  StrCpy $R1 "$Dir\${WORKER}"
  ${IfNot} ${FileExists} $R1
    Push "$R1 is missing."
    Call Fail
  ${EndIf}
  Call MakeCopyDir
  ClearErrors
  CopyFiles /SILENT $R1 "$CopyDir\${WORKER}"
  ${If} ${Errors}
    Push "could not copy $R1 to $CopyDir."
    Call Fail
  ${EndIf}

  ; $R2 1 for a run without _?=: the copy's exehead takes the folder from the
  ; last " _?=" on its command line.
  StrCpy $R2 1
  StrCpy $0 " $R0"
  StrLen $1 $0
  IntOp $1 $1 - 4
  ${ForEach} $2 0 $1 + 1
    StrCpy $3 $0 4 $2
    ${If} $3 == " _?="
      StrCpy $R2 0
      ${Break}
    ${EndIf}
  ${Next}
  StrCpy $0 '"$CopyDir\${WORKER}" $R0'
  ${If} $R2 == 1
    ; /ENTRYNOTE: not setup's call, so entry.nsh may say what stays.
    StrCpy $0 '$0 /ENTRYNOTE _?=$Dir'
  ${EndIf}
  StrCpy $1 1
  Call StartProgram
  ${If} $1 == error
    Push "could not start $CopyDir\${WORKER} (error $2)."
    Call Fail
  ${EndIf}
  StrCpy $R3 $1
  ${If} $R2 == 1
  ${AndIf} $R3 == 0
    Call Finish
  ${Else}
    Call DeleteCopy
  ${EndIf}
  SetErrorLevel $R3
  ${QUIT}
FunctionEnd

Section
SectionEnd
