; NORMALIZE_PATH, included by qconvoy.nsi and uninstall.nsi, and INSTALL_FOLDER,
; which only qconvoy.nsi inserts.

!macro NORMALIZE_PATH UN
; Sets $R7 to its full long path: GetFullPathName resolves . and .., then
; GetLongPathName expands 8.3 names. A folder that does not exist yet keeps
; the GetFullPathName result, so a short name in it stays. Sets $R7 to ""
; when GetFullPathName fails. Junctions and links stay unresolved.
Function ${UN}NormalizePath
  Push $0
  Push $1
  System::Call 'kernel32::GetFullPathNameW(w R7, i ${NSIS_MAX_STRLEN}, w .r0, p 0) i .r1'
  ${If} $1 > 0
  ${AndIf} $1 < ${NSIS_MAX_STRLEN}
    StrCpy $R7 $0
    System::Call 'kernel32::GetLongPathNameW(w R7, w .r0, i ${NSIS_MAX_STRLEN}) i .r1'
    ${If} $1 > 0
    ${AndIf} $1 < ${NSIS_MAX_STRLEN}
      StrCpy $R7 $0
    ${EndIf}
  ${Else}
    StrCpy $R7 ""
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd
!macroend

!macro INSTALL_FOLDER UN
; Sets $INSTDIR to its long name, or leaves it when the lookup fails.
Function ${UN}ResolveInstDir
  Push $R7
  StrCpy $R7 $INSTDIR
  Call ${UN}NormalizePath
  ${If} $R7 != ""
    StrCpy $INSTDIR $R7
  ${EndIf}
  Pop $R7
FunctionEnd

; Sets $1 to 1 when the InstallLocation $0 names the resolved $INSTDIR, else 0,
; and $OldSpelling to $0 when it does so in another spelling, else "".
Function ${UN}IsInstDir
  Push $R7
  StrCpy $1 0
  StrCpy $OldSpelling ""
  ${If} $0 != ""
    StrCpy $R7 $0
    Call ${UN}NormalizePath
    ${If} $0 == $INSTDIR
      StrCpy $1 1
    ${ElseIf} $R7 == $INSTDIR
      StrCpy $1 1
      StrCpy $OldSpelling $0
    ${EndIf}
  ${EndIf}
  Pop $R7
FunctionEnd

; Removes $OldSpelling, if any, from the Path of $UninstKey's scope.
Function ${UN}RemoveOldSpelling
  ${If} $OldSpelling != ""
    Push $0
    Push $INSTDIR
    StrCpy $INSTDIR $OldSpelling
    StrCpy $0 remove
    Call ${UN}EditPath
    Pop $INSTDIR
    Pop $0
  ${EndIf}
FunctionEnd
!macroend
