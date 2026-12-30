; ClearEnvironment and un.ClearEnvironment, included by qconvoy.nsi and
; uninstall.nsi. Call one before each PowerShell start.
;
; An elevated run has the user's environment, which an unelevated program of
; the same user can write (HKCU\Environment). COR_*, CORECLR_* and COMPLUS_*
; variables can make the .NET runtime load a DLL, such as a profiler, into
; PowerShell. PSModulePath names the folders PowerShell loads modules from;
; unset, it starts with one in the user's Documents.

!macro CLEAR_ENVIRONMENT UN
; Removes every COR_*, CORECLR_* and COMPLUS_* variable from this process's
; environment and sets PSModulePath to the Windows folder's modules alone.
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
      StrCpy $4 $3 4
      ${If} $4 != "COR_"
        StrCpy $4 $3 8
        ${If} $4 != "CORECLR_"
        ${AndIf} $4 != "COMPLUS_"
          ${Continue}
        ${EndIf}
      ${EndIf}
      ${ForEach} $5 4 62 + 1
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
  System::Call 'kernel32::SetEnvironmentVariableW(w "PSModulePath", w "$SYSDIR\WindowsPowerShell\v1.0\Modules")'
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
