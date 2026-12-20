param([Parameter(Mandatory)][ValidateSet('upgrade-opted-in','upgrade-default','fresh')][string]$Scenario)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_REF -cne 'refs/heads/qa/public-hub-srez-0126-verification'){throw 'Only permitted on the isolated hosted runner'}
foreach($token in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN'){if([Environment]::GetEnvironmentVariable($token)){throw 'Must test the public client without credentials'}}
$out=(New-Item -ItemType Directory -Force 'public-srez-evidence').FullName
$work=(New-Item -ItemType Directory -Force (Join-Path $env:RUNNER_TEMP 'released-srez')).FullName
$native=Join-Path $env:LOCALAPPDATA 'native'
if(Test-Path $native){throw 'Expected empty profile'}
$arp='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$arpKey="$arp\native.Srez.Preview_is1"
$dir=Join-Path $env:LOCALAPPDATA 'Programs/native/Srez Preview'
$exe=Join-Path $dir 'Srez.exe'
$conf=Join-Path $env:LOCALAPPDATA 'Srez/settings.json'
$policy='HKCU:\Software\Policies\Microsoft\TabletPC'
$owner='HKCU:\Software\Srez\Snipping'
$start='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$catalog=Join-Path $native 'components'
$marker=Join-Path $catalog 'native.srez.path'
$Family='native'
$app=$null
$hub=$null
$hubProc=$null
$table=Get-Content assets/runtime-binding.v1.json -Raw | ConvertFrom-Json
$old=@($table.rows|Where-Object {$_.component -ceq 'native.srez' -and $_.tag -ceq 'v0.1.25'})
$new=@($table.rows|Where-Object {$_.component -ceq 'native.srez' -and $_.tag -ceq 'v0.1.26'})
if($old.Count -ne 1 -or $new.Count -ne 1){throw 'Missing reviewed release provenance'}
$old=$old[0];$new=$new[0]
if($old.release_id -ne 488984907 -or $old.asset_id -ne 905470740 -or $old.asset_sha256 -cne '22c6bd08f4126dc5ebfb48a1509062ca7e8a325c345c0640dd0ac59f24b4f672' -or
   $new.release_id -ne 490083387 -or $new.asset_id -ne 910976015 -or $new.asset_sha256 -cne '0c13849d57fc374f4abb91d6716a009c241fb4003eea8e1f3bb312b12c4d5ace'){throw 'Wrong immutable Srez release target'}
$repo=Invoke-RestMethod 'https://api.github.com/repos/native-rs/srez' -TimeoutSec 30
if($repo.id -ne $new.repo_id -or $repo.full_name -cne 'native-rs/srez'){throw 'Wrong Srez repository'}
$latest=Invoke-RestMethod 'https://api.github.com/repos/native-rs/srez/releases/latest' -TimeoutSec 30
if($latest.id -ne $new.release_id -or $latest.tag_name -cne $new.tag){throw 'Staged or stale public Latest, not a genuine update test'}
function Assert-PublicAsset($Release,[string]$Name,[long]$Id,[long]$Bytes,[string]$Pin) {
 $assets=@($Release.assets|Where-Object name -ceq $Name)
 if($assets.Count -ne 1 -or $assets[0].id -ne $Id -or $assets[0].size -ne $Bytes -or $assets[0].digest -cne "sha256:$Pin" -or $assets[0].state -cne 'uploaded'){throw "GitHub asset mismatch for $Name"}
 $assets[0]
}
function Assert-PublicSidecar($Release,[string]$Repo,[string]$Name,[string]$Pin){
 $a=@($Release.assets|Where-Object name -ceq "$Name.sha256")
 if($a.Count -ne 1 -or $a[0].state -cne 'uploaded' -or $a[0].digest -notmatch '^sha256:[0-9a-f]{64}$'){throw "Missing checksum for $Name"}
 $side=Join-Path $work "$Name.sha256"
 Invoke-WebRequest "https://github.com/$Repo/releases/download/$($Release.tag_name)/$Name.sha256" -OutFile $side -TimeoutSec 60
 if(("sha256:"+((Get-FileHash $side).Hash.ToLowerInvariant())) -cne $a[0].digest -or (Get-Item $side).Length -ne $a[0].size){throw 'Sidecar bytes do not match public record'}
 $line=[IO.File]::ReadAllText($side).Trim()
 if($line -notmatch '^([a-fA-F0-9]{64})\s+\*?([^\/\\]+)$' -or $Matches[1] -ine $Pin -or $Matches[2] -cne $Name){throw "Sidecar does not identify $Name"}
}
function Test-SrezRelease($p){
 $rel=Invoke-RestMethod "https://api.github.com/repos/native-rs/srez/releases/tags/$($p.tag)" -TimeoutSec 30
 $commit=Invoke-RestMethod "https://api.github.com/repos/native-rs/srez/commits/$($p.tag)" -TimeoutSec 30
 if($rel.id -ne $p.release_id -or $rel.tag_name -cne $p.tag -or $rel.draft -or $rel.prerelease -or $commit.sha -cne $p.commit -or $p.family -cne 'native-setup'){throw 'Unexpected public Srez source/family'}
 $a=Assert-PublicAsset $rel $p.asset $p.asset_id $p.asset_bytes $p.asset_sha256
 Assert-PublicSidecar $rel 'native-rs/srez' $p.asset $p.asset_sha256
 $a
}
function Download-Exact($asset,[string]$Repo,[string]$Tag){
 $fname=Join-Path $work $asset.name
 Invoke-WebRequest "https://github.com/$Repo/releases/download/$Tag/$($asset.name)" -OutFile $fname -TimeoutSec 105 -MaximumRetryCount 2
 if((Get-Item $fname).Length -ne $asset.size -or ("sha256:"+((Get-FileHash $fname).Hash.ToLowerInvariant())) -cne $asset.digest){throw 'Downloaded payload does not match public record'}
 $fname
}
$newInfo=Test-SrezRelease $new
$hrel=Invoke-RestMethod 'https://api.github.com/repos/native-rs/hub/releases/latest' -TimeoutSec 30
$hPin='c68feae343dc6d381279f12a2d7200580669a47f94325c2743d0ca117d7014e2'
$hName='Hub-Setup-0.6.14-x64.exe'
if($hrel.id -ne 490148620 -or $hrel.tag_name -cne 'v0.6.14' -or $hrel.draft -or $hrel.prerelease -or $hrel.target_commitish -cne '2bb65d77b4a263356e3af1228b842482e7f99aac'){throw 'Not exact current public Hub'}
$ha=Assert-PublicAsset $hrel $hName 911291785 7190300 $hPin
Assert-PublicSidecar $hrel 'native-rs/hub' $hName $hPin
$hubInstaller=Download-Exact $ha 'native-rs/hub' 'v0.6.14'
function Assert-Installed($p){
 $keys=@(Get-ChildItem $arp|Where-Object {$_.Name -match '(?i)Srez' -or $_.GetValue('DisplayName') -match '(?i)^(native[. ]+)?(Srez|Срез)( Preview)?$'})
 $k=Get-ItemProperty $arpKey
 if($keys.Count -ne 1 -or $k.DisplayVersion -cne $p.tag.Substring(1) -or $k.InstallLocation.TrimEnd('\') -ine ($dir -replace '/','\') -or
    $k.Publisher -cne $p.publisher -or (Get-Item $exe).Length -ne $p.exe_bytes -or (Get-FileHash $exe).Hash -ine $p.exe_sha256 -or
    [IO.File]::ReadAllText($marker) -ine ($exe -replace '/','\')){throw "Installed Srez does not uniquely match canonical $($p.tag) package"}
 $k
}
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SrezShortcutCheck {
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls,string title);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [StructLayout(LayoutKind.Sequential)] struct Point {public int X,Y;}
    [StructLayout(LayoutKind.Sequential)] struct Rect {public int L,T,R,B;}
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h,out Rect r);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h,ref Point p);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags,uint dx,uint dy,uint data,UIntPtr ext);
    public static void Click(IntPtr h,int x,int y,int width,int height) {
        Rect r; if(!GetClientRect(h,out r)) throw new InvalidOperationException();
        var p=new Point{X=r.R*x/width,Y=r.B*y/height};
        if(!ClientToScreen(h,ref p)||!SetCursorPos(p.X,p.Y))throw new InvalidOperationException();
        mouse_event(2,0,0,0,UIntPtr.Zero);
        mouse_event(4,0,0,0,UIntPtr.Zero);
    }
}
'@

function Read-RegistryValue([string]$path,[string]$name) {
    $key=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($path.Substring(6))
    if($null -eq $key){return $null}
    try {return $key.GetValue($name)} finally {$key.Close()}
}
function State {
    return [ordered]@{
        policy=(Read-RegistryValue $policy 'DisableSnippingTool')
        owner=(Read-RegistryValue $owner 'PolicyOwned')
        start=(Read-RegistryValue $start 'Srez')
    }
}
function Exec($path,$params) {
    $proc=Start-Process $path -ArgumentList $params -Wait -PassThru
    if($proc.ExitCode -notin 0,3010){throw "$path exited $($proc.ExitCode)"}
}
function Wait-Until([scriptblock]$test,[string]$why) {
    for($i=0;$i -lt 100;$i++){
        if(&$test){return}
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 100
    }
    throw $why
}
function Key($seq) {
    [Windows.Forms.SendKeys]::SendWait($seq)
    Start-Sleep -Milliseconds 120
}


function Settings {
    $existing=@(Get-Process Srez -ErrorAction SilentlyContinue|Where-Object {$_.Path -ieq ($exe -replace '/','\')})
    if($existing.Count -gt 1){throw 'Expected only one owned Srez process'}
    if($existing.Count -eq 1){$script:app=$existing[0];Exec $exe '--settings'}else{
        $script:app=Start-Process $exe -ArgumentList '--settings' -PassThru
    }
    Wait-Until { $app.Refresh(); $app.MainWindowHandle -ne [IntPtr]::Zero -and ($app.MainWindowTitle -like '*Настройки*') } 'No real settings window'
    $script:window=$app.MainWindowHandle
    Wait-Until { [void][SrezShortcutCheck]::SetForegroundWindow($window); [SrezShortcutCheck]::GetForegroundWindow() -eq $window } 'Settings not in foreground'
}
function Choice {
    return (Get-Content $conf -Raw | ConvertFrom-Json).take_snipping_shortcut
}
function Ensure-Choice([bool]$value) {
    if((Choice) -eq $value){return}
    1..3 | ForEach-Object { Key '{TAB}' }
    Key '{ENTER}' # Windows tab
    Key '{TAB}'   # Autorun
    Key '{TAB}'   # Win+Shift+S
    Key ' '       # local consent only
    Wait-Until { (Choice) -eq $value } "Real settings did not save Win+Shift+S=$value"
}
function Quit-Srez {
    [SrezShortcutCheck]::Click($window,65,412,608,440)
    Wait-Until { $app.HasExited } 'Normal exit from Settings failed'
}
function Check-Fallback {
    Key '{ESC}'
    Wait-Until { ![SrezShortcutCheck]::IsWindowVisible($window) -and !$app.HasExited } 'Settings did not close normally'
    $form.Activate()
    [void][SrezShortcutCheck]::SetForegroundWindow($form.Handle)
    Wait-Until { [SrezShortcutCheck]::GetForegroundWindow() -eq $form.Handle } 'Could not focus synthetic target'
    Key '^+{F8}'
    $overlay=[SrezShortcutCheck]::FindWindow('SrezWindow','Срез · Захват')
    Wait-Until { $overlay -ne [IntPtr]::Zero -and [SrezShortcutCheck]::IsWindowVisible($overlay) } 'Independent Ctrl+Shift+F8 did not open the actual capture overlay'
    Write-Host "PASS $Family independent Ctrl+Shift+F8 opens real capture while Windows binding is not owned"
    [void][SrezShortcutCheck]::SetForegroundWindow($overlay)
    Key '{ESC}'
    Wait-Until { ![SrezShortcutCheck]::IsWindowVisible($overlay) } 'Esc did not leave capture overlay'
}

. "$PSScriptRoot/qa-live-binding/hub-link-menu.ps1"
$pref=Join-Path $native 'native.hub/catalog.json'
$update= $Scenario -ne 'fresh'
$wantedConsent= $Scenario -ceq 'upgrade-opted-in'
$form=[Windows.Forms.Form]::new()
$form.Text='Synthetic shortcut target'
$form.ShowInTaskbar=$false
$prior=State
try {
 $startInfo=if($update){Test-SrezRelease $old}else{$newInfo}
 $baseFile=Download-Exact $startInfo 'native-rs/srez' ($startInfo.browser_download_url.Split('/')[-2])
 Exec $baseFile '/silent'
 $originalInstall=Assert-Installed $(if($update){$old}else{$new})
 $note=Join-Path $dir 'retained-user.txt'
 [IO.File]::WriteAllText($note,'retain me')
 $startDir=[Environment]::GetFolderPath('Programs')
 $shell=New-Object -ComObject WScript.Shell
 $links=@(Get-ChildItem -LiteralPath $startDir -Filter 'Srez Preview.lnk' -File -Recurse)
 if($links.Count -ne 1 -or $shell.CreateShortcut($links[0].FullName).TargetPath -ine ($exe -replace '/','\')){throw 'Wrong original Srez shortcut'}
 $originalShortcut=$links[0].FullName
 Settings
 if(Choice){throw 'Fresh Srez assigned the Windows shortcut without opt-in'}
 if($wantedConsent){Ensure-Choice $true}
 $registeredBefore=State
 # Use the product's own Quit command, as requested by the Hub update confirmation.
 Quit-Srez
 $savedChoice=(Get-FileHash $conf).Hash
 Exec $hubInstaller '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
 $hubInstall=Get-ItemProperty "$arp\native.Hub_is1"
 $hubExe=Join-Path $hubInstall.InstallLocation 'Hub.exe'
 if($hubInstall.DisplayVersion -cne '0.6.14' -or (Get-FileHash $hubExe).Hash -ine 'a783db22fc690295625effa2d4b6445e014e0e0c6317e03a23b794db85e079e8'){throw 'Wrong exact public Hub PE'}
 $null=New-Item -ItemType Directory -Force (Split-Path $pref)
 '{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content -LiteralPath $pref -Encoding utf8NoBOM
 $hub=Open-InstalledHubLink $hubExe $out
 $hubProc=$hub.Proc
 $h=$hub.Hwnd
 $stepLog=@()
 $rootPid=0
 if($update){
  $next=$new.asset
  $newBytes=$new.asset_bytes
  $newPin=$new.asset_sha256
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
$shell.SendKeys('^4');Start-Sleep -Milliseconds 300;$shell.SendKeys('{F5}');Start-Sleep -Milliseconds 300;$shell.SendKeys('^f');Start-Sleep -Milliseconds 250;$shell.SendKeys('native.srez')
# Only Hub and Srez are installed.. Restrict a screenshot-derived pointer event to the line that
# visibly contains both published versions, and never guess a version, package, or dialog.
$until=[DateTime]::UtcNow.AddSeconds(115);$cy=$null
do {
 Start-Sleep -Seconds 3
 Shot '01-f5'
 $file=Join-Path $out '01-f5.png'
 $json=(& powershell.exe -NoProfile -File ./scripts/qa-ocr-words.ps1 $file)|Out-String
 if($LASTEXITCODE){throw 'System OCR unavailable; do not click'}
 $words=@($json|ConvertFrom-Json);$words|ConvertTo-Json -Depth 3|Set-Content (Join-Path $out 'last-ocr.json')
 $oldExpression='^0[.,][1Il][.,]25$'
 $before=@($words|Where-Object {$_.text -match $oldExpression -and $_.x -gt 480 -and $_.x -lt 860})
 $after=@($words|Where-Object {$_.text -match '^0[.,][1Il][.,]26$' -and $_.x -gt 480 -and $_.x -lt 860})
 if($before.Count -eq 1 -and $after.Count -eq 1 -and [Math]::Abs($before[0].y-$after[0].y) -le 8){
  $y=$after[0].y+$after[0].h/2
  $action=@($words|Where-Object {$_.x -gt 820 -and $_.x -lt 965 -and [Math]::Abs(($_.y+$_.h/2)-$y) -le 8})
  if($action.Count -eq 1){$cy=[int]$y;$cx=[int]($action[0].x+$action[0].w/2)}
 }
}until($null -ne $cy -or [DateTime]::UtcNow -gt $until)
if($null -eq $cy){throw 'No unambiguous Srez 0.1.25 → 0.1.26 row and download action visible; no click'}
Press $cx $cy
$updates=Join-Path (Split-Path $pref) 'updates'
$until=[DateTime]::UtcNow.AddSeconds(100);$staged=$null
do {
 Start-Sleep -Milliseconds 750
 $files=@(Get-ChildItem $updates -Filter '*.exe' -Recurse -File -ErrorAction SilentlyContinue)
 if($files.Count -gt 1 -or ($files.Count -eq 1 -and $files[0].Name -cne $next)){throw 'Hub fetched another installer family'}
 if($files.Count -eq 1 -and $files[0].Length -eq $newBytes){try {if((Get-FileHash $files[0].FullName).Hash -ieq $newPin){$staged=$files[0]}}catch [System.IO.IOException]{}}
}until($staged -or [DateTime]::UtcNow -gt $until)
Shot '02-downloaded'
if(!$staged){throw 'No verified same-family installer in the actual Hub update directory'}
$origin=[HubUi+Point]::new()
if(![HubUi]::ClientToScreen($h,[ref]$origin) -or [HubUi]::GetForegroundWindow() -ne $h){throw 'Lost Hub before verifying row'}
[void][HubUi]::SetCursorPos($origin.X+38,$origin.Y+32)
# Let the released Hub request precisely the Srez graphical installer. The QA never invokes that file.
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
 $pss=@(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($hubProc.Id)"|Where-Object {$_.ExecutablePath -and $_.ExecutablePath -ieq $staged.FullName})
 if($pss.Count -eq 1){$rootPid=[int]$pss[0].ProcessId}else{Start-Sleep -Milliseconds 150}
}until($rootPid -or [DateTime]::UtcNow -gt $until)
if(!$rootPid){throw 'Old Hub did not launch the exact staged installer after its on-screen confirmation'}
if($hubProc.HasExited){throw 'Hub exited while updating a different component'}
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

  if((Get-FileHash $conf).Hash -ine $savedChoice){throw 'Settings bytes changed on installer exit'}
 }
 $finalInstall=Assert-Installed $new
 if($finalInstall.InstallLocation -ine $originalInstall.InstallLocation -or [IO.File]::ReadAllText($note) -cne 'retain me' -or
    $shell.CreateShortcut($originalShortcut).TargetPath -ine ($exe -replace '/','\')){throw 'Expected original path, shortcut and all probe user data to persist'}
 if($hubProc.HasExited){throw 'Updating Srez closed Hub'}
 Focus-HubLink $hub
 $hub.Shell.SendKeys('^1')
 Start-Sleep -Milliseconds 350
 $form.Show()
 [Windows.Forms.Application]::DoEvents()
 Settings
 if((Choice) -ne $wantedConsent){throw 'Original Windows shortcut consent did not survive update'}
 $ownerPid=$app.Id
 $exeNow=(Get-CimInstance Win32_Process -Filter "ProcessId=$ownerPid").ExecutablePath
 if($exeNow -ine ($exe -replace '/','\') -or (Get-FileHash $exeNow).Hash -ine $new.exe_sha256){throw 'Wrong running provider; does not prove a live acknowledgement'}
 $localSaved=(Get-FileHash $conf).Hash
 if($wantedConsent){
   Invoke-HubLinkMenu $hub 'native.srez' $false 'live-release'
   if((Get-FileHash $conf).Hash -cne $localSaved -or $app.HasExited -or $app.Id -ne $ownerPid){throw 'Hub edited local consent or restarted Srez during release'}
   Settings
   Check-Fallback
   Invoke-HubLinkMenu $hub 'native.srez' $true 'live-reacquire'
   if(!(Choice) -or $app.HasExited -or $app.Id -ne $ownerPid){throw 'Hub edited local consent or restarted Srez during reacquire'}
 }else{
   Invoke-HubLinkMenu $hub 'native.srez' $false 'no-consent-off'
   Invoke-HubLinkMenu $hub 'native.srez' $true 'no-consent-on'
   if((Choice) -or $app.HasExited -or $app.Id -ne $ownerPid){throw 'Hub granted consent or restarted Srez'}
   Settings
   Check-Fallback
 }
 if(($registeredBefore|ConvertTo-Json -Compress) -cne ((State)|ConvertTo-Json -Compress) -or $prior.policy -ne (State).policy){throw 'Global policy, ownership-registry or autorun changed'}
 if($wantedConsent){Settings;Ensure-Choice $false}
 Settings
 Quit-Srez
 [void]$hubProc.CloseMainWindow()
 @{scenario=$Scenario; update_in_place=$update; latest=$new.tag; family=$new.family; source=$new.commit; release_id=$new.release_id; asset_id=$new.asset_id;
   filename=$new.asset; sha256=$new.asset_sha256; installed_pe=$new.exe_sha256; installed_path=$exe; issuer_pid=$hubProc.Id; wizard_pid=$rootPid;
   installer_buttons=@($stepLog); consent_preserved=$true; preexisting_consent=$wantedConsent; hub_restarted_provider=$false;
   user_data_retained=$true; arp_count=1; shell_required=$false; independent_capture_validated=$true}|ConvertTo-Json|Set-Content (Join-Path $out 'result.json')
 Write-Host "PASS released Hub/real Srez $Scenario : precise public package, original registration/path/settings, live owner, independent capture"
}finally{
 if($app -and !$app.HasExited){$app.Kill();$app.WaitForExit()}
 if($hubProc -and !$hubProc.HasExited){[void]$hubProc.CloseMainWindow()}
 $form.Dispose()
}
