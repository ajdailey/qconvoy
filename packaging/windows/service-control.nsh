; The stop of the receive service before the files change and its start again,
; included by qconvoy.nsi.

; Waits of ${SERVICE_WAIT_MS} ms: 30 s for a state to end, 15 s for a stopped
; service's program to unload.
!define SERVICE_WAIT_MS 250
!define SERVICE_STATE_WAITS 120
!define SERVICE_UNLOAD_WAITS 60

; dwCurrentState values.
!define SERVICE_STOPPED 1
!define SERVICE_START_PENDING 2
!define SERVICE_STOP_PENDING 3
!define SERVICE_RUNNING 4

Var SvcState ; the service's state after the last ServiceRequest, 0 when it is not registered
Var SvcExit ; the error code the service last stopped with
Var SvcError ; why the last ServiceRequest failed, else 0

!macro SERVICE_CONTROL UN WHO
; Sends the service the request on the stack, query, stop or start, and sets
; $SvcState, $SvcExit and $SvcError.
Function ${UN}ServiceRequest
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $SvcState 0
  StrCpy $SvcExit 0
  StrCpy $SvcError 0
  ; SERVICE_QUERY_STATUS, with SERVICE_STOP or SERVICE_START
  StrCpy $4 4
  ${If} $0 == stop
    StrCpy $4 36
  ${ElseIf} $0 == start
    StrCpy $4 20
  ${EndIf}
  ; SC_MANAGER_CONNECT
  System::Call "advapi32::OpenSCManagerW(p 0, p 0, i 1) p .r1 ?e"
  Pop $3
  ${If} $1 P= 0
    StrCpy $SvcError $3
  ${Else}
    System::Call "advapi32::OpenServiceW(p r1, w '${SERVICE_NAME}', i r4) p .r2 ?e"
    Pop $3
    ${If} $2 P= 0
      StrCpy $SvcError $3
    ${Else}
      System::Call "*(i, i, i, i, i, i, i) p .r4"
      ${If} $0 == start
        System::Call "advapi32::StartServiceW(p r2, i 0, p 0) i .r0 ?e"
        Pop $3
      ${ElseIf} $0 == stop
        ; SERVICE_CONTROL_STOP
        System::Call "advapi32::ControlService(p r2, i 1, p r4) i .r0 ?e"
        Pop $3
      ${Else}
        StrCpy $0 1
      ${EndIf}
      ${If} $0 == 0
        StrCpy $SvcError $3
      ${EndIf}
      System::Call "advapi32::QueryServiceStatus(p r2, p r4) i .r0"
      ${If} $0 != 0
        System::Call "*$4(i, i .r0, i, i .r3, i, i, i)"
        StrCpy $SvcState $0
        StrCpy $SvcExit $3
      ${EndIf}
      System::Free $4
      System::Call "advapi32::CloseServiceHandle(p r2)"
    ${EndIf}
    System::Call "advapi32::CloseServiceHandle(p r1)"
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Waits up to 30 s while the service is in the state on the stack.
Function ${UN}WaitService
  Exch $0
  Push $1
  ${ForEach} $1 1 ${SERVICE_STATE_WAITS} + 1
    Push query
    Call ${UN}ServiceRequest
    ${If} $SvcState != $0
      ${Break}
    ${EndIf}
    Sleep ${SERVICE_WAIT_MS}
  ${Next}
  Pop $1
  Pop $0
FunctionEnd

; Pushes 1 when the service is registered with qconvoy.exe in $INSTDIR, else 0.
; It compares full paths with links resolved, as "qconvoy service remove" does.
Function ${UN}ServiceIsHere
  Push $0
  Push $1
  Push $2
  Push $3
  StrCpy $0 0
  StrCpy $1 "$INSTDIR\qconvoy.exe"
  ; No access right, FILE_SHARE_READ|WRITE|DELETE, OPEN_EXISTING
  System::Call 'kernel32::CreateFileW(w r1, i 0, i 7, p 0, i 3, i 0, p 0) p .r1'
  ${If} $1 != -1
    System::Call 'kernel32::GetFinalPathNameByHandleW(p r1, w .r2, i ${NSIS_MAX_STRLEN}, i 0) i .r3'
    System::Call 'kernel32::CloseHandle(p r1)'
    ${If} $3 > 0
    ${AndIf} $3 < ${NSIS_MAX_STRLEN}
      ; Without its \\?\ prefix.
      StrCpy $2 $2 "" 4
      StrCpy $2 '"$2"'
      StrLen $3 $2
      ReadRegStr $1 HKLM "${SERVICE_KEY}" "ImagePath"
      StrCpy $1 $1 $3
      ${If} $1 == $2
        StrCpy $0 1
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Stops the service when it runs or starts, and sets $SvcWasRunning to 1 then,
; else to 0. Waits up to 30 s for the stop, then up to 15 s for the QConvoy
; programs in $INSTDIR to unload.
Function ${UN}StopService
  Push $1
  Push $2
  StrCpy $SvcWasRunning 0
  Push query
  Call ${UN}ServiceRequest
  ${If} $SvcState == ${SERVICE_START_PENDING}
  ${OrIf} $SvcState == ${SERVICE_RUNNING}
    StrCpy $SvcWasRunning 1
    ; A service takes no stop request before it runs.
    Push ${SERVICE_START_PENDING}
    Call ${UN}WaitService
    Push stop
    Call ${UN}ServiceRequest
  ${EndIf}
  ${If} $SvcWasRunning == 1
  ${OrIf} $SvcState == ${SERVICE_STOP_PENDING}
    Push ${SERVICE_STOP_PENDING}
    Call ${UN}WaitService
    ${If} $SvcState == ${SERVICE_STOPPED}
      DetailPrint "Stopped the receive service while the files change"
    ${EndIf}
    ${ForEach} $2 1 ${SERVICE_UNLOAD_WAITS} + 1
      Push $INSTDIR
      Call ${UN}IsRunning
      Pop $1
      ${If} $1 == 0
        ${Break}
      ${EndIf}
      Sleep ${SERVICE_WAIT_MS}
    ${Next}
  ${EndIf}
  Pop $2
  Pop $1
FunctionEnd

; Writes the text on the stack to standard error in a silent run, else shows it.
Function ${UN}ReportText
  Exch $0
  ${If} ${Silent}
    Push "${WHO}: $0"
    Call ${UN}WriteStderr
  ${Else}
    MessageBox MB_OK|MB_ICONEXCLAMATION "${WHO}: $0"
  ${EndIf}
  Pop $0
FunctionEnd

; Starts the service again when StopService found it running, and waits up to
; 30 s until it runs; reports why when it does not. Does not start a
; qconvoy.exe that setup did not write completely, which does not run. Call it
; before every end of a run that follows StopService; a second call does
; nothing. A service that is not registered any more is the caller's to report.
Function ${UN}StartService
  ${If} $SvcWasRunning != 1
    Return
  ${EndIf}
  StrCpy $SvcWasRunning 0
  Push $0
  Push $1
  ${If} $FilesChanged == 1
    Call ${UN}ServiceIsHere
    Pop $0
    ${If} $0 == 1
      Push '"$INSTDIR\qconvoy.exe" --version'
      Call ${UN}RunHidden
      Pop $0
      Pop $1
      ${If} $0 != 0
        Push "the receive service is stopped, because $INSTDIR\qconvoy.exe is not complete. Run setup again, then start the service."
        Call ${UN}ReportText
        Pop $1
        Pop $0
        Return
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Push ${SERVICE_STOP_PENDING}
  Call ${UN}WaitService
  StrCpy $0 0
  ${If} $SvcState == ${SERVICE_STOPPED}
    Push start
    Call ${UN}ServiceRequest
    StrCpy $0 $SvcError
    Push ${SERVICE_START_PENDING}
    Call ${UN}WaitService
    ${If} $SvcState == ${SERVICE_RUNNING}
      DetailPrint "Started the receive service again"
    ${EndIf}
  ${EndIf}
  ${If} $SvcState != ${SERVICE_RUNNING}
  ${AndIf} $SvcState != 0
    ${If} $0 == 0
      StrCpy $0 $SvcExit
    ${EndIf}
    Push "the receive service did not start again (error $0). Start it with: sc.exe start ${SERVICE_NAME}"
    Call ${UN}ReportText
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro SERVICE_CONTROL "" "QConvoy setup"
!insertmacro SERVICE_CONTROL "un." "QConvoy uninstall"

; StartService for a setup that ends after the uninstaller of the install it
; replaces ran, which removes the service: reports once that it is gone.
Function RestoreService
  Push $0
  ReadRegStr $0 HKLM "${SERVICE_KEY}" "ImagePath"
  ${If} $Mode == machine
  ${AndIf} $SvcExists == 1
  ${AndIf} $0 == ""
    Push "the receive service was removed with the old install. Its settings and key are kept. Run setup again with the receive service, port $SvcOldPort and landing folder $SvcOldLanding."
    Call ReportText
    StrCpy $SvcExists 0
  ${Else}
    Call StartService
  ${EndIf}
  Pop $0
FunctionEnd

; Ends setup when the uninstaller of the install in the folder $0 exited $1 and
; not 0: with that exit code for 4, 7 and 8, else with 2. Nothing is installed
; then.
Function QuitWhenNotRemoved
  ${If} $1 == 0
    Return
  ${EndIf}
  Push "QConvoy in $0 was not removed (exit $1), and nothing was installed in $INSTDIR. Close QConvoy and every program that uses a file in $0, then run setup again."
  Call ReportText
  Call RestoreService
  ${If} $1 != ${LEFT_FILES_EXIT}
  ${AndIf} $1 != 7
  ${AndIf} $1 != 8
    StrCpy $1 2
  ${EndIf}
  SetErrorLevel $1
  ${QUIT}
FunctionEnd
