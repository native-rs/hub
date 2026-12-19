# Exercise the exact released Hub and its real public package feed on disposable Windows.
param([Parameter(Mandatory)][ValidateSet('Peek','Find','Disk')][string]$Name, [Parameter(Mandatory)][ValidateSet('0.6.10')][string]$HubVersion)
$ErrorActionPreference='Stop'
if (!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or
    $env:GITHUB_REF -cne 'refs/heads/qa/companions-012-standard-hub0610') {throw 'Disposable hosted Windows QA only'}
foreach($v in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN') {
    if([Environment]::GetEnvironmentVariable($v)){throw 'Must run without GitHub API credentials'}
}
$native=Join-Path $env:LOCALAPPDATA 'native'
if (Test-Path $native) {throw 'Expected empty profile'}
$work=(New-Item -Type Directory -Path (Join-Path $env:RUNNER_TEMP 'companion-hub-smoke')).FullName
$out=(New-Item -Type Directory 'public-hub-evidence').FullName
$arpBase='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$appKey="$arpBase\native.$Name.Preview_is1"
$hubKey="$arpBase\native.Hub_is1"
$pins=@{
 Peek=@(7900475,'d35b6a3d3c2e26ce9936fdea87e94523013382f8639ede0bf2bcf4f78682156a',7900739,'b54fca5b5ba1bf9a2646c91d7d4a56906e37a1d6669280a485377708c2d1b316','64cdf1a02c19fbb32f74bb280bbe1d14de9c211c8f156259b67d93c26546dbcb','1242a78a9ffff91a0fde6292ad88567f18b58164808ddc8c69ed0cff37a80232')
 Find=@(7889755,'833b4f47820666200fd21941345a73dc6b52eb10df1a4c87786018669967ba6a',7884600,'13cdadf59c6dd019990254e9e7f9817e26c753a062292851bd18b2af72ca5b4b','7268112b04f0cc4912069f06ce5ad3283255219cbc1a6c9ae6d587ed1be0f0f0','7c64be9b554f01cbb74429f28e89d42732cb93cc0c8003bee8955bb9a9e5b6e7')
 Disk=@(7904001,'de3fa63f43f05ada82c4a110adc230e71adfffcb9c232efdd0c42732ce64bf38',7897699,'efcf8123a64029f65d3c8cc9f34d51d4f299f5a659422dedb729361b9bdd03ea','6e0b2c169d3979892cf1c25ac6417adab7b2f39f1bfd6d809c47fe00f3602600','a03974698d36170403cbfd71acfaa83b4c69e2d5353e898fb1f4037db828d933')
}[$Name]
$oldBytes,$oldSha,$newBytes,$newSha,$peSha,$oldPe=$pins
$full=Invoke-RestMethod 'https://api.github.com/repos/native-rs/path/releases/latest' -TimeoutSec 30
$release=Invoke-RestMethod 'https://api.github.com/repos/native-rs/path/releases/tags/light-v0.3.7' -TimeoutSec 30
if ($full.tag_name -cne 'v0.3.74' -or $full.target_commitish -cne '9f389781e186d81f025f1f253774b61d07129f8b' -or $full.prerelease -or $full.draft -or $release.tag_name -cne 'light-v0.3.7' -or $release.target_commitish -cne '44b7f81e43a5779762a3c9739a99418d59c27902' -or $release.prerelease -or $release.draft){throw 'Wrong public release state'}
$candidate="$Name-Preview-Setup-0.1.2-x64.exe"
$m=@($release.assets|Where-Object name -ceq $candidate)
if($m.Count -ne 1 -or $m[0].digest -cne "sha256:$newSha" -or $m[0].size -ne $newBytes -or $m[0].state -ne 'uploaded'){throw 'Published installer mismatch'}
function Setup([string]$Repo,[string]$Tag,[string]$Asset,[long]$Length,[string]$Hash,[string]$Flags){
 $file=Join-Path $work $Asset
 Invoke-WebRequest "https://github.com/native-rs/$Repo/releases/download/$Tag/$Asset" -OutFile $file -TimeoutSec 120 -MaximumRetryCount 2
 if ((Get-Item $file).Length -ne $Length -or (Get-FileHash $file).Hash -ine $Hash) {throw "Wrong public baseline: $Asset"}
 $p=Start-Process $file -ArgumentList $Flags -PassThru
 try {$null=$p.Handle;if (!$p.WaitForExit(90000) -or $p.ExitCode -ne 0){throw "Setup failed: $Asset"}}finally{$p.Dispose()}
}
$hubBytes,$hubPin=@(7165251,'41d0aa1c68434304c2c91885730c306b164773a400b79c057c5722bb480225df')
Setup 'hub' "v$HubVersion" "Hub-Setup-$HubVersion-x64.exe" $hubBytes $hubPin '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
Setup 'path' 'light-v0.3.6' "$Name-Preview-Setup-0.1.1-x64.exe" $oldBytes $oldSha '/silent'
$base=Get-ItemProperty $appKey
$hub=Get-ItemProperty $hubKey
$exe=Join-Path $hub.InstallLocation 'Hub.exe'
$appExe=Join-Path $base.InstallLocation "$Name.exe"
if ($base.DisplayVersion -ne '0.1.1' -or $hub.DisplayVersion -ne $HubVersion -or (Get-FileHash $appExe).Hash -ine $oldPe){throw 'Wrong public baseline'}
$note=Join-Path $base.InstallLocation 'user-file.txt'
[IO.File]::WriteAllText($note,'retain me')
$pref=Join-Path $native 'native.hub\catalog.json'
$null=New-Item -Type Directory -Force (Split-Path $pref)
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content $pref -Encoding utf8NoBOM
$start=[Environment]::GetFolderPath('Programs')
$shell=New-Object -ComObject WScript.Shell
$link=@(Get-ChildItem $start -Filter 'Hub.lnk' -File -Recurse)
if ($link.Count -ne 1 -or $shell.CreateShortcut($link[0].FullName).TargetPath -ne $exe) {throw 'Start menu registration mismatch'}
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class HubUi {
  [StructLayout(LayoutKind.Sequential)] public struct Point {public int X; public int Y;}
  [StructLayout(LayoutKind.Sequential)] public struct Rect {public int Left; public int Top; public int Right; public int Bottom;}
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd,int cmd);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint x,uint y,uint data,UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point p);
}
'@
[void][HubUi]::SetProcessDPIAware()

Start-Process $link[0].FullName
$end=[DateTime]::UtcNow.AddSeconds(35)
do {Start-Sleep -Milliseconds 400; $app=Get-Process Hub -ErrorAction SilentlyContinue|Where-Object {$_.Path -eq $exe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub'}}until($app -or [DateTime]::UtcNow -gt $end)
if (!$app) {throw 'Released Hub did not open'}
$h=$app.MainWindowHandle
[void][HubUi]::ShowWindow($h,3); [void]$shell.AppActivate($app.Id); [void][HubUi]::SetForegroundWindow($h)
function Frame {
 $r=New-Object HubUi+Rect; $origin=New-Object HubUi+Point
 if (![HubUi]::GetClientRect($h,[ref]$r) -or ![HubUi]::ClientToScreen($h,[ref]$origin) -or
     $r.Right -ne 1024 -or $r.Bottom -ne 720 -or [HubUi]::GetForegroundWindow() -ne $h){throw 'Unrecognised Hub desktop / client; not clicking'}
 $b=[Drawing.Bitmap]::new($r.Right,$r.Bottom); $g=[Drawing.Graphics]::FromImage($b)
 try {$g.CopyFromScreen($origin.X,$origin.Y,0,0,$b.Size)} finally {$g.Dispose()}
 return $b
}
function Shot([string]$n){$b=Frame;try{$b.Save((Join-Path $out "$n.png"),[Drawing.Imaging.ImageFormat]::Png)}finally{$b.Dispose()}}
# Find the single filled primary command in the Updates heading, only after it becomes enabled;
# excludes title bar, toolbar and product rows. Do not guess on an unknown layout.
function Batch($b) {
 $ys=@()
 for ($y=86;$y -le 178;$y+=2){
    $hits=0
    for ($x=875;$x -le 985;$x+=2){$p=$b.GetPixel($x,$y);if ([Math]::Abs($p.R-46) -le 3 -and [Math]::Abs($p.G-46) -le 3 -and [Math]::Abs($p.B-48) -le 4){$hits++}}
    if ($hits -ge 29){$ys+= $y}
 }
 if ($ys.Count -lt 7 -or $ys[-1]-$ys[0] -gt 38){return $null}
 return [int](($ys[0]+$ys[-1])/2)
}
function Press([int]$x,[int]$y){
 $origin=New-Object HubUi+Point
 if ([HubUi]::GetForegroundWindow() -ne $h -or ![HubUi]::ClientToScreen($h,[ref]$origin)){throw 'Lost foreground before click'}
 [void][HubUi]::SetCursorPos($origin.X+$x,$origin.Y+$y);Start-Sleep -Milliseconds 160
 [HubUi]::mouse_event(2,0,0,0,[UIntPtr]::Zero);[HubUi]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
}
Start-Sleep -Milliseconds 800
$shell.SendKeys('^4');Start-Sleep -Milliseconds 600;Shot '00-updates';$shell.SendKeys('{F5}')
$end=[DateTime]::UtcNow.AddSeconds(140); $y0=$null
do {Start-Sleep -Milliseconds 500;$b=Frame;try{$y0=Batch $b}finally{$b.Dispose()}}until($null -ne $y0 -or [DateTime]::UtcNow -gt $end)
Shot '01-checked-public-feed'
if ($null -eq $y0){throw 'No enabled batch button; see released Hub screenshot'}
Press 938 $y0;Start-Sleep -Milliseconds 750;Shot '02-confirm'
if ([HubUi]::GetForegroundWindow() -ne $h){throw 'Cannot confirm unknown dialog'}
$shell.SendKeys('{ENTER}')
$end=[DateTime]::UtcNow.AddSeconds(180)
do {
 Start-Sleep -Milliseconds 250
 $now=Get-ItemProperty $appKey -ErrorAction SilentlyContinue
}until(($now -and $now.DisplayVersion -eq '0.1.2') -or [DateTime]::UtcNow -gt $end)
Shot '03-after-update'
if (!$now -or $now.DisplayVersion -ne '0.1.2' -or $now.InstallLocation -ne $base.InstallLocation -or
    !(Test-Path $appExe) -or (Get-FileHash $appExe).Hash -ine $peSha -or [IO.File]::ReadAllText($note) -cne 'retain me') {throw 'Hub did not deliver the expected PE and preserve the original installation'}
$entries=@(Get-ChildItem $arpBase|Where-Object { $_.GetValue('InstallLocation') -eq $now.InstallLocation })
if($entries.Count -ne 1 -or $entries[0].PSChildName -ne "native.$Name.Preview_is1"){throw 'Side by side registration'}
Start-Sleep -Seconds 2;$shell.SendKeys('{F5}');Start-Sleep -Seconds 45;Shot '04-check-again'
$b=Frame;try {if ($null -ne (Batch $b)){throw 'Installer offered again despite successful update'}} finally {$b.Dispose()}
@{hub=$HubVersion; component=$Name; from='0.1.1'; to=$now.DisplayVersion; installerSha256=$newSha; installedPeSha256=$peSha; platform=[Environment]::OSVersion.VersionString}|ConvertTo-Json|Set-Content (Join-Path $out 'result.json')
