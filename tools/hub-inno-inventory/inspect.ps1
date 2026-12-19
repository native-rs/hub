param([Parameter(Mandatory)][ValidateSet("default","custom","update")][string]$Case)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_REF -cne 'refs/heads/qa/inno-receipt-inventory'){
  throw 'This read-only inspection uses exclusively the three isolated official hosted fixtures'
}
$base=Join-Path $env:LOCALAPPDATA 'Programs/native/Hub'
$sandbox=Join-Path $env:RUNNER_TEMP 'native-hub-inventory'
if($Case -ne 'default'){$base=Join-Path $sandbox 'папка установки Hub'}
$reg='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Hub_is1'
$previewReg='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Hub.Preview_is1'
$marker=Join-Path $env:LOCALAPPDATA 'native/components/native.hub.path'
if((Test-Path $base) -or (Test-Path $reg) -or (Test-Path $previewReg) -or (Test-Path $marker)){throw 'Non-empty fixture'}
$sha=@{'0.6.8'='bdc86681c65cad06e4aa63e10079724d6a1c5b349a7bd06a7a3696a40c8902d2';'0.6.9'='ff6fe9aa8d5547e2123a51cf2fc5b5ea7911c1ac18cfc611c4bbba1f6acec8f1'}
function Install-Official([string]$version,[bool]$explicitDir) {
  $name="Hub-Setup-$version-x64.exe"
  $p=Join-Path $env:RUNNER_TEMP $name
  Invoke-WebRequest -Uri "https://github.com/native-rs/hub/releases/download/v$version/$name" -OutFile $p -MaximumRetryCount 2 -TimeoutSec 120
  if((Get-FileHash $p).Hash -ine $sha[$version]){throw 'Wrong public installer'}
  $argsFixed='/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
  if($explicitDir){$argsFixed += (' /DIR="{0}"' -f $base)}
  $child=Start-Process $p -ArgumentList $argsFixed -PassThru
  try{$null=$child.Handle;if(!$child.WaitForExit(90000) -or $child.ExitCode){throw 'Official fixture failed'}}finally{$child.Dispose()}
}
# WScript may legally return the 8.3 spelling for a non-ASCII shortcut target.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
[ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IShellLinkWInventory {
    [PreserveSig] int GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder name, int capacity, IntPtr findData, uint flags);
}
public static class HubLongPath {
  public static string ReadLinkTarget(string file) {
    var cls = Type.GetTypeFromCLSID(new Guid("00021401-0000-0000-C000-000000000046"), true);
    var link = Activator.CreateInstance(cls);
    try {
      ((System.Runtime.InteropServices.ComTypes.IPersistFile)link).Load(file, 0);
      var dst = new StringBuilder(32768);
      var hr = ((IShellLinkWInventory)link).GetPath(dst, dst.Capacity, IntPtr.Zero, 0);
      if (hr != 0) throw new InvalidOperationException("IShellLinkW::GetPath: " + hr);
      return dst.ToString();
    } finally { Marshal.FinalReleaseComObject(link); }
  }
  [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
  public static extern uint GetLongPathNameW(string src, StringBuilder dst, uint n);
}
'@
function Local-LongName([string]$path){
  if(!$path -or $path -notmatch '^[A-Za-z]:\\'){return $null}
  $sb=[Text.StringBuilder]::new(32768)
  $n=[HubLongPath]::GetLongPathNameW($path,$sb,$sb.Capacity)
  if(!$n -or $n -ge $sb.Capacity){return $null}
  $sb.ToString()
}
function Snapshot([string]$version) {
  $regItem=Get-Item $reg
  $a=Get-ItemProperty $reg
  if($a.DisplayVersion -cne $version -or (!(Test-Path $base -PathType Container)) -or (Test-Path $previewReg)){throw 'Wrong identity/version/second family'}
  if(([IO.Path]::TrimEndingDirectorySeparator($a.InstallLocation) -ine $base) -or ([IO.File]::ReadAllText($marker) -ine (Join-Path $base 'Hub.exe'))){throw 'Wrong root or registration'}
  $regNames=@('DisplayName','DisplayVersion','Publisher','InstallLocation','DisplayIcon','UninstallString','QuietUninstallString','Inno Setup: App Path','Inno Setup: Setup Version','Inno Setup: Language')
  $fields=[ordered]@{}
  foreach($n in $regNames){if ($regItem.GetValueNames() -contains $n){$fields[$n]=@{type=$regItem.GetValueKind($n).ToString();value=$regItem.GetValue($n)}}}
  $files=@(Get-ChildItem -LiteralPath $base -File | Sort-Object Name | ForEach-Object {[ordered]@{name=$_.Name;bytes=$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()}})
  $names=@($files.name)
  foreach($n in @('Hub.exe','unins000.exe','unins000.dat','gpui-apache.txt')){if(!($names -contains $n)){throw "Missing Inno product record: $n"}}
  $start=[Environment]::GetFolderPath('Programs')
  $links=@(Get-ChildItem -LiteralPath $start -Filter 'Hub.lnk' -File -Recurse)
  $shell=New-Object -ComObject WScript.Shell
  $targets=@($links | ForEach-Object{$shell.CreateShortcut($_.FullName).TargetPath})
  Write-Host ('Link inventory: paths={0}; targets={1}; expected={2}' -f ($links.FullName -join ';'),($targets -join ';'),(Join-Path $base 'Hub.exe'))
  $wide=if($links.Count -eq 1){[HubLongPath]::ReadLinkTarget($links[0].FullName)}
  $resolved=if($wide){Local-LongName $wide}
  Write-Host "IShellLinkW raw/long: $wide => $resolved"
  if($links.Count -ne 1 -or !$resolved -or $resolved -ine (Local-LongName (Join-Path $base 'Hub.exe'))){throw 'Missing unique official shortcut to expected installed executable'}
  [ordered]@{case=$Case;version=$version;installer=$sha[$version];root=$base;registry=$fields;files=$files;shortcut=$links[0].FullName;wscript_target=$targets[0];target=$wide;resolved_target=$resolved;marker=[IO.File]::ReadAllText($marker)}
}
$snap=@()
if($Case -eq 'update'){
  Install-Official '0.6.8' $true
  $snap+=Snapshot '0.6.8'
  $note=Join-Path $base 'user-note.txt'
  [IO.File]::WriteAllText($note,'retain this note')
  Install-Official '0.6.9' $false
  if([IO.File]::ReadAllText($note) -cne 'retain this note'){throw 'Unrelated data lost'}
}else{Install-Official '0.6.9' ($Case -eq 'custom')}
$snap+=Snapshot '0.6.9'
$snap|ConvertTo-Json -Depth 9 -AsArray|Set-Content "$env:RUNNER_TEMP/inno-receipts.json"
Get-Content "$env:RUNNER_TEMP/inno-receipts.json" -Raw
# Intentionally no migration, unregister, deletion, or uninstaller launch here.
