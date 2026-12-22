# Tests a direct upgrade with the latest *installer*. This does NOT click the old
# application's update button; 0.6.0 hides that button without GitHub credentials.
# Run each baseline in a separate disposable Windows job, never on a user's machine.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('nsis-060','nsis-061','nsis-062','nsis-063','preview-064','preview-065','inno-065','preview-066','inno-066','preview-067','inno-067','preview-068','inno-068','preview-069','inno-069','preview-0610','inno-0610','preview-0611','inno-0611','preview-0612','inno-0612','preview-0613','inno-0613','preview-0614','inno-0614')][string]$Baseline,
    [Parameter(Mandatory)][string]$CandidateDir,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$HubSha256
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Only run on a disposable GitHub-hosted Windows runner'
}
$cases = @{
    'nsis-060' = @('0.6.0', 'ef471e307c0a4f7d14b7317317200c279f452d399e32605ef80fc8a42baf6150')
    'nsis-061' = @('0.6.1', 'dbd5369b272ee561bc5a4e1b72ad83bb06e7fce18b9b5a7f8cd82b1a358bc603')
    'nsis-062' = @('0.6.2', 'e58733a896f34450a8cd6db53d5c655388a6501cc41b8f328eb9fd2c4ecc2b04')
    'nsis-063' = @('0.6.3', '0ebc0747f216b53e9fc8107b62cd407c7030b583a27603941ad35d3e6c697b4d')
    'preview-064' = @('0.6.4', '98cf7dfed6a5b24154105e075b60af413ac93eede0caf7038498459207977179')
    'preview-065' = @('0.6.5', '3d0be3b3b95d5edb8ca2fc607866833c2815724c113f3647c0fd9303fb16083f')
    'inno-065' = @('0.6.5', '570b81608abb82ee1a2accb4f940265308c4f7d33a72cf55f907c157a4dc4ed8')
    'preview-066' = @('0.6.6', '198ba305d25daac4f5e9b673953863c84b9353cf3e94f18aaf109309cbeae8fb')
    'inno-066' = @('0.6.6', '724dbd79bd7193f303a736bdc39dfbcebe6315f84eb3a400d9c6da19b481a169')
    'preview-067' = @('0.6.7', '6fad51c4d6956f5c1524beb84625ea1ae7104f5bdf43374db3ac105b21fab438')
    'inno-067' = @('0.6.7', 'd10f45b73d07132644027bb30460f8efb5560109cc182c38ece39c5905c730cd')
    'preview-068' = @('0.6.8', '0344b6f6680491925fb9633f235b7fc8a01bf6d2cd84e4e3026820afd9ef8c1b')
    'preview-069' = @('0.6.9', 'ba81ac1e1a07821e6d632059843e46be7b11d097a3298b42f9c0b2429d64b537')
    'inno-069' = @('0.6.9', 'ff6fe9aa8d5547e2123a51cf2fc5b5ea7911c1ac18cfc611c4bbba1f6acec8f1')
    'preview-0610' = @('0.6.10', '060a2cdf91668e41697c19442743e0e3b10be340d85f8c81ec86a3f1f1e6c866')
    'inno-0610' = @('0.6.10', '41d0aa1c68434304c2c91885730c306b164773a400b79c057c5722bb480225df')
    'preview-0611' = @('0.6.11', 'f8d613e7ad086291bb01c732e85c8c16a81a71070408fd17d4048fb6432b5b37')
    'inno-0611' = @('0.6.11', '0ba116c8273eb082ea1cdebb487d9f84528bd2417a8a86d1f354c46f5595b5f0')
    'preview-0612' = @('0.6.12', '52ef1b55064459496464a9232c1ee9e0a73db817f6f6aa935270b7a584e89efb')
    'inno-0612' = @('0.6.12', '6d344fdf4e2a6282259adf38635ceacb6fec0620db46bb1ebff2cefc536f5bc3')
    'preview-0613' = @('0.6.13', '4d58590f57018890547f83add4a5d7757c7503eeda8e15b9bebab3863e0b338d')
    'inno-0613' = @('0.6.13', '5314850259431162a42e3fb07b6c4b4890f0005532061ecf609fea65705f80bc')
    'preview-0614' = @('0.6.14', '01dee599c9be444cb123a059c203911a57dd69be659e4c7e9a59f521572b7c55')
    'inno-0614' = @('0.6.14', 'c68feae343dc6d381279f12a2d7200580669a47f94325c2743d0ca117d7014e2')
    'inno-068' = @('0.6.8', 'bdc86681c65cad06e4aa63e10079724d6a1c5b349a7bd06a7a3696a40c8902d2')
}
$old, $digest = $cases[$Baseline]
$new = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
if ([version]$new -le [version]$old) { throw "Expected upgrade, not reinstall: $old -> $new" }

$inno = $Baseline -like 'inno-*'
$family = if ($inno) { 'Hub' } else { 'Hub Preview' }
$prefix = if ($inno) { 'Hub-Setup' } else { 'Hub-Preview-Setup' }
$arp = if ($inno) { 'native.Hub_is1' } else { 'native.Hub.Preview_is1' }
$flags = if ($inno) { '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' } else { '/silent' }
$legacyFlags = if ($Baseline -like 'nsis-*') { '/S' } else { $flags }
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$state = "$env:LOCALAPPDATA\native"
$components = "$state\components"
$marker = "$components\native.hub.path"
$prefs = "$state\native.hub\catalog.json"
$startMenu = [Environment]::GetFolderPath('Programs')
$oldName = "$prefix-$old-x64.exe"
$oldSetup = Join-Path $env:RUNNER_TEMP $oldName
$newSetup = (Get-Item -LiteralPath (Join-Path $CandidateDir "$prefix-$new-x64.exe")).FullName

function Invoke-Installer([string]$File, [string]$Options) {
    $p = Start-Process -FilePath $File -ArgumentList $Options -PassThru
    $null = $p.Handle
    if (!$p.WaitForExit(180000)) { throw "Timed out: $File" }
    if ($p.ExitCode -ne 0) {
        # The upgrade fixture runs in a newly-created disposable Windows profile.
        # Report native-setup's OWN terminal diagnosis rather than a generic exit code.
        $log=Join-Path $env:LOCALAPPDATA 'native/setup/native.hub.log'
        if(Test-Path -LiteralPath $log -PathType Leaf){
            Write-Host 'native.hub setup log (last 12 lines):'
            Get-Content -LiteralPath $log -Tail 12 | ForEach-Object {Write-Host $_}
        }
        throw "Exit code $($p.ExitCode): $File; baseline=$Baseline"
    }
}
function Get-HubKeys {
    Get-ChildItem -LiteralPath $uninstall -ErrorAction SilentlyContinue |
        Where-Object { $_.PSChildName -in @('native.Hub_is1','native.Hub.Preview_is1') }
}
function Assert-Installation([string]$Version) {
    $keys = @(Get-HubKeys)
    if ($keys.Count -ne 1 -or $keys[0].PSChildName -ne $arp) { throw 'Unexpected parallel Hub registration' }
    $entry = Get-ItemProperty -LiteralPath "$uninstall\$arp"
    if ($entry.DisplayVersion -ne $Version) { throw "Expected $Version, found $($entry.DisplayVersion)" }
    $program = Join-Path $entry.InstallLocation 'Hub.exe'
    if (!(Test-Path -LiteralPath $program -PathType Leaf) -or [IO.File]::ReadAllText($marker) -ne $program) {
        throw 'Hub registration and executable differ'
    }
    $remover = Join-Path $entry.InstallLocation $(if ($inno) { 'unins000.exe' } else { 'Uninstall.exe' })
    if (!(Test-Path -LiteralPath $remover -PathType Leaf) -or !$entry.UninstallString.Contains($remover, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Invalid uninstaller registration'
    }
    $links = @(Get-ChildItem -LiteralPath $startMenu -Filter "$family.lnk" -File -Recurse)
    if ($links.Count -ne 1) { throw "Expected one Start menu shortcut, got $($links.Count)" }
    $shell = New-Object -ComObject WScript.Shell
    if ($shell.CreateShortcut($links[0].FullName).TargetPath -ne $program) { throw 'Shortcut target mismatch' }
    return @{ Program = $program; Link = $links[0].FullName }
}

if (@(Get-HubKeys).Count -or (Test-Path $state) -or (Get-Process Hub -ErrorAction SilentlyContinue)) {
    throw 'Expected a clean runner'
}
Invoke-WebRequest -Uri "https://github.com/native-rs/hub/releases/download/v$old/$oldName" -OutFile $oldSetup -MaximumRetryCount 2 -TimeoutSec 120
if ((Get-FileHash $oldSetup -Algorithm SHA256).Hash -ne $digest) { throw 'Historical installer hash mismatch' }
Invoke-Installer $oldSetup $legacyFlags
$before = Assert-Installation $old
$exe = $before.Program
if ((Get-FileHash $exe).Hash -eq $HubSha256) { throw 'Baseline already contains the new Hub.exe' }

# Seed an old profile and an unrelated disabled component's markers before upgrading.
$null = New-Item -ItemType Directory -Force -Path (Split-Path $prefs)
[IO.File]::WriteAllText($prefs, '{"list":true,"alphabetical":true,"automatic":false}')
$other = Join-Path $env:RUNNER_TEMP 'Flow.exe'
[IO.File]::WriteAllText($other, 'inert fixture; never launch')
[IO.File]::WriteAllText("$components\native.flow.path", $other)
[IO.File]::WriteAllText("$components\native.flow.off", '')
$note = Join-Path (Split-Path $exe) 'user.txt'
[IO.File]::WriteAllText($note, 'keep')
if (!(Test-Path $run)) { $null = New-Item -Path $run }
$startup = '"' + $exe + '"'
$null = New-ItemProperty -LiteralPath $run -Name 'native.hub' -PropertyType String -Value $startup
function Assert-UserState {
    $settings = Get-Content $prefs -Raw | ConvertFrom-Json
    if ($settings.list -ne $true -or $settings.alphabetical -ne $true -or $settings.automatic -ne $false) {
        throw 'Profile changed'
    }
    if ((Get-ItemPropertyValue $run -Name 'native.hub') -ne $startup) { throw 'Autostart changed' }
    if ([IO.File]::ReadAllText($note) -ne 'keep' -or [IO.File]::ReadAllText("$components\native.flow.path") -ne $other -or
        !(Test-Path "$components\native.flow.off") -or [IO.File]::ReadAllText($other) -ne 'inert fixture; never launch') {
        throw 'Changed user files or another component registration'
    }
}

function Snapshot-Hub {
    $oldDir=Split-Path $exe
    $all=[ordered]@{}
    foreach($f in (Get-ChildItem -LiteralPath $oldDir -Recurse -File -Force|Sort-Object FullName)){
        $all[[IO.Path]::GetRelativePath($oldDir,$f.FullName)]=(Get-FileHash -LiteralPath $f.FullName).Hash
    }
    $values=[ordered]@{};$key=Get-Item -LiteralPath "$uninstall\$arp"
    foreach($name in ($key.GetValueNames()|Sort-Object)){ $values[$name]=@($key.GetValueKind($name).ToString(),$key.GetValue($name)) }
    [ordered]@{files=$all;arp=$values;lnk=(Get-FileHash $before.Link).Hash;profile=(Get-FileHash $prefs).Hash;marker=(Get-FileHash $marker).Hash}|ConvertTo-Json -Depth 6 -Compress
}
function Assert-Snapshot([string]$Expected,[string]$Actual,[string]$Phase) {
    if($Actual -ceq $Expected){return}
    $left=$Expected|ConvertFrom-Json -AsHashtable
    $right=$Actual|ConvertFrom-Json -AsHashtable
    foreach($name in 'lnk','profile','marker'){
        if($right[$name] -cne $left[$name]){Write-Host "CHANGED $Phase / $name : $($left[$name]) -> $($right[$name])"}
    }
    foreach($section in 'files','arp'){
        $names=@(@($left[$section].Keys) + @($right[$section].Keys) | Sort-Object -Unique)
        foreach($name in $names){
            $old=$left[$section][$name]|ConvertTo-Json -Depth 6 -Compress
            $newValue=$right[$section][$name]|ConvertTo-Json -Depth 6 -Compress
            if($old -cne $newValue){Write-Host "CHANGED $Phase / $section / $name : $old -> $newValue"}
        }
    }
    # The original whole-snapshot equality remains the acceptance criterion.
    throw "Exact original changed: $Phase"
}
function Reject-Upgrade {
    $p=Start-Process $newSetup -ArgumentList $flags -PassThru
    try{$null=$p.Handle;if(!$p.WaitForExit(90000) -or $p.ExitCode -ne 1){throw 'Expected definite refusal with exit 1'}}finally{$p.Dispose()}
}
function Read-HistoricalCache([string]$Path) {
    if(Test-Path -LiteralPath $Path -PathType Container){Get-ChildItem -LiteralPath $Path -File -Recurse|Sort-Object FullName|Get-FileHash|ForEach-Object {"$($_.Path):$($_.Hash)"}}
}
# Keep old bundled tools and any user-owned files with legacy-looking names. Do not execute them.
if ($Baseline -like 'nsis-*') {
    $oldDir=Split-Path $exe
    $unowned=Join-Path $oldDir 'WebView2Loader.dll'
    if(Test-Path $unowned){throw 'Unexpected baseline file'}
    [IO.File]::WriteAllText($unowned,'foreign user-owned fixture')
    $cache=Join-Path $oldDir 'packages'
    $cacheExisted=Test-Path -LiteralPath $cache -PathType Container
    $oldCache=@(Read-HistoricalCache $cache)
    $expectedCount=if($Baseline -eq 'nsis-063'){0}else{9}
    if($oldCache.Count -ne $expectedCount){throw 'Unexpected original cache'}
    $exact=Snapshot-Hub
    # Catch a move followed by restoration as well as an altered final state.
    # Do not watch/inspect anything beyond this known disposable fixture folder.
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Concurrent;
using System.IO;
public sealed class HubOriginalWatch : IDisposable {
 readonly FileSystemWatcher watch; readonly ConcurrentQueue<string> moves=new ConcurrentQueue<string>();
 static bool IsOwned(string name) {return String.Equals(name,"Hub.exe",StringComparison.OrdinalIgnoreCase) || String.Equals(name,"gpui-apache.txt",StringComparison.OrdinalIgnoreCase) || String.Equals(name,"Uninstall.exe",StringComparison.OrdinalIgnoreCase);}
 public HubOriginalWatch(string dir) {
  watch=new FileSystemWatcher(dir);watch.IncludeSubdirectories=false;watch.NotifyFilter=NotifyFilters.FileName;
  watch.Deleted+=(s,e)=>{if(IsOwned(e.Name))moves.Enqueue("delete "+e.Name);};
  watch.Created+=(s,e)=>{if(IsOwned(e.Name))moves.Enqueue("create "+e.Name);};
  watch.Renamed+=(s,e)=>{if(IsOwned(e.OldName)||IsOwned(e.Name))moves.Enqueue("rename "+e.OldName+" to "+e.Name);};
  watch.Error+=(s,e)=>moves.Enqueue("watch error");
  watch.EnableRaisingEvents=true;
 }
 public string[] Events(){return moves.ToArray();}
 public void Dispose(){watch.Dispose();}
}
'@
    $trials=if($Baseline -ceq 'nsis-061'){3}else{1}
    foreach($n in 1..$trials){
        $watch=[HubOriginalWatch]::new($oldDir)
        try{
            $hold=[IO.File]::Open((Join-Path $oldDir 'Uninstall.exe'),[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
            try{Reject-Upgrade}finally{$hold.Dispose()}
            Start-Sleep -Milliseconds 300
            $moves=@($watch.Events())
        }finally{$watch.Dispose()}
        Assert-Snapshot $exact (Snapshot-Hub) "locked-$Baseline-pass-$n"
        if($moves.Count){throw "Original file name changed while locked: $($moves -join '; ')"}
        Write-Host "PASS lock preflight $Baseline ($n/$trials): no original file moved; exact files, ARP, shortcut, marker and preferences unchanged."
    }
    $notice=Join-Path $oldDir 'gpui-apache.txt'
    $origin=[IO.File]::ReadAllBytes($notice)
    try {
        [IO.File]::AppendAllText($notice,'modified fixture')
        $changed=Snapshot-Hub;Reject-Upgrade
        Assert-Snapshot $changed (Snapshot-Hub) "modified-origin-$Baseline"
    } finally { [IO.File]::WriteAllBytes($notice,$origin) }
    Assert-Snapshot $exact (Snapshot-Hub) "original-restored-$Baseline"
}

# The preceding production releases must survive failed same-family
# attempts before the normal update. An open read handle on the exact owned
# payload denies replacement. Do not kill processes, delete files or move roots.
if ($Baseline -in @('preview-0611','preview-0612','inno-0611','inno-0612','preview-0613','inno-0613','preview-0614','inno-0614')) {
    $exact=Snapshot-Hub
    $hold=[IO.File]::Open($exe,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try {
        $lockLog=Join-Path $env:RUNNER_TEMP 'hub-locked-payload.log'
        $lockFlags=if($inno){$flags+' /LOG="'+$lockLog+'"'}else{$flags}
        $p=Start-Process $newSetup -ArgumentList $lockFlags -PassThru
        try {
            $null=$p.Handle
            if(!$p.WaitForExit(120000) -or $p.ExitCode -eq 0){throw "Installer did not reject locked owned Hub payload: $Baseline"}
            Write-Host "Rejected locked $Baseline update with exit $($p.ExitCode)"
            if($inno -and ($p.ExitCode -ne 7 -or !(Select-String -LiteralPath $lockLog -SimpleMatch 'Hub update refused before writes: existing executable unavailable' -Quiet))){
                throw 'Expected a definite preinstallation refusal without shutting down the holder'
            }
        } finally { $p.Dispose() }
    } finally { $hold.Dispose() }
    Assert-Snapshot $exact (Snapshot-Hub) "same-family-refusal-$Baseline"
    $null=Assert-Installation $old
    Assert-UserState
}
# The initial client is closed; there is no intermediate installer or uninstallation.
Invoke-Installer $newSetup $flags
if($Baseline -like 'nsis-*'){
    $retained=@(Read-HistoricalCache $cache)
    if((Test-Path -LiteralPath $cache -PathType Container) -ne $cacheExisted){throw 'Historical cache folder changed'}
    if (($oldCache -join "`n") -cne ($retained -join "`n") -or [IO.File]::ReadAllText($unowned) -cne 'foreign user-owned fixture'){throw 'Legacy cache or unowned file changed'}
}
$after = Assert-Installation $new
if ($after.Program -ne $exe -or $after.Link -ne $before.Link) { throw 'Path or Start menu link changed' }
if ((Get-FileHash $exe).Hash -ne $HubSha256) { throw 'Registry advanced but the installed binary differs from this build' }
Assert-UserState
Start-Process -FilePath $after.Link
$until = [DateTime]::UtcNow.AddSeconds(35)
do {
    Start-Sleep -Milliseconds 500
    $apps = @(Get-Process Hub -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' -and $_.Responding })
} until ($apps.Count -eq 1 -or [DateTime]::UtcNow -gt $until)
if ($apps.Count -ne 1) { throw 'Could not open the upgraded Hub from the original Start menu shortcut' }
Assert-UserState
if (!$apps[0].CloseMainWindow() -or !$apps[0].WaitForExit(15000)) { throw 'Upgraded window did not close' }
Write-Host "PASS direct setup: $Baseline $old -> $new; EXE SHA-256, registry, SDK markers, shortcut launch, settings, autostart and user file verified."
