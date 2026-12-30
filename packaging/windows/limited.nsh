; NeedsLimited and LimitedToken, included by qconvoy.nsi and uninstall.nsi, and
; RunOldUninstaller, which only qconvoy.nsi inserts.
;
; A current-user install is in a folder the user can write, so an unelevated
; program of that user can replace a program in it. A run with the elevated
; half of a split token starts such a program without administrator rights.
; An elevated run whose account has no unelevated half (UAC off, the built-in
; Administrator) starts it with its own token: every program of that account
; is elevated.

; Sets $1 to 1 when the programs in the folder $0 must start without
; administrator rights: this process has the elevated half of a split token,
; and the folder is neither under Program Files nor the all-users install's.
; Else 0.
Function NeedsLimited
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
      ; The user chooses the folder's spelling: resolve "..", "/" and 8.3
      ; names before comparing it.
      StrCpy $2 $0
      System::Call 'kernel32::GetFullPathNameW(w r0, i ${NSIS_MAX_STRLEN}, w .r2, p 0)'
      System::Call 'kernel32::GetLongPathNameW(w r2, w .r3, i ${NSIS_MAX_STRLEN}) i .r4'
      ${If} $4 != 0
        StrCpy $2 $3
      ${EndIf}
      StrLen $3 "$PROGRAMFILES64\"
      StrCpy $4 $2 $3
      ReadRegStr $3 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy" "InstallLocation"
      ${If} $4 == "$PROGRAMFILES64\"
      ${OrIf} $2 == $3
        StrCpy $1 0
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
FunctionEnd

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

!macro RUN_OLD_UNINSTALLER
; Runs the uninstaller of the install in $0 in place and waits for it, without
; administrator rights when the folder needs that. Sets $1 to "error" when it
; did not start, which is logged, and in a silent run written to standard
; error; that install then stays.
Function RunOldUninstaller
  Push $2
  Push $3
  Push $4
  Push $5
  Call NeedsLimited
  ${If} $1 != 1
    ExecWait '"$0\uninstall.exe" /S _?=$0'
  ${Else}
    Call LimitedToken
    StrCpy $3 $1
    StrCpy $1 error
    ${If} $3 != 0
      ; A zeroed STARTUPINFOW and PROCESS_INFORMATION.
      System::Alloc 104
      Pop $4
      System::Call '*$4(i 104)'
      System::Alloc 24
      Pop $5
      StrCpy $1 '"$0\uninstall.exe" /S _?=$0'
      System::Call 'advapi32::CreateProcessAsUserW(p r3, p 0, w r1, p 0, p 0, i 0, i 0x08000000, p 0, p 0, p r4, p r5) i .r1 ?e'
      Pop $2
      System::Call 'kernel32::CloseHandle(p r3)'
      ${If} $1 == 0
        StrCpy $1 error
      ${Else}
        System::Call '*$5(p .r2, p .r3)'
        System::Call 'kernel32::CloseHandle(p r3)'
        System::Call 'kernel32::WaitForSingleObject(p r2, i -1)'
        System::Call 'kernel32::CloseHandle(p r2)'
      ${EndIf}
      System::Free $4
      System::Free $5
    ${EndIf}
    ${If} $1 == error
      DetailPrint "Could not start $0\uninstall.exe without administrator rights (error $2)"
      ${If} ${Silent}
        Push "QConvoy setup: could not start $0\uninstall.exe without administrator rights (error $2). The install in $0 stays."
        Call WriteStderr
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $5
  Pop $4
  Pop $3
  Pop $2
FunctionEnd
!macroend
