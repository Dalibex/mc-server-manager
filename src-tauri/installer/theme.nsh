; The look of the installer for Windows: the colors of the app in the first and last pages and in the
; header. Windows paints the rest. Without classic controls, the boxes to tick would keep a black text.
!define MUI_BGCOLOR "1D1B26"
!define MUI_TEXTCOLOR "F0EFF4"
!define MUI_FORCECLASSICCONTROLS
!define MUI_HEADERIMAGE_RIGHT

; The usual one asks to close every program, and this app does not need it
!define MUI_WELCOMEPAGE_TEXT "$(welcome)"
