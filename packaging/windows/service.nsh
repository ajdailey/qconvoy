; The Receive service component of qconvoy.nsi: its section, components and
; service pages, the check of its choices, the installed service's values and
; the uninstaller's "qconvoy service remove". qconvoy.nsi includes it after its
; main section.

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

; Sets $5 to 1 for a registered service, which is gone when the old folder's
; uninstaller ran, else to 0, and $1 to the options of "qconvoy service install"
; for the page's or the switches' choices: for a registered service only the
; changed values, so "" when nothing changes. --generate-key keeps an existing
; key; --new-key replaces it. This folder's unfinished service without a key
; counts as not registered once the changed values are in $1: the command itself
; takes the others from qconvoy.toml. Another folder's is left alone.
Function ServiceChanges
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
      StrCpy $0 $SvcLanding 1 -1
      ${If} $0 == "\"
        ; A drive root: "\\" before the quote, or the backslash would escape it.
        StrCpy $1 '$1 --landing "$SvcLanding\"'
      ${Else}
        StrCpy $1 '$1 --landing "$SvcLanding"'
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $5 == 1
    Call UnfinishedWithoutKey
    ${If} $SvcNoKey == 1
      Call ServiceIsHere
      Pop $0
      ${If} $0 == 1
        StrCpy $5 0
      ${Else}
        StrCpy $SvcStart 0
      ${EndIf}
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
FunctionEnd

; Sets $SvcNoKey to 1 for an unfinished installation with no key, else to 0. Over
; one, "qconvoy service install" without a key option would remove the service
; and then refuse. Needs the shell context all.
Function UnfinishedWithoutKey
  Push $0
  StrCpy $SvcNoKey 0
  ReadRegStr $0 HKLM "${SERVICE_KEY}" "DisplayName"
  ${If} $0 == "${SERVICE_UNFINISHED}"
  ${AndIfNot} ${FileExists} "$APPDATA\QConvoy\receive.key"
    StrCpy $SvcNoKey 1
  ${EndIf}
  Pop $0
FunctionEnd

; Runs "qconvoy service install" with the page's or the switches' choices, or
; leaves a service without a changed value to RefreshService, which ran before it.
Section /o "Receive service" SecService
  ${If} $Mode != machine
  ${OrIf} $SvcRefreshed == 1
    Return
  ${EndIf}
  Call ServiceChanges
  ${If} $1 == ""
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
  Call UnfinishedWithoutKey
  ${If} $5 == 1
  ${OrIf} $SvcNoKey == 1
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

; Over a service that $INSTDIR\qconvoy.exe registered, and that the service
; section does not change, runs "qconvoy service install" without options: it
; sets the permissions of the service's folder and finishes a command that was cut
; short. Call it while the service is stopped and before StartService. A refusal
; is reported. It fails setup only when the service is gone: the files are
; installed and the service is as it was.
Function RefreshService
  StrCpy $SvcRefreshed 0
  ${If} $Mode != machine
  ${OrIf} $SvcExists != 1
    Return
  ${EndIf}
  Call ServiceIsHere
  Pop $0
  ${If} $0 != 1
    Return
  ${EndIf}
  ${If} ${SectionIsSelected} ${SecService}
    Call ServiceChanges
    ${If} $1 != ""
      Return
    ${EndIf}
  ${EndIf}
  StrCpy $SvcRefreshed 1
  Call UnfinishedWithoutKey
  ${If} $SvcNoKey == 1
    Push 'the receive service stays as it was: its installation did not finish, and it has no key. To finish it, run from an administrator command prompt: "$INSTDIR\qconvoy.exe" service install --generate-key --start'
    Call ReportText
    Return
  ${EndIf}
  DetailPrint "Checking the receive service"
  Push '"$INSTDIR\qconvoy.exe" service install'
  Call RunHidden
  Pop $2
  Pop $3
  DetailPrint "$3"
  ${If} $2 == 0
    Return
  ${EndIf}
  ReadRegStr $0 HKLM "${SERVICE_KEY}" "ImagePath"
  ${If} $0 == ""
    Push "the unfinished receive service was removed, and was not installed again (exit $2): $3"
    SetErrorLevel ${SERVICE_EXIT}
  ${Else}
    Push "the receive service keeps its settings, but its update failed (exit $2): $3"
  ${EndIf}
  Call ReportText
FunctionEnd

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
  ${EndIf}
  ${If} $SvcExists == 1
  ${AndIf} $SvcNoKey != 1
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

; Runs "qconvoy service remove", which removes the service only when this
; folder's qconvoy.exe registered it. A failure of an all-users uninstall is
; logged, and in a silent run written to standard error. Sets $0 to its exit
; code, or to 0 without a qconvoy.exe.
Function un.RemoveService
  StrCpy $0 0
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
