; RunHidden and un.RunHidden, included by qconvoy.nsi.
;
; Runs the command line on the stack with no window and waits up to five
; minutes. Leaves the exit code on the stack, then the output under it. The
; exit code is a number, "error" when the program did not start, or "timeout"
; when it was ended at the deadline. Standard output and standard error go to
; a file in $PLUGINSDIR, the only handle the program inherits, read back up to
; the NSIS string length. Output that is empty after a failure is replaced by a
; line naming the exit code.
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
  Push $7
  Push $8
  InitPluginsDir
  StrCpy $6 "$PLUGINSDIR\run.out"
  StrCpy $1 error
  StrCpy $2 ""
  ; GENERIC_READ and GENERIC_WRITE, shared for reading only, CREATE_ALWAYS.
  ; The handle stays open until the output is read back through it, so no
  ; other process can write, rename or delete the file meanwhile.
  System::Call 'kernel32::CreateFileW(w r6, i 0xC0000000, i 1, p 0, i 2, i 0x80, p 0) p .r3 ?e'
  Pop $4
  ${If} $3 == -1
    StrCpy $2 "could not create $6 (error $4)."
  ${Else}
    System::Call 'kernel32::SetHandleInformation(p r3, i 1, i 1)'
    ; An attribute list with PROC_THREAD_ATTRIBUTE_HANDLE_LIST limits what
    ; the program inherits to the output handle. The list points into the
    ; handle array at $8, which must outlive it.
    StrCpy $4 0
    System::Call 'kernel32::InitializeProcThreadAttributeList(p 0, i 1, i 0, *p 0 r4)'
    System::Alloc $4
    Pop $7
    System::Call '*(p r3) p .r8'
    System::Call 'kernel32::InitializeProcThreadAttributeList(p r7, i 1, i 0, *p r4) i .r1 ?e'
    Pop $2
    ${If} $1 != 0
      System::Call 'kernel32::UpdateProcThreadAttribute(p r7, i 0, p 0x20002, p r8, p 8, p 0, p 0) i .r1 ?e'
      Pop $2
      ${If} $1 != 0
        ; STARTUPINFOEXW: cb, dwFlags at 60 STARTF_USESTDHANDLES and
        ; STARTF_USESHOWWINDOW, wShowWindow SW_HIDE, no standard input, the
        ; file as standard output and error at 88 and 96, the list at 104.
        System::Alloc 112
        Pop $4
        System::Call '*$4(i 112)'
        IntPtrOp $5 $4 + 60
        System::Call '*$5(i 0x101, &i2 0)'
        IntPtrOp $5 $4 + 80
        System::Call '*$5(p 0, p r3, p r3, p r7)'
        System::Alloc 24
        Pop $5
        ; Inherit the listed handle, CREATE_NO_WINDOW,
        ; EXTENDED_STARTUPINFO_PRESENT.
        System::Call 'kernel32::CreateProcessW(p 0, w r0, p 0, p 0, i 1, i 0x08080000, p 0, p 0, p r4, p r5) i .r1 ?e'
        Pop $2
        System::Free $4
        ${If} $1 != 0
          StrCpy $2 ""
          System::Call '*$5(p .r4, p .r1)'
          System::Call 'kernel32::CloseHandle(p r1)'
          System::Call 'kernel32::WaitForSingleObject(p r4, i 300000) i .r1'
          ${If} $1 == 0
            System::Call 'kernel32::GetExitCodeProcess(p r4, *i .r1)'
          ${Else}
            System::Call 'kernel32::TerminateProcess(p r4, i 1)'
            System::Call 'kernel32::WaitForSingleObject(p r4, i 5000)'
            StrCpy $1 timeout
          ${EndIf}
          System::Call 'kernel32::CloseHandle(p r4)'
        ${EndIf}
        System::Free $5
      ${EndIf}
      System::Call 'kernel32::DeleteProcThreadAttributeList(p r7)'
    ${EndIf}
    System::Free $7
    System::Free $8
    ${If} $2 != ""
      StrCpy $1 error
      StrCpy $2 "could not start the program (error $2)."
    ${Else}
      FileSeek $3 0 SET
      ClearErrors
      ${Do}
        FileRead $3 $4
        ${IfThen} ${Errors} ${|} ${Break} ${|}
        StrCpy $2 "$2$4"
      ${Loop}
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r3)'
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
  Pop $8
  Pop $7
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
