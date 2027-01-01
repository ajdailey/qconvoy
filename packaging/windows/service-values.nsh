; The installed service's port and landing folder, as its qconvoy.toml gives
; them, and the check of the service options. qconvoy.nsi includes it.

; The largest qconvoy.toml that qconvoy reads, in bytes, and the most lines that
; setup reads, which take it about a second. The service's account can write the
; file.
!define MAX_CONFIG 1048576
!define MAX_CONFIG_LINES 2000

; Sets $SvcOldPort and $SvcOldLanding from the registered service's
; qconvoy.toml, and $SvcIsRunning. They are what the page shows and what a choice
; is compared with: over a registered service setup passes on a changed value
; only, and "qconvoy service install" reads the file itself and refuses one that
; it cannot use.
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

; Reads the two values where [receive] has them as qconvoy writes them:
; address = "<host>:<port>" and landing_dir = '<folder>', each on a line of its
; own. Any other form, and a file over ${MAX_CONFIG} or ${MAX_CONFIG_LINES} or with a
; line longer than FileRead reads at once, gives "", which the page shows and which
; changes nothing. Needs the shell context all.
Function ReadServiceFile
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  StrCpy $SvcOldPort ""
  StrCpy $SvcOldLanding ""
  StrCpy $2 0
  ClearErrors
  FileOpen $1 "$APPDATA\QConvoy\qconvoy.toml" r
  ${IfNot} ${Errors}
    FileSeek $1 0 END $5
    FileSeek $1 0 SET
    ; 2 GiB or more reads as a negative number.
    ${If} $5 > ${MAX_CONFIG}
    ${OrIf} $5 < 0
      FileClose $1
      Goto done
    ${EndIf}
    StrCpy $5 0
    StrCpy $6 0 ; 1 when the last read ended before the end of its line
    ${Do}
      FileRead $1 $3
      ${If} ${Errors}
        ${Break}
      ${EndIf}
      IntOp $5 $5 + 1
      ${If} $5 > ${MAX_CONFIG_LINES}
      ${OrIf} $6 == 1
        StrCpy $SvcOldPort ""
        StrCpy $SvcOldLanding ""
        ${Break}
      ${EndIf}
      StrCpy $4 $3 1 -1
      ${If} $4 != "$\r"
      ${AndIf} $4 != "$\n"
        StrCpy $6 1
      ${EndIf}
      System::Call `shlwapi::StrStrW(w r3, w "'''") p .r4`
      ${If} $4 P= 0
        System::Call `shlwapi::StrStrW(w r3, w '"""') p .r4`
      ${EndIf}
      ${If} $4 P<> 0
        ; The lines of such a string could look like these values.
        StrCpy $SvcOldPort ""
        StrCpy $SvcOldLanding ""
        ${Break}
      ${EndIf}
      ${Do}
        StrCpy $4 $3 1 -1
        ${If} $4 != "$\r"
        ${AndIf} $4 != "$\n"
          ${Break}
        ${EndIf}
        StrCpy $3 $3 -1
      ${Loop}
      StrCpy $4 $3 1
      ${If} $3 S== "[receive]"
        StrCpy $2 1
      ${ElseIf} $4 == "["
        StrCpy $2 0
      ${ElseIf} $2 == 1
        Call TakePort
        Call TakeLanding
      ${EndIf}
    ${Loop}
    FileClose $1
  ${EndIf}
done:
  ClearErrors
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
FunctionEnd

; Sets $SvcOldPort when $3 is address = "<host>:<port>", with an IPv6 host in
; brackets and no other quotation mark.
Function TakePort
  Push $1
  Push $2
  StrCpy $1 $3 11
  StrCpy $2 $3 1 -1
  ${If} $1 S== 'address = "'
  ${AndIf} $2 == '"'
    StrCpy $1 $3 -1 11
    Push $3
    StrLen $3 $1
    System::Call `shlwapi::StrCSpnW(w r1, w '"') i .r2`
    ${If} $2 != $3
      StrCpy $1 ""
    ${EndIf}
    Pop $3
    StrCpy $2 $1 1
    ${If} $2 == "["
      System::Call 'shlwapi::StrCSpnW(w r1, w "]") i .r2'
      IntOp $2 $2 + 1
      StrCpy $1 $1 "" $2
    ${EndIf}
    System::Call 'shlwapi::StrCSpnW(w r1, w ":") i .r2'
    IntOp $2 $2 + 1
    StrCpy $1 $1 "" $2
    ; A number reads back unchanged through IntOp.
    IntOp $2 $1 + 0
    ${If} "$2" == "$1"
    ${AndIf} $2 >= 1
    ${AndIf} $2 <= 65535
      StrCpy $SvcOldPort $1
    ${EndIf}
  ${EndIf}
  Pop $2
  Pop $1
FunctionEnd

; Sets $SvcOldLanding when $3 is landing_dir = '<folder>' with a full path.
Function TakeLanding
  Push $1
  Push $2
  Push $4
  StrCpy $1 $3 15
  ; LogicLib does not take the quotation mark ' as text.
  StrCpy $2 "landing_dir = '"
  ${If} $1 S== $2
    StrCpy $1 $3 "" 15
    System::Call `shlwapi::StrCSpnW(w r1, w "'") i .r2`
    StrLen $4 $1
    IntOp $4 $4 - 1
    ${If} $2 = $4
      StrCpy $1 $1 -1
      ; FileRead took the UTF-8 file for the ANSI code page: back to its bytes, then
      ; as UTF-8, with MB_ERR_INVALID_CHARS.
      System::Alloc 4096
      Pop $2
      System::Call "kernel32::WideCharToMultiByte(i 0, i 0, w r1, i -1, p r2, i 4096, p 0, p 0) i .r4"
      ${If} $4 != 0
        System::Call "kernel32::MultiByteToWideChar(i 65001, i 8, p r2, i -1, w .r1, i ${NSIS_MAX_STRLEN}) i .r4"
      ${EndIf}
      System::Free $2
      ${If} $4 != 0
        StrCpy $2 $1 2
        StrCpy $4 $1 2 1
        System::Call `shlwapi::StrChrW(w r1, i 34) p .s`
        ${If} $2 == "\\"
        ${OrIf} $4 == ":\"
          StrCpy $SvcOldLanding $1
        ${EndIf}
        ; No folder has a quotation mark, which would end an argument.
        Pop $2
        ${If} $2 P<> 0
          StrCpy $SvcOldLanding ""
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $4
  Pop $2
  Pop $1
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

; Sets $R9 to why the service options cannot be used, or to "". Call it before
; anything changes. A value that stays as the registered service has it passes:
; setup does not pass it on.
Function CheckServiceOptions
  StrCpy $R9 ""
  ${If} $SvcExists != 1
  ${OrIf} $SvcPort != $SvcOldPort
    ; A number reads back unchanged through IntOp.
    IntOp $1 $SvcPort + 0
    ${If} "$1" != "$SvcPort"
    ${OrIf} $SvcPort < 1
    ${OrIf} $SvcPort > 65535
      StrCpy $R9 "the port must be a number from 1 to 65535, not $SvcPort."
      Return
    ${EndIf}
  ${EndIf}
  ${If} $SvcExists != 1
  ${OrIf} $SvcLanding != $SvcOldLanding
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
