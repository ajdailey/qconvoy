; UseSafeTemp and un.UseSafeTemp, included by qconvoy.nsi and uninstall.nsi.
;
; %TEMP% belongs to the user, so an unelevated program of that user may rename
; any folder in it, whatever the folder's own access rights, and put its own
; there. An elevated run therefore keeps $PLUGINSDIR, whose DLLs and path.ps1
; it runs, in Program Files, where only administrators can create, rename or
; delete an entry.

!macro USE_SAFE_TEMP UN
; In an elevated run sets $TEMP to Program Files, or to $SYSDIR when it cannot
; create a folder there; callers that need Program Files compare $TEMP and exit
; with a message, whose plugins then load from $SYSDIR. With neither folder it
; exits 2 itself, and shows the reason unless /S was given: writing to standard
; error needs a plugin. An unelevated run keeps %TEMP%.
;
; Call it before the first plugin call, which creates $PLUGINSDIR in $TEMP and
; loads a DLL from it; so it uses no plugin. The probe is a folder of an unused
; name: GetTempFileName can take minutes in a folder that denies writes.
Function ${UN}UseSafeTemp
  Push $0
  Push $1
  ClearErrors
  ; RegDLL calls the function in this process and sets the error flag when it
  ; returns other than 0, or cannot be called.
  RegDLL "$SYSDIR\shell32.dll" IsUserAnAdmin
  ${If} ${Errors}
    StrCpy $1 $PROGRAMFILES64
    ${Do}
      ${Do}
        ClearErrors
        GetTempFileName $0
        ${If} ${Errors}
          StrCpy $0 ""
          StrCpy $1 $SYSDIR
          ${Break}
        ${EndIf}
        Delete $0
        ${GetFileName} $0 $0
        StrCpy $0 "$1\$0"
      ${LoopWhile} ${FileExists} $0
      ${If} $0 != ""
        ClearErrors
        CreateDirectory $0
        ${IfNot} ${Errors}
          RMDir $0
          UnsafeStrCpy $TEMP $1
          ${Break}
        ${EndIf}
      ${EndIf}
      ${If} $1 == $SYSDIR
        ${GetParameters} $0
        ClearErrors
        ${GetOptions} $0 "/S" $1
        ${If} ${Errors}
          MessageBox MB_OK|MB_ICONSTOP "QConvoy could not create a folder in $PROGRAMFILES64."
        ${EndIf}
        SetErrorLevel 2
        Quit
      ${EndIf}
      StrCpy $1 $SYSDIR
    ${Loop}
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd
!macroend
