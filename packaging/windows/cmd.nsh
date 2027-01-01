; The cmd.exe command lines that delete temporary folders after a program of
; setup ends, and PrepareCmd and un.PrepareCmd, included by qconvoy.nsi and
; uninstall.nsi. Setup and the uninstaller start no PowerShell.
;
; The user's environment and registry must not change what cmd.exe runs:
;
;   - cmd.exe, and each program it starts, by full path, so COMSPEC, Path and
;     PATHEXT are not used.
;   - /d runs no AutoRun command, and /e:on and /v:on replace the user's
;     EnableExtensions and DelayedExpansion values.
;   - Folder names are in environment variables, read as !NAME!: cmd.exe does not
;     parse the value, whatever characters it holds.
;
; cmd.exe replaces %name% in a command line before it parses it, and a name can be
; any text, so CMD_LINE refuses a second percent sign at build time.
;
; ping.exe loads a DLL from a path that starts with %SystemRoot%, which
; SetWindowsFolders (environment.nsh) has set.

; Sets VAR to the command line that runs COMMANDS in cmd.exe. Use it for every
; start of cmd.exe, after PrepareCmd.
!macro CMD_LINE VAR COMMANDS
  !searchparse /noerrors `${COMMANDS}` "%" CMD_AFTER_PERCENT
  !ifdef CMD_AFTER_PERCENT
    !searchparse /noerrors `${CMD_AFTER_PERCENT}` "%" CMD_AFTER_SECOND
    !ifdef CMD_AFTER_SECOND
      !error `a cmd.exe command line has more than one percent sign: ${COMMANDS}`
    !endif
    !undef CMD_AFTER_PERCENT
  !endif
  StrCpy ${VAR} `"$SYSDIR\cmd.exe" /d /e:on /v:on /s /c "${COMMANDS}"`
!macroend

; Deletes the folder in the environment variable QCONVOY_DELETE_DIR. While
; Windows holds a file in it, tries again 50 times as fast as ping.exe starts,
; then every second for 60 s. rd removes a link in the folder, not what it names.
!define CMD_DELETE_DIR `for /l %i in (1,1,110) do @if exist "!QCONVOY_DELETE_DIR!" (set /a QCONVOY_DELETE_TRY+=1 >nul & rd /s /q "!QCONVOY_DELETE_DIR!" & if exist "!QCONVOY_DELETE_DIR!" if !QCONVOY_DELETE_TRY! leq 50 ("$SYSDIR\ping.exe" -n 1 127.0.0.1 >nul) else ("$SYSDIR\ping.exe" -n 2 127.0.0.1 >nul))`

!macro PREPARE_CMD UN
; Call before each start of cmd.exe. Starts the count of CMD_DELETE_DIR at 0. Sets
; $1 to 1, or to 0 when the DisableCMD policy is set: cmd.exe would then start, run
; nothing and wait for a key.
Function ${UN}PrepareCmd
  System::Call 'kernel32::SetEnvironmentVariableW(w "QCONVOY_DELETE_TRY", w "0")'
  ReadRegDWORD $1 HKCU "Software\Policies\Microsoft\Windows\System" "DisableCMD"
  ${If} $1 = 1
    StrCpy $1 0
  ${Else}
    StrCpy $1 1
  ${EndIf}
FunctionEnd
!macroend
