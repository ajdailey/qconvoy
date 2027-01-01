; The reader of the port and the landing folder in the installed service's
; qconvoy.toml. qconvoy.nsi includes it.

; Reads address and landing_dir of [receive] into $SvcOldPort and
; $SvcOldLanding. Each is "" when the key or the file is absent, and then
; $SvcPortUnread or $SvcLandingUnread is 0. It is 1 when the value can be there
; in a form that this reader does not take: it knows the forms that qconvoy
; writes and plain edits of them, and gives up at any other line, because that
; line can hold the value. Needs the shell context all.
Function ReadServiceFile
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  StrCpy $SvcOldPort ""
  StrCpy $SvcOldLanding ""
  StrCpy $SvcPortUnread 1
  StrCpy $SvcLandingUnread 1
  StrCpy $8 0
  StrCpy $9 0
  ; GENERIC_READ, FILE_SHARE_READ|WRITE|DELETE, OPEN_EXISTING
  System::Call 'kernel32::CreateFileW(w "$APPDATA\QConvoy\qconvoy.toml", i 0x80000000, i 7, p 0, i 3, i 0, p 0) p .r1 ?e'
  Pop $2
  ${If} $1 == -1
    ; ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND
    ${If} $2 = 2
    ${OrIf} $2 = 3
      StrCpy $SvcPortUnread 0
      StrCpy $SvcLandingUnread 0
    ${EndIf}
    Goto done
  ${EndIf}
  ; qconvoy reads at most 1 MiB, in UTF-8.
  System::Alloc 1048577
  Pop $8
  System::Call 'kernel32::ReadFile(p r1, p r8, i 1048577, *i .r3, p 0) i .r4'
  System::Call 'kernel32::CloseHandle(p r1)'
  ${If} $4 = 0
  ${OrIf} $3 > 1048576
    Goto done
  ${EndIf}
  ${If} $3 > 0
    ; CP_UTF8, MB_ERR_INVALID_CHARS
    System::Call 'kernel32::MultiByteToWideChar(i 65001, i 8, p r8, i r3, p 0, i 0) i .r4'
    ${If} $4 = 0
      Goto done
    ${EndIf}
    IntOp $5 $4 * 2
    IntOp $5 $5 + 2
    System::Alloc $5
    Pop $9
    System::Call 'kernel32::MultiByteToWideChar(i 65001, i 8, p r8, i r3, p r9, i r4)'
    System::Call 'kernel32::lstrlenW(p r9) i .r5'
    ${If} $5 <> $4
      ; A NUL would hide what follows it.
      Goto done
    ${EndIf}
  ${EndIf}
  StrCpy $SvcPortUnread 0
  StrCpy $SvcLandingUnread 0
  ${If} $3 = 0
    Goto done
  ${EndIf}

  ; $5: the line, $6 its length, $7 its section.
  StrCpy $5 $9
  System::Call '*$5(&i2 .r1)'
  IntOp $1 $1 & 0xFFFF
  ${If} $1 = 0xFEFF
    IntPtrOp $5 $5 + 2
  ${EndIf}
  StrCpy $7 ""
  ${Do}
    System::Call 'shlwapi::StrCSpnW(p r5, w "$\n") i .r6'
    StrCpy $2 0
    IntOp $3 $6 + 1
    ${If} $3 > ${NSIS_MAX_STRLEN}
      StrCpy $2 1
      StrCpy $3 ${NSIS_MAX_STRLEN}
    ${EndIf}
    System::Call 'kernel32::lstrcpynW(w .r1, p r5, i r3)'
    Call ReadServiceLine
    ${If} $7 == "stop"
      ${Break}
    ${EndIf}
    IntOp $3 $6 * 2
    IntPtrOp $5 $5 + $3
    System::Call '*$5(&i2 .r3)'
    ${If} $3 = 0
      ${Break}
    ${EndIf}
    IntPtrOp $5 $5 + 2
  ${Loop}
done:
  ${If} $8 P<> 0
    System::Free $8
  ${EndIf}
  ${If} $9 P<> 0
    System::Free $9
  ${EndIf}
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

; Ends ReadServiceFile at a line it does not know. A value that it has read
; stays: qconvoy refuses a file with the same key twice.
Function ServiceFileUnread
  StrCpy $7 stop
  ${If} $SvcOldPort == ""
    StrCpy $SvcPortUnread 1
  ${EndIf}
  ${If} $SvcOldLanding == ""
    StrCpy $SvcLandingUnread 1
  ${EndIf}
FunctionEnd

; Reads the line $1 of ReadServiceFile, which is cut off when $2 is 1, and sets
; $7 at a section. Changes $1, $3 and $4.
Function ReadServiceLine
  ${If} $2 == 1
    Call HasTripleQuote
    ${If} $4 == 1
      Call ServiceFileUnread
      Return
    ${EndIf}
  ${Else}
    StrCpy $3 $1 1 -1
    ${If} $3 == "$\r"
      StrCpy $1 $1 -1
    ${EndIf}
  ${EndIf}
  Call CutLeadingSpace
  StrCpy $3 $1 1
  ${If} $3 == "#"
    Return
  ${EndIf}
  ${If} $3 == ""
    ${If} $2 == 1
      Call ServiceFileUnread
    ${EndIf}
    Return
  ${EndIf}

  ${If} $3 == "["
    System::Call 'shlwapi::StrCSpnW(w r1, w "]") i .r3'
    IntOp $3 $3 - 1
    StrCpy $1 $1 $3 1
    Call CutLeadingSpace
    Call CutTrailingSpace
    StrCpy $7 $1
    ${If} $7 S!= "receive"
    ${AndIf} $7 S!= "send"
    ${AndIf} $7 S!= "log"
      Call ServiceFileUnread
    ${EndIf}
    Return
  ${EndIf}

  ; A quoted key, or an entry of a list over several lines.
  ${If} $3 == '"'
  ${OrIf} $3 == "'"
    Call HasTripleQuote
    ${If} $4 == 0
      StrCpy $1 $1 "" 1
      ${If} $3 == '"'
        System::Call `shlwapi::StrCSpnW(w r1, w '"') i .r3`
      ${Else}
        System::Call `shlwapi::StrCSpnW(w r1, w "'") i .r3`
      ${EndIf}
      IntOp $3 $3 + 1
      StrCpy $1 $1 "" $3
      Call CutLeadingSpace
      StrCpy $3 $1 1
      ${If} $3 == "="
      ${OrIf} $3 == "."
        StrCpy $4 1
      ${ElseIf} $3 == ""
        StrCpy $4 $2
      ${EndIf}
    ${EndIf}
    ${If} $4 == 1
      Call ServiceFileUnread
    ${EndIf}
    Return
  ${EndIf}

  ; What follows an entry of such a list.
  ${If} $3 == "]"
  ${OrIf} $3 == ","
    Call HasTripleQuote
    ${If} $4 == 1
      Call ServiceFileUnread
    ${EndIf}
    Return
  ${EndIf}

  ; $4: the key.
  System::Call 'shlwapi::StrCSpnW(w r1, w "=") i .r3'
  StrCpy $4 $1 1 $3
  ${If} $4 == ""
    Call HasTripleQuote
    ${If} $4 == 1
    ${OrIf} $2 == 1
      Call ServiceFileUnread
    ${EndIf}
    Return
  ${EndIf}
  Push $1
  StrCpy $1 $1 $3
  Call CutTrailingSpace
  StrCpy $4 $1
  Pop $1
  IntOp $3 $3 + 1
  StrCpy $1 $1 "" $3
  Call CutLeadingSpace

  ${If} $7 == "receive"
    ${If} $4 S== "address"
    ${OrIf} $4 S== "landing_dir"
      StrCpy $3 0
      ${If} $2 == 0
        Push $1
        Call TakeTomlString
        ${If} $3 == 1
          Pop $3
          ${If} $4 S== "address"
            Call TakePort
          ${Else}
            Call TakeLanding
          ${EndIf}
          Return
        ${EndIf}
        Pop $1
      ${EndIf}
      ${If} $4 S== "address"
        StrCpy $SvcPortUnread 1
      ${Else}
        StrCpy $SvcLandingUnread 1
      ${EndIf}
    ${ElseIf} $4 S!= "staging_dir"
    ${AndIf} $4 S!= "max_file_size"
    ${AndIf} $4 S!= "sessions"
    ${AndIf} $4 S!= "key_file"
    ${AndIf} $4 S!= "allow"
      Call ServiceFileUnread
      Return
    ${EndIf}
  ${ElseIf} $7 == ""
    ; send.peer = ..., log = { ... }
    StrCpy $3 $4 4
    StrCpy $4 $4 5
    ${If} $4 S!= "send"
    ${AndIf} $4 S!= "send."
    ${AndIf} $3 S!= "log"
    ${AndIf} $3 S!= "log."
      Call ServiceFileUnread
      Return
    ${EndIf}
  ${EndIf}

  ; A string over several lines could hold lines that look like a key.
  Call HasTripleQuote
  ${If} $4 == 1
    StrCpy $3 0
    ${If} $2 == 0
      Call TakeTomlString
    ${EndIf}
    ${If} $3 == 0
      Call ServiceFileUnread
    ${EndIf}
  ${EndIf}
FunctionEnd

; Sets $4 to 1 when the line of ReadServiceLine holds three quotes in a row, else
; to 0: in all of it when $2 is 1, else in $1.
Function HasTripleQuote
  Push $0
  Push $3
  StrCpy $4 0
  ${If} $2 == 1
    System::Call `shlwapi::StrStrW(p r5, w "'''") p .r0`
    System::Call `shlwapi::StrStrW(p r5, w '"""') p .r3`
    ${If} $0 P<> 0
      IntPtrOp $0 $0 - $5
      IntOp $0 $0 / 2
      ${If} $0 < $6
        StrCpy $4 1
      ${EndIf}
    ${EndIf}
    ${If} $3 P<> 0
      IntPtrOp $3 $3 - $5
      IntOp $3 $3 / 2
      ${If} $3 < $6
        StrCpy $4 1
      ${EndIf}
    ${EndIf}
  ${Else}
    System::Call `shlwapi::StrStrW(w r1, w "'''") p .r0`
    System::Call `shlwapi::StrStrW(w r1, w '"""') p .r3`
    ${If} $0 P<> 0
    ${OrIf} $3 P<> 0
      StrCpy $4 1
    ${EndIf}
  ${EndIf}
  Pop $3
  Pop $0
FunctionEnd

; Take the spaces and tabs off one end of $1.
Function CutLeadingSpace
  Push $0
  System::Call 'shlwapi::StrSpnW(w r1, w " $\t") i .r0'
  StrCpy $1 $1 "" $0
  Pop $0
FunctionEnd

Function CutTrailingSpace
  Push $0
  ${Do}
    StrCpy $0 $1 1 -1
    ${If} $0 != " "
    ${AndIf} $0 != "$\t"
      ${Break}
    ${EndIf}
    StrCpy $1 $1 -1
  ${Loop}
  Pop $0
FunctionEnd

; Replaces the TOML value $1 by its text and sets $3 to 1, or to 0 when it is not
; a string on one line, alone or before a comment: '...', "..." with \\ and \" as
; its only escapes, or three single quotes on each side, which qconvoy writes
; around a folder with a single quote.
Function TakeTomlString
  Push $0
  Push $2
  Push $4
  StrCpy $3 0
  StrCpy $4 $1 3
  StrCpy $2 $1 1
  ${If} $4 == "'''"
    StrCpy $1 $1 "" 3
    StrCpy $0 0
    ${Do}
      StrCpy $4 $1 3 $0
      ${If} $4 == "'''"
      ${OrIf} $4 == ""
        ${Break}
      ${EndIf}
      IntOp $0 $0 + 1
    ${Loop}
    ${If} $4 != ""
      StrCpy $3 1
      ; Up to two quotes before the closing three belong to the text.
      StrCpy $2 $1 4 $0
      ${If} $2 == "''''"
        IntOp $0 $0 + 1
        StrCpy $2 $1 4 $0
        ${If} $2 == "''''"
          IntOp $0 $0 + 1
        ${EndIf}
      ${EndIf}
      StrCpy $4 $1 $0
      IntOp $0 $0 + 3
      StrCpy $1 $1 "" $0
    ${EndIf}
  ${ElseIf} $2 == "'"
    StrCpy $1 $1 "" 1
    System::Call `shlwapi::StrCSpnW(w r1, w "'") i .r0`
    StrCpy $4 $1 1 $0
    ${If} $4 != ""
      StrCpy $3 1
      StrCpy $4 $1 $0
      IntOp $0 $0 + 1
      StrCpy $1 $1 "" $0
    ${EndIf}
  ${ElseIf} $2 == '"'
  ${AndIf} $4 != '"""'
    StrCpy $4 ""
    StrCpy $0 0
    ${Do}
      IntOp $0 $0 + 1
      StrCpy $2 $1 1 $0
      ${If} $2 == ""
        ${Break}
      ${ElseIf} $2 == '"'
        StrCpy $3 1
        IntOp $0 $0 + 1
        StrCpy $1 $1 "" $0
        ${Break}
      ${ElseIf} $2 == "\"
        IntOp $0 $0 + 1
        StrCpy $2 $1 1 $0
        ${If} $2 != "\"
        ${AndIf} $2 != '"'
          ${Break}
        ${EndIf}
      ${EndIf}
      StrCpy $4 "$4$2"
    ${Loop}
  ${EndIf}
  ${If} $3 == 1
    Call CutLeadingSpace
    StrCpy $2 $1 1
    ${If} $2 != ""
    ${AndIf} $2 != "#"
      StrCpy $3 0
    ${EndIf}
    StrCpy $1 $4
  ${EndIf}
  Pop $4
  Pop $2
  Pop $0
FunctionEnd
