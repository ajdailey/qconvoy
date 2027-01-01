; ClearEnvironment and un.ClearEnvironment, included by qconvoy.nsi and
; uninstall.nsi. Call one before each PowerShell start, and begin its command
; with ${IMPORT_MODULES}.
;
; An elevated run has the user's environment, which an unelevated program of
; the same user can write (HKCU\Environment). What these variables name can
; decide the DLLs, assemblies and modules PowerShell loads and the files it
; writes:
;
;   COR_*, CORECLR_*, COMPLUS_*  .NET runtime settings, such as a profiler
;   APPDOMAIN_MANAGER_*          the .NET application domain manager
;   PSModulePath                 module folders; unset, it starts with one in
;                                the user's Documents
;   PSModuleAnalysisCachePath    a file PowerShell writes; unset, one under
;                                LOCALAPPDATA
;   SystemRoot, windir, SystemDrive, ProgramData
;                                the start of paths, such as the DLL paths of
;                                COM classes in the registry

; The modules with the commands that setup's PowerShell calls. For a command of a
; module not loaded, PowerShell looks through every module in PSModulePath, which
; takes 10 to 50 s when its module cache does not hold them.
!define IMPORT_MODULES "Import-Module Microsoft.PowerShell.Management, Microsoft.PowerShell.Utility"

!macro CLEAR_PREFIX PREFIX
  ${If} $5 == 0
    StrLen $5 "${PREFIX}"
    StrCpy $4 $3 $5
    ${If} $4 != "${PREFIX}"
      StrCpy $5 0
    ${EndIf}
  ${EndIf}
!macroend

!macro CLEAR_ENVIRONMENT UN
; In this process's environment removes every COR_*, CORECLR_*, COMPLUS_* and
; APPDOMAIN_MANAGER_* variable, sets the Windows folders to the system's,
; PSModulePath to the Windows folder's modules alone, and
; PSModuleAnalysisCachePath to the machine's value, or removes it without one.
Function ${UN}ClearEnvironment
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  ; A copy of "name=value" strings, each ended by a NUL, the last one empty.
  System::Call 'kernel32::GetEnvironmentStringsW() p .r0'
  StrCpy $1 $0
  ${If} $0 != 0
    ${Do}
      System::Call 'kernel32::lstrlenW(p r1) i .r2'
      ${If} $2 = 0
        ${Break}
      ${EndIf}
      ; The first 63 characters hold every name looked for.
      System::Call 'kernel32::lstrcpynW(w .r3, p r1, i 64)'
      IntOp $2 $2 + 1
      IntOp $2 $2 * 2
      IntPtrOp $1 $1 + $2
      ; $5: the length of the prefix the name starts with, else 0.
      StrCpy $5 0
      !insertmacro CLEAR_PREFIX "COR_"
      !insertmacro CLEAR_PREFIX "CORECLR_"
      !insertmacro CLEAR_PREFIX "COMPLUS_"
      !insertmacro CLEAR_PREFIX "APPDOMAIN_MANAGER_"
      ${If} $5 == 0
        ${Continue}
      ${EndIf}
      ${ForEach} $5 $5 62 + 1
        StrCpy $4 $3 1 $5
        ${If} $4 == "="
          StrCpy $3 $3 $5
          System::Call 'kernel32::SetEnvironmentVariableW(w r3, p 0)'
          ${Break}
        ${EndIf}
      ${Next}
    ${Loop}
    System::Call 'kernel32::FreeEnvironmentStringsW(p r0)'
  ${EndIf}
  ; $WINDIR and $SYSDIR come from Windows, not from the environment.
  System::Call 'kernel32::SetEnvironmentVariableW(w "SystemRoot", w "$WINDIR")'
  System::Call 'kernel32::SetEnvironmentVariableW(w "windir", w "$WINDIR")'
  StrCpy $3 $WINDIR 2
  System::Call 'kernel32::SetEnvironmentVariableW(w "SystemDrive", w r3)'
  ; "%SystemDrive%\ProgramData". SHGetFolderPath would expand it with the
  ; SystemDrive this process started with.
  ReadRegStr $3 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList" "ProgramData"
  ${If} $3 != ""
    ExpandEnvStrings $3 $3
    System::Call 'kernel32::SetEnvironmentVariableW(w "ProgramData", w r3)'
  ${EndIf}
  System::Call 'kernel32::SetEnvironmentVariableW(w "PSModulePath", w "$SYSDIR\WindowsPowerShell\v1.0\Modules")'
  ; The variables of all users, which only administrators can set.
  ReadRegStr $3 HKLM "SYSTEM\CurrentControlSet\Control\Session Manager\Environment" "PSModuleAnalysisCachePath"
  ${If} $3 == ""
    System::Call 'kernel32::SetEnvironmentVariableW(w "PSModuleAnalysisCachePath", p 0)'
  ${Else}
    ExpandEnvStrings $3 $3
    System::Call 'kernel32::SetEnvironmentVariableW(w "PSModuleAnalysisCachePath", w r3)'
  ${EndIf}
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
