; StartProgram, included by qconvoy.nsi and uninstall.nsi.

!include "output.nsh"

; The token StartProgram starts a program with, or 0 for this process's own.
Var Token

; Sets $3 and $4 to this program's standard output and error, 0 for none.
Function StdHandles
  System::Call 'kernel32::GetStdHandle(i -11) p .r3'
  System::Call 'kernel32::GetStdHandle(i -12) p .r4'
  ${If} $3 == -1
    StrCpy $3 0
  ${EndIf}
  ${If} $4 == -1
    StrCpy $4 0
  ${EndIf}
FunctionEnd

; Starts the command line in $0 in $TEMP. With $1 1 the program inherits this
; program's standard output and error and no other handle, and StartProgram waits
; and sets $1 to its exit code; with $1 0 it inherits nothing, gets no console
; window and StartProgram returns at once with $1 0. Sets $1 to "error" and $2 to
; the Windows error when the program does not start. A $Token other than 0 is
; the program's token, and with $1 1 the program then inherits two pipes instead,
; whose text StartProgram writes once the program has ended (output.nsh). Do not
; attach to a console before that: the program could attach to the same one.
; The wait hides an interactive caller's window, since the program shows its
; own, and still handles the messages sent to it.
Function StartProgram
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  Push $R3
  Push $R4
  Push $R5
  Push $R6
  Push $R7
  StrCpy $R3 $1
  StrCpy $R6 $TEMP
  StrCpy $3 0
  StrCpy $4 0
  ; $R7: 1 with the two pipes.
  StrCpy $R7 0
  ${If} $R3 == 1
  ${AndIf} $Token != 0
    StrCpy $R7 1
    Call OpenOutput
    ${If} $3 == 0
      StrCpy $1 error
      Goto done
    ${EndIf}
  ${ElseIf} $R3 == 1
    Call StdHandles
    ; Without a passed handle, the caller's console, so the program's
    ; standard error reaches it as from a direct run.
    ${If} $3 == 0
    ${AndIf} $4 == 0
      System::Call 'kernel32::AttachConsole(i -1)'
      Call StdHandles
    ${EndIf}
  ${EndIf}
  ; The handles to pass, each once: $7 of them, in $5 and $6.
  StrCpy $7 0
  ${If} $3 != 0
    StrCpy $5 $3
    StrCpy $7 1
  ${EndIf}
  ${If} $4 != 0
  ${AndIf} $4 != $3
    ${If} $7 == 0
      StrCpy $5 $4
    ${Else}
      StrCpy $6 $4
    ${EndIf}
    IntOp $7 $7 + 1
  ${EndIf}
  ; STARTUPINFOEXW: cb at 0, dwFlags at 60, standard input, output and error
  ; at 80, 88 and 96, the attribute list at 104.
  System::Alloc 112
  Pop $8
  System::Alloc 24
  Pop $9
  StrCpy $1 0
  StrCpy $2 ""
  ${If} $7 == 0
    System::Call '*$8(i 104)'
    ; CREATE_NO_WINDOW, which a GUI program ignores.
    ${If} $Token != 0
      System::Call 'advapi32::CreateProcessAsUserW(p $Token, p 0, w r0, p 0, p 0, i 0, i 0x08000000, p 0, w R6, p r8, p r9) i .r1 ?e'
    ${Else}
      System::Call 'kernel32::CreateProcessW(p 0, w r0, p 0, p 0, i 0, i 0x08000000, p 0, w R6, p r8, p r9) i .r1 ?e'
    ${EndIf}
    Pop $2
  ${Else}
    ; PROC_THREAD_ATTRIBUTE_HANDLE_LIST limits what the program inherits to
    ; the listed handles. The list points into the array at $6, which must
    ; outlive it.
    System::Call 'kernel32::SetHandleInformation(p r5, i 1, i 1)'
    ${If} $7 == 1
      System::Call '*(p r5) p .r6'
    ${Else}
      System::Call 'kernel32::SetHandleInformation(p r6, i 1, i 1)'
      System::Call '*(p r5, p r6) p .r6'
    ${EndIf}
    StrCpy $5 0
    System::Call 'kernel32::InitializeProcThreadAttributeList(p 0, i 1, i 0, *p 0 r5)'
    System::Alloc $5
    Pop $R4
    System::Call 'kernel32::InitializeProcThreadAttributeList(p R4, i 1, i 0, *p r5) i .R5 ?e'
    Pop $2
    ${If} $R5 != 0
      IntOp $5 $7 * 8
      System::Call 'kernel32::UpdateProcThreadAttribute(p R4, i 0, p 0x20002, p r6, p r5, p 0, p 0) i .R5 ?e'
      Pop $2
      ${If} $R5 != 0
        System::Call '*$8(i 112)'
        ; STARTF_USESTDHANDLES
        IntPtrOp $5 $8 + 60
        System::Call '*$5(i 0x100)'
        IntPtrOp $5 $8 + 80
        System::Call '*$5(p 0, p r3, p r4, p R4)'
        ; Inherit the listed handles, EXTENDED_STARTUPINFO_PRESENT, and with a
        ; token CREATE_NO_WINDOW.
        ${If} $Token != 0
          System::Call 'advapi32::CreateProcessAsUserW(p $Token, p 0, w r0, p 0, p 0, i 1, i 0x08080000, p 0, w R6, p r8, p r9) i .r1 ?e'
        ${Else}
          System::Call 'kernel32::CreateProcessW(p 0, w r0, p 0, p 0, i 1, i 0x00080000, p 0, w R6, p r8, p r9) i .r1 ?e'
        ${EndIf}
        Pop $2
      ${EndIf}
      System::Call 'kernel32::DeleteProcThreadAttributeList(p R4)'
    ${EndIf}
    System::Free $R4
    System::Free $6
  ${EndIf}
  System::Free $8
  ${If} $R7 == 1
    System::Call 'kernel32::CloseHandle(p r3)'
    System::Call 'kernel32::CloseHandle(p r4)'
  ${EndIf}
  ${If} $1 == 0
    StrCpy $1 error
    ${If} $R7 == 1
      Call WriteOutput
    ${EndIf}
  ${Else}
    StrCpy $2 ""
    System::Call '*$9(p .r3, p .r4)'
    System::Call 'kernel32::CloseHandle(p r4)'
    StrCpy $1 0
    ${If} $R3 == 1
      ${IfNot} ${Silent}
        HideWindow
      ${EndIf}
      System::Call '*(p r3) p .r5'
      ; A MSG, which PeekMessageW does not fill here.
      System::Alloc 48
      Pop $6
      ; $4: how long to wait, in ms. The pipes are read every 100 ms, and again
      ; at once after bytes came, so that a full one does not block the program.
      StrCpy $4 -1
      ${Do}
        ${If} $R7 == 1
          StrCpy $4 100
          Call ReadOutput
          ${If} $1 != ""
            StrCpy $4 0
          ${EndIf}
        ${EndIf}
        ; QS_SENDMESSAGE: 1 for a sent message, which PeekMessageW handles, and
        ; 258 when the time is over.
        System::Call 'user32::MsgWaitForMultipleObjects(i 1, p r5, i 0, i r4, i 0x40) i .r1'
        ${If} $1 == 1
          System::Call 'user32::PeekMessageW(p r6, p 0, i 0, i 0, i 0)'
        ${ElseIf} $1 == -1
          System::Call 'kernel32::WaitForSingleObject(p r3, i 100) i .r1'
        ${EndIf}
      ${LoopUntil} $1 == 0
      System::Free $5
      System::Free $6
      System::Call 'kernel32::GetExitCodeProcess(p r3, *i .r1)'
      ${If} $R7 == 1
        Call WriteOutput
      ${EndIf}
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r3)'
  ${EndIf}
  System::Free $9
  done:
  Pop $R7
  Pop $R6
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
FunctionEnd
