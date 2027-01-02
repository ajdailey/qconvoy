; An install that moves to another folder, with or without the receive service.
; qconvoy.nsi includes it after service.nsh.
;
; The service is never removed. Once the new files are in place,
; "qconvoy service install --moved-from <old folder>" checks the settings and
; points the service at the new qconvoy.exe, or undoes everything. Only then
; does the old uninstaller run: each version's leaves a service alone that runs
; another folder's qconvoy.exe.

; In the service's key: the folder MoveService last moved it to. The value counts
; only while the service runs from that folder.
!define MOVED_TO "MovedTo"

; Sets $0 to the folder of the all-users install, or to "". A setup that ended
; after the service moved left the Installed apps entry with the old folder, or
; without one: the new folder is then the install's.
Function ReadMachineDir
  Push $1
  Push $INSTDIR
  ReadRegStr $0 HKLM "${SERVICE_KEY}" "${MOVED_TO}"
  StrCpy $1 0
  ${If} $0 != ""
    StrCpy $INSTDIR $0
    Call ServiceIsHere
    Pop $1
  ${EndIf}
  ${If} $1 != 1
    ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
  ${EndIf}
  Pop $INSTDIR
  Pop $1
FunctionEnd

; Names the folder of a registered service that runs from another folder than
; $INSTDIR: setup did not update its qconvoy.exe.
Function ReportOtherService
  ReadRegStr $0 HKLM "${SERVICE_KEY}" "ImagePath"
  ${If} $Mode != machine
  ${OrIf} $SvcExists != 1
  ${OrIf} $0 == ""
    Return
  ${EndIf}
  Call ServiceIsHere
  Pop $1
  ${If} $1 == 1
    Return
  ${EndIf}
  ; "<folder>\qconvoy.exe" service run
  StrCpy $1 $0 1
  ${If} $1 == '"'
    StrCpy $0 $0 "" 1
    System::Call `shlwapi::StrCSpnW(w r0, w '"') i .r1`
    StrCpy $0 $0 $1
  ${EndIf}
  ${GetParent} $0 $0
  Push "the receive service runs from $0, and this setup did not update it. To update it, run setup again for that folder: /D=$0"
  Call ReportText
FunctionEnd

; Sets $SvcMoves to 1 when the registered service moves with the install in the
; folder $0, else to 0. It runs from that folder, or already from $INSTDIR after
; a setup that ended early. An unfinished one without a key moves only when the
; service section gives it one. Needs the shell context all.
Function ServiceMoves
  StrCpy $SvcMoves 0
  ${If} $Mode != machine
  ${OrIf} $SvcExists != 1
  ${OrIf} $0 == ""
    Return
  ${EndIf}
  Call ServiceIsHere
  Pop $SvcMoves
  ${If} $SvcMoves == 0
    Push $INSTDIR
    StrCpy $INSTDIR $0
    Call ServiceIsHere
    Pop $SvcMoves
    Pop $INSTDIR
  ${EndIf}
  Call UnfinishedWithoutKey
  ${If} $SvcNoKey == 1
  ${AndIfNot} ${SectionIsSelected} ${SecService}
    StrCpy $SvcMoves 0
  ${EndIf}
FunctionEnd

; Moves the service from the folder $0 to $INSTDIR, with the changes of the page
; or the switches, and starts it when it ran. When the service stays in $0,
; deletes the new files, starts it again and ends setup with exit ${SERVICE_EXIT}.
; After any other failure setup goes on: the service is in $INSTDIR, or was an
; unfinished one that is gone.
Function MoveService
  Push $0
  StrCpy $1 ""
  ${If} ${SectionIsSelected} ${SecService}
    Call ServiceChanges
  ${EndIf}
  ${If} $SvcWasRunning == 1
    StrCpy $1 "$1 --start"
  ${EndIf}
  Pop $0
  Push $0
  Call CutBackslash
  StrCpy $1 '"$INSTDIR\qconvoy.exe" service install --moved-from "$0"$1'
  Pop $0
  DetailPrint "Moving the receive service"
  ; Before the move, so that no end of setup leaves a moved service without it.
  WriteRegStr HKLM "${SERVICE_KEY}" "${MOVED_TO}" "$INSTDIR"
  Call RunServiceInstall
  ${If} $2 == 0
    StrCpy $SvcWasRunning 0
    StrCpy $SvcOutput $3
    Call ReportStopped
    Return
  ${EndIf}
  ReadRegStr $4 HKLM "${SERVICE_KEY}" "ImagePath"
  ${If} $4 == ""
    StrCpy $SvcExists 0
    Push "the unfinished receive service was removed, and was not installed again (exit $2): $3"
    Call ReportText
    SetErrorLevel ${SERVICE_EXIT}
    Return
  ${EndIf}
  Call ServiceIsHere
  Pop $4
  ${If} $4 == 1
    Push "the receive service is in $INSTDIR now, but its change did not complete (exit $2): $3"
    Call ReportText
    SetErrorLevel ${SERVICE_EXIT}
    Return
  ${EndIf}
  ; Leaves $INSTDIR, the current folder, which could not be deleted.
  SetOutPath $0
  !insertmacro QCONVOY_UNINSTALL_FILES DeleteInstalled
  Push $INSTDIR
  Call RMDirWithRetry
  Push "QConvoy stays in $0, because its receive service could not be moved to $INSTDIR (exit $2): $3"
  Call ReportText
  Call StartService
  SetErrorLevel ${SERVICE_EXIT}
  ${QUIT}
FunctionEnd

; Runs the uninstaller of the install in the folder $0 and deletes what it
; leaves. When it fails, ends setup before the new files are written, or reports
; the folder when the service has moved.
Function RemoveOldInstall
  DetailPrint "Removing QConvoy from $0"
  ; Stays "error" when the uninstaller does not start.
  StrCpy $1 error
  ExecWait '"$0\uninstall.exe" /S _?=$0' $1
  ${If} $1 != 0
    ${If} $SvcMoves != 1
      Call QuitWhenNotRemoved
    ${EndIf}
    Call LeaveOldInstall
    Return
  ${EndIf}
  Push "$0\uninstall.exe"
  Call DeleteInstalled
  ${IfNot} ${FileExists} "$0\uninstall.exe"
    Push "$0"
    Call RMDirWithRetry
  ${EndIf}
  Call ReportRemovedService
FunctionEnd

; Ends setup when the uninstaller of the install in the folder $0 exited $1: with
; that exit code for 4, 7 and 8, else with 2. Nothing is installed then.
Function QuitWhenNotRemoved
  Push "QConvoy in $0 was not removed (exit $1), and nothing was installed in $INSTDIR. Close QConvoy and every program that uses a file in $0, then run setup again."
  Call ReportText
  Call StartService
  ${If} $1 != ${LEFT_FILES_EXIT}
  ${AndIf} $1 != 7
  ${AndIf} $1 != 8
    StrCpy $1 2
  ${EndIf}
  SetErrorLevel $1
  ${QUIT}
FunctionEnd

; After a service that moved and an uninstaller in the folder $0 that exited $1:
; names that folder, and takes its Path entry and desktop shortcuts away. The new
; install replaces the Start menu shortcuts and the Installed apps entry.
Function LeaveOldInstall
  Push "QConvoy and its receive service are in $INSTDIR now, but the old install in $0 was not removed completely (exit $1). Close every program that uses a file in $0, then delete that folder."
  Call ReportText
  SetErrorLevel ${LEFT_FILES_EXIT}
  Push $0
  Push $INSTDIR
  StrCpy $INSTDIR $0
  StrCpy $0 remove
  Call EditPath
  Pop $INSTDIR
  Pop $0
  Delete "$DESKTOP\${SEND_LINK}"
  Delete "$DESKTOP\${RECEIVE_LINK}"
FunctionEnd

; The old uninstaller removes an unfinished service without a key, unless
; setup moved it: names the command that installs it.
Function ReportRemovedService
  ${If} $Mode != machine
  ${OrIf} $SvcExists != 1
    Return
  ${EndIf}
  ReadRegStr $1 HKLM "${SERVICE_KEY}" "ImagePath"
  ${If} $1 != ""
    Return
  ${EndIf}
  StrCpy $SvcExists 0
  StrCpy $SvcWasRunning 0
  Push $0
  Call ServiceChanges
  Pop $0
  Push 'the receive service, whose installation did not finish, was removed with the old install. To install it, run from an administrator command prompt: "$INSTDIR\qconvoy.exe" service install$1'
  Call ReportText
FunctionEnd
