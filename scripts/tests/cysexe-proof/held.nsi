; 0157-CYSEXE: CYS_LASTDITCH of the REAL hook, alone, on a cys.exe that somebody holds (held.ps1). In a whole setup the moment
; between its clean-up and this look is too short to be hit from outside. SIDE = new (hook of this commit) or old (v0.15.6).
Unicode true
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include "build\${SIDE}\nsis-hooks.nsh"
!define VERSION "0.0.0"
Var UpdateMode
Name "held ${SIDE}"
OutFile "build\held-${SIDE}.exe"
InstallDir "$TEMP\cys-held"
RequestExecutionLevel user
SilentInstall silent
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
  StrCpy $UpdateMode 0
  StrCpy $R6 ""
  StrCpy $R7 ""
  !insertmacro CYS_LASTDITCH "cys" "ldcys" "${CYS_V_CYS_High}" "${CYS_V_CYS_Low}"
  ${If} "$R6$R7" != ""
    SetErrorLevel 3
    Abort   ; as in the hook: .onInstFailed (CYS_ABORT_RESCUE) runs behind it
  ${EndIf}
SectionEnd
