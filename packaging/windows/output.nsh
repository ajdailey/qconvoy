; OpenOutput, ReadOutput and WriteOutput for StartProgram (start.nsh), included
; by qconvoy.nsi and uninstall.nsi.
;
; Two anonymous pipes bring the standard output and error of a program started
; without administrator rights to this program, which writes them to its own. The
; started program so gets no handle to the caller's console.
;
; The text is untrusted. This program keeps the first ${OUTPUT_MAX} bytes of each
; stream and only writes them, without control characters other than line ends.

!define OUTPUT_MAX 16384

Var OutPipe ; the read ends
Var ErrPipe
Var OutText ; ${OUTPUT_MAX} bytes each
Var ErrText
Var OutSize ; how many of them hold text
Var ErrSize
Var DropText ; gets the bytes over the limit

; Creates both pipes. Sets $3 and $4 to the write ends for standard output and
; error, which the caller closes, or $3 to 0 and $2 to the Windows error.
Function OpenOutput
  Push $0
  Push $5
  Push $6
  System::Call 'kernel32::CreatePipe(*p 0 r5, *p 0 r3, p 0, i 65536) i .r0 ?e'
  Pop $2
  ${If} $0 == 0
    StrCpy $3 0
  ${Else}
    System::Call 'kernel32::CreatePipe(*p 0 r6, *p 0 r4, p 0, i 65536) i .r0 ?e'
    Pop $2
    ${If} $0 == 0
      System::Call 'kernel32::CloseHandle(p r5)'
      System::Call 'kernel32::CloseHandle(p r3)'
      StrCpy $3 0
    ${Else}
      StrCpy $OutPipe $5
      StrCpy $ErrPipe $6
      StrCpy $OutSize 0
      StrCpy $ErrSize 0
      System::Alloc ${OUTPUT_MAX}
      Pop $OutText
      System::Alloc ${OUTPUT_MAX}
      Pop $ErrText
      System::Alloc ${OUTPUT_MAX}
      Pop $DropText
    ${EndIf}
  ${EndIf}
  Pop $6
  Pop $5
  Pop $0
FunctionEnd

; Reads from PIPE once when it holds bytes: into TEXT, or past the limit into
; $DropText.
!macro READ_PIPE PIPE TEXT SIZE
  StrCpy $2 0
  System::Call 'kernel32::PeekNamedPipe(p ${PIPE}, p 0, i 0, p 0, *i 0 r2, p 0)'
  ${If} $2 <> 0
    IntOp $3 ${OUTPUT_MAX} - ${SIZE}
    ${If} $3 > 0
      StrCpy $1 kept
      IntPtrOp $4 ${TEXT} + ${SIZE}
    ${Else}
      ${If} $1 == ""
        StrCpy $1 dropped
      ${EndIf}
      StrCpy $3 ${OUTPUT_MAX}
      StrCpy $4 $DropText
    ${EndIf}
    ${If} $2 U> $3
      StrCpy $2 $3
    ${EndIf}
    System::Call 'kernel32::ReadFile(p ${PIPE}, p r4, i r2, *i 0 r2, p 0)'
    ${If} $4 != $DropText
      IntOp ${SIZE} ${SIZE} + $2
    ${EndIf}
  ${EndIf}
!macroend

; Reads what both pipes hold now, at most ${OUTPUT_MAX} bytes each, and never
; waits for more. Sets $1 to "kept" when it kept some of it, "dropped" when all
; of it was over the limit, and "" when both were empty.
Function ReadOutput
  Push $2
  Push $3
  Push $4
  StrCpy $1 ""
  !insertmacro READ_PIPE $OutPipe $OutText $OutSize
  !insertmacro READ_PIPE $ErrPipe $ErrText $ErrSize
  Pop $4
  Pop $3
  Pop $2
FunctionEnd

; Ends the use of both pipes: reads what they hold, closes them, and writes the
; text kept to this program's standard output and error. Another program that
; still has a write end does not hold this up: it stops at an empty pipe and at
; the limit.
Function WriteOutput
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  ${Do}
    Call ReadOutput
  ${LoopWhile} $1 == kept
  System::Call 'kernel32::CloseHandle(p $OutPipe)'
  System::Call 'kernel32::CloseHandle(p $ErrPipe)'
  ; Both before WriteText can attach to a console, which sets them.
  Call StdHandles
  StrCpy $0 $3
  StrCpy $1 $OutText
  StrCpy $2 $OutSize
  StrCpy $3 -11
  Call WriteText
  StrCpy $0 $4
  StrCpy $1 $ErrText
  StrCpy $2 $ErrSize
  StrCpy $3 -12
  Call WriteText
  System::Free $OutText
  System::Free $ErrText
  System::Free $DropText
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Writes the $2 bytes of ANSI text at $1 to the handle $0, without control
; characters other than CR LF and LF. With $0 0 it writes to the standard handle
; $3 of the calling console, if there is one.
Function WriteText
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  Push $R0
  Push $R1
  ${If} $2 <> 0
  ${AndIf} $0 == 0
    System::Call 'kernel32::AttachConsole(i -1)'
    System::Call 'kernel32::GetStdHandle(i r3) p .r0'
    ${If} $0 == -1
      StrCpy $0 0
    ${EndIf}
  ${EndIf}
  ${If} $2 <> 0
  ${AndIf} $0 != 0
    ; $8: the C0 controls but LF, DEL and the C1 controls, as a string.
    System::Alloc 256
    Pop $8
    StrCpy $5 $8
    ${ForEach} $4 1 159 + 1
      ${If} $4 = 32
        StrCpy $4 127
      ${EndIf}
      ${If} $4 <> 10
        System::Call '*$5(&i2 r4)'
        IntPtrOp $5 $5 + 2
      ${EndIf}
    ${Next}
    ; $9: the text as UTF-16 with a NUL after it, $4 how many characters are
    ; left from $5 on, $6 how many stay.
    IntOp $4 $2 * 2
    IntOp $4 $4 + 2
    System::Alloc $4
    Pop $9
    System::Call 'kernel32::MultiByteToWideChar(i 0, i 0, p r1, i r2, p r9, i r2) i .r4'
    StrCpy $5 $9
    StrCpy $6 0
    ${DoWhile} $4 > 0
      ; $7: how many characters to keep; the next one is a control character, or
      ; a NUL.
      System::Call 'shlwapi::StrCSpnW(p r5, p r8) i .r7'
      ${If} $7 = 0
        System::Call '*$5(&i2 .r7, &i2 .R0)'
        ${If} $7 = 13
        ${AndIf} $R0 = 10
          StrCpy $7 2
        ${Else}
          StrCpy $7 0
          IntPtrOp $5 $5 + 2
          IntOp $4 $4 - 1
        ${EndIf}
      ${EndIf}
      ${If} $7 > 0
        IntOp $R0 $6 * 2
        IntPtrOp $R0 $9 + $R0
        IntOp $R1 $7 * 2
        System::Call 'kernel32::RtlMoveMemory(p R0, p r5, p R1)'
        IntPtrOp $5 $5 + $R1
        IntOp $6 $6 + $7
        IntOp $4 $4 - $7
      ${EndIf}
    ${Loop}
    ; A console gets UTF-16: it would read the bytes in another code page.
    StrCpy $7 0
    System::Call 'kernel32::GetConsoleMode(p r0, *i .r4) i .r7'
    ${If} $7 <> 0
      System::Call 'kernel32::WriteConsoleW(p r0, p r9, i r6, *i .r4, p 0) i .r7'
    ${EndIf}
    ${If} $7 = 0
      System::Call 'kernel32::WideCharToMultiByte(i 0, i 0, p r9, i r6, p 0, i 0, p 0, p 0) i .r4'
      ${If} $4 > 0
        System::Alloc $4
        Pop $5
        System::Call 'kernel32::WideCharToMultiByte(i 0, i 0, p r9, i r6, p r5, i r4, p 0, p 0) i .r4'
        System::Call 'kernel32::WriteFile(p r0, p r5, i r4, *i .r4, p 0)'
        System::Free $5
      ${EndIf}
    ${EndIf}
    System::Free $9
    System::Free $8
  ${EndIf}
  Pop $R1
  Pop $R0
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
FunctionEnd
