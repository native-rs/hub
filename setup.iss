[Setup]
AppId=native.Hub
AppName=Hub
AppVersion=0.6.4
AppPublisher=native.
DefaultDirName={localappdata}\Programs\native\Hub
DefaultGroupName=native.
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
WizardStyle=modern
SetupIconFile=assets\mark.ico
UninstallDisplayIcon={app}\Hub.exe
OutputDir=dist
OutputBaseFilename=Hub-Setup-0.6.4-x64
Compression=lzma2
[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
[Files]
Source: "vendor\native-ui\src\gpui_kit\INPUT-LICENSE"; DestDir: "{app}"; DestName: "gpui-apache.txt"; Flags: ignoreversion
Source: "target\release\Hub.exe"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{autoprograms}\native.\Hub"; Filename: "{app}\Hub.exe"
[UninstallRun]
Filename: "{app}\Hub.exe"; Parameters: "--native-remove-startup"; Flags: runhidden waituntilterminated; RunOnceId: "HubRemoveStartup"
[Run]
Filename: "{app}\Hub.exe"; Parameters: "--native-register"; Flags: runhidden waituntilterminated
Filename: "{app}\Hub.exe"; Description: "Открыть Hub"; Flags: nowait postinstall skipifsilent
