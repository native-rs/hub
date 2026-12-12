[Setup]
AppId=native.Hub
AppName=Hub
AppVersion=0.1.0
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
OutputBaseFilename=Hub-Setup-0.1.0-x64
Compression=lzma2
[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
[Files]
Source: "target\release\Hub.exe"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{autoprograms}\native.\Hub"; Filename: "{app}\Hub.exe"
[Run]
Filename: "{app}\Hub.exe"; Parameters: "--native-register"; Flags: runhidden waituntilterminated
Filename: "{app}\Hub.exe"; Description: "Открыть Hub"; Flags: nowait postinstall skipifsilent
