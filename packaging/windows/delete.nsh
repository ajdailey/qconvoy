; DeleteInstalled and RMDirWithRetry for setup, which removes the folder of the
; install it replaces, and for the uninstaller, included by qconvoy.nsi.

!macro DELETE_RETRY UN
; Deletes the file named on the stack, retrying every 200 ms for up to 10 s: a
; shortcut or a program can be open for a moment without delete sharing after
; the held-file check, and arm64 Windows holds uninstall.exe for a moment after
; it exits. A file still held after that stays; the uninstall then keeps its
; entry and exits ${LEFT_FILES_EXIT}. Installed files queue no restart delete,
; which would remove the file of a reinstall made before the restart.
Function ${UN}DeleteInstalled
  Exch $0
  Push $1
  StrCpy $1 0
  ${Do}
    Delete "$0"
    ${IfNot} ${FileExists} "$0"
    ${OrIf} $1 >= 50
      ${Break}
    ${EndIf}
    IntOp $1 $1 + 1
    Sleep 200
  ${Loop}
  Pop $1
  Pop $0
FunctionEnd

; Removes the folder named on the stack, retrying for up to 10 s while a
; deleted file in it is still held open. The uninstaller then leaves it to the
; next restart; setup does not, because its last page would ask for one. It stops
; at once when the folder holds an entry the install did not write (portable.txt,
; qconvoy.toml, the user's files), which stays.
Function ${UN}RMDirWithRetry
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $R0
  Push $R1
  StrCpy $1 0
  ${Do}
    RMDir "$0"
    ${IfNot} ${FileExists} "$0\*.*"
      ${Break}
    ${EndIf}
    StrCpy $3 0
    FindFirst $2 $R0 "$0\*.*"
    ${DoWhile} $R0 != ""
      ${If} $R0 != "."
      ${AndIf} $R0 != ".."
      ${AndIf} $R0 != "uninstall.exe"
        !insertmacro QCONVOY_OWNED_NAME
        ${If} $R1 == 0
          StrCpy $3 1
        ${EndIf}
      ${EndIf}
      FindNext $2 $R0
    ${Loop}
    FindClose $2
    ${If} $3 == 1
      ${Break}
    ${EndIf}
    ${If} $1 >= 50
      !if "${UN}" == "un."
        RMDir /REBOOTOK "$0"
      !endif
      ${Break}
    ${EndIf}
    IntOp $1 $1 + 1
    Sleep 200
  ${Loop}
  Pop $R1
  Pop $R0
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro DELETE_RETRY ""
!insertmacro DELETE_RETRY "un."
