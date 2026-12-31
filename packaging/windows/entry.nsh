; un.FindEntry, included by qconvoy.nsi.

Var OtherEntry ; 1 when this account's Installed apps entry names another folder
Var EntryNote ; what stays after the uninstall, for its caller, or ""

; Sets $1 to an ID of the ${WORKER} in the folder $0, the same for every spelling
; of that folder: case, 8.3 names, junctions, a mapped drive. "" without the file.
Function un.WorkerId
  Push $2
  Push $3
  Push $4
  Push $5
  StrCpy $1 ""
  ; No access right, FILE_SHARE_READ|WRITE|DELETE, OPEN_EXISTING
  System::Call 'kernel32::CreateFileW(w "$0\${WORKER}", i 0, i 7, p 0, i 3, i 0, p 0) p .r2'
  ${If} $2 != -1
    ; BY_HANDLE_FILE_INFORMATION: the volume's serial number after 28 bytes,
    ; the file index in the last 8 of 52.
    System::Alloc 52
    Pop $3
    System::Call 'kernel32::GetFileInformationByHandle(p r2, p r3) i .r4'
    ${If} $4 != 0
      System::Call '*$3(i, i, i, i, i, i, i, i .r4, i, i, i, i .r5, i .r1)'
      StrCpy $1 "$4 $5 $1"
    ${EndIf}
    System::Free $3
    System::Call 'kernel32::CloseHandle(p r2)'
  ${EndIf}
  Pop $5
  Pop $4
  Pop $3
  Pop $2
FunctionEnd

; Sets $OtherEntry, $OldSpelling when this account's entry spells $INSTDIR in
; another way, and $EntryNote when the install in $INSTDIR is another account's:
; uninstall.exe passed /ENTRYNOTE, so its caller did not give _?= as
; setup does, and no entry this account can see names $INSTDIR. Call it before
; ${WORKER} is deleted.
Function un.FindEntry
  Push $0
  Push $1
  Push $2
  StrCpy $OtherEntry 0
  StrCpy $EntryNote ""
  StrCpy $0 $INSTDIR
  Call un.WorkerId
  StrCpy $2 $1
  ReadRegStr $0 HKCU "${USER_UNINSTKEY}" "InstallLocation"
  Call un.WorkerId
  ${If} $0 == $INSTDIR
    StrCpy $OldSpelling ""
  ${ElseIf} $1 == $2
    StrCpy $OldSpelling ""
    ${If} $1 != ""
      StrCpy $OldSpelling $0
    ${EndIf}
  ${Else}
    StrCpy $OldSpelling ""
    ${If} $0 != ""
      StrCpy $OtherEntry 1
    ${EndIf}
    ReadRegStr $0 HKLM "${UNINSTKEY}" "InstallLocation"
    Call un.WorkerId
    ${If} $0 != $INSTDIR
    ${AndIf} $1 != $2
    ${AndIfNot} ${FileExists} "$INSTDIR\portable.txt"
      ${GetParameters} $0
      ClearErrors
      ${GetOptions} $0 "/ENTRYNOTE" $1
      ${IfNot} ${Errors}
        StrCpy $EntryNote "$(EntryNoteText)"
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
