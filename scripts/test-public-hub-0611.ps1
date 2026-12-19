param([Parameter(Mandatory)][ValidateSet('stable','preview')][string]$Family)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_REF -cne 'refs/heads/qa/public-hub-0611-same-family'){throw 'Only permitted on the isolated hosted runner'}
$old='0.6.10';$new='0.6.11'
$preview=$Family -eq 'preview'
$prefix=if($preview){'Hub-Preview-Setup'}else{'Hub-Setup'}
$oldPin=if($preview){'060a2cdf91668e41697c19442743e0e3b10be340d85f8c81ec86a3f1f1e6c866'}else{'41d0aa1c68434304c2c91885730c306b164773a400b79c057c5722bb480225df'}
$flags=if($preview){'/silent'}else{'/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'}
$familyName=if($preview){'Hub Preview'}else{'Hub'}
$keyName=if($preview){'native.Hub.Preview_is1'}else{'native.Hub_is1'}
$arp='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$native=Join-Path $env:LOCALAPPDATA 'native'
if(Test-Path $native){throw 'Expected empty profile'}
$work=(New-Item -Type Directory -Path (Join-Path $env:RUNNER_TEMP "released-hub-$Family")).FullName
$out=(New-Item -Type Directory 'public-hub-evidence').FullName
$published=Invoke-RestMethod 'https://api.github.com/repos/native-rs/hub/releases/latest' -TimeoutSec 30
if($published.tag_name -cne 'v0.6.11' -or $published.prerelease -or $published.draft -or $published.target_commitish -cne 'bea6d7ce072c550bd8908f8d0e2c212d14f415ab'){throw 'Wrong public release'}
$next="$prefix-$new-x64.exe"
$a=@($published.assets|Where-Object name -ceq $next)
if($a.Count -ne 1 -or $a[0].digest -notmatch '^sha256:[a-f0-9]{64}$' -or $a[0].state -ne 'uploaded'){throw 'Wrong asset'}
$newPin=$a[0].digest.Substring(7); $newBytes=$a[0].size
$fixedPublic=if($preview){'f8d613e7ad086291bb01c732e85c8c16a81a71070408fd17d4048fb6432b5b37'}else{'0ba116c8273eb082ea1cdebb487d9f84528bd2417a8a86d1f354c46f5595b5f0'}
if($newPin -cne $fixedPublic){throw 'Unexpected published digest'}
function Invoke-VerifiedSetup([string]$File,[string]$Pin){
 if((Get-FileHash $File).Hash -ine $Pin){throw 'Unexpected setup payload'}
 $p=Start-Process $File -ArgumentList $flags -PassThru
 try{$null=$p.Handle;if(!$p.WaitForExit(120000) -or $p.ExitCode){throw 'Installer failed'}}finally{$p.Dispose()}
}
$baseline=Join-Path $work "$prefix-$old-x64.exe"
Invoke-WebRequest "https://github.com/native-rs/hub/releases/download/v$old/$prefix-$old-x64.exe" -OutFile $baseline -TimeoutSec 90 -MaximumRetryCount 2
Invoke-VerifiedSetup $baseline $oldPin
$hub=Get-ItemProperty "$arp\$keyName"
$exe=Join-Path $hub.InstallLocation 'Hub.exe'
if($hub.DisplayVersion -ne $old -or !(Test-Path $exe)){throw 'Invalid baseline'}
$oldPe=(Get-FileHash $exe).Hash
$note=Join-Path $hub.InstallLocation 'my-note.txt';[IO.File]::WriteAllText($note,'retain me')
$pref=Join-Path $native 'native.hub\catalog.json'
$null=New-Item -Type Directory -Force (Split-Path $pref)
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}'|Set-Content $pref -Encoding utf8NoBOM
$start=[Environment]::GetFolderPath('Programs')
$shell=New-Object -ComObject WScript.Shell
$link=@(Get-ChildItem $start -Filter "$familyName.lnk" -File -Recurse)
if($link.Count -ne 1 -or $shell.CreateShortcut($link[0].FullName).TargetPath -ne $exe){throw 'Incorrect Start shortcut'}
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
function Press([int]$x,[int]$y){
 $origin=New-Object HubUi+Point
 if ([HubUi]::GetForegroundWindow() -ne $h -or ![HubUi]::ClientToScreen($h,[ref]$origin)){throw 'Lost foreground before click'}
 [void][HubUi]::SetCursorPos($origin.X+$x,$origin.Y+$y);Start-Sleep -Milliseconds 160
 [HubUi]::mouse_event(2,0,0,0,[UIntPtr]::Zero);[HubUi]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
}

Start-Sleep -Milliseconds 800
$shell.SendKeys('^4');Start-Sleep -Milliseconds 300;$shell.SendKeys('{F5}');Start-Sleep -Milliseconds 300;$shell.SendKeys('^f');Start-Sleep -Milliseconds 250;$shell.SendKeys('Hub')
# No other app is installed. Restrict a screenshot-derived pointer event to the line that
# visibly contains both published versions, and never guess a version, package, or dialog.
$until=[DateTime]::UtcNow.AddSeconds(115);$cy=$null
do {
 Start-Sleep -Seconds 3
 Shot '01-f5'
 $file=Join-Path $out '01-f5.png'
 $json=(& powershell.exe -NoProfile -File ./scripts/qa-ocr-words.ps1 $file)|Out-String
 if($LASTEXITCODE){throw 'System OCR unavailable; do not click'}
 $words=@($json|ConvertFrom-Json);$words|ConvertTo-Json -Depth 3|Set-Content (Join-Path $out 'last-ocr.json')
 $before=@($words|Where-Object {$_.text -match '^0[.,]6[.,][1Il][0Oo]$' -and $_.x -gt 480 -and $_.x -lt 860})
 $after=@($words|Where-Object {$_.text -match '^0[.,]6[.,][1Il][1Il]$' -and $_.x -gt 480 -and $_.x -lt 860})
 if($before.Count -eq 1 -and $after.Count -eq 1 -and [Math]::Abs($before[0].y-$after[0].y) -le 8){
  $y=$after[0].y+$after[0].h/2
  $action=@($words|Where-Object {$_.x -gt 820 -and $_.x -lt 965 -and [Math]::Abs(($_.y+$_.h/2)-$y) -le 8})
  if($action.Count -eq 1){$cy=[int]$y;$cx=[int]($action[0].x+$action[0].w/2)}
 }
}until($null -ne $cy -or [DateTime]::UtcNow -gt $until)
if($null -eq $cy){throw 'No unambiguous 0.6.10 → 0.6.11 row and download action visible; no click'}
Press $cx $cy
$updates=Join-Path (Split-Path $pref) 'updates'
$until=[DateTime]::UtcNow.AddSeconds(100);$staged=$null
do {
 Start-Sleep -Milliseconds 750
 $files=@(Get-ChildItem $updates -Filter '*Setup-0.6.11-x64.exe' -Recurse -File -ErrorAction SilentlyContinue)
 if($files.Count -gt 1 -or ($files.Count -eq 1 -and $files[0].Name -cne $next)){throw 'Hub fetched another installer family'}
 if($files.Count -eq 1 -and $files[0].Length -eq $newBytes){try {if((Get-FileHash $files[0].FullName).Hash -ieq $newPin){$staged=$files[0]}}catch [System.IO.IOException]{}}
}until($staged -or [DateTime]::UtcNow -gt $until)
Shot '02-downloaded'
if(!$staged){throw 'No verified same-family installer in the actual Hub update directory'}
# Preserve the bytes downloaded by the app before it cleans its temporary workspace.
$copy=Join-Path $work $next;Copy-Item -LiteralPath $staged.FullName -Destination $copy
if(!$app.CloseMainWindow() -or !$app.WaitForExit(25000)){throw 'Could not close the old Hub normally'}
Invoke-VerifiedSetup $copy $newPin
$now=Get-ItemProperty "$arp\$keyName"
$all=@(Get-ChildItem $arp|Where-Object {$_.PSChildName -in @('native.Hub.Preview_is1','native.Hub_is1')})
if($all.Count -ne 1 -or $now.DisplayVersion -ne $new -or $now.InstallLocation -ne $hub.InstallLocation -or (Get-FileHash $exe).Hash -eq $oldPe -or [IO.File]::ReadAllText($note) -cne 'retain me' -or $shell.CreateShortcut($link[0].FullName).TargetPath -ne $exe){throw 'Installed version, family, note or link changed incorrectly'}
Start-Process $link[0].FullName
$until=[DateTime]::UtcNow.AddSeconds(35)
do{Start-Sleep -Milliseconds 350;$again=@(Get-Process Hub -ErrorAction SilentlyContinue|Where-Object {$_.Path -eq $exe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' -and $_.Responding})}until($again.Count -eq 1 -or [DateTime]::UtcNow -gt $until)
if($again.Count -ne 1){throw 'New Hub did not reopen from original shortcut'}
@{from=$old;to=$new;family=$Family;action='released Hub F5 and row-click downloaded exact same-family EXE; executed that file explicitly';filename=$next;sha256=$newPin;installedPe=(Get-FileHash $exe).Hash}|ConvertTo-Json|Set-Content (Join-Path $out 'result.json')
