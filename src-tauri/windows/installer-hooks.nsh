; NOVA installer additions (D-028). Tauri's NSIS template creates the "NOVA Browser" Start menu entry; this adds the
; safe-mode entry the Dostosuj drawer points to, and removes it again on uninstall.

!macro NSIS_HOOK_POSTINSTALL
  CreateShortcut "$SMPROGRAMS\NOVA (tryb awaryjny).lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "--safe-mode" "$INSTDIR\${MAINBINARYNAME}.exe" 0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Delete "$SMPROGRAMS\NOVA (tryb awaryjny).lnk"
!macroend
