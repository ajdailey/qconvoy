; uninstall.exe of a regular install. scripts/windows-setup.sh builds it with
; VERSION, VI_VERSION, ICON, OUTFILE and optionally SIGN_INSTALLER, and
; qconvoy.nsi installs it beside WORKER, its own uninstaller.
;
; An NSIS uninstaller started without _?= copies itself to %TEMP%, starts the
; copy and exits 0 at once, so its caller never sees the result. This program
; copies WORKER to $PLUGINSDIR, runs the copy with the arguments given, adding
; _?=<this folder> when they hold none, waits for it and exits with its exit
; code. The copy inherits this program's standard output and error and no
; other handle. After a run without _?= that exited 0 it starts the copy
; again with /FINISH, which deletes uninstall.exe and the folder once this
; program has exited.
;
; Exits 2 with a message when WORKER is missing or the copy cannot be made or
; started.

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

; Writes the message on the stack to standard error after a /S run, else shows
; it in a message box, then exits 2.
Function Fail
  Exch $0
  ClearErrors
  ${GetOptions} $R0 "/S" $1
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "QConvoy uninstall: $0"
  ${Else}
    Push "QConvoy uninstall: $0"
    Call WriteStderr
  ${EndIf}
  SetErrorLevel 2
  Quit
FunctionEnd

; Sets $3 and $4 to this program's standard output and error, 0 for none.
Function StdHandles
  System::Call 'kernel32::GetStdHandle(i -11) p .r3'
  System::Call 'kernel32::GetStdHandle(i -12) p .r4'
  ${If} $3 == -1
    StrCpy $3 0
  ${EndIf}
  ${If} $4 == -1
    StrCpy $4 0
  ${EndIf}
FunctionEnd

; Starts the command line in $0 in $PLUGINSDIR. With $1 1 the program
; inherits this program's standard output and error and no other handle, and
; RunWorker waits and sets $1 to its exit code; with $1 0 it inherits nothing
; and RunWorker returns at once with $1 0. Sets $1 to "error" and $2 to the
; Windows error when the program does not start.
Function RunWorker
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  Push $R3
  Push $R4
  Push $R5
  Push $R6
  StrCpy $R3 $1
  StrCpy $R6 $PLUGINSDIR
  StrCpy $3 0
  StrCpy $4 0
  ${If} $R3 == 1
    Call StdHandles
    ; Without a passed handle, the caller's console, so the program's
    ; standard error reaches it as from a direct run.
    ${If} $3 == 0
    ${AndIf} $4 == 0
      System::Call 'kernel32::AttachConsole(i -1)'
      Call StdHandles
    ${EndIf}
  ${EndIf}
  ; The handles to pass, each once: $7 of them, in $5 and $6.
  StrCpy $7 0
  ${If} $3 != 0
    StrCpy $5 $3
    StrCpy $7 1
  ${EndIf}
  ${If} $4 != 0
  ${AndIf} $4 != $3
    ${If} $7 == 0
      StrCpy $5 $4
    ${Else}
      StrCpy $6 $4
    ${EndIf}
    IntOp $7 $7 + 1
  ${EndIf}
  ; STARTUPINFOEXW: cb at 0, dwFlags at 60, standard input, output and error
  ; at 80, 88 and 96, the attribute list at 104.
  System::Alloc 112
  Pop $8
  System::Alloc 24
  Pop $9
  StrCpy $1 0
  StrCpy $2 ""
  ${If} $7 == 0
    System::Call '*$8(i 104)'
    System::Call 'kernel32::CreateProcessW(p 0, w r0, p 0, p 0, i 0, i 0, p 0, w R6, p r8, p r9) i .r1 ?e'
    Pop $2
  ${Else}
    ; PROC_THREAD_ATTRIBUTE_HANDLE_LIST limits what the program inherits to
    ; the listed handles. The list points into the array at $6, which must
    ; outlive it.
    System::Call 'kernel32::SetHandleInformation(p r5, i 1, i 1)'
    ${If} $7 == 1
      System::Call '*(p r5) p .r6'
    ${Else}
      System::Call 'kernel32::SetHandleInformation(p r6, i 1, i 1)'
      System::Call '*(p r5, p r6) p .r6'
    ${EndIf}
    StrCpy $5 0
    System::Call 'kernel32::InitializeProcThreadAttributeList(p 0, i 1, i 0, *p 0 r5)'
    System::Alloc $5
    Pop $R4
    System::Call 'kernel32::InitializeProcThreadAttributeList(p R4, i 1, i 0, *p r5) i .R5 ?e'
    Pop $2
    ${If} $R5 != 0
      IntOp $5 $7 * 8
      System::Call 'kernel32::UpdateProcThreadAttribute(p R4, i 0, p 0x20002, p r6, p r5, p 0, p 0) i .R5 ?e'
      Pop $2
      ${If} $R5 != 0
        System::Call '*$8(i 112)'
        ; STARTF_USESTDHANDLES
        IntPtrOp $5 $8 + 60
        System::Call '*$5(i 0x100)'
        IntPtrOp $5 $8 + 80
        System::Call '*$5(p 0, p r3, p r4, p R4)'
        ; Inherit the listed handles, EXTENDED_STARTUPINFO_PRESENT.
        System::Call 'kernel32::CreateProcessW(p 0, w r0, p 0, p 0, i 1, i 0x00080000, p 0, w R6, p r8, p r9) i .r1 ?e'
        Pop $2
      ${EndIf}
      System::Call 'kernel32::DeleteProcThreadAttributeList(p R4)'
    ${EndIf}
    System::Free $R4
    System::Free $6
  ${EndIf}
  System::Free $8
  ${If} $1 == 0
    StrCpy $1 error
  ${Else}
    StrCpy $2 ""
    System::Call '*$9(p .r3, p .r4)'
    System::Call 'kernel32::CloseHandle(p r4)'
    StrCpy $1 0
    ${If} $R3 == 1
      System::Call 'kernel32::WaitForSingleObject(p r3, i -1)'
      System::Call 'kernel32::GetExitCodeProcess(p r3, *i .r1)'
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r3)'
  ${EndIf}
  System::Free $9
  Pop $R6
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
FunctionEnd

Function .onInit
  ${GetParameters} $R0
  StrCpy $R1 "$EXEDIR\${WORKER}"
  ${IfNot} ${FileExists} $R1
    Push "$R1 is missing."
    Call Fail
  ${EndIf}
  InitPluginsDir
  ClearErrors
  CopyFiles /SILENT $R1 "$PLUGINSDIR\${WORKER}"
  ${If} ${Errors}
    Push "could not copy $R1 to $PLUGINSDIR."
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
  StrCpy $0 '"$PLUGINSDIR\${WORKER}" $R0'
  ${If} $R2 == 1
    StrCpy $0 '$0 _?=$EXEDIR'
  ${EndIf}
  StrCpy $1 1
  Call RunWorker
  ${If} $1 == error
    Push "could not start $PLUGINSDIR\${WORKER} (error $2)."
    Call Fail
  ${EndIf}
  StrCpy $R3 $1
  ${If} $R2 == 1
  ${AndIf} $R3 == 0
    StrCpy $0 '"$PLUGINSDIR\${WORKER}" /S /FINISH _?=$EXEDIR'
    StrCpy $1 0
    Call RunWorker
  ${EndIf}
  SetErrorLevel $R3
  Quit
FunctionEnd

Section
SectionEnd
