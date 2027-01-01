; CheckFolderName, included by qconvoy.nsi.

; Sets $R9 to a refusal when the folder $INSTDIR holds a ";" or a "%", which a
; Path entry cannot: ";" ends the entry and "%" can start a variable. An install
; of $Mode that is already in the folder stays there. Sets $INSTDIR to its long
; name.
Function CheckFolderName
  Call ResolveInstDir
  StrCpy $0 $INSTDIR
  Call HasPathMark
  ${If} $1 == 0
    ; A new folder gets a long name only when it exists: check the one it goes
    ; in, which an 8.3 name can hide.
    StrCpy $R7 $INSTDIR
    ${Do}
      ${If} $R7 == ""
      ${OrIf} ${FileExists} "$R7\*.*"
        ${Break}
      ${EndIf}
      ${GetParent} $R7 $R7
    ${Loop}
    ${If} $R7 != ""
      Call NormalizePath
    ${EndIf}
    StrCpy $0 $R7
    Call HasPathMark
    ${If} $1 == 0
      Return
    ${EndIf}
  ${EndIf}
  Push $0
  ${If} $Mode == machine
    ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
  ${Else}
    ReadRegStr $0 HKCU "${USER_UNINSTKEY}" "InstallLocation"
  ${EndIf}
  Call IsInstDir
  Pop $0
  ${If} $1 != 1
    StrCpy $R9 "QConvoy cannot be installed in $0, because Windows cannot use a folder with a ; or % in Path. Choose a folder without them."
  ${EndIf}
FunctionEnd

; Sets $1 to 1 when $0 holds a ";" or a "%", else to 0.
Function HasPathMark
  System::Call 'shlwapi::StrPBrkW(w r0, w ";%") p .r1'
  ${If} $1 != 0
    StrCpy $1 1
  ${EndIf}
FunctionEnd
