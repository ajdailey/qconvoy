; EndPlugins, un.EndPlugins and ${QUIT}, included by qconvoy.nsi and
; uninstall.nsi.
;
; On arm64 Windows this x64 program runs under emulation, and the XtaCache
; service holds each plugin DLL open while it is loaded and for a moment after
; NSIS unloads it. NSIS unloads System.dll and nsDialogs.dll only in its exit
; clean-up, just before it deletes $PLUGINSDIR, so that delete fails on them:
; the folder stays in %TEMP%, and an elevated run queues it for deletion at
; restart.

; The cmd.exe commands, for /v:on, that delete the folder in the environment
; variable QCONVOY_DELETE_DIR, retrying every second for up to 60 s while a file
; in it is held. rd removes a link in the folder, not what the link names.
!define CMD_DELETE_DIR `for /l %i in (1,1,60) do @if exist "!QCONVOY_DELETE_DIR!" (rd /s /q "!QCONVOY_DELETE_DIR!" & if exist "!QCONVOY_DELETE_DIR!" "$SYSDIR\ping.exe" -n 2 127.0.0.1 >nul)`

!macro END_PLUGINS UN
; On an arm64 host, starts PowerShell with no window and no inherited handle,
; which waits up to 60 s for this process to exit and then deletes $PLUGINSDIR,
; retrying every 200 ms for up to 30 s, and sets $PLUGINSDIR to "", so NSIS's
; exit clean-up neither deletes the folder nor queues it. When PowerShell does
; not start, cmd.exe deletes the folder. On another host, or when neither
; starts, NSIS deletes the folder as usual. The process ID and the folder reach
; both in environment variables, never as script text. Must be the last plugin
; use before the process exits; a second call does nothing.
Function ${UN}EndPlugins
  ${If} $PLUGINSDIR == ""
    Return
  ${EndIf}
  Push $0
  Push $1
  Push $2
  Push $3
  ; IsWow64Process2 writes the host's machine type, a USHORT, into the low
  ; half of $2; 0xAA64 is IMAGE_FILE_MACHINE_ARM64. Windows before 10 1709
  ; has no IsWow64Process2, and $0 is then "error".
  StrCpy $2 0
  System::Call 'kernel32::IsWow64Process2(p -1, *i 0 r1, *i 0 r2) i .r0'
  ${If} $0 != 0
  ${AndIf} $0 != error
  ${AndIf} $2 = 0xAA64
    System::Call 'kernel32::GetCurrentProcessId() i .r1'
    System::Call 'kernel32::SetEnvironmentVariableW(w "QCONVOY_PLUGINS_PID", w "$1")'
    System::Call 'kernel32::SetEnvironmentVariableW(w "QCONVOY_DELETE_DIR", w "$PLUGINSDIR")'
    Call ${UN}ClearEnvironment
    ; Directory.Delete does not recurse through a reparse point.
    StrCpy $0 `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "${IMPORT_MODULES}; Wait-Process -Id $$env:QCONVOY_PLUGINS_PID -Timeout 60 -ErrorAction SilentlyContinue; foreach ($$i in 1..150) { try { [IO.Directory]::Delete($$env:QCONVOY_DELETE_DIR, $$true) } catch {}; if (-not [IO.Directory]::Exists($$env:QCONVOY_DELETE_DIR)) { break }; Start-Sleep -Milliseconds 200 }"`
    ; A zeroed STARTUPINFOW and PROCESS_INFORMATION.
    System::Alloc 104
    Pop $2
    System::Call '*$2(i 104)'
    System::Alloc 24
    Pop $3
    ; No inherited handle, CREATE_NO_WINDOW, in $TEMP so no folder it would
    ; delete is its working folder.
    System::Call 'kernel32::CreateProcessW(p 0, w r0, p 0, p 0, i 0, i 0x08000000, p 0, w "$TEMP", p r2, p r3) i .r1'
    ${If} $1 = 0
      StrCpy $0 `"$SYSDIR\cmd.exe" /d /e:on /v:on /s /c "${CMD_DELETE_DIR}"`
      System::Call 'kernel32::CreateProcessW(p 0, w r0, p 0, p 0, i 0, i 0x08000000, p 0, w "$TEMP", p r2, p r3) i .r1'
    ${EndIf}
    ${If} $1 != 0
      System::Call '*$3(p .r0, p .r1)'
      System::Call 'kernel32::CloseHandle(p r0)'
      System::Call 'kernel32::CloseHandle(p r1)'
      StrCpy $1 1
    ${EndIf}
    System::Free $2
    System::Free $3
    ; Last: a plugin call after this would create a new $PLUGINSDIR.
    ${If} $1 == 1
      UnsafeStrCpy $PLUGINSDIR ""
    ${EndIf}
  ${EndIf}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend

; Calls EndPlugins, or un.EndPlugins in uninstaller code, then Quit. Use it for
; every Quit.
!macro QUIT
  !ifdef __UNINSTALL__
    Call un.EndPlugins
  !else
    Call EndPlugins
  !endif
  Quit
!macroend
!define QUIT "!insertmacro QUIT"
