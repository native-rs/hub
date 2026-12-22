# Disposable Windows gate, exact Hub candidate, three public companions and the public Pack installer.
param([Parameter(Mandatory)][string]$HubSetup, [Parameter(Mandatory)][string]$HubBinarySha,
      [Parameter(Mandatory)][string]$Tests, [Parameter(Mandatory)][string]$HubVersion,
      [ValidateSet('0.1.1','0.1.2')][string]$Baseline='0.1.1', [switch]$IncludeFullPath)
$ErrorActionPreference='Stop'
if(!$IsWindows -or !$env:GITHUB_ACTIONS -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
   $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or !(($env:GITHUB_EVENT_NAME -ceq 'pull_request') -or ($env:GITHUB_REF -ceq 'refs/heads/main' -and $env:GITHUB_EVENT_NAME -in @('push','workflow_dispatch'))) -or ![Environment]::UserInteractive) {
    throw 'Only the disposable hosted Windows keyboard/UI fixture is allowed.'
}
foreach($v in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN') {
    if([Environment]::GetEnvironmentVariable($v)){throw 'Must run without GitHub API credentials'}
}
foreach($n in 'Hub','Peek','Find','Disk','Path','Shell','Pack') {
    if(Get-Process -Name $n -ErrorAction SilentlyContinue) {throw 'Expected empty hosted profile'}
}
$evidence=Join-Path $env:RUNNER_TEMP 'live-companion-hub-proof'
$null=New-Item $evidence -ItemType Directory
$arpBase='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$base=[Environment]::GetFolderPath('LocalApplicationData')
$menu=Join-Path ([Environment]::GetFolderPath('Programs')) 'native.'
$core=Join-Path $base 'native\core\settings.v1.json'
$prefs=Join-Path $base 'native\native.hub\catalog.json'
$witness=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'qa-live-binding/public-companion-versions.json') | ConvertFrom-Json -AsHashtable
$latest='0.1.3'
$prior=$witness[$Baseline];$latestInfo=$witness[$latest]
if(!$prior -or !$latestInfo -or ([version]$Baseline -ge [version]$latest)){throw 'Expected exact earlier tested public baseline'}
$target=[ordered]@{run=$env:GITHUB_RUN_ID; result='not reached'; hub=$HubVersion; from=$Baseline; published_release=$latestInfo.tag; gates=[ordered]@{}}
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
# Independently verify the installed Pack. An exited installer or a new ARP version alone is not a successful update.
function Pack-State([string]$Version,[string]$ExpectedPayload) {
    $app=Get-ItemProperty "$arpBase\native.Pack.Preview_is1"
    $dir=[IO.Path]::GetFullPath((Join-Path $base 'Programs/native/Pack Preview'))
    $exe=Join-Path $dir 'Pack.exe'
    $registrations=@(Get-ChildItem $arpBase|Where-Object {$_.PSChildName -match '^native\.Pack([._]|$)' -or $_.GetValue('DisplayName') -match '^(native[. ]+)?Pack( Preview)?$'})
    $marker=Join-Path $base 'native/components/native.pack.path'
    if($app.DisplayVersion -cne $Version -or $app.InstallLocation.TrimEnd('\') -ine $dir -or $registrations.Count -ne 1 -or
       (Sha $exe) -cne $ExpectedPayload -or [IO.File]::ReadAllText($marker).TrimEnd() -ine $exe){throw 'Wrong installed version / package / registration of Pack'}
    $shell=New-Object -ComObject WScript.Shell
    $links=@(Get-ChildItem ([Environment]::GetFolderPath('Programs')) -Filter '*Pack*.lnk' -Recurse -File | Where-Object {$shell.CreateShortcut($_.FullName).TargetPath -ieq $exe})
    # The SDK requests Programs/native./Pack Preview.lnk. Win32 can return the
    # directory as "native" when enumerated from Programs (trailing DOT normalization).
    # Verify a single link, its exact filename, the direct parent, its real target
    # and identical before/after FullName, not the spelling of an alias.
    $programs=[Environment]::GetFolderPath('Programs')
    $names=@($links | ForEach-Object {$_.FullName})
    if($links.Count -ne 1){throw "Expected ONE Start shortcut targeting exact Pack EXE; matching links: [$($names -join '; ')]"}
    $rel=[IO.Path]::GetRelativePath($programs,$links[0].FullName)
    if($links[0].Name -cne 'Pack Preview.lnk' -or $rel -notin @('native/Pack Preview.lnk','native./Pack Preview.lnk','native\Pack Preview.lnk','native.\Pack Preview.lnk')){
        throw "Unexpected Pack Start shortcut path under Programs: [$rel]"
    }
    Write-Host "Verified single Pack Start shortcut [$rel] points to [$exe] on $Version"
    return @{dir=$dir;exe=$exe;link=$links[0].FullName}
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
    $candidate=(Get-Item -LiteralPath $HubSetup).FullName
    if([IO.Path]::GetFileName($candidate) -cne "Hub-Setup-$HubVersion-x64.exe" -or $HubBinarySha -notmatch '^[a-fA-F0-9]{64}$') {throw 'Expected normal matching CI setup'}
    $setupProcess=Start-Process $candidate -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru
    try {if(!$setupProcess.WaitForExit(90000) -or $setupProcess.ExitCode -ne 0){throw 'Candidate setup failed'}} finally{$setupProcess.Dispose()}
    $hubRow=Get-ItemProperty -LiteralPath (Join-Path $arpBase 'native.Hub_is1')
    $hubExe=Join-Path $hubRow.InstallLocation 'Hub.exe'
    if($hubRow.DisplayVersion -cne $HubVersion -or (Sha $hubExe) -ine $HubBinarySha){throw 'Unexpected installed Hub candidate'}
    $hubHash=Sha $hubExe
    $note=@{}
    foreach($n in 'Peek','Find','Disk'){
        $slug=$n.ToLowerInvariant()
        $name="$n-Preview-Setup-$Baseline-x64.exe"
        Setup $name $prior[$slug].setupSha "https://github.com/native-rs/path/releases/download/$($prior.tag)/$name"
        $dir=Installed $n $Baseline $prior[$slug].peSha
        $note[$slug]=Join-Path $dir 'user-note.txt'
        [IO.File]::WriteAllText($note[$slug],'fixture data to retain')
    }
    $oldPack='Pack-Preview-Setup-0.3.5-x64.exe'
    Setup $oldPack '184ad5cb9bb752a135736653dab2b03c06908777b14e4a199fe79e7c27aa8268' "https://github.com/native-rs/pack/releases/download/v0.3.5/$oldPack"
    $priorPack=Pack-State '0.3.5' '6f667684cf4f15f81e6006a60a84914ede0cbdee29c905266e0e578a668094c0'
    $packNote=Join-Path $priorPack.dir 'user-note-to-preserve.txt'
    [IO.File]::WriteAllText($packNote,'keep me during real Hub update')
    if($IncludeFullPath){
        . "$PSScriptRoot/qa-live-binding/full-path-batch.ps1"
        $pathDocs=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'qa-live-binding/public-full-path-versions.json')|ConvertFrom-Json -AsHashtable
        $oldPath=$pathDocs['0.3.77'];$newPath=$pathDocs['0.3.78']
        if(!$oldPath -or !$newPath){throw 'Missing exact published Path release identities'}
        Confirm-PublicFullPath '0.3.78' $newPath
        $name='Path-Rebuilt-Preview-Setup-0.3.77.exe'
        Setup $name $oldPath.setupSha "https://github.com/native-rs/path/releases/download/v0.3.77/$name"
        $beforePath=Get-InstalledFullPath '0.3.77' $oldPath.peSha
        [IO.File]::AppendAllText($beforePath.settings,[Environment]::NewLine + '# Hub upgrade must retain this user setting.' + [Environment]::NewLine)
        if((Get-Item $beforePath.exe).Length -ne $oldPath.peSize){throw 'Wrong old full Path size'}
        $pathCfg=Sha $beforePath.settings
    }
    $null=New-Item -ItemType Directory -Force (Split-Path $prefs)
    [IO.File]::WriteAllText($prefs,'{"list":true,"alphabetical":false,"automatic":false,"tray":false,"theme":"light"}')
    $prevPrefs=Sha $prefs
    $script:keyboard=New-Object -ComObject WScript.Shell
    # Simulate only an installer exit; verify that unchanged official files remain a failure.
    $env:NATIVE_HUB_QA_BATCH_PRIOR=$Baseline
    $env:NATIVE_HUB_QA_BATCH_TARGET=$latest
    $testLog=@(& $Tests batch_exit_zero_on_unchanged_real_install_is_not_success --ignored --nocapture 2>&1)
    Write-Output $testLog
    if($LASTEXITCODE -or !(($testLog -join ' ') -match '1 passed;')){throw 'False-success regression not exercised'}
    . "$PSScriptRoot/qa-live-binding/hub-link-menu.ps1"
    $hub=Open-InstalledHubLink $hubExe $evidence
    $script:proc=$hub.Proc;$w=Window;Raise $w
    Invoke-HubLinkMenu $hub 'native.peek' $false 'disable-peek-before-update'
    $flag=Join-Path $base 'native/components/native.peek.off'
    $beforeFlag=Sha $flag
    $keyboard.SendKeys('{ESC}');Start-Sleep -Milliseconds 500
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
    $confirm=Find-Button $w $true 'live-confirm-pack-and-companions'
    if(!$confirm.X){throw 'No confirmation action found after clicking the batch offer'}
    Click $w $confirm
    $tracked=@('native.Peek.Preview_is1','native.Find.Preview_is1','native.Disk.Preview_is1','native.Pack.Preview_is1')
    $expected=@($latest,$latest,$latest,'0.3.6')
    if($IncludeFullPath){$tracked+='native.Path.Rebuilt.Preview_is1';$expected+='0.3.78'}
    $expectedVersions=$expected -join ','
    $until=[DateTime]::UtcNow.AddSeconds(230)
    do {
        Start-Sleep -Milliseconds 950
        $versions=@(foreach($key in $tracked){(Get-ItemProperty -LiteralPath (Join-Path $arpBase $key)).DisplayVersion})
    } until(($versions -join ',') -ceq $expectedVersions -or [DateTime]::UtcNow -gt $until)
    $frame=Shot $w 'updated-in-place';$frame.Dispose()
    if(($versions -join ',') -cne $expectedVersions){throw ('Hub did not apply the expected public installers; found: '+($versions -join ','))}
    # Catch the visible completion message as the last installer exits; verify outside the app.
    for($i=0;$i -lt 24;$i++){
        $frame=Shot $w ("result-{0:D2}" -f $i);$frame.Dispose()
        Start-Sleep -Milliseconds 200
    }
    foreach($n in 'Peek','Find','Disk'){
        $slug=$n.ToLowerInvariant()
        $dir=Installed $n $latest $latestInfo[$slug].peSha
        if((Sha (Join-Path $dir 'native.json')) -cne $latestInfo[$slug].manifestSha -or [IO.File]::ReadAllText($note[$slug]) -cne 'fixture data to retain'){
          throw "Hash or retained fixture file mismatch: $n"
        }
        $target.gates[$n]=[ordered]@{from=$Baseline;version=$latest;exact_payload=$latestInfo[$slug].peSha;manifest=$latestInfo[$slug].manifestSha;retained_user_file=$true}
    }
    $afterPack=Pack-State '0.3.6' '761a442ad62ea392a29aa63434d1179c51b2492f2c3c283e3b949c688cc8c9d9'
    if($afterPack.link -ine $priorPack.link -or $afterPack.exe -ine $priorPack.exe -or [IO.File]::ReadAllText($packNote) -cne 'keep me during real Hub update'){throw 'Pack was installed alongside the original or lost user files/shortcut'}
    $target.gates.Pack=[ordered]@{from='0.3.5';version='0.3.6';installed_sha256=(Sha $afterPack.exe);retained_user_file=$true;original_shortcut=$true;one_registration=$true}
    $routedPath=$null
    if($IncludeFullPath){
        $afterPath=Get-InstalledFullPath '0.3.78' $newPath.peSha
        if($afterPath.exe -ine $beforePath.exe -or $afterPath.shortcut -ine $beforePath.shortcut -or (Get-Item $afterPath.exe).Length -ne $newPath.peSize -or (Sha $afterPath.settings) -ine $pathCfg){
            throw 'Full Path installed alongside existing copy or replaced user data / shortcut'
        }
        $routedPath=$afterPath.exe
        $target.gates.Path=@{from='0.3.77';version='0.3.78';installed_sha256=(Sha $afterPath.exe);settings_unchanged=$true;shortcut_unchanged=$true;one_registration=$true}
    }
    if((Sha $hubExe) -cne $hubHash -or (Sha $prefs) -cne $prevPrefs) {throw 'Hub itself or its preferences changed'}
    Start-Sleep -Seconds 4
    Raise $w
    $keyboard.SendKeys('{F5}')
    Start-Sleep -Seconds 14
    $again=Find-Button $w $false 'live-recheck-no-batch'
    if($again.X){throw 'No installed component should still offer this same update'}
    if(!(Test-Path -LiteralPath $flag -PathType Leaf) -or (Sha $flag) -cne $beforeFlag){throw 'Updating re-enabled the Peek integration'}
    # Launch by the installed shortcut with one regular file, still unlinked and without Path/Shell.
    $txt=Join-Path $env:RUNNER_TEMP 'native-standalone-peek.txt'
    [IO.File]::WriteAllText($txt,'Standalone Peek after a disabled-link batch update.')
    $peekLink=Join-Path $menu 'Peek Preview.lnk'
    $peekExe=(New-Object -ComObject WScript.Shell).CreateShortcut($peekLink).TargetPath
    Start-Process -FilePath $peekLink -ArgumentList ('"'+$txt+'"')
    $until=[DateTime]::UtcNow.AddSeconds(25)
    do {Start-Sleep -Milliseconds 200;$peek=@(Get-Process Peek -ErrorAction SilentlyContinue|Where-Object {$_.Path -ieq $peekExe -and $_.MainWindowHandle -and $_.Responding})} until($peek.Count -eq 1 -or [DateTime]::UtcNow -gt $until)
    if($peek.Count -ne 1 -or !(Test-Path -LiteralPath $flag)){throw 'Disabled-link standalone Peek did not open'}
    # Close only this verified stand-alone PID before testing inter-app routes.
    [void]$peek[0].CloseMainWindow()
    if (!$peek[0].WaitForExit(6000)){throw 'Could not close the verified standalone Peek'}
    $target.gates.standalone_while_unlinked=$true
    $target.gates.path_initially_absent=(-not $IncludeFullPath)
    . "$PSScriptRoot/qa-live-binding/peek-after-batch.ps1"
    Test-PeekAfterBatch $hub $hubExe $peekExe $txt $flag $evidence $routedPath
    $target.gates.peek_disabled_path_fallback=$true
    $target.gates.peek_enabled_path_provider=$true
    $target.gates.recheck_no_batch=$true
    $target.result='PASS'
    Write-Host 'PASS actual public Hub: F5, updates, batch confirmation, all expected published payloads installed in-place, recheck.'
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
