; RunLimited, included by qconvoy.nsi.

; With the elevated half of a split token, runs setup again without
; administrator rights, with the switches in $0 after /LIMITED, and exits with its
; exit code. Else returns. Call it before the first change of an install for the
; current user or a portable copy. When the second start fails, or still has
; administrator rights, this one exits 2 with a message.
;
; The second start is a copy in $PLUGINSDIR, which is in Program Files
; (temp.nsh): without administrator rights the account may be unable to read the
; setup file, such as one in another account's profile.
Function RunLimited
  Call HasSplitToken
  ${If} $1 != 1
    Return
  ${EndIf}
  ${If} $LimitedSwitch == 1
    StrCpy $R9 "could not give up administrator rights. Run setup without administrator rights."
    Call RefuseSwitches
  ${EndIf}
  Call CopyForLimited
  Call RefuseSwitches
  Call LimitedToken
  ${If} $1 == 0
    StrCpy $R9 "could not give up administrator rights (error $2). Run setup without administrator rights."
    Call RefuseSwitches
  ${EndIf}
  StrCpy $Token $1
  ; Before the switches, whose /D= takes the rest of the line.
  StrCpy $0 '"$3" /LIMITED $0'
  StrCpy $1 1
  Call StartProgram
  System::Call 'kernel32::CloseHandle(p $Token)'
  ${If} $1 == error
    StrCpy $R9 "could not start setup without administrator rights (error $2). Run setup without administrator rights."
    Call RefuseSwitches
  ${EndIf}
  Push $1
  Call DeleteLimitedCopy
  Pop $1
  SetErrorLevel $1
  ${QUIT}
FunctionEnd

; Copies setup to $3, a file in $PLUGINSDIR that signed-in accounts may read and
; run and only administrators may change. Sets $R9 to why it could not, or to "".
; Reading a file by its full path needs no access to $PLUGINSDIR itself.
Function CopyForLimited
  StrCpy $R9 ""
  InitPluginsDir
  StrCpy $3 "$PLUGINSDIR\qconvoy-setup.exe"
  System::Call 'kernel32::CopyFileW(w "$EXEPATH", w r3, i 1) i .r1 ?e'
  Pop $2
  ${If} $1 != 0
    System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w "D:P(A;;FA;;;BA)(A;;FRFX;;;AU)", i 1, *p .r4, p 0) i .r1 ?e'
    Pop $2
    ${If} $1 != 0
      ; DACL_SECURITY_INFORMATION
      System::Call 'advapi32::SetFileSecurityW(w r3, i 4, p r4) i .r1 ?e'
      Pop $2
      System::Call 'kernel32::LocalFree(p r4)'
    ${EndIf}
  ${EndIf}
  ${If} $1 == 0
    StrCpy $R9 "could not copy setup to $3 (error $2)."
  ${EndIf}
FunctionEnd

; Deletes the copy $3, retrying every 200 ms for up to 10 s while its image is
; still held after its process exits. NSIS would queue a file it cannot delete
; for deletion at restart.
Function DeleteLimitedCopy
  StrCpy $1 0
  ${Do}
    Delete $3
    ${IfNot} ${FileExists} $3
    ${OrIf} $1 >= 50
      ${Break}
    ${EndIf}
    IntOp $1 $1 + 1
    Sleep 200
  ${Loop}
FunctionEnd
