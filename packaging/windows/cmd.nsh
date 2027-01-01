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
; ping.exe loads a DLL from a path that starts with %SystemRoot%, which
; SetWindowsFolders (environment.nsh) has set.

!define CMD_EXE `"$SYSDIR\cmd.exe" /d /e:on /v:on /s /c`

; Deletes the folder in the environment variable QCONVOY_DELETE_DIR. While
; Windows holds a file in it, tries again 50 times as fast as ping.exe starts,
; then every second for 60 s. rd removes a link in the folder, not what it names.
!define CMD_DELETE_DIR `for /l %i in (1,1,110) do @if exist "!QCONVOY_DELETE_DIR!" (rd /s /q "!QCONVOY_DELETE_DIR!" & if exist "!QCONVOY_DELETE_DIR!" if %i leq 50 ("$SYSDIR\ping.exe" -n 1 127.0.0.1 >nul) else ("$SYSDIR\ping.exe" -n 2 127.0.0.1 >nul))`

!macro PREPARE_CMD UN
; Call before each start of ${CMD_EXE}. Sets $1 to 1, or to 0 when the DisableCMD
; policy is set: cmd.exe would then start, run nothing and wait for a key.
Function ${UN}PrepareCmd
  ReadRegDWORD $1 HKCU "Software\Policies\Microsoft\Windows\System" "DisableCMD"
  ${If} $1 = 1
    StrCpy $1 0
  ${Else}
    StrCpy $1 1
  ${EndIf}
FunctionEnd
!macroend
