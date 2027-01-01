; The installed service's port and landing folder, as its qconvoy.toml gives
; them, and the check of the service options. qconvoy.nsi includes it.

; Sets $SvcOldPort and $SvcOldLanding from the registered service's
; qconvoy.toml, "" for a value that does not read, and $SvcIsRunning. They are
; what the page shows and what a choice is compared with: over a registered
; service setup passes on a changed value only, and "qconvoy service install"
; reads the file itself. CheckServiceOptions checks them before setup uses them.
Function ReadInstalledService
  SetShellVarContext all
  ClearErrors
  ReadINIStr $1 "$APPDATA\QConvoy\qconvoy.toml" "receive" "address"
  Call CutComment
  StrCpy $2 0
  ${Do}
    IntOp $2 $2 - 1
    StrCpy $3 $1 1 $2
    ${If} $3 == ""
      ${Break}
    ${EndIf}
    ${If} $3 == ":"
      IntOp $2 $2 + 1
      StrCpy $SvcOldPort $1 "" $2
      ${Break}
    ${EndIf}
  ${Loop}
  ReadINIStr $1 "$APPDATA\QConvoy\qconvoy.toml" "receive" "landing_dir"
  SetShellVarContext current
  ; Windows read the UTF-8 file in the ANSI code page: back to its bytes, then
  ; as UTF-8.
  System::Alloc 4096
  Pop $2
  System::Call "kernel32::WideCharToMultiByte(i 0, i 0, w r1, i -1, p r2, i 4096, p 0, p 0) i .r3"
  ${If} $3 != 0
    System::Call "kernel32::MultiByteToWideChar(i 65001, i 0, p r2, i -1, w .r1, i ${NSIS_MAX_STRLEN}) i .r3"
    ${If} $3 != 0
      Call CutComment
      StrCpy $0 $1
      Call CutBackslash
      StrCpy $SvcOldLanding $0
    ${EndIf}
  ${EndIf}
  System::Free $2
  ClearErrors

  StrCpy $SvcIsRunning 0
  Push query
  Call ServiceRequest
  ${If} $SvcState == ${SERVICE_START_PENDING}
  ${OrIf} $SvcState == ${SERVICE_RUNNING}
    StrCpy $SvcIsRunning 1
  ${EndIf}
FunctionEnd

; Takes the quotes and the comment off the value $1, as in "0.0.0.0:7655" # mock.
; ReadINIStr takes off only quotes around the whole value.
Function CutComment
  Push $2
  Push $3
  Push $4
  StrCpy $2 $1 1
  ${If} $2 == '"'
  ${OrIf} $2 == "'"
    StrCpy $3 0
    ${Do}
      IntOp $3 $3 + 1
      StrCpy $4 $1 1 $3
      ${If} $4 == ""
        ${Break}
      ${EndIf}
    ${LoopUntil} $4 == $2
    ${If} $4 != ""
      IntOp $4 $3 + 1
      StrCpy $4 $1 "" $4
      ${Do}
        StrCpy $2 $4 1
        ${If} $2 != " "
        ${AndIf} $2 != "$\t"
          ${Break}
        ${EndIf}
        StrCpy $4 $4 "" 1
      ${Loop}
      ${If} $2 == "#"
        IntOp $3 $3 - 1
        StrCpy $1 $1 $3 1
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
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
; it moves the install. One that could not be read is "" and passes, because
; ServiceChanges leaves it out. Call it before anything changes.
Function CheckServiceOptions
  StrCpy $R9 ""
  SetShellVarContext all
  StrCpy $3 "$APPDATA\QConvoy\qconvoy.toml"
  SetShellVarContext current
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
