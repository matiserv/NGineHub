; StopApps has asked the hub to quit. An already accepted export or the
; last marked recording may still be publishing. Never kill a process by
; name or wait on a different installation (e.g. a portable copy).
Var MomentsHandle

!macro WaitForMoments Attempts
  StrCpy $MomentsHandle ""
  StrCpy $R0 0
  ${Do}
    ${IfNot} ${FileExists} "$INSTDIR\momentsngine.exe"
      ${ExitDo}
    ${EndIf}
    ; GENERIC_WRITE, FILE_SHARE_READ | WRITE | DELETE, OPEN_EXISTING.
    ; Windows denies write access to an executable mapped as an image.
    ; No bytes are written. Hold through rename/removal to prevent relaunch.
    System::Call 'kernel32::CreateFileW(w "$INSTDIR\momentsngine.exe", i 0x40000000, i 7, p 0, i 3, i 0, p 0) p.s ?e'
    Pop $R1
    Pop $MomentsHandle
    ${If} $MomentsHandle != -1
      ${ExitDo}
    ${EndIf}
    StrCpy $MomentsHandle ""
    IntOp $R0 $R0 + 1
    ${If} $R1 == 32
    ${AndIf} $R0 < ${Attempts}
      Sleep 100
    ${Else}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(MomentsBusy)" /SD IDCANCEL IDRETRY +3
      SetErrorLevel 2
      Abort
      StrCpy $R0 0
    ${EndIf}
  ${Loop}
!macroend

!macro ReleaseMoments
  ${If} $MomentsHandle != ""
    System::Call 'kernel32::CloseHandle(p $MomentsHandle)'
    StrCpy $MomentsHandle ""
  ${EndIf}
!macroend
