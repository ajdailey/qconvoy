; Reads and checks the switches of the Receive service, for qconvoy.nsi, which
; includes it before service.nsh.

; Reads whether the service is registered and runs, and /PORT=, /LANDING=,
; /KEYFILE= and /ALLOW= from the parameters in $R0. An option not given has the
; registered service's value, or the default without one; $SvcAllow is then "".
Function ServiceOptions
  StrCpy $SvcExists 0
  StrCpy $SvcOldPort ""
  StrCpy $SvcOldLanding ""
  ReadRegStr $1 HKLM "${SERVICE_KEY}" "ImagePath"
  ${If} $1 != ""
    StrCpy $SvcExists 1
    Call ReadInstalledService
  ${EndIf}
  StrCpy $SvcPort 7655
  ${If} $SvcExists == 1
    StrCpy $SvcPort $SvcOldPort
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/PORT=" $1
  ${IfNot} ${Errors}
    StrCpy $SvcPort $1
  ${EndIf}
  SetShellVarContext all
  StrCpy $SvcLanding "$APPDATA\QConvoy\landing"
  StrCpy $SvcHasKey $SvcExists
  ${If} ${FileExists} "$APPDATA\QConvoy\receive.key"
    StrCpy $SvcHasKey 1
  ${EndIf}
  SetShellVarContext current
  ${If} $SvcExists == 1
    StrCpy $SvcLanding $SvcOldLanding
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/LANDING=" $1
  ${IfNot} ${Errors}
    StrCpy $SvcLanding $1
  ${EndIf}
  StrCpy $SvcKeyFile ""
  ClearErrors
  ${GetOptions} $R0 "/KEYFILE=" $1
  ${IfNot} ${Errors}
    StrCpy $SvcKeyFile $1
  ${EndIf}
  Call ReadAllow
  StrCpy $SvcNewKey 0
  StrCpy $SvcStart 1
  ${If} $SvcExists == 1
    StrCpy $SvcStart $SvcIsRunning
  ${EndIf}
FunctionEnd

; Sets $SvcAllow to the values of every /ALLOW= joined by commas, and
; $SvcAllowError to why one cannot be used, else to "". The arguments come
; from CommandLineToArgvW: GetOptions ends a value at the / of a prefix, and
; skips a switch that is quoted as a whole. A backslash before a closing quote
; joins the next switch to its argument, so an /ALLOW inside one is refused.
Function ReadAllow
  StrCpy $SvcAllow ""
  StrCpy $SvcAllowError ""
  ; Without /D=, which NSIS cuts off.
  StrCpy $1 $CMDLINE
  System::Call 'shell32::CommandLineToArgvW(w r1, *i .r2) p .r3'
  ${If} $3 P= 0
    StrCpy $SvcAllowError "the command line could not be read."
    Return
  ${EndIf}
  ; $4: 1 when the argument before is an /ALLOW=.
  StrCpy $4 0
  IntOp $2 $2 - 1
  ${ForEach} $5 1 $2 + 1
    IntOp $6 $5 * ${NSIS_PTR_SIZE}
    IntPtrOp $6 $3 + $6
    System::Call '*$6(p .r6)'
    System::Call 'kernel32::lstrcpynW(w .r7, p r6, i ${NSIS_MAX_STRLEN})'
    StrCpy $6 $7 1
    ${If} $4 == 1
    ${AndIf} $6 != "/"
      StrCpy $SvcAllowError "quote the /ALLOW= addresses when they hold a space."
    ${EndIf}
    StrCpy $4 0
    StrCpy $6 $7 6
    ${If} $6 == "/ALLOW"
      StrCpy $4 1
      StrCpy $6 $7 1 6
      StrCpy $7 $7 "" 7
      ${If} $6 != "="
      ${OrIf} $7 == ""
        StrCpy $SvcAllowError "/ALLOW= needs an address or a prefix; ::/0 allows any address."
      ${ElseIf} $SvcAllow == ""
        StrCpy $SvcAllow $7
      ${Else}
        StrCpy $SvcAllow "$SvcAllow,$7"
      ${EndIf}
    ${Else}
      StrCpy $R7 $7
      Call HoldsAllow
      ${If} $R8 == 1
        StrCpy $SvcAllowError "leave out the \ before a quotation mark: it hides /ALLOW=."
      ${EndIf}
    ${EndIf}
  ${Next}
  System::Call 'kernel32::LocalFree(p r3)'
FunctionEnd

; Sets $R8 to 1 when $R7 holds "/ALLOW", else to 0.
Function HoldsAllow
  Push $0
  Push $1
  StrCpy $R8 0
  StrCpy $0 0
  ${Do}
    StrCpy $1 $R7 6 $0
    ${If} $1 == ""
      ${Break}
    ${EndIf}
    ${If} $1 == "/ALLOW"
      StrCpy $R8 1
      ${Break}
    ${EndIf}
    IntOp $0 $0 + 1
  ${Loop}
  Pop $1
  Pop $0
FunctionEnd

; Sets $R8 to 1 when $R7 holds a double quote, else to 0.
Function HasQuote
  Push $0
  Push $1
  StrCpy $R8 0
  StrCpy $0 0
  ${Do}
    StrCpy $1 $R7 1 $0
    ${If} $1 == ""
      ${Break}
    ${EndIf}
    ${If} $1 == '"'
      StrCpy $R8 1
      ${Break}
    ${EndIf}
    IntOp $0 $0 + 1
  ${Loop}
  Pop $1
  Pop $0
FunctionEnd

; Sets $R9 to a refusal when the landing folder or the key file holds a double
; quote, which would end its argument.
Function CheckQuotes
  ${If} $SvcLanding != $SvcOldLanding
    StrCpy $R7 $SvcLanding
    Call HasQuote
    ${If} $R8 == 1
      StrCpy $R9 "the landing folder $SvcLanding holds a quotation mark."
      Return
    ${EndIf}
  ${EndIf}
  StrCpy $R7 $SvcKeyFile
  Call HasQuote
  ${If} $R8 == 1
    StrCpy $R9 "the key file $SvcKeyFile holds a quotation mark."
  ${EndIf}
FunctionEnd

; Sets $R9 to why the switches cannot be passed on, or to "". An NSIS string
; holds ${NSIS_MAX_STRLEN} characters and loses the rest, which can turn a
; prefix into a wider one: the limit leaves room for what Elevate adds.
Function CheckSwitches
  StrCpy $R9 ""
  System::Call 'kernel32::GetCommandLineW() p .r1'
  System::Call 'kernel32::lstrlenW(p r1) i .r1'
  ${If} $1 > ${MAX_COMMAND_LINE}
    StrCpy $R9 "the command line is longer than ${MAX_COMMAND_LINE} characters."
    Return
  ${EndIf}
  ${If} $SvcAllowError != ""
    StrCpy $R9 $SvcAllowError
    Return
  ${EndIf}
  ${If} $SvcAllow != ""
  ${AndIf} $SvcSwitch != 1
  ${AndIf} ${Silent}
    StrCpy $R9 "/ALLOW= needs /SERVICE."
    Return
  ${EndIf}
  ; Either character could end the quoted argument. No address holds one.
  StrCpy $1 0
  ${Do}
    StrCpy $2 $SvcAllow 1 $1
    ${If} $2 == ""
      ${Break}
    ${EndIf}
    ${If} $2 == '"'
    ${OrIf} $2 == "\"
      StrCpy $R9 "/ALLOW= takes addresses and prefixes separated by commas, not $SvcAllow"
      Return
    ${EndIf}
    IntOp $1 $1 + 1
  ${Loop}
  StrCpy $R7 $SvcPort
  Call HasQuote
  ${If} $R8 == 1
    StrCpy $R9 "/PORT= takes a number from 1 to 65535."
    Return
  ${EndIf}
  Call CheckQuotes
FunctionEnd
