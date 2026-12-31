; HasSplitToken and LimitedToken, included by qconvoy.nsi and uninstall.nsi, and
; NeedsLimited, which only uninstall.nsi inserts.
;
; A current-user install or a portable copy is in a folder the user can write, so
; an unelevated program of that user can replace a program or a folder in it. A
; run with the elevated half of a split token therefore changes it, and starts a
; program in it, without administrator rights. An elevated run whose account has
; no unelevated half (UAC off, the built-in Administrator) keeps its own token:
; every program of that account is elevated.

; Sets $1 to 1 when this process has the elevated half of a split token, else 0.
Function HasSplitToken
  Push $2
  Push $3
  Push $4
  StrCpy $1 0
  System::Call 'shell32::IsUserAnAdmin() i .r2'
  ${If} $2 != 0
    StrCpy $3 0
    ; TOKEN_QUERY, TokenElevationType
    System::Call 'advapi32::OpenProcessToken(p -1, i 8, *p .r2)'
    System::Call 'advapi32::GetTokenInformation(p r2, i 18, *i .r3, i 4, *i .r4)'
    System::Call 'kernel32::CloseHandle(p r2)'
    ; TokenElevationTypeFull
    ${If} $3 == 2
      StrCpy $1 1
    ${EndIf}
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
FunctionEnd

!macro NEEDS_LIMITED
; Sets $1 to 1 when the programs in the folder $0 must start without
; administrator rights: HasSplitToken, and the folder is neither under Program
; Files nor the all-users install's. Else 0.
Function NeedsLimited
  Push $2
  Push $3
  Push $4
  Call HasSplitToken
  ${If} $1 == 1
    ; The user chooses the folder's spelling: resolve "..", "/" and 8.3
    ; names before comparing it. $2 is "" when that fails, which matches
    ; neither folder below.
    Push $R7
    StrCpy $R7 $0
    Call NormalizePath
    StrCpy $2 $R7
    StrLen $3 "$PROGRAMFILES64\"
    StrCpy $4 $2 $3
    ReadRegStr $3 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy" "InstallLocation"
    StrCpy $R7 $3
    Call NormalizePath
    StrCpy $3 $R7
    Pop $R7
    ${If} $4 == "$PROGRAMFILES64\"
      StrCpy $1 0
    ${ElseIf} $2 != ""
    ${AndIf} $2 == $3
      StrCpy $1 0
    ${EndIf}
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
FunctionEnd
!macroend

; Sets $1 to a copy of this process's token without administrator rights, for
; CreateProcessAsUserW, or to 0, with $2 the Windows error. The caller closes
; the token.
Function LimitedToken
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  StrCpy $1 0
  StrCpy $3 0
  StrCpy $4 0
  StrCpy $6 0
  StrCpy $8 0
  System::Alloc 256
  Pop $5
  ; TOKEN_ALL_ACCESS
  System::Call 'advapi32::OpenProcessToken(p -1, i 0xF01FF, *p .r3) i .r7 ?e'
  Pop $2
  ${If} $7 != 0
    ; LUA_TOKEN: Administrators for deny only, no administrator privilege.
    System::Call 'advapi32::CreateRestrictedToken(p r3, i 4, i 0, p 0, i 0, p 0, i 0, p 0, *p .r4) i .r7 ?e'
    Pop $2
  ${EndIf}
  ${If} $7 != 0
    ; TokenUser: a SID_AND_ATTRIBUTES, the SID first.
    System::Call 'advapi32::GetTokenInformation(p r4, i 1, p r5, i 256, *i .r7) i .r7 ?e'
    Pop $2
  ${EndIf}
  ${If} $7 != 0
    System::Call '*$5(p .r7)'
    System::Call 'advapi32::ConvertSidToStringSidW(p r7, *w .r6) i .r7 ?e'
    Pop $2
  ${EndIf}
  ${If} $7 != 0
    ; The default DACL names Administrators, whom the token denies: the
    ; program's own objects are open to the user and SYSTEM instead.
    System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w "D:(A;;GA;;;SY)(A;;GA;;;$6)", i 1, *p .r8, p 0) i .r7 ?e'
    Pop $2
  ${EndIf}
  ${If} $7 != 0
    System::Call 'advapi32::GetSecurityDescriptorDacl(p r8, *i .r7, *p .r6, *i .r7)'
    System::Call '*$5(p r6)'
    ; TokenDefaultDacl
    System::Call 'advapi32::SetTokenInformation(p r4, i 6, p r5, i 8) i .r7 ?e'
    Pop $2
    System::Call 'kernel32::LocalFree(p r8)'
  ${EndIf}
  ${If} $7 != 0
    ; Medium integrity.
    System::Call 'advapi32::ConvertStringSidToSidW(w "S-1-16-8192", *p .r6) i .r7 ?e'
    Pop $2
  ${EndIf}
  ${If} $7 != 0
    ; TOKEN_MANDATORY_LABEL with SE_GROUP_INTEGRITY, TokenIntegrityLevel
    System::Call '*$5(p r6, i 0x20)'
    System::Call 'advapi32::SetTokenInformation(p r4, i 25, p r5, i 16) i .r7 ?e'
    Pop $2
    System::Call 'kernel32::LocalFree(p r6)'
  ${EndIf}
  ${If} $7 != 0
    StrCpy $1 $4
    StrCpy $2 ""
  ${ElseIf} $4 != 0
    System::Call 'kernel32::CloseHandle(p r4)'
  ${EndIf}
  ${If} $3 != 0
    System::Call 'kernel32::CloseHandle(p r3)'
  ${EndIf}
  System::Free $5
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
FunctionEnd
