; UseSafeTemp and un.UseSafeTemp, included by qconvoy.nsi and uninstall.nsi.
;
; %TEMP% belongs to the user, so an unelevated program of that user may rename
; any folder in it, whatever the folder's own access rights, and put its own
; there. An elevated run therefore keeps $PLUGINSDIR, whose DLLs and path.ps1
; it runs, in Program Files, where only administrators can create, rename or
; delete an entry.

!macro USE_SAFE_TEMP UN
; Sets $TEMP to Program Files when this run can create a folder there. Call it
; before the first plugin call, which creates $PLUGINSDIR in $TEMP and loads a
; DLL from it; so it uses no plugin. The probe is a folder of an unused name:
; GetTempFileName can take minutes in a folder that denies writes.
Function ${UN}UseSafeTemp
  Push $0
  ${Do}
    ClearErrors
    GetTempFileName $0
    ${If} ${Errors}
      Pop $0
      Return
    ${EndIf}
    Delete $0
    ${GetFileName} $0 $0
    StrCpy $0 "$PROGRAMFILES64\$0"
  ${LoopWhile} ${FileExists} $0
  ClearErrors
  CreateDirectory $0
  ${IfNot} ${Errors}
    RMDir $0
    UnsafeStrCpy $TEMP $PROGRAMFILES64
  ${EndIf}
  Pop $0
FunctionEnd
!macroend
