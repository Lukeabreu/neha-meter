; The capture driver stays loaded after the meter exits, until its service is stopped or
; Windows restarts, and Windows refuses to overwrite or delete the file of a loaded driver.
!macro NehaStopCaptureDriver
  ; An update starts the installer just before the meter exits, so the driver may still
  ; have an open handle for a moment: retry for up to ten seconds.
  StrCpy $R1 0
  neha_driver_stop_loop:
    nsExec::Exec '"$SYSDIR\sc.exe" stop WinDivert'
    Pop $R0
    ; 1060: the service does not exist, 1062: it is not running, 5: no administrator rights.
    StrCmp $R0 "1060" neha_driver_stop_done
    StrCmp $R0 "1062" neha_driver_stop_done
    StrCmp $R0 "5" neha_driver_stop_done
    IntOp $R1 $R1 + 1
    IntCmp $R1 20 neha_driver_stop_done
    Sleep 500
    Goto neha_driver_stop_loop
  neha_driver_stop_done:
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro NehaStopCaptureDriver
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro NehaStopCaptureDriver
!macroend
