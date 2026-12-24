; WRITE_STDERR, included by qconvoy.nsi and uninstall.nsi.
;
; Writes the message on the stack and a line break to standard error: the
; inherited handle, else the calling console. Writes nothing without either.
!macro WRITE_STDERR UN
Function ${UN}WriteStderr
  Exch $0
  Push $1
  Push $2
  StrCpy $0 "$0$\r$\n"
  System::Call 'kernel32::GetStdHandle(i -12) p .r1'
  ${If} $1 == 0
  ${OrIf} $1 == -1
    System::Call 'kernel32::AttachConsole(i -1)'
    System::Call 'kernel32::GetStdHandle(i -12) p .r1'
  ${EndIf}
  ${If} $1 != 0
  ${AndIf} $1 != -1
    StrLen $2 $0
    System::Call 'kernel32::WriteFile(p r1, m r0, i r2, *i .r2, p 0)'
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
