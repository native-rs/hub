# Production-shaped proof: one clean Windows runner and official public releases.
$ErrorActionPreference='Stop'
if(!$IsWindows -or !$env:GITHUB_ACTIONS -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
   $env:GITHUB_REF -cne 'refs/heads/qa/live-companion-012-hub0610' -or ![Environment]::UserInteractive) {
    throw 'Only the disposable hosted Windows keyboard/UI fixture is allowed.'
}
foreach($v in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN') {
    if([Environment]::GetEnvironmentVariable($v)){throw 'Must run without GitHub API credentials'}
}
foreach($n in 'Hub','Peek','Find','Disk','Path','Shell') {
    if(Get-Process -Name $n -ErrorAction SilentlyContinue) {throw 'Expected empty hosted profile'}
}
$evidence=Join-Path $env:RUNNER_TEMP 'live-companion-hub-proof'
$null=New-Item $evidence -ItemType Directory
$arpBase='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$base=[Environment]::GetFolderPath('LocalApplicationData')
$menu=Join-Path ([Environment]::GetFolderPath('Programs')) 'native.'
$core=Join-Path $base 'native\core\settings.v1.json'
$prefs=Join-Path $base 'native\native.hub\catalog.json'
$spec=@{
    'peek'=@('d35b6a3d3c2e26ce9936fdea87e94523013382f8639ede0bf2bcf4f78682156a','1242a78a9ffff91a0fde6292ad88567f18b58164808ddc8c69ed0cff37a80232','64cdf1a02c19fbb32f74bb280bbe1d14de9c211c8f156259b67d93c26546dbcb','155a8e2fcfb82e498003592ce980150505b97788c886ec01135c9495d93b294e')
    'find'=@('833b4f47820666200fd21941345a73dc6b52eb10df1a4c87786018669967ba6a','7c64be9b554f01cbb74429f28e89d42732cb93cc0c8003bee8955bb9a9e5b6e7','7268112b04f0cc4912069f06ce5ad3283255219cbc1a6c9ae6d587ed1be0f0f0','53823b56f95dfeb74e67a7b8a46051389d53bd2de4c3f71a029d69632890b530')
    'disk'=@('de3fa63f43f05ada82c4a110adc230e71adfffcb9c232efdd0c42732ce64bf38','a03974698d36170403cbfd71acfaa83b4c69e2d5353e898fb1f4037db828d933','6e0b2c169d3979892cf1c25ac6417adab7b2f39f1bfd6d809c47fe00f3602600','5dc48702d3747fb785e67dd4319b2c3d789a6c56deb45c9cbba440d359e2a78f')
}
$target=[ordered]@{run=$env:GITHUB_RUN_ID; result='not reached'; hub='0.6.10'; published_release='light-v0.3.7'; gates=[ordered]@{}}
function Sha($f){(Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash.ToLowerInvariant()}
function Setup([string]$name,[string]$known,[string]$url) {
    $out=Join-Path $env:RUNNER_TEMP $name
    Invoke-WebRequest -Uri $url -OutFile $out -TimeoutSec 120 -MaximumRetryCount 2
    if((Sha $out) -cne $known){throw "Wrong public byte hash $name"}
    $p=Start-Process -FilePath $out -ArgumentList '/silent' -PassThru
    try {if(!$p.WaitForExit(90000) -or $p.ExitCode -ne 0){throw "Fixture installer failed $name"}}
    finally { $p.Dispose() }
}
function Installed($title,[string]$ver,[string]$want) {
    $slug=$title.ToLowerInvariant();$keyName="native.$title.Preview_is1"
    $key=Join-Path $arpBase $keyName
    $row=Get-ItemProperty -LiteralPath $key -ErrorAction Stop
    $names=@(Get-ChildItem $arpBase|Where-Object {$_.PSChildName -match ("^native\."+ $title +"([.]|$)") -or $_.GetValue('DisplayName') -match ("^(native[. ]+)?"+$title+"( Preview)?$")})
    $dir=Join-Path $base "Programs\native\apps\$slug";$exe=Join-Path $dir "$slug.exe"
    if($row.DisplayVersion -cne $ver -or $row.InstallLocation -ine $dir -or $names.Count -ne 1 -or
       (Sha $exe) -cne $want -or (Get-Item $exe).VersionInfo.ProductVersion -cne $ver){
        throw "Wrong version, placement or identity $title"
    }
    $link=Join-Path $menu "$title Preview.lnk"
    if((New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -ine $exe){throw 'Broken shortcut'}
    return $dir
}
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies 'System.Drawing.Primitives','System.Drawing.Common','System.Runtime' -TypeDefinition @'
using System;
using System.Drawing;
using System.Runtime.InteropServices;
public static class LiveHubInput {
 [StructLayout(LayoutKind.Sequential)] public struct Point {public int X,Y;}
 [StructLayout(LayoutKind.Sequential)] public struct Rect {public int L,T,R,B;}
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point p);
 [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect r);
 [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint a,uint b,uint c,UIntPtr d);
 public static Point Action(Bitmap b,int x0,int y0,int x1,int y1,int min) {
    Point output=new Point();
    for(int y=Math.Max(0,y0);y<Math.Min(b.Height,y1);y++) {
      int n=0;
      for(int x=Math.Max(0,x0);x<Math.Min(b.Width,x1);x++) {
        Color c=b.GetPixel(x,y);
        bool match = c.R==46 && c.G==46 && c.B==48;
        n=match?n+1:0;
        if(n>=min) {
          Color w=b.GetPixel(x-min/2,y+2);
          if(w.R==46&&w.G==46&&w.B==48) {output.X=x-min/2;output.Y=y+1;return output;}
        }
      }
    }
    return output;
 }
}
'@
function Window {
    $script:proc.Refresh()
    $h=$script:proc.MainWindowHandle
    $origin=[LiveHubInput+Point]::new();$r=[LiveHubInput+Rect]::new()
    if(!$h -or ![LiveHubInput]::ClientToScreen($h,[ref]$origin) -or ![LiveHubInput]::GetClientRect($h,[ref]$r)){
        throw 'Hub client area unavailable'
    }
    $scale=[LiveHubInput]::GetDpiForWindow($h)/96.0
    if($scale -lt .9 -or $scale -gt 2.1 -or $r.R -le 640 -or $r.B -le 420) {throw 'Unexpected Windows geometry'}
    return @{h=$h;x=$origin.X;y=$origin.Y;w=$r.R;hpx=$r.B;scale=$scale}
}
function Raise($w){
    [void]$script:keyboard.AppActivate($script:proc.Id)
    Start-Sleep -Milliseconds 150
    if([LiveHubInput]::GetForegroundWindow() -ne $w.h){throw 'Unexpected foreground window'}
}
function Shot($w,[string]$name){
    $bmp=[Drawing.Bitmap]::new($w.w,$w.hpx)
    $graphics=[Drawing.Graphics]::FromImage($bmp)
    try {$graphics.CopyFromScreen($w.x,$w.y,0,0,$bmp.Size)} finally {$graphics.Dispose()}
    if($name){$bmp.Save((Join-Path $evidence "$name.png"),[Drawing.Imaging.ImageFormat]::Png)}
    return $bmp
}
function Click($w,$pt) {
    Raise $w
    if(!$pt.X -or !$pt.Y -or ![LiveHubInput]::SetCursorPos($w.x+$pt.X,$w.y+$pt.Y)){throw 'Action not identified'}
    [LiveHubInput]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [LiveHubInput]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    [void][LiveHubInput]::SetCursorPos($w.x+8,$w.y+8)
}
function Find-Button($w,[bool]$confirmation,[string]$shotName) {
    $s=$w.scale;$img=Shot $w $shotName
    try {
      if($confirmation){
        return [LiveHubInput]::Action($img,[int]($w.w/2),[int]($w.hpx/2+20*$s),[int]($w.w/2+287*$s),[int]($w.hpx/2+182*$s),[int](54*$s))
      }
      return [LiveHubInput]::Action($img,[int]($w.w-214*$s),[int](69*$s),[int]($w.w-19*$s),[int](152*$s),[int](54*$s))
    } finally { $img.Dispose() }
}
try {
    if(Test-Path (Join-Path $base 'native')){throw 'Unexpected pre-existing state'}
    Setup 'Hub-Preview-Setup-0.6.10-x64.exe' '060a2cdf91668e41697c19442743e0e3b10be340d85f8c81ec86a3f1f1e6c866' 'https://github.com/native-rs/hub/releases/download/v0.6.10/Hub-Preview-Setup-0.6.10-x64.exe'
    $hubDir=Join-Path $base 'Programs\native\Hub Preview';$hubExe=Join-Path $hubDir 'Hub.exe'
    $hubLink=Join-Path $menu 'Hub Preview.lnk';$hubRow=Get-ItemProperty -LiteralPath (Join-Path $arpBase 'native.Hub.Preview_is1')
    if($hubRow.DisplayVersion -cne '0.6.10' -or $hubRow.InstallLocation -ine $hubDir -or
       (New-Object -ComObject WScript.Shell).CreateShortcut($hubLink).TargetPath -ine $hubExe){throw 'Wrong public Hub setup identity'}
    $hubHash=Sha $hubExe
    $note=@{}
    foreach($n in 'Peek','Find','Disk'){
        $slug=$n.ToLowerInvariant()
        $name="$n-Preview-Setup-0.1.1-x64.exe"
        Setup $name $spec[$slug][0] "https://github.com/native-rs/path/releases/download/light-v0.3.6/$name"
        $dir=Installed $n '0.1.1' $spec[$slug][1]
        $note[$slug]=Join-Path $dir 'user-note.txt'
        [IO.File]::WriteAllText($note[$slug],'fixture data to retain')
    }
    $null=New-Item -ItemType Directory -Force (Split-Path $prefs)
    [IO.File]::WriteAllText($prefs,'{"list":false,"alphabetical":false,"automatic":false,"tray":false,"theme":"light"}')
    $prevPrefs=Sha $prefs
    $script:keyboard=New-Object -ComObject WScript.Shell
    Start-Process -FilePath $hubLink
    $until=[DateTime]::UtcNow.AddSeconds(35)
    do {
        Start-Sleep -Milliseconds 350
        $list=@(Get-Process Hub -ErrorAction SilentlyContinue|Where-Object {$_.Path -eq $hubExe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' -and $_.Responding})
    } until($list.Count -eq 1 -or [DateTime]::UtcNow -gt $until)
    if($list.Count -ne 1){throw 'Hub Start menu shortcut did not open the expected focused window'}
    $script:proc=$list[0];$w=Window;Raise $w
    $keyboard.SendKeys('^4');Start-Sleep -Milliseconds 700
    $frame=Shot $w 'before-manual-check';$frame.Dispose()
    $keyboard.SendKeys('{F5}')
    $until=[DateTime]::UtcNow.AddSeconds(55)
    do {
        Start-Sleep -Milliseconds 800
        $batch=Find-Button $w $false ''
    } until($batch.X -or [DateTime]::UtcNow -gt $until)
    $frame=Shot $w 'live-update-offer';$frame.Dispose()
    if(!$batch.X){throw 'No actionable batch update offer on the installed public Hub'}
    Click $w $batch
    Start-Sleep -Milliseconds 600
    $confirm=Find-Button $w $true 'live-confirm-three'
    if(!$confirm.X){throw 'No confirmation action found after clicking the batch offer'}
    Click $w $confirm
    $until=[DateTime]::UtcNow.AddSeconds(145)
    do {
        Start-Sleep -Milliseconds 950
        $versions=@(foreach($n in 'Peek','Find','Disk'){(Get-ItemProperty -LiteralPath (Join-Path $arpBase "native.$n.Preview_is1")).DisplayVersion})
    } until(($versions -join ',') -ceq '0.1.2,0.1.2,0.1.2' -or [DateTime]::UtcNow -gt $until)
    $frame=Shot $w 'updated-in-place';$frame.Dispose()
    if(($versions -join ',') -cne '0.1.2,0.1.2,0.1.2'){throw ('Hub did not apply all three remote installers; versions '+($versions -join ','))}
    foreach($n in 'Peek','Find','Disk'){
        $slug=$n.ToLowerInvariant()
        $dir=Installed $n '0.1.2' $spec[$slug][2]
        if((Sha (Join-Path $dir 'native.json')) -cne $spec[$slug][3] -or [IO.File]::ReadAllText($note[$slug]) -cne 'fixture data to retain'){
          throw "Hash or retained fixture file mismatch: $n"
        }
        $target.gates[$n]=[ordered]@{version='0.1.2';exact_payload=$spec[$slug][2];retained_user_file=$true}
    }
    if((Sha $hubExe) -cne $hubHash -or (Sha $prefs) -cne $prevPrefs) {throw 'Hub itself or its preferences changed'}
    Start-Sleep -Seconds 4
    Raise $w
    $keyboard.SendKeys('{F5}')
    Start-Sleep -Seconds 14
    $again=Find-Button $w $false 'live-recheck-no-batch'
    if($again.X){throw 'The three repeat update offers should be gone'}
    $target.gates.recheck_no_batch=$true
    $target.result='PASS'
    Write-Host 'PASS actual public Hub: F5, updates, batch confirmation, three verified payloads installed in-place, recheck.'
} catch {
    $target.error=$_.Exception.Message
    if($script:proc -and $script:proc.MainWindowHandle){
        try {$frame=Shot (Window) 'unverified-final-state';$frame.Dispose()} catch {}
    }
    throw
} finally {
    $target|ConvertTo-Json -Depth 7|Set-Content (Join-Path $evidence 'proof.json') -Encoding utf8NoBOM
    if($script:proc -and !$script:proc.HasExited){[void]$script:proc.CloseMainWindow()}
}
