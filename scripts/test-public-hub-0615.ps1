param([Parameter(Mandatory)][ValidateSet('stable','preview')][string]$Family,[Parameter(Mandatory)][ValidateSet('0.6.13','0.6.14')][string]$OldVersion,
      [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$SourceCommit,
      [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$SetupSha256,
      [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$HubPeSha256)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_REF -cne 'refs/heads/main' -or $env:GITHUB_EVENT_NAME -cne 'push' -or $env:GITHUB_SHA -cne $SourceCommit){throw 'Only permitted on the isolated hosted runner'}
$old=$OldVersion;$new='0.6.15'
foreach($token in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN'){if([Environment]::GetEnvironmentVariable($token)){throw 'Must test the public client without credentials'}}
$preview=$Family -eq 'preview'
$prefix=if($preview){'Hub-Preview-Setup'}else{'Hub-Setup'}
$oldPin=switch ($old){
 '0.6.13' {if($preview){'4d58590f57018890547f83add4a5d7757c7503eeda8e15b9bebab3863e0b338d'}else{'5314850259431162a42e3fb07b6c4b4890f0005532061ecf609fea65705f80bc'}}
 '0.6.14' {if($preview){'01dee599c9be444cb123a059c203911a57dd69be659e4c7e9a59f521572b7c55'}else{'c68feae343dc6d381279f12a2d7200580669a47f94325c2743d0ca117d7014e2'}}
}
$flags=if($preview){'/silent'}else{'/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'}
$familyName=if($preview){'Hub Preview'}else{'Hub'}
$keyName=if($preview){'native.Hub.Preview_is1'}else{'native.Hub_is1'}
$arp='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$native=Join-Path $env:LOCALAPPDATA 'native'
if(Test-Path $native){throw 'Expected empty profile'}
$work=(New-Item -Type Directory -Path (Join-Path $env:RUNNER_TEMP "released-hub-$Family")).FullName
$out=(New-Item -Type Directory 'public-hub-evidence').FullName
$published=Invoke-RestMethod 'https://api.github.com/repos/native-rs/hub/releases/latest' -TimeoutSec 30
if($published.tag_name -cne "v$new" -or $published.prerelease -or $published.draft -or $published.target_commitish -cne $SourceCommit){throw 'Wrong public release'}
$next="$prefix-$new-x64.exe"
$a=@($published.assets|Where-Object name -ceq $next)
if($a.Count -ne 1 -or $a[0].digest -notmatch '^sha256:[a-f0-9]{64}$' -or $a[0].state -ne 'uploaded'){throw 'Wrong asset'}
$newPin=$a[0].digest.Substring(7); $newBytes=$a[0].size
if($newPin -ine $SetupSha256){throw 'Unexpected published digest'}
$side=@($published.assets|Where-Object name -ceq "$next.sha256")
if($side.Count -ne 1 -or $side[0].state -ne 'uploaded'){throw 'Missing official checksum'}
$sidefile=Join-Path $work "$next.sha256"
Invoke-WebRequest "https://github.com/native-rs/hub/releases/download/v$new/$next.sha256" -OutFile $sidefile -TimeoutSec 60
$line=[IO.File]::ReadAllText($sidefile).Trim()
if($line -notmatch '^([a-fA-F0-9]{64})\s+\*?([^\/\\]+)$' -or $Matches[1] -ine $newPin -or $Matches[2] -cne $next){throw 'Official published sidecar does not identify this file'}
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
 $oldExpression=if($old -eq '0.6.13'){'^0[.,]6[.,][1Il]3$'}else{'^0[.,]6[.,][1Il]4$'}
 $before=@($words|Where-Object {$_.text -match $oldExpression -and $_.x -gt 480 -and $_.x -lt 860})
 $after=@($words|Where-Object {$_.text -match '^0[.,]6[.,][1Il]5$' -and $_.x -gt 480 -and $_.x -lt 860})
 if($before.Count -eq 1 -and $after.Count -eq 1 -and [Math]::Abs($before[0].y-$after[0].y) -le 8){
  $y=$after[0].y+$after[0].h/2
  $action=@($words|Where-Object {$_.x -gt 820 -and $_.x -lt 965 -and [Math]::Abs(($_.y+$_.h/2)-$y) -le 8})
  if($action.Count -eq 1){$cy=[int]$y;$cx=[int]($action[0].x+$action[0].w/2)}
 }
}until($null -ne $cy -or [DateTime]::UtcNow -gt $until)
if($null -eq $cy){throw 'No unambiguous historical → 0.6.15 row and download action visible; no click'}
Press $cx $cy
$updates=Join-Path (Split-Path $pref) 'updates'
$until=[DateTime]::UtcNow.AddSeconds(100);$staged=$null
do {
 Start-Sleep -Milliseconds 750
 $files=@(Get-ChildItem $updates -Filter "*Setup-$new-x64.exe" -Recurse -File -ErrorAction SilentlyContinue)
 if($files.Count -gt 1 -or ($files.Count -eq 1 -and $files[0].Name -cne $next)){throw 'Hub fetched another installer family'}
 if($files.Count -eq 1 -and $files[0].Length -eq $newBytes){try {if((Get-FileHash $files[0].FullName).Hash -ieq $newPin){$staged=$files[0]}}catch [System.IO.IOException]{}}
}until($staged -or [DateTime]::UtcNow -gt $until)
Shot '02-downloaded'
if(!$staged){throw 'No verified same-family installer in the actual Hub update directory'}
$origin=[HubUi+Point]::new()
if(![HubUi]::ClientToScreen($h,[ref]$origin) -or [HubUi]::GetForegroundWindow() -ne $h){throw 'Lost Hub before verifying row'}
[void][HubUi]::SetCursorPos($origin.X+38,$origin.Y+32)
# Let the released Hub request precisely its own graphical installer. The QA never invokes that file.
Start-Sleep -Milliseconds 900
$btn=$null; $until=[DateTime]::UtcNow.AddSeconds(12)
do{
 $b=Frame
 try{
  # The staged primary button is dark; pin its center to the same verified Hub row.
  foreach($yy in @(([int]$cy-9),([int]$cy-8),([int]$cy+8))){$n=0
  for($x=817;$x -lt 1002;$x++){ $c=$b.GetPixel($x,$yy);if($c.R -eq 46 -and $c.G -eq 46 -and $c.B -eq 48){$n++}else{$n=0};if($n -ge 28){$btn=$x-12;break} };if($null -ne $btn){break} }
 }finally{$b.Dispose()}
 if($null -eq $btn){Start-Sleep -Milliseconds 250}
}until($null -ne $btn -or [DateTime]::UtcNow -gt $until)
if($null -eq $btn){throw 'Verified release downloaded but its row did not expose a primary install action'}
Press $btn $cy
Start-Sleep -Milliseconds 450
Shot '03-actual-update-confirmation'
$b=Frame;$confirm=$null
try{
 for($y=380;$y -lt 542 -and !$confirm;$y++){
  $n=0
  for($x=512;$x -lt 799;$x++){$c=$b.GetPixel($x,$y);if($c.R -eq 46 -and $c.G -eq 46 -and $c.B -eq 48){$n++}else{$n=0};if($n -ge 54){$t=$b.GetPixel($x-27,$y+2);if($t.R -eq 46 -and $t.G -eq 46 -and $t.B -eq 48){$confirm=@(($x-27),($y+1));break}}}
 }
}finally{$b.Dispose()}
if(!$confirm){throw 'No confirm action in the actual Hub dialog'}
Press $confirm[0] $confirm[1]
# Bind the installer owner to its exact checked executable/Hub parent, then only its descendants.
$rootPid=0;$until=[DateTime]::UtcNow.AddSeconds(28)
do{
 $pss=@(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($app.Id)"|Where-Object {$_.ExecutablePath -and $_.ExecutablePath -ieq $staged.FullName})
 if($pss.Count -eq 1){$rootPid=[int]$pss[0].ProcessId}else{Start-Sleep -Milliseconds 150}
}until($rootPid -or [DateTime]::UtcNow -gt $until)
if(!$rootPid){throw 'Old Hub did not launch the exact staged installer after its on-screen confirmation'}
if(!$app.WaitForExit(20000)){throw 'Original Hub did not exit on its own; not closing it for the test'}
$stepLog=[Collections.Generic.List[string]]::new()
$ids=[Collections.Generic.HashSet[int]]::new();[void]$ids.Add($rootPid)
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class KnownWizard {
 public delegate bool E(IntPtr h,IntPtr p);
 [DllImport("user32.dll")] static extern bool EnumWindows(E f,IntPtr p);
 [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h,E f,IntPtr p);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint id);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder t,int size);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr h,uint msg,UIntPtr a,StringBuilder b,uint flags,uint ms,out UIntPtr result);
 [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
 public class Button {public string Name,Class;public int Owner;public IntPtr H;}
 public static Button[] Buttons(int id) {
  var ls=new List<Button>(); EnumWindows((root,z)=>{uint p;GetWindowThreadProcessId(root,out p); if(p!=id||!IsWindowVisible(root)||!IsWindowEnabled(root))return true;
   EnumChildWindows(root,(h,v)=>{uint childPid;GetWindowThreadProcessId(h,out childPid);if(childPid!=id||!IsWindowEnabled(h)||!IsWindowVisible(h))return true;
    var c=new StringBuilder(128);GetClassName(h,c,128);if(c.ToString()!="Button"&&c.ToString()!="TNewButton"&&c.ToString()!="TButton")return true;
    var name=new StringBuilder(256);UIntPtr n;SendMessageTimeout(h,13,(UIntPtr)256,name,2,350,out n);
    ls.Add(new Button{Name=name.ToString(),Class=c.ToString(),H=h,Owner=id});return true;},IntPtr.Zero);return true;},IntPtr.Zero);
  return ls.ToArray();
 }
 public static bool Invoke(Button b){uint p;GetWindowThreadProcessId(b.H,out p);return p==b.Owner&&IsWindowVisible(b.H)&&IsWindowEnabled(b.H)&&PostMessage(b.H,0xF5,IntPtr.Zero,IntPtr.Zero);}
}
'@
$until=[DateTime]::UtcNow.AddSeconds(100);$clicks=0;$seen=@{};$done=$false
do {
 $procRows=@(Get-CimInstance Win32_Process)
 for($i=0;$i -lt 3;$i++){foreach($row in $procRows){if($ids.Contains([int]$row.ParentProcessId) -and $row.Name -ine 'Hub.exe'){[void]$ids.Add([int]$row.ProcessId)}}}
 $wanted=@();$live=@()
 foreach($pidVal in $ids){$r=@($procRows|Where-Object ProcessId -eq $pidVal);if(!$r){continue};$live+=$pidVal
  foreach($button in [KnownWizard]::Buttons($pidVal)){
   $label=($button.Name -replace '&','' -replace '\s*[>»]\s*$','').Trim()
   if($label -in @('Далее','Next','Установить','Install','Обновить','Update','Завершить','Готово','Finish','Закрыть','Close')){$wanted+=[pscustomobject]@{label=$label;button=$button}}
  }
 }
 if(!$live){$done=$true;break}
 if($wanted.Count -eq 1){
  $w=$wanted[0];$key="$($w.button.H):$($w.label)"
  if(!$seen.ContainsKey($key) -or ([DateTime]::UtcNow-$seen[$key]).TotalSeconds -gt 3){
   if($clicks -gt 12){throw 'Wizard failed to advance within bounded number of UI actions'}
   if(![KnownWizard]::Invoke($w.button)){throw 'Wizard button ceased to belong to known process'}
   $seen[$key]=[DateTime]::UtcNow;$clicks++;$stepLog.Add("$($w.button.Class):$($w.label)");Write-Host "Actual installer click $($w.label)"
  }
 }elseif($wanted.Count -gt 1){throw "Ambiguous actual wizard commands: $($wanted.label -join ', ')"}
 Start-Sleep -Milliseconds 350
}until([DateTime]::UtcNow -gt $until)
if(!$done -or !$clicks){throw "Known graphical installer did not finish via its own buttons: $($stepLog -join '; ')"}
$now=Get-ItemProperty "$arp\$keyName"
$all=@(Get-ChildItem $arp|Where-Object {$_.PSChildName -in @('native.Hub.Preview_is1','native.Hub_is1')})
if($all.Count -ne 1 -or $now.DisplayVersion -ne $new -or $now.InstallLocation -ne $hub.InstallLocation -or (Get-FileHash $exe).Hash -eq $oldPe -or [IO.File]::ReadAllText($note) -cne 'retain me' -or $shell.CreateShortcut($link[0].FullName).TargetPath -ne $exe){throw 'Installed version, family, note or link changed incorrectly'}
if(!(Get-Process Hub -ErrorAction SilentlyContinue|Where-Object {$_.Path -ieq $exe -and $_.MainWindowHandle})){Start-Process $link[0].FullName}
$until=[DateTime]::UtcNow.AddSeconds(35)
do{Start-Sleep -Milliseconds 350;$again=@(Get-Process Hub -ErrorAction SilentlyContinue|Where-Object {$_.Path -eq $exe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' -and $_.Responding})}until($again.Count -eq 1 -or [DateTime]::UtcNow -gt $until)
if($again.Count -ne 1){throw 'New Hub did not reopen from original shortcut'}
if((Get-FileHash $exe).Hash -ine $HubPeSha256){throw 'Installed binary is not the verified release executable'}
$marker=Join-Path $native 'components/native.hub.path'
if([IO.File]::ReadAllText($marker) -ine $exe){throw 'Hub marker no longer points at original installation'}
$tag=Invoke-RestMethod "https://api.github.com/repos/native-rs/hub/git/ref/tags/v$new" -TimeoutSec 30
if($tag.object.type -cne 'commit' -or $tag.object.sha -cne $SourceCommit){throw 'Wrong public release source'}
$settings=Get-Content $pref -Raw|ConvertFrom-Json
if($settings.automatic -ne $false -or $settings.alphabetical -ne $false -or $settings.list -ne $true -or $settings.theme -cne 'light'){throw 'Settings did not survive update'}
@{from=$old;to=$new;family=$Family;installer_buttons=$stepLog;installer_pid=$rootPid;action='public Hub shortcut -> F5 -> download -> row Install -> confirmation -> Hub-launched same-family graphical wizard -> original install';filename=$next;sha256=$newPin;installedPe=(Get-FileHash $exe).Hash}|ConvertTo-Json|Set-Content (Join-Path $out 'result.json')
