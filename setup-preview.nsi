Unicode true
!ifndef PREVIEW_VERSION
!define PREVIEW_VERSION "0.6.3"
!endif
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
SetCompressorDictSize 112
!include "MUI2.nsh"
!include "x64.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Hub.Preview_is1"
!ifndef PROGRAM
!define PROGRAM "target\x86_64-pc-windows-gnu\release"
!endif
Name "Hub Preview ${PREVIEW_VERSION}"
Caption "native. / Hub"
OutFile "dist\Hub-Preview-Setup-${PREVIEW_VERSION}-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\native\Hub Preview"
!define MUI_ICON "assets\mark.ico"
!define MUI_UNICON "assets\mark.ico"
!define MUI_WELCOMEPAGE_TITLE "native. Hub"
!define MUI_WELCOMEPAGE_TEXT "Каталог приложений для Windows 11.$\r$\n$\r$\nУстановится только Hub. Нужные приложения выбери в каталоге после запуска: Hub загрузит актуальный выпуск каждого с GitHub.$\r$\n$\r$\nЗакрой предыдущую версию Hub."
!define MUI_FINISHPAGE_RUN "$INSTDIR\Hub.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Открыть Hub"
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
  File "${PROGRAM}\Hub.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  File /oname=gpui-apache.txt "vendor\native-desktop\LICENSE"
  ; Earlier previews carried a bundle of installers.
  Delete "$INSTDIR\packages\*-Setup-*.exe"
  Delete "$INSTDIR\packages\SrezSetup-*.exe"
  RMDir "$INSTDIR\packages"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${ARP}" "DisplayName" "Hub Preview"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${PREVIEW_VERSION}"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\Hub.exe"
  WriteRegStr HKCU "${ARP}" "Publisher" "native."
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  CreateDirectory "$SMPROGRAMS\native."
  CreateShortcut "$SMPROGRAMS\native.\Hub Preview.lnk" "$INSTDIR\Hub.exe"
  ClearErrors
  ExecWait '"$INSTDIR\Hub.exe" --native-register' $0
  IfErrors failed
  StrCmp $0 0 ok
  failed:
    MessageBox MB_OK|MB_ICONSTOP "Не удалось зарегистрировать Hub."
    Abort
  ok:
SectionEnd
Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  ExecWait '"$INSTDIR\Hub.exe" --native-remove-startup'
  ClearErrors
  Delete "$INSTDIR\Hub.exe"
  IfErrors 0 +3
  MessageBox MB_OK|MB_ICONSTOP "Закрой Hub и повтори удаление."
  Abort
  Delete "$SMPROGRAMS\native.\Hub Preview.lnk"
  Delete "$INSTDIR\packages\*-Setup-*.exe"
  Delete "$INSTDIR\packages\SrezSetup-*.exe"
  RMDir "$INSTDIR\packages"
  Delete "$INSTDIR\gpui-apache.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${ARP}"
SectionEnd
