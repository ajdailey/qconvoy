; SetWindowsFolders and un.SetWindowsFolders, included by qconvoy.nsi and
; uninstall.nsi.

!macro SET_WINDOWS_FOLDERS UN
; Sets the environment variables that registry paths of COM classes, Windows
; socket DLLs, the landing folder and the all-users shortcuts start with to the
; folders Windows reports, for this program and every program it starts. Call it in .onInit or un.onInit, right after
; UseSafeTemp: it uses a plugin.
Function ${UN}SetWindowsFolders
  Push $0
  ; $WINDIR does not come from the environment.
  System::Call 'kernel32::SetEnvironmentVariableW(w "SystemRoot", w "$WINDIR")'
  System::Call 'kernel32::SetEnvironmentVariableW(w "windir", w "$WINDIR")'
  StrCpy $0 $WINDIR 2
  System::Call 'kernel32::SetEnvironmentVariableW(w "SystemDrive", w r0)'
  ; "%SystemDrive%\ProgramData" and "%SystemDrive%\Users\Public"
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList" "ProgramData"
  ${If} $0 != ""
    ExpandEnvStrings $0 $0
    System::Call 'kernel32::SetEnvironmentVariableW(w "ProgramData", w r0)'
    System::Call 'kernel32::SetEnvironmentVariableW(w "ALLUSERSPROFILE", w r0)'
  ${EndIf}
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList" "Public"
  ${If} $0 != ""
    ExpandEnvStrings $0 $0
    System::Call 'kernel32::SetEnvironmentVariableW(w "PUBLIC", w r0)'
  ${EndIf}
  Pop $0
FunctionEnd
!macroend
