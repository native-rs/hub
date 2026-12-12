Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "x64.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\native.${APP}.Preview_is1"
Name "${APP} Preview ${VER}"
Caption "native. / ${APP}"
OutFile "..\dist\packages\${APP}-Preview-Setup-${VER}-x64.exe"
!ifdef EXT
InstallDir "$LOCALAPPDATA\Programs\native\apps\${EXT}"
!else
InstallDir "$LOCALAPPDATA\Programs\native\${APP} Preview"
!endif
!define MUI_ICON "${SRC}\app.ico"
!define MUI_UNICON "${SRC}\app.ico"
!define MUI_WELCOMEPAGE_TITLE "native. ${APP}"
!ifdef WEB
!define EXTRA "Для работы нужен Microsoft Edge WebView2 Runtime."
!else
!define EXTRA ""
!endif
!define MUI_WELCOMEPAGE_TEXT "${SUMMARY}$\r$\n$\r$\nЗакрой приложение и его значок в трее перед установкой. Preview использует настройки текущего пользователя и подключается к другим приложениям native. $\r$\n$\r$\n${EXTRA}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Открыть ${APP}"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"
Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Нужна 64-разрядная версия Windows 11."
    Abort
  ${EndIf}
FunctionEnd
Section
  SetRegView 64
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "${SRC}\${EXE}"
!ifdef WEB
  File "${SRC}\WebView2Loader.dll"
!endif
!ifdef VIDEO
  File "${SRC}\ffmpeg.exe"
  File "${SRC}\FFmpeg-sources.zip"
  File "${SRC}\Readme.txt"
!endif
!ifdef EXT
  File "${SRC}\gpui-apache.txt"
  File "${SRC}\rustyfiles.txt"
  File "${SRC}\THIRD_PARTY_NOTICES.md"
  File "${SRC}\native.json"
!else
  ClearErrors
  ExecWait '"$INSTDIR\${EXE}" --native-register' $0
  IfErrors failed
  StrCmp $0 0 ok
  failed:
    MessageBox MB_OK|MB_ICONSTOP "Не удалось подключить ${APP}. Закрой приложение и повтори установку."
    Abort
  ok:
!endif
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${ARP}" "DisplayName" "${APP} Preview"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VER}"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${ARP}" "Publisher" "native."
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  CreateDirectory "$SMPROGRAMS\native."
  CreateShortcut "$SMPROGRAMS\native.\${APP} Preview.lnk" "$INSTDIR\${EXE}"
SectionEnd
Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\${EXE}"
  IfErrors 0 +3
  MessageBox MB_OK|MB_ICONSTOP "Закрой ${APP} и повтори удаление."
  Abort
!ifdef EXT
  Delete "$INSTDIR\native.json"
  Delete "$INSTDIR\gpui-apache.txt"
  Delete "$INSTDIR\rustyfiles.txt"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
!endif
!ifdef WEB
  Delete "$INSTDIR\WebView2Loader.dll"
!endif
!ifdef VIDEO
  Delete "$INSTDIR\ffmpeg.exe"
  Delete "$INSTDIR\FFmpeg-sources.zip"
  Delete "$INSTDIR\Readme.txt"
!endif
  Delete "$SMPROGRAMS\native.\${APP} Preview.lnk"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${ARP}"
SectionEnd
