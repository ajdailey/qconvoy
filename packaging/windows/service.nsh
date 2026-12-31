; The Receive service component of qconvoy.nsi: its section, components and
; service pages, the /SERVICE options, the installed service's values, the
; stop and start around an upgrade, and the uninstaller's "qconvoy service
; remove". qconvoy.nsi includes it after its main section.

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

; Sets $SvcOldPort and $SvcOldLanding from the registered service's
; qconvoy.toml, "" for a value that does not read, and $SvcIsRunning. They are
; what the page shows and what a choice is compared with: setup passes on a
; changed value only, and "qconvoy service install" reads the file itself.
Function ReadInstalledService
  SetShellVarContext all
  ClearErrors
  ReadINIStr $1 "$APPDATA\QConvoy\qconvoy.toml" "receive" "address"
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
      StrCpy $SvcOldLanding $1
    ${EndIf}
  ${EndIf}
  System::Free $2
  ClearErrors

  StrCpy $SvcIsRunning 0
  ; SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS
  System::Call "advapi32::OpenSCManagerW(p 0, p 0, i 1) p .r1"
  ${If} $1 P<> 0
    System::Call "advapi32::OpenServiceW(p r1, w '${SERVICE_NAME}', i 4) p .r2"
    ${If} $2 P<> 0
      System::Call "*(i, i, i, i, i, i, i) p .r3"
      System::Call "advapi32::QueryServiceStatus(p r2, p r3) i .r4"
      System::Call "*$3(i, i .r5, i, i, i, i, i)"
      System::Free $3
      ; SERVICE_START_PENDING, SERVICE_RUNNING
      ${If} $4 != 0
        ${If} $5 == 2
        ${OrIf} $5 == 4
          StrCpy $SvcIsRunning 1
        ${EndIf}
      ${EndIf}
      System::Call "advapi32::CloseServiceHandle(p r2)"
    ${EndIf}
    System::Call "advapi32::CloseServiceHandle(p r1)"
  ${EndIf}
FunctionEnd

; Sets $0 to 1 when the registered service runs qconvoy.exe from $INSTDIR or
; from the all-users install setup replaces, else to 0.
Function ServiceIsOurs
  ReadRegStr $1 HKLM "${SERVICE_KEY}" "ImagePath"
  ReadRegStr $2 HKLM "${UNINSTKEY}" "InstallLocation"
  StrCpy $0 0
  StrCpy $3 '"$INSTDIR\qconvoy.exe"'
  StrLen $4 $3
  StrCpy $4 $1 $4
  ${If} $4 == $3
    StrCpy $0 1
  ${EndIf}
  StrCpy $3 '"$2\qconvoy.exe"'
  StrLen $4 $3
  StrCpy $4 $1 $4
  ${If} $4 == $3
    StrCpy $0 1
  ${EndIf}
FunctionEnd

; Sets $R9 to why the service options cannot be used, or to "". A registered
; service's own values pass. Strips a trailing backslash from the landing
; folder, which would otherwise escape the closing quote of its argument.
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
    ${Do}
      StrCpy $1 $SvcLanding 1 -1
      ${If} $1 != "\"
        ${Break}
      ${EndIf}
      StrCpy $SvcLanding $SvcLanding -1
    ${Loop}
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

; Runs "qconvoy service install" with the page's or the switches' choices. With
; a registered service, only the changed values go on the command line, and
; without one the command does not run. --generate-key keeps an existing key;
; --new-key replaces it.
Section /o "Receive service" SecService
  ${If} $Mode != machine
    Return
  ${EndIf}
  ; $5: 1 to change a service. It is gone when the old folder's uninstaller ran.
  StrCpy $5 0
  ReadRegStr $0 HKLM "${SERVICE_KEY}" "ImagePath"
  ${If} $SvcExists == 1
  ${AndIf} $0 != ""
    StrCpy $5 1
  ${EndIf}
  StrCpy $1 ""
  ${If} $SvcPort != ""
    ${If} $5 == 0
    ${OrIf} $SvcPort != $SvcOldPort
      StrCpy $1 "$1 --port $SvcPort"
    ${EndIf}
  ${EndIf}
  ${If} $SvcLanding != ""
    ${If} $5 == 0
    ${OrIf} $SvcLanding != $SvcOldLanding
      StrCpy $1 '$1 --landing "$SvcLanding"'
    ${EndIf}
  ${EndIf}
  ${If} $SvcNewKey == 1
    StrCpy $1 "$1 --new-key"
  ${ElseIf} $SvcKeyFile != ""
    StrCpy $1 '$1 --key-file "$SvcKeyFile"'
  ${ElseIf} $5 == 0
    StrCpy $1 "$1 --generate-key"
  ${EndIf}
  ${If} $SvcAllow != ""
    StrCpy $1 '$1 --allow "$SvcAllow"'
  ${EndIf}
  ${If} $SvcStart == 1
    ${If} $5 == 0
    ${OrIf} $SvcIsRunning == 0
      StrCpy $1 "$1 --start"
    ${EndIf}
  ${EndIf}
  ${If} $1 == ""
    DetailPrint "The receive service is installed; its settings are kept."
    Return
  ${EndIf}
  StrCpy $1 '"$INSTDIR\qconvoy.exe" service install$1'
  ${If} $5 == 1
    DetailPrint "Changing the receive service"
  ${Else}
    DetailPrint "Installing the receive service"
  ${EndIf}
  ; A longer command line would have lost its end.
  StrLen $2 $1
  IntOp $2 $2 + 1
  ${If} $2 >= ${NSIS_MAX_STRLEN}
    StrCpy $2 2
    StrCpy $3 "the port, landing folder, key file and allowed addresses are too long together."
  ${Else}
    Push $1
    Call RunHidden
    Pop $2
    Pop $3
  ${EndIf}
  DetailPrint "$3"
  ${If} $2 == 0
    StrCpy $SvcOutput $3
    Return
  ${EndIf}
  ; With --start, exit 1 can follow a completed install.
  ReadRegStr $4 HKLM "${SERVICE_KEY}" "ImagePath"
  ${If} $5 == 1
    StrCpy $4 "the receive service was not changed"
  ${ElseIf} $4 != ""
    StrCpy $4 "the receive service is installed but not running"
    StrCpy $SvcOutput $3
  ${Else}
    StrCpy $4 "the receive service was not installed"
  ${EndIf}
  ${If} ${Silent}
    Push "QConvoy setup: $4 (exit $2): $3"
    Call WriteStderr
    SetErrorLevel ${SERVICE_EXIT}
  ${Else}
    MessageBox MB_OK|MB_ICONEXCLAMATION "QConvoy setup: $4:$\r$\n$\r$\n$3"
  ${EndIf}
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecService} $SvcDesc
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; Selects the service component for a /SERVICE install for all users.
Function ApplyServiceSwitch
  ${If} $SvcSwitch == 1
  ${AndIf} $Mode == machine
    !insertmacro SelectSection ${SecService}
  ${Else}
    !insertmacro UnselectSection ${SecService}
  ${EndIf}
FunctionEnd

; Portable copies skip the page. For the current user the component is
; greyed; a registered service shows selected and greyed.
Function ComponentsPre
  ${If} $Mode == portable
    Abort
  ${EndIf}
  ${If} $Mode != machine
    !insertmacro UnselectSection ${SecService}
    !insertmacro SetSectionFlag ${SecService} ${SF_RO}
    SectionSetText ${SecService} "Receive service (requires an install for all users)"
    StrCpy $SvcDesc "Requires an install for all users."
  ${ElseIf} $SvcExists == 1
    !insertmacro SelectSection ${SecService}
    !insertmacro SetSectionFlag ${SecService} ${SF_RO}
    SectionSetText ${SecService} "Receive service (installed)"
    StrCpy $SvcDesc "The receive service is installed. The next page shows its settings, which you can keep or change."
  ${Else}
    !insertmacro ClearSectionFlag ${SecService} ${SF_RO}
    SectionSetText ${SecService} "Receive service"
    StrCpy $SvcDesc "Runs the QConvoy receiver as a Windows service from startup, with no user signed in."
  ${EndIf}
FunctionEnd

; For a registered service the page shows its values and changes nothing unless
; one is edited. Another folder's service skips the page.
Function ServicePage
  ${IfNot} ${SectionIsSelected} ${SecService}
  ${OrIf} $Mode != machine
    Abort
  ${EndIf}
  ${If} $SvcExists == 1
    Call ServiceIsOurs
    ${If} $0 != 1
      Abort
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "Receive Service" "Keep or change the settings of the installed receive service."
  ${Else}
    !insertmacro MUI_HEADER_TEXT "Receive Service" "Choose the port, the landing folder and the key of the receive service."
  ${EndIf}
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 2u 70u 10u "&Port:"
  Pop $0
  ${NSD_CreateNumber} 72u 0 50u 12u "$SvcPort"
  Pop $SvcPortField
  ${NSD_CreateLabel} 0 20u 70u 10u "&Landing folder:"
  Pop $0
  ${NSD_CreateText} 72u 18u -132u 12u "$SvcLanding"
  Pop $SvcLandingField
  ${NSD_CreateBrowseButton} -56u 17u 56u 14u "&Browse..."
  Pop $0
  ${NSD_OnClick} $0 BrowseLanding
  ${NSD_CreateLabel} 0 40u 70u 10u "Key:"
  Pop $0
  ${NSD_CreateRadioButton} 72u 38u -72u 12u "Use the &existing key"
  Pop $SvcReuse
  ${NSD_CreateRadioButton} 72u 50u -72u 12u "&Generate a new key"
  Pop $SvcGenerate
  ${NSD_CreateRadioButton} 72u 62u -72u 12u "&Import a key file:"
  Pop $SvcImport
  ${NSD_CreateText} 84u 76u -144u 12u "$SvcKeyFile"
  Pop $SvcKeyField
  ${NSD_CreateBrowseButton} -56u 75u 56u 14u "B&rowse..."
  Pop $0
  ${NSD_OnClick} $0 BrowseKey
  ${NSD_CreateCheckbox} 0 94u 100% 12u "&Start the service now"
  Pop $SvcStartBox
  ${NSD_CreateLabel} 0 112u 100% 26u "The key is also written to sender.key in the service's folder under ProgramData; copy it to the senders. An inbound Windows Firewall rule opens the port to this service only."
  Pop $0
  ${If} $SvcKeyFile != ""
    ${NSD_Check} $SvcImport
  ${ElseIf} $SvcHasKey == 1
    ${NSD_Check} $SvcReuse
  ${Else}
    ${NSD_Check} $SvcGenerate
  ${EndIf}
  ${If} $SvcHasKey != 1
    EnableWindow $SvcReuse 0
  ${EndIf}
  ${If} $SvcStart == 1
    ${NSD_Check} $SvcStartBox
  ${EndIf}
  ${If} $SvcExists == 1
  ${AndIf} $SvcIsRunning == 1
    ; A running service starts again after the files change.
    EnableWindow $SvcStartBox 0
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function BrowseLanding
  Pop $0
  ${NSD_GetText} $SvcLandingField $0
  nsDialogs::SelectFolderDialog "Choose the landing folder" $0
  Pop $0
  ${If} $0 != error
    ${NSD_SetText} $SvcLandingField $0
  ${EndIf}
FunctionEnd

Function BrowseKey
  Pop $0
  nsDialogs::SelectFileDialog open "" "Key files (*.key)|*.key|All files|*.*"
  Pop $0
  ${If} $0 != ""
  ${AndIf} $0 != error
    ${NSD_SetText} $SvcKeyField $0
    ${NSD_Check} $SvcImport
    ${NSD_Uncheck} $SvcGenerate
    ${NSD_Uncheck} $SvcReuse
  ${EndIf}
FunctionEnd

Function ServicePageLeave
  ${NSD_GetText} $SvcPortField $SvcPort
  ${NSD_GetText} $SvcLandingField $SvcLanding
  StrCpy $SvcKeyFile ""
  StrCpy $SvcNewKey 0
  ${NSD_GetState} $SvcGenerate $0
  ${If} $0 == ${BST_CHECKED}
  ${AndIf} $SvcHasKey == 1
    StrCpy $SvcNewKey 1
  ${EndIf}
  ${NSD_GetState} $SvcImport $0
  ${If} $0 == ${BST_CHECKED}
    ${NSD_GetText} $SvcKeyField $SvcKeyFile
    ${If} $SvcKeyFile == ""
      MessageBox MB_OK|MB_ICONEXCLAMATION "Choose the key file to import, or generate a new key."
      Abort
    ${EndIf}
  ${EndIf}
  ${NSD_GetState} $SvcStartBox $0
  StrCpy $SvcStart 0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $SvcStart 1
  ${EndIf}
  Call CheckServiceOptions
  ${If} $R9 != ""
    MessageBox MB_OK|MB_ICONEXCLAMATION "The receive service: $R9"
    Abort
  ${EndIf}
FunctionEnd

; Stops the registered service, setting $SvcWasRunning when it ran, and
; waits up to 30 s for qconvoy.exe in $INSTDIR to unload.
Function StopService
  Push '"$SYSDIR\sc.exe" stop ${SERVICE_NAME}'
  Call RunHidden
  Pop $1
  Pop $2
  ${If} $1 == 0
    StrCpy $SvcWasRunning 1
    DetailPrint "Stopped the receive service while the files change"
  ${EndIf}
  ${ForEach} $2 1 60 + 1
    Push $INSTDIR
    Call IsRunning
    Pop $1
    ${If} $1 == 0
      ${Break}
    ${EndIf}
    Sleep 500
  ${Next}
FunctionEnd

; Runs "qconvoy service remove", which removes the service only when this
; folder's qconvoy.exe registered it. A failure of an all-users uninstall is
; logged, and in a silent run written to standard error; the uninstall goes on.
Function un.RemoveService
  ${IfNot} ${FileExists} "$INSTDIR\qconvoy.exe"
    Return
  ${EndIf}
  Push '"$INSTDIR\qconvoy.exe" service remove'
  Call un.RunHidden
  Pop $0
  Pop $1
  DetailPrint "$1"
  ${If} $0 != 0
  ${AndIf} $UninstKey == "${UNINSTKEY}"
  ${AndIf} ${Silent}
    Push "QConvoy uninstall: qconvoy service remove exited $0: $1"
    Call un.WriteStderr
  ${EndIf}
FunctionEnd
