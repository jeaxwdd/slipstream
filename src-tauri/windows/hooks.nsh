!include WinVer.nsh

!macro STOP_WITH TR EN
  ${If} $LANGUAGE = 1055
    MessageBox MB_OK|MB_ICONSTOP "${TR}" /SD IDOK
  ${Else}
    MessageBox MB_OK|MB_ICONSTOP "${EN}" /SD IDOK
  ${EndIf}
  Abort
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${IfNot} ${AtLeastWin10}
    !insertmacro STOP_WITH "Slipstream için Windows 10 veya 11 gerekir." "Slipstream needs Windows 10 or 11."
  ${EndIf}
  ${IfNot} ${RunningX64}
    !insertmacro STOP_WITH "Slipstream için 64 bit Windows gerekir." "Slipstream needs 64-bit Windows."
  ${EndIf}
  ; A running copy saves its recording and lets go of its files, so an update never meets a locked file.
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
    Sleep 2500
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Antivirus programs sometimes remove a file right after it is written.
  ${IfNot} ${FileExists} "$INSTDIR\ffmpeg\ffmpeg.exe"
    ${If} $LANGUAGE = 1055
      MessageBox MB_OK|MB_ICONEXCLAMATION "Kayıt için gereken ffmpeg.exe yerinde değil. Antivirüsün silmiş olabilir. Oradan geri yükle ya da kurulumu yeniden çalıştır. Uygulamanın geri kalanı çalışır." /SD IDOK
    ${Else}
      MessageBox MB_OK|MB_ICONEXCLAMATION "ffmpeg.exe, needed for recording, is missing. Your antivirus may have removed it. Restore it there or run this setup again. The rest of the app works." /SD IDOK
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
    Sleep 2000
    StrCpy $0 "--goodbye"
    ${If} $LANGUAGE = 1055
      ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION "Slipstream'in değiştirdiği Windows ve oyun ayarları eski hâline dönsün mü?" /SD IDYES IDYES`
        StrCpy $0 "--restore"
      ${EndIf}
    ${Else}
      ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION "Put back the Windows and game settings that Slipstream changed?" /SD IDYES IDYES`
        StrCpy $0 "--restore"
      ${EndIf}
    ${EndIf}
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" $0'
  ${EndIf}
!macroend
