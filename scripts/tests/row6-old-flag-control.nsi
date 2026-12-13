; Test-only. The restricted Windows rehearsal compiles this into its scratch directory.
Unicode true
Name "Row 6 old PATH hook flag control"
OutFile "row6-old-flag-control.exe"
RequestExecutionLevel user
SilentInstall silent
AutoCloseWindow true

!if ${NSIS_PTR_SIZE} != 4
  !error "The Row 6 control requires the x86 NSIS stub layout"
!endif

Section
  StrCpy $3 "parent-has-console"
  StrCpy $4 0
  System::Call 'kernel32::GetConsoleCP() i.r7'
  System::Call 'kernel32::GetConsoleWindow() p.r0'
  StrCmp $7 0 0 record_result
  StrCmp $0 0 0 record_result

  ReadEnvStr $R0 ROW6_OLD_FLAG_CYS
  ReadEnvStr $R1 ROW6_OLD_FLAG_CWD
  StrCpy $3 "start-error"
  StrCpy $4 87 ; Invalid control input
  StrCmp $R0 "" record_result
  StrCmp $R1 "" record_result
  StrCpy $4 8
  System::Alloc 84 ; STARTUPINFOW (68 bytes) and PROCESS_INFORMATION (16 bytes)
  Pop $1
  StrCmp $1 0 record_result
  IntOp $2 $1 + 68
  System::Call '*$1(i 68)'
  StrCpy $0 '"$R0" --version'
  System::Call 'kernel32::CreateProcessW(w "$R0", w r0, p 0, p 0, i 0, i 0x08000000, p 0, w "$R1", p r1, p r2) i.r0 ?e'
  Pop $4
  StrCmp $0 0 free_structs
  System::Call '*$2(p .r8, p .r9)'
  System::Call 'kernel32::CloseHandle(p r9)'
  System::Call 'kernel32::WaitForSingleObject(p r8, i 10000) i.r0 ?e'
  Pop $4
  StrCmp $0 0 read_exit
  StrCpy $3 "wait-error"
  StrCmp $0 258 0 terminate_child
  StrCpy $3 "timeout"
  StrCpy $4 258
terminate_child:
  System::Call 'kernel32::TerminateProcess(p r8, i 124)'
  Goto close_child
read_exit:
  StrCpy $3 "exit-query-error"
  System::Call 'kernel32::GetExitCodeProcess(p r8, *i .r0) i.r9 ?e'
  Pop $4
  StrCmp $9 0 close_child
  StrCpy $3 "exit"
  StrCpy $4 $0
close_child:
  System::Call 'kernel32::CloseHandle(p r8)'
free_structs:
  System::Free $1
record_result:
  ClearErrors
  FileOpen $9 "$EXEDIR\row6-old-flag-result.txt" w
  IfErrors control_done
  FileWrite $9 "status=$3 code=$4 consoleCP=$7$\r$\n"
  FileClose $9
control_done:
SectionEnd
