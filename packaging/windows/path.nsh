; EditPath and un.EditPath, included by qconvoy.nsi.
;
; An NSIS string cuts a longer Path, so the value stays in buffers of its own
; size: no ReadRegStr, and no System::Call "w" or "t" for it. Starting
; PowerShell for the edit took 40 to 60 s on some arm64 computers
; (packaging/docs/windows-setup.md).

!macro EDIT_PATH UN WHO
; Adds $INSTDIR to the Path of $UninstKey's scope, or removes it ($0 add or
; remove), then tells running programs that the environment changed. Reads and
; writes the value as stored: its type is kept and %variables% stay unexpanded.
; Add appends the folder unless an entry already names it, before a ";" that
; ends the value; remove drops only the entries that name it; every other entry,
; empty ones included, stays. Entries compare case-insensitively, ignoring
; backslashes at the end. A failure is logged, and in a silent run written to
; standard error; it does not stop setup or the uninstaller.
Function ${UN}EditPath
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  ; $R0: the folder. $R1: its length. $R2: why the edit failed. $R3: the scope.
  StrCpy $R0 $INSTDIR
  ${Do}
    StrCpy $1 $R0 1 -1
    ${If} $1 != "\"
      ${Break}
    ${EndIf}
    StrCpy $R0 $R0 -1
  ${Loop}
  StrLen $R1 $R0
  StrCpy $R2 ""
  ; $1: the key. $2 and $5: the old and the new value.
  StrCpy $1 0
  StrCpy $2 0
  StrCpy $5 0
  ; HKEY_LOCAL_MACHINE and HKEY_CURRENT_USER, sign-extended as winreg.h does;
  ; KEY_QUERY_VALUE, KEY_SET_VALUE and KEY_WOW64_64KEY.
  ${If} $UninstKey == "${UNINSTKEY}"
    StrCpy $R3 machine
    System::Call 'advapi32::RegOpenKeyExW(p -2147483646, w "SYSTEM\CurrentControlSet\Control\Session Manager\Environment", i 0, i 0x103, *p 0 r1) i .r9'
  ${Else}
    StrCpy $R3 user
    System::Call 'advapi32::RegCreateKeyExW(p -2147483647, w "Environment", i 0, p 0, i 0, i 0x103, p 0, *p 0 r1, p 0) i .r9'
  ${EndIf}
  ${If} $9 != 0
    StrCpy $R2 "opening its key failed, error $9"
  ${Else}
    Call ${UN}ReadPath
  ${EndIf}
  ${If} $R2 == ""
    Call ${UN}BuildPath
  ${EndIf}
  ${If} $R2 == ""
  ${AndIf} $5 != 0
    System::Call 'kernel32::lstrlenW(p r5) i .r8'
    IntOp $8 $8 + 1
    IntOp $8 $8 * 2
    System::Call 'advapi32::RegSetValueExW(p r1, w "Path", i 0, i r3, p r5, i r8) i .r9'
    ${If} $9 != 0
      StrCpy $R2 "writing it failed, error $9"
    ${EndIf}
  ${EndIf}
  ${If} $5 != 0
    System::Free $5
  ${EndIf}
  ${If} $2 != 0
    System::Free $2
  ${EndIf}
  ${If} $1 != 0
    System::Call 'advapi32::RegCloseKey(p r1)'
  ${EndIf}
  ${If} $R2 != ""
    DetailPrint "Could not $0 $INSTDIR in the $R3 Path: $R2"
    ${If} ${Silent}
      Push "${WHO}: could not $0 $INSTDIR in the $R3 Path: $R2"
      Call ${UN}WriteStderr
    ${EndIf}
  ${EndIf}
  ; HWND_BROADCAST, WM_SETTINGCHANGE, SMTO_ABORTIFHUNG. The time limit is for
  ; each window; one that Windows counts as hung is passed over.
  System::Call 'user32::SendMessageTimeoutW(p 0xFFFF, i 0x1A, p 0, w "Environment", i 2, i 1000, p 0)'
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
FunctionEnd

; Reads Path of key $1 into the zeroed buffer $2, with its type in $3 and its
; length in characters in $4. A missing value reads as an empty REG_EXPAND_SZ.
; Sets $R2 on a failure.
Function ${UN}ReadPath
  StrCpy $3 2
  StrCpy $4 0
  System::Call 'advapi32::RegQueryValueExW(p r1, w "Path", p 0, *i 0 r3, p 0, *i 0 r4) i .r9'
  ; ERROR_FILE_NOT_FOUND
  ${If} $9 = 2
    StrCpy $3 2
    StrCpy $4 0
    StrCpy $9 0
    System::Alloc 4
    Pop $2
  ${ElseIf} $9 = 0
    IntOp $8 $4 + 4
    System::Alloc $8
    Pop $2
    ${If} $2 != 0
      ; Fails with ERROR_MORE_DATA when the value has grown.
      System::Call 'advapi32::RegQueryValueExW(p r1, w "Path", p 0, *i 0 r3, p r2, *i r4 r4) i .r9'
    ${EndIf}
  ${EndIf}
  ${If} $9 != 0
    StrCpy $R2 "reading it failed, error $9"
    Return
  ${EndIf}
  ${If} $2 = 0
    StrCpy $R2 "there is not enough memory"
    Return
  ${EndIf}
  ; REG_SZ and REG_EXPAND_SZ
  ${If} $3 != 1
  ${AndIf} $3 != 2
    StrCpy $R2 "its registry type is $3, not text"
    Return
  ${EndIf}
  StrCpy $8 $4
  System::Call 'kernel32::lstrlenW(p r2) i .r4'
  ; Writing it back would lose what follows a NUL.
  IntOp $9 $4 + 1
  IntOp $9 $9 * 2
  ${If} $8 > $9
    StrCpy $R2 "it holds a NUL character"
  ${EndIf}
FunctionEnd

; Builds the value to write from $2 (length $4) in the new buffer $5, which
; stays 0 when nothing changes. Sets $R2 on a failure.
Function ${UN}BuildPath
  Push $R4
  Push $R5
  Push $R6
  ; The old value, two ";", the folder and the NUL.
  IntOp $8 $4 + $R1
  IntOp $8 $8 + 4
  IntOp $8 $8 * 2
  System::Alloc $8
  Pop $5
  ${If} $5 = 0
    StrCpy $R2 "there is not enough memory"
  ${Else}
    ; $5 gets the entries that do not name the folder. $6: the entry. $7: where
    ; the next one goes. $R4: how many name the folder. $R6: how many do not.
    StrCpy $6 $2
    StrCpy $7 $5
    StrCpy $R4 0
    StrCpy $R6 0
    ${Do}
      ; $R5: the ";" after the entry, or 0. $8: the entry's length.
      System::Call 'shlwapi::StrChrW(p r6, i 59) p .R5'
      ${If} $R5 = 0
        System::Call 'kernel32::lstrlenW(p r6) i .r8'
      ${Else}
        IntPtrOp $8 $R5 - $6
        IntOp $8 $8 / 2
      ${EndIf}
      Call ${UN}NamesFolder
      ${If} $9 = 1
        IntOp $R4 $R4 + 1
      ${Else}
        ${If} $R6 != 0
          System::Call '*$7(&i2 59)'
          IntPtrOp $7 $7 + 2
        ${EndIf}
        IntOp $8 $8 * 2
        System::Call 'kernel32::RtlMoveMemory(p r7, p r6, p r8)'
        IntPtrOp $7 $7 + $8
        IntOp $R6 $R6 + 1
      ${EndIf}
      IntPtrOp $6 $R5 + 2
    ${LoopUntil} $R5 = 0
    ${If} $0 == remove
      ${If} $R4 = 0
        System::Free $5
        StrCpy $5 0
      ${EndIf}
    ${ElseIf} $R4 != 0
      System::Free $5
      StrCpy $5 0
    ${Else}
      System::Call 'kernel32::lstrcpyW(p r5, p r2)'
      ; $9: the last character.
      StrCpy $9 0
      ${If} $4 != 0
        IntOp $8 $4 - 1
        IntOp $8 $8 * 2
        IntPtrOp $8 $2 + $8
        System::Call '*$8(&i2 .r9)'
        ${If} $9 != 59
          System::Call 'kernel32::lstrcatW(p r5, w ";")'
        ${EndIf}
      ${EndIf}
      System::Call 'kernel32::lstrcatW(p r5, w R0)'
      ${If} $9 = 59
        System::Call 'kernel32::lstrcatW(p r5, w ";")'
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $R6
  Pop $R5
  Pop $R4
FunctionEnd

; Sets $9 to 1 when the value from $6 on starts with an entry for the folder $R0,
; and $R5 to the ";" after that entry, or 0. Else sets $9 to 0. The folder can hold
; a ";", in an install of 0.1.0, which makes the entry longer than $8.
Function ${UN}NamesFolder
  Push $8
  StrCpy $9 0
  System::Call 'kernel32::lstrlenW(p r6) i .r8'
  ${If} $8 >= $R1
    System::Call 'kernel32::CompareStringOrdinal(p r6, i R1, w R0, i R1, i 1) i .r9'
    ; CSTR_EQUAL
    ${If} $9 = 2
      IntOp $8 $R1 * 2
      IntPtrOp $8 $6 + $8
      ${Do}
        System::Call '*$8(&i2 .r9)'
        ; A backslash.
        ${If} $9 != 92
          ${Break}
        ${EndIf}
        IntPtrOp $8 $8 + 2
      ${Loop}
      ${If} $9 = 59
        StrCpy $R5 $8
        StrCpy $9 1
      ${ElseIf} $9 = 0
        StrCpy $R5 0
        StrCpy $9 1
      ${Else}
        StrCpy $9 0
      ${EndIf}
    ${Else}
      StrCpy $9 0
    ${EndIf}
  ${EndIf}
  Pop $8
FunctionEnd
!macroend
!insertmacro EDIT_PATH "" "QConvoy setup"
!insertmacro EDIT_PATH "un." "QConvoy uninstall"
