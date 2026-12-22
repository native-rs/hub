[Setup]
AppId=native.Hub
AppName=Hub
AppVersion=0.6.15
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
OutputBaseFilename=Hub-Setup-0.6.15-x64
Compression=lzma2
; A silent update must never terminate a different process to release a file.
CloseApplications=no
RestartApplications=no
[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
[Files]
Source: "assets\licenses\gpui-input-LICENSE"; DestDir: "{app}"; DestName: "gpui-apache.txt"; Flags: ignoreversion
Source: "assets\licenses\Inter-OFL.txt"; DestDir: "{app}"; DestName: "Inter-LICENSE.txt"; Flags: ignoreversion
Source: "target\release\Hub.exe"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{autoprograms}\native.\Hub"; Filename: "{app}\Hub.exe"
[UninstallRun]
Filename: "{app}\Hub.exe"; Parameters: "--native-remove-startup"; Flags: runhidden waituntilterminated; RunOnceId: "HubRemoveStartup"
[Run]
Filename: "{app}\Hub.exe"; Parameters: "--native-register"; Flags: runhidden waituntilterminated
Filename: "{app}\Hub.exe"; Description: "Открыть Hub"; Flags: nowait postinstall skipifsilent

[Code]
const
  { Delphi TFileStream: open existing for R/W, permit concurrent access.
    The probe neither creates/truncates the file nor writes any bytes. }
  OpenExistingReadWriteShared = $0042;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  PayloadPath: String;
  Existing: TFileStream;
begin
  Result := '';
  PayloadPath := ExpandConstant('{app}\Hub.exe');
  if not FileExists(PayloadPath) then Exit;
  try
    Existing := TFileStream.Create(PayloadPath, OpenExistingReadWriteShared);
    Existing.Free;
  except
    Log('Hub update refused before writes: existing executable unavailable');
    Result := 'Установщик не может заменить Hub.exe. Закройте Hub и повторите обновление.';
  end;
end;
