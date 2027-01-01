; Setup's switches: the one list of them, the reader that refuses an unknown one,
; and the checks of the service switches. qconvoy.nsi includes it before
; service.nsh.

; Every switch but NSIS's own /S, /NCRC and /D=: FLAG with a name and the
; variable it sets to 1, VALUE with a name, the variable that takes the value
; and what the value is. /ELEVATED is what Elevate passes, /LIMITED what
; RunLimited does.
!macro SETUP_SWITCHES FLAG VALUE
  !insertmacro ${FLAG} "/MACHINE" $MachineSwitch
  !insertmacro ${FLAG} "/USER" $UserSwitch
  !insertmacro ${FLAG} "/PORTABLE" $PortableSwitch
  !insertmacro ${FLAG} "/DESKTOP" $DesktopSwitch
  !insertmacro ${FLAG} "/ELEVATED" $SecondStart
  !insertmacro ${FLAG} "/LIMITED" $LimitedSwitch
  !insertmacro ${FLAG} "/SERVICE" $SvcSwitch
  !insertmacro ${VALUE} "/PORT=" $SvcPort "a number from 1 to 65535."
  !insertmacro ${VALUE} "/LANDING=" $SvcLanding "a folder."
  !insertmacro ${VALUE} "/KEYFILE=" $SvcKeyFile "a file."
  !insertmacro ${VALUE} "/ALLOW=" $SvcAllow "an address or a prefix; ::/0 allows any address."
!macroend

!macro CLEAR_FLAG NAME VAR
  StrCpy ${VAR} 0
!macroend
!macro CLEAR_VALUE NAME VAR NEEDS
  StrCpy ${VAR} ""
!macroend

; For ReadSwitch, while $5 is 0: when $R1 is NAME, alone or before another
; switch, sets VAR and $5 to 1 and $R2 to that other switch; when a "=" follows
; NAME, sets $5 to 1 and $R9.
!macro READ_FLAG NAME VAR
  ${If} $5 == 0
    StrLen $6 "${NAME}"
    StrCpy $7 $R1 $6
    StrCpy $8 $R1 1 $6
    ${If} $7 == "${NAME}"
      ${If} $8 == ""
        StrCpy ${VAR} 1
        StrCpy $5 1
      ${ElseIf} $8 == "="
        StrCpy $R9 "${NAME} takes no value."
        StrCpy $5 1
      ${ElseIf} $8 == "/"
        StrCpy ${VAR} 1
        StrCpy $5 1
        StrCpy $R2 $R1 "" $6
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

; For ReadSwitch, while $5 is 0: when $R1 is NAME, sets VAR to the value after
; it and $5 to 1, or $R9 when there is none. The first value stands, except that
; /ALLOW= collects every one. An empty /KEYFILE= counts as none given.
!macro READ_VALUE NAME VAR NEEDS
  ${If} $5 == 0
    StrLen $6 "${NAME}"
    StrCpy $7 $R1 $6
    StrCpy $8 $R1 "" $6
    ${If} "$R1=" == "${NAME}"
      StrCpy $R9 "${NAME} needs ${NEEDS}"
      StrCpy $5 1
    ${ElseIf} $7 == "${NAME}"
      StrCpy $5 1
      ${If} $8 == ""
        !if "${NAME}" != "/KEYFILE="
          StrCpy $R9 "${NAME} needs ${NEEDS}"
        !endif
      ${ElseIf} ${VAR} == ""
        StrCpy ${VAR} $8
      !if "${NAME}" == "/ALLOW="
      ${Else}
        StrCpy ${VAR} "${VAR},$8"
      !endif
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

; Reads every switch into its variable and sets $R9 to why setup refuses the
; command line, or to "". NSIS has read /S, /NCRC and /D= itself, and cut the
; " /D=" it found and what follows from $CMDLINE. A switch after it is part of the
; folder. No folder with a "/" works: NSIS drops the "/", or ignores the folder
; when the "/" follows the drive. An NSIS string holds ${NSIS_MAX_STRLEN} characters
; and loses the rest, which can turn a prefix into a wider one: the limit leaves
; room for what Elevate adds.
Function ReadSwitches
  !insertmacro SETUP_SWITCHES CLEAR_FLAG CLEAR_VALUE
  StrCpy $R9 ""
  System::Call 'kernel32::GetCommandLineW() p .r1'
  System::Call 'kernel32::lstrlenW(p r1) i .r1'
  ${If} $1 > ${MAX_COMMAND_LINE}
    StrCpy $R9 "the command line is longer than ${MAX_COMMAND_LINE} characters."
    Return
  ${EndIf}
  Call SwitchText
  ${Do}
    Call NextArgument
    ${If} $R9 == ""
    ${AndIf} $R1 != ""
      Call ReadSwitch
    ${EndIf}
    ${If} $R9 != ""
      ${Break}
    ${EndIf}
  ${LoopUntil} $R0 == ""
  ${If} $R9 == ""
    Call CheckFolderSwitch
  ${EndIf}
FunctionEnd

; Sets $R9 when the text NSIS took for /D= holds a "/" or a quotation mark. NSIS
; ignores a folder that starts with a quotation mark, and drops a later one.
Function CheckFolderSwitch
  System::Call 'kernel32::GetCommandLineW() w .r3'
  StrLen $2 $CMDLINE
  IntOp $2 $2 + 4
  StrCpy $3 $3 "" $2
  ; $5 and $6: the marks LogicLib does not take as text. A folder can hold them,
  ; but not start with one.
  StrCpy $5 "'"
  StrCpy $6 "`"
  StrCpy $2 0
  ${Do}
    StrCpy $4 $3 1 $2
    ${If} $4 == ""
      Return
    ${ElseIf} $4 == "/"
      StrCpy $R9 '/D= must be the last switch, and its folder cannot hold a "/": $3'
      Return
    ${EndIf}
    ${If} $2 == 0
      ${If} $4 == $5
      ${OrIf} $4 == $6
        StrCpy $4 '"'
      ${EndIf}
    ${EndIf}
    ${If} $4 == '"'
      StrCpy $R9 "leave out the quotation marks after /D=, also for a folder with a space: $3"
      Return
    ${EndIf}
    IntOp $2 $2 + 1
  ${Loop}
FunctionEnd

; Sets $1 to the command line after the program, and $R0 to what NSIS left of
; that in $CMDLINE, which ends before /D=.
Function SwitchText
  Push $2
  ${GetParameters} $R0
  ; Windows also starts a program whose path holds a space and is not quoted.
  StrLen $1 $EXEPATH
  StrCpy $2 $CMDLINE $1
  ${If} $2 == $EXEPATH
    StrCpy $R0 $CMDLINE "" $1
  ${EndIf}
  StrLen $1 $R0
  StrLen $2 $CMDLINE
  IntOp $2 $2 - $1
  System::Call 'kernel32::GetCommandLineW() w .r1'
  StrCpy $1 $1 "" $2
  Pop $2
FunctionEnd

; Moves the first argument of $R0 to $R1, without its quotation marks. As in
; GetOptions, a backslash before a quotation mark is an ordinary character, and
; ' and ` quote a value as " does; here they do so only right after the "=", so
; a path can hold them. Sets $R9 when a quotation mark is not closed.
Function NextArgument
  StrCpy $R1 ""
  ; $2: the open quotation mark. $3: the position. $4: the character before.
  StrCpy $2 ""
  StrCpy $3 0
  StrCpy $4 " "
  ; $5 and $6: the other two, which LogicLib does not take as text.
  StrCpy $5 "'"
  StrCpy $6 "`"
  ${Do}
    StrCpy $1 $R0 1 $3
    ${If} $1 == ""
      ${Break}
    ${EndIf}
    IntOp $3 $3 + 1
    ${If} $2 != ""
      ${If} $1 == $2
        StrCpy $2 ""
      ${Else}
        StrCpy $R1 "$R1$1"
      ${EndIf}
    ${ElseIf} $1 == '"'
      StrCpy $2 $1
    ${ElseIf} $1 == " "
      ${If} $4 != " "
        ${Break}
      ${EndIf}
    ${ElseIf} $4 == "="
    ${AndIf} $1 == $5
      StrCpy $2 $1
    ${ElseIf} $4 == "="
    ${AndIf} $1 == $6
      StrCpy $2 $1
    ${Else}
      StrCpy $R1 "$R1$1"
    ${EndIf}
    StrCpy $4 $1
  ${Loop}
  StrCpy $R0 $R0 "" $3
  ${If} $2 != ""
    StrCpy $R9 "a quotation mark is not closed: $R1"
  ${EndIf}
FunctionEnd

; Reads the switch in $R1 into its variable, or sets $R9 to why it is refused.
; Names match in any case; /S and /NCRC are NSIS's and match in capitals only.
Function ReadSwitch
  ${Do}
    StrCpy $5 0
    StrCpy $R2 ""
    ${If} $R1 S== "/S"
    ${OrIf} $R1 S== "/NCRC"
      StrCpy $5 1
    ${EndIf}
    !insertmacro SETUP_SWITCHES READ_FLAG READ_VALUE
    ${If} $5 == 0
      StrCpy $6 $R1 1
      StrCpy $7 $R1 3
      ${If} $6 != "/"
        StrCpy $R9 '$R1 is not a switch. Put a value that holds a space in double quotation marks: /LANDING="D:\mock folder".'
      ${ElseIf} $7 == "/D="
        StrCpy $R9 "write /D=<folder> last on the command line, in capitals and without quotation marks, also for a folder with a space."
      ${Else}
        ; The name, without a value.
        StrCpy $6 0
        ${Do}
          IntOp $6 $6 + 1
          StrCpy $7 $R1 1 $6
          ${If} $7 == "="
            ${Break}
          ${EndIf}
        ${LoopUntil} $7 == ""
        StrCpy $7 $R1 $6
        StrCpy $R9 "unknown switch $7."
      ${EndIf}
      Return
    ${EndIf}
    StrCpy $R1 $R2
  ${LoopUntil} $R1 == ""
FunctionEnd

; When $R9 holds a refusal, reports it, on standard error in a silent run and
; else in a message box, and exits 2.
Function RefuseSwitches
  ${If} $R9 == ""
    Return
  ${EndIf}
  ${If} ${Silent}
    Push "QConvoy setup: $R9"
    Call WriteStderr
  ${Else}
    MessageBox MB_OK|MB_ICONSTOP "QConvoy setup: $R9"
  ${EndIf}
  SetErrorLevel 2
  ${QUIT}
FunctionEnd

; After ReadSwitches: reads whether the service is registered and runs, and
; gives a /PORT= or /LANDING= that was not given the registered service's
; value, or the default without one. An unfinished service without a key gets a
; new key and is started, as a new one.
Function ServiceOptions
  StrCpy $SvcExists 0
  StrCpy $SvcOldPort ""
  StrCpy $SvcOldLanding ""
  StrCpy $SvcPortUnread 0
  StrCpy $SvcLandingUnread 0
  ReadRegStr $1 HKLM "${SERVICE_KEY}" "ImagePath"
  ${If} $1 != ""
    StrCpy $SvcExists 1
    Call ReadInstalledService
  ${EndIf}
  ${If} $SvcPort == ""
    StrCpy $SvcPort 7655
    ${If} $SvcExists == 1
      StrCpy $SvcPort $SvcOldPort
    ${EndIf}
  ${EndIf}
  SetShellVarContext all
  ${If} $SvcLanding == ""
    StrCpy $SvcLanding "$APPDATA\QConvoy\landing"
    ${If} $SvcExists == 1
      StrCpy $SvcLanding $SvcOldLanding
    ${EndIf}
  ${EndIf}
  StrCpy $SvcHasKey $SvcExists
  ${If} ${FileExists} "$APPDATA\QConvoy\receive.key"
    StrCpy $SvcHasKey 1
  ${EndIf}
  Call UnfinishedWithoutKey
  SetShellVarContext current
  StrCpy $SvcNewKey 0
  StrCpy $SvcStart 1
  ${If} $SvcExists == 1
    StrCpy $SvcStart $SvcIsRunning
  ${EndIf}
  ${If} $SvcNoKey == 1
    StrCpy $SvcHasKey 0
    StrCpy $SvcStart 1
  ${EndIf}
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
; quote, which would end its argument. The registered service's own landing
; folder passes: only a run that changes the service checks it
; (CheckServiceOptions).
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

; Sets $R9 to why the values read cannot be passed on, or to "".
Function CheckSwitches
  StrCpy $R9 ""
  ${If} $SvcAllow != ""
  ${AndIf} $SvcSwitch != 1
  ${AndIf} ${Silent}
    StrCpy $R9 "/ALLOW= needs /SERVICE."
    Return
  ${EndIf}
  ; Either character could end the argument qconvoy gets. No address holds one.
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
  ${If} $SvcPort != $SvcOldPort
    StrCpy $R7 $SvcPort
    Call HasQuote
    ${If} $R8 == 1
      StrCpy $R9 "/PORT= takes a number from 1 to 65535."
      Return
    ${EndIf}
  ${EndIf}
  Call CheckQuotes
FunctionEnd
