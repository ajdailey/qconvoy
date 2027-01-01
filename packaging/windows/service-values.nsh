; The installed service's port and landing folder, as its qconvoy.toml gives
; them, and the check of the service options. qconvoy.nsi includes it.

; Sets $SvcOldPort and $SvcOldLanding from the registered service's
; qconvoy.toml, and $SvcIsRunning. They are what the page shows and what a choice
; is compared with: over a registered service setup passes on a changed value
; only, and "qconvoy service install" reads the file itself. CheckServiceOptions
; checks them before setup uses them.
Function ReadInstalledService
  SetShellVarContext all
  Call ReadServiceFile
  SetShellVarContext current

  StrCpy $SvcIsRunning 0
  Push query
  Call ServiceRequest
  ${If} $SvcState == ${SERVICE_START_PENDING}
  ${OrIf} $SvcState == ${SERVICE_RUNNING}
    StrCpy $SvcIsRunning 1
  ${EndIf}
FunctionEnd

; Sets $SvcOldPort to the port of the address $1 as qconvoy reads it: 7655 when
; it names none, and without a "+" or zeros before the number. An address that
; can be an IPv6 address without brackets is not read: its last part is no port.
Function TakePort
  Push $0
  Push $2
  Push $3
  StrCpy $SvcOldPort 7655
  StrCpy $0 $1 1 -1
  System::Call 'shlwapi::StrCSpnW(w r1, w ":") i .r2'
  StrCpy $3 $1 1 $2
  ${If} $3 != ""
  ${AndIf} $0 != "]"
    IntOp $2 $2 + 1
    StrCpy $0 $1 "" $2
    System::Call 'shlwapi::StrCSpnW(w r0, w ":") i .r2'
    StrCpy $3 $0 1 $2
    ${If} $3 != ""
      StrLen $0 $1
      System::Call 'shlwapi::StrSpnW(w r1, w "0123456789abcdefABCDEF:.") i .r2'
      ${If} $0 = $2
        StrCpy $SvcOldPort ""
        StrCpy $SvcPortUnread 1
        Goto taken
      ${EndIf}
    ${EndIf}
    ; What follows the last colon.
    StrCpy $2 0
    ${Do}
      IntOp $2 $2 - 1
      StrCpy $3 $1 1 $2
    ${LoopUntil} $3 == ":"
    IntOp $2 $2 + 1
    StrCpy $SvcOldPort ""
    ${If} $2 <> 0
      StrCpy $SvcOldPort $1 "" $2
    ${EndIf}
    StrCpy $3 $SvcOldPort 1
    ${If} $3 == "+"
      StrCpy $SvcOldPort $SvcOldPort "" 1
    ${EndIf}
    ${Do}
      StrCpy $3 $SvcOldPort 1
      StrCpy $0 $SvcOldPort 1 1
      ${If} $3 != "0"
      ${OrIf} $0 == ""
        ${Break}
      ${EndIf}
      StrCpy $SvcOldPort $SvcOldPort "" 1
    ${Loop}
    ${If} $SvcOldPort == ""
      StrCpy $SvcPortUnread 1
    ${EndIf}
  ${EndIf}
taken:
  Pop $3
  Pop $2
  Pop $0
FunctionEnd

; Sets $SvcOldLanding to the landing folder $1. qconvoy takes a relative one from
; the folder of its qconvoy.toml. One that starts at the root or the current
; folder of a drive is not read.
Function TakeLanding
  Push $0
  Push $2
  StrCpy $0 $1 2
  StrCpy $2 $1 1 1
  ${If} $2 == ":"
    StrCpy $2 $1 1 2
    ${If} $2 == "\"
    ${OrIf} $2 == "/"
      StrCpy $0 "\\"
    ${Else}
      StrCpy $0 ""
    ${EndIf}
  ${ElseIf} $0 != "\\"
    StrCpy $2 $1 1
    ${If} $2 == "\"
    ${OrIf} $2 == "/"
    ${OrIf} $2 == ""
      StrCpy $0 ""
    ${Else}
      StrCpy $1 "$APPDATA\QConvoy\$1"
      StrCpy $0 "\\"
    ${EndIf}
  ${EndIf}
  ${If} $0 == "\\"
    StrCpy $0 $1
    Call CutBackslash
    StrCpy $SvcOldLanding $0
  ${Else}
    StrCpy $SvcLandingUnread 1
  ${EndIf}
  Pop $2
  Pop $0
FunctionEnd

; Takes the trailing backslashes off the folder $0, except the one of a drive
; root such as D:\.
Function CutBackslash
  Push $1
  ${Do}
    StrCpy $1 $0 1 -1
    ${If} $1 != "\"
      ${Break}
    ${EndIf}
    StrCpy $1 $0 2 -2
    ${If} $1 == ":\"
      ${Break}
    ${EndIf}
    StrCpy $0 $0 -1
  ${Loop}
  Pop $1
FunctionEnd

; Sets $R9 to why the service options cannot be used, or to "". The registered
; service's own port and landing folder are checked too: setup passes them on when
; it moves the install. One that could not be read is refused then, and passes
; otherwise, because "qconvoy service install" reads it itself. Call it before
; anything changes.
Function CheckServiceOptions
  StrCpy $R9 ""
  SetShellVarContext all
  StrCpy $3 "$APPDATA\QConvoy\qconvoy.toml"
  SetShellVarContext current
  Call ServiceMoves
  ${If} $2 == 1
  ${AndIf} $SvcPort == ""
  ${AndIf} $SvcPortUnread == 1
    StrCpy $R9 'setup cannot read the port in $3. Write it there under [receive] as address = "0.0.0.0:<port>", or choose the port, then run setup again.'
    Return
  ${EndIf}
  ${If} $2 == 1
  ${AndIf} $SvcLanding == ""
  ${AndIf} $SvcLandingUnread == 1
    StrCpy $R9 "setup cannot read the landing folder in $3. Write it there under [receive] as landing_dir = '<folder>', or choose the landing folder, then run setup again."
    Return
  ${EndIf}
  ${If} $SvcExists != 1
  ${OrIf} $SvcPort != $SvcOldPort
  ${OrIf} $SvcPort != ""
    ; A number reads back unchanged through IntOp.
    IntOp $1 $SvcPort + 0
    ${If} "$1" != "$SvcPort"
    ${OrIf} $SvcPort < 1
    ${OrIf} $SvcPort > 65535
      ${If} $SvcExists == 1
      ${AndIf} $SvcPort == $SvcOldPort
        StrCpy $R9 "the port in $3 is not a number from 1 to 65535. Correct the file, then run setup again."
      ${Else}
        StrCpy $R9 "the port must be a number from 1 to 65535, not $SvcPort."
      ${EndIf}
      Return
    ${EndIf}
  ${EndIf}
  ${If} $SvcExists == 1
  ${AndIf} $SvcLanding == $SvcOldLanding
    StrCpy $R7 $SvcLanding
    Call HasQuote
    ${If} $R8 == 1
      StrCpy $R9 "the landing folder in $3 holds a quotation mark. Correct the file, then run setup again."
      Return
    ${EndIf}
  ${Else}
    StrCpy $0 $SvcLanding
    Call CutBackslash
    StrCpy $SvcLanding $0
    ${If} $SvcLanding == ""
      StrCpy $R9 "choose a landing folder."
      Return
    ${EndIf}
  ${EndIf}
  Call CheckQuotes
  ${If} $R9 != ""
    Return
  ${EndIf}
  ${If} $SvcKeyFile == ""
    Return
  ${EndIf}
  StrCpy $1 $SvcKeyFile 1 -1
  ${If} $1 == "\"
    StrCpy $R9 "$SvcKeyFile is a folder, not a key file."
  ${ElseIfNot} ${FileExists} $SvcKeyFile
    StrCpy $R9 "the key file $SvcKeyFile does not exist."
  ${EndIf}
FunctionEnd

; Sets $2 to 1 when the main section will remove the registered service with the
; install in another folder, so that it is installed again, else to 0.
Function ServiceMoves
  Push $0
  Push $1
  Push $INSTDIR
  StrCpy $2 0
  ${If} $SvcExists == 1
    Call ResolveInstDir
    ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
    Call IsInstDir
    ${If} $0 != ""
    ${AndIf} $1 != 1
    ${AndIf} ${FileExists} "$0\uninstall.exe"
      ; The uninstaller there removes only its own folder's service.
      StrCpy $INSTDIR $0
      Call ServiceIsHere
      Pop $2
    ${EndIf}
  ${EndIf}
  Pop $INSTDIR
  Pop $1
  Pop $0
FunctionEnd
