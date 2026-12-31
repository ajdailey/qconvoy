; RECHECK, included by qconvoy.nsi.

!define RECHECKS 20
!define RECHECK_MS 250

Var Rechecks ; how often this run has waited for a held file
Var Rechecked ; 1 when it has waited since the section last cleared it

; Pushes 1 after ${RECHECK_MS} ms when a silent run may check the held files once
; more before it refuses, else 0: an interactive run asks instead, and one run
; waits ${RECHECKS} times in all. Windows Explorer holds a new program for a
; moment to read its icon. A check that follows a wait says nothing about the
; files checked before it, so the section repeats all of them.
!macro RECHECK UN
Function ${UN}Recheck
  ${If} ${Silent}
  ${AndIf} $Rechecks < ${RECHECKS}
    IntOp $Rechecks $Rechecks + 1
    StrCpy $Rechecked 1
    Sleep ${RECHECK_MS}
    Push 1
  ${Else}
    Push 0
  ${EndIf}
FunctionEnd
!macroend
!insertmacro RECHECK ""
!insertmacro RECHECK "un."
