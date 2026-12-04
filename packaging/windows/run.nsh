; RunHidden and un.RunHidden, included by qconvoy.nsi.
;
; Runs the command line on the stack with no window and waits up to five
; minutes. Leaves the exit code on the stack, then the output under it. The
; exit code is a number, "error" when the program did not start, or "timeout"
; when it was ended at the deadline. Standard output and standard error go to
; a file in $PLUGINSDIR, read back up to the NSIS string length. Output that
; is empty after a failure is replaced by a line naming the exit code.
;
; Do not use nsExec for a native program: from this x64 setup on arm64
; Windows, an arm64 program started through nsExec exits 0xC0000017 before it
; runs (packaging/docs/windows-setup.md).
!macro RUN_HIDDEN UN
Function ${UN}RunHidden
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  InitPluginsDir
  StrCpy $6 "$PLUGINSDIR\run.out"
  StrCpy $1 error
  StrCpy $2 ""
  ; GENERIC_WRITE, shared read and write, CREATE_ALWAYS.
  System::Call 'kernel32::CreateFileW(w r6, i 0x40000000, i 3, p 0, i 2, i 0x80, p 0) p .r3 ?e'
  Pop $4
  ${If} $3 == -1
    StrCpy $2 "could not create $6 (error $4)."
  ${Else}
    System::Call 'kernel32::SetHandleInformation(p r3, i 1, i 1)'
    ; STARTUPINFOW: cb, dwFlags at 60 STARTF_USESTDHANDLES and
    ; STARTF_USESHOWWINDOW, wShowWindow SW_HIDE, no standard input, the file
    ; as standard output and error at 88 and 96.
    System::Alloc 104
    Pop $4
    System::Call '*$4(i 104)'
    IntPtrOp $5 $4 + 60
    System::Call '*$5(i 0x101, &i2 0)'
    IntPtrOp $5 $4 + 80
    System::Call '*$5(p 0, p r3, p r3)'
    System::Alloc 24
    Pop $5
    ; Inherit handles, CREATE_NO_WINDOW.
    System::Call 'kernel32::CreateProcessW(p 0, w r0, p 0, p 0, i 1, i 0x08000000, p 0, p 0, p r4, p r5) i .r1 ?e'
    Pop $2
    System::Free $4
    System::Call 'kernel32::CloseHandle(p r3)'
    ${If} $1 == 0
      StrCpy $1 error
      StrCpy $2 "could not start the program (error $2)."
    ${Else}
      StrCpy $2 ""
      System::Call '*$5(p .r3, p .r4)'
      System::Call 'kernel32::CloseHandle(p r4)'
      System::Call 'kernel32::WaitForSingleObject(p r3, i 300000) i .r1'
      ${If} $1 == 0
        System::Call 'kernel32::GetExitCodeProcess(p r3, *i .r1)'
      ${Else}
        System::Call 'kernel32::TerminateProcess(p r3, i 1)'
        StrCpy $1 timeout
      ${EndIf}
      System::Call 'kernel32::CloseHandle(p r3)'
    ${EndIf}
    System::Free $5
    ClearErrors
    FileOpen $3 $6 r
    ${IfNot} ${Errors}
      ${Do}
        FileRead $3 $4
        ${IfThen} ${Errors} ${|} ${Break} ${|}
        StrCpy $2 "$2$4"
      ${Loop}
      FileClose $3
    ${EndIf}
    Delete $6
  ${EndIf}
  ${Do}
    StrCpy $4 $2 1 -1
    ${If} $4 != "$\r"
    ${AndIf} $4 != "$\n"
      ${Break}
    ${EndIf}
    StrCpy $2 $2 -1
  ${Loop}
  ${If} $2 == ""
  ${AndIf} $1 != 0
    ${If} $1 == timeout
      StrCpy $2 "the program did not finish within 5 minutes and was ended."
    ${Else}
      IntFmt $4 "0x%08X" $1
      StrCpy $2 "the program exited $4 and wrote nothing."
    ${EndIf}
  ${EndIf}
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Exch $2
  Exch
  Exch $1
  Exch 2
  Pop $0
  Exch
FunctionEnd
!macroend
!insertmacro RUN_HIDDEN ""
!insertmacro RUN_HIDDEN "un."
