Unicode true
!ifndef PREVIEW_VERSION
!define PREVIEW_VERSION "0.6.2"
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
!define MUI_WELCOMEPAGE_TEXT "Каталог приложений для Windows 11.$\r$\n$\r$\nУстановится только Hub. В комплекте есть девять мастеров установки. Выбери нужные приложения в каталоге после запуска.$\r$\n$\r$\nЗакрой предыдущую версию Hub."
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
  SetOutPath "$INSTDIR\packages"
  Delete "$INSTDIR\packages\Flow-Preview-Setup-0.2.1-x64.exe"
  Delete "$INSTDIR\packages\Path-Preview-Setup-0.3.1-x64.exe"
  Delete "$INSTDIR\packages\Flow-Preview-Setup-0.2.2-x64.exe"
  Delete "$INSTDIR\packages\Run-Setup-0.1.0-x64.exe"
  Delete "$INSTDIR\packages\SrezSetup-0.1.14-x64.exe"
  Delete "$INSTDIR\packages\Clip-Setup-0.7.0.exe"
  Delete "$INSTDIR\packages\Pack-Setup-0.1.2-x64.exe"
  Delete "$INSTDIR\packages\Run-Preview-Setup-0.1.0-x64.exe"
  Delete "$INSTDIR\packages\Flow-Preview-Setup-0.2.3-x64.exe"
  Delete "$INSTDIR\packages\Clip-Preview-Setup-0.7.0-x64.exe"
  Delete "$INSTDIR\packages\Srez-Preview-Setup-0.1.14-x64.exe"
  Delete "$INSTDIR\packages\Pack-Preview-Setup-0.1.2-x64.exe"
  Delete "$INSTDIR\packages\Path-Preview-Setup-0.3.2-x64.exe"
  Delete "$INSTDIR\packages\Clip-Preview-Setup-0.7.1-x64.exe"
  Delete "$INSTDIR\packages\Srez-Preview-Setup-0.1.15-x64.exe"
  Delete "$INSTDIR\packages\Pack-Preview-Setup-0.1.3-x64.exe"
  Delete "$INSTDIR\packages\Path-Preview-Setup-0.3.3-x64.exe"
  Delete "$INSTDIR\packages\Run-Preview-Setup-0.1.1-x64.exe"
  Delete "$INSTDIR\packages\Clip-Preview-Setup-0.8.0-x64.exe"
  Delete "$INSTDIR\packages\Run-Preview-Setup-0.1.2-x64.exe"
  Delete "$INSTDIR\packages\Flow-Preview-Setup-0.2.4-x64.exe"
  Delete "$INSTDIR\packages\Pack-Preview-Setup-0.2.0-x64.exe"
  Delete "$INSTDIR\packages\Path-Preview-Setup-0.3.4-x64.exe"
  File "dist\packages\Path-Preview-Setup-0.3.5-x64.exe"
  File "dist\packages\Flow-Preview-Setup-0.3.0-x64.exe"
  File "dist\packages\Run-Preview-Setup-0.2.0-x64.exe"
  File "dist\packages\Srez-Preview-Setup-0.1.16-x64.exe"
  Delete "$INSTDIR\packages\Clip-Preview-Setup-0.9.0-x64.exe"
  File "dist\packages\Clip-Preview-Setup-0.9.1-x64.exe"
  File "dist\packages\Pack-Preview-Setup-0.3.0-x64.exe"
  File "dist\packages\Peek-Preview-Setup-0.1.0-x64.exe"
  File "dist\packages\Find-Preview-Setup-0.1.0-x64.exe"
  File "dist\packages\Disk-Preview-Setup-0.1.0-x64.exe"
  SetOutPath "$INSTDIR"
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
  Delete "$INSTDIR\packages\Path-Preview-Setup-0.3.5-x64.exe"
  Delete "$INSTDIR\packages\Flow-Preview-Setup-0.3.0-x64.exe"
  Delete "$INSTDIR\packages\Peek-Preview-Setup-0.1.0-x64.exe"
  Delete "$INSTDIR\packages\Find-Preview-Setup-0.1.0-x64.exe"
  Delete "$INSTDIR\packages\Disk-Preview-Setup-0.1.0-x64.exe"
  Delete "$INSTDIR\packages\Run-Preview-Setup-0.2.0-x64.exe"
  Delete "$INSTDIR\packages\Srez-Preview-Setup-0.1.16-x64.exe"
  Delete "$INSTDIR\packages\Clip-Preview-Setup-0.9.1-x64.exe"
  Delete "$INSTDIR\packages\Pack-Preview-Setup-0.3.0-x64.exe"
  RMDir "$INSTDIR\packages"
  Delete "$INSTDIR\gpui-apache.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${ARP}"
SectionEnd
