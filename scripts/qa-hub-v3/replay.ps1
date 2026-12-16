# Run only on a fresh hosted CI account. Never use a user's registration.
param(
    [ValidateSet('preview-066','nsis-060','nsis-061')][string]$Baseline,
    [Parameter(Mandatory)][string]$Candidate
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Only run on disposable GitHub-hosted Windows runners.'
}
$rows = @{
    'preview-066' = @('0.6.6','198ba305d25daac4f5e9b673953863c84b9353cf3e94f18aaf109309cbeae8fb')
    'nsis-060' = @('0.6.0','ef471e307c0a4f7d14b7317317200c279f452d399e32605ef80fc8a42baf6150')
    'nsis-061' = @('0.6.1','dbd5369b272ee561bc5a4e1b72ad83bb06e7fce18b9b5a7f8cd82b1a358bc603')
}
$version, $sha = $rows[$Baseline]
$arp = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$key = Join-Path $arp 'native.Hub.Preview_is1'
$normal = Join-Path $arp 'native.Hub_is1'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$state = Join-Path $env:LOCALAPPDATA 'native'
$marker = Join-Path $state 'components\native.hub.path'
$prefs = Join-Path $state 'native.hub\catalog.json'
$oldName = "Hub-Preview-Setup-$version-x64.exe"
$oldSetup = Join-Path $env:RUNNER_TEMP $oldName
$Candidate = (Resolve-Path -LiteralPath $Candidate).Path
$out = New-Item -ItemType Directory -Force 'hub-v3-qa'
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type -Path (Join-Path $PSScriptRoot 'SetupIcons.cs')
if ((Test-Path $key) -or (Test-Path $normal) -or (Test-Path $state)) { throw 'Expected a clean runner' }

function Run($file,[string]$argsText,[int]$expect) {
    $p=Start-Process -FilePath $file -ArgumentList $argsText -PassThru
    $null=$p.Handle
    if(!$p.WaitForExit(60000)) { throw "Timed out: $file" }
    if($p.ExitCode -ne $expect) { throw "$file exit: $($p.ExitCode), expected: $expect" }
}
function Wait-ForWindow($p) {
    for ($i=0;$i -lt 100;$i++) {
        $p.Refresh()
        if ($p.HasExited) { throw "Exited before showing a window: $($p.ExitCode)" }
        if ($p.MainWindowHandle -ne 0) { return $p.MainWindowHandle }
        Start-Sleep -Milliseconds 250
    }
    throw "No window for process $($p.Id)"
}
function IconDigest([IntPtr]$handle) {
    $bm = [Drawing.Icon]::FromHandle($handle).ToBitmap()
    $sb = [Text.StringBuilder]::new()
    $transparent=0; $visible=0
    try {
        for ($y=0; $y -lt $bm.Height; $y++) {
            for ($x=0; $x -lt $bm.Width; $x++) {
                $c=$bm.GetPixel($x,$y)
                if ($c.A -eq 0) { $transparent++; $null=$sb.Append("0,") }
                else { if($c.A -gt 127){$visible++}; $null=$sb.Append($c.ToArgb()).Append(',') }
            }
        }
        if ($transparent -lt 4 -or $visible -lt 4) { throw 'Opaque or blank icon' }
        $sb.ToString()
    } finally { $bm.Dispose() }
}
function Capture($name) {
    $rect=[Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap=[Drawing.Bitmap]::new($rect.Width,$rect.Height)
    $graphics=[Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($rect.Left,$rect.Top,0,0,$bitmap.Size)
        $bitmap.Save((Join-Path $out.FullName "$name.png"),[Drawing.Imaging.ImageFormat]::Png)
    } finally { $graphics.Dispose();$bitmap.Dispose() }
}
function Snapshot($homeDir) {
    [pscustomobject]@{
        Registry = Get-ItemProperty $key | Select-Object DisplayVersion,DisplayIcon,InstallLocation,UninstallString,QuietUninstallString,Publisher
        Startup = Get-ItemPropertyValue $run -Name 'native.hub'
        Profile = (Get-FileHash $prefs).Hash
        Marker = [IO.File]::ReadAllText($marker)
        Files = @(Get-ChildItem -LiteralPath $homeDir -Recurse -Force -File | Sort-Object FullName | ForEach-Object { "$($_.FullName):$((Get-FileHash -LiteralPath $_.FullName).Hash)" })
    } | ConvertTo-Json -Depth 6 -Compress
}
function Assert-Installation([string]$expect,[string]$expectedExe) {
    if ((Test-Path $normal) -or !(Test-Path $key)) { throw 'Wrong or duplicate ARP key' }
    $entry = Get-ItemProperty $key
    $actual = Join-Path $entry.InstallLocation 'Hub.exe'
    if ($entry.DisplayVersion -ne $expect -or $actual -ne $expectedExe -or [IO.File]::ReadAllText($marker) -ne $actual) {
        throw 'Hub path, version or marker changed'
    }
    $uninstall = Join-Path $entry.InstallLocation 'Uninstall.exe'
    if (!(Test-Path -LiteralPath $uninstall -PathType Leaf) -or !$entry.UninstallString.Contains($uninstall,[StringComparison]::OrdinalIgnoreCase)) { throw 'Wrong uninstall entry' }
    $programs = [Environment]::GetFolderPath('Programs')
    $links = @(Get-ChildItem -LiteralPath $programs -Filter 'Hub Preview.lnk' -Recurse -File)
    if ($links.Count -ne 1) { throw "Expected one Hub Preview link in $programs, found $($links.Count)" }
    $linkTarget=[SetupIcons]::ReadLink($links[0].FullName)
    if ($linkTarget -ne $actual) { throw "Shortcut $($links[0].FullName) points to '$linkTarget', expected '$actual'" }
    return $links[0].FullName
}
Invoke-WebRequest -Uri "https://github.com/native-rs/hub/releases/download/v$version/$oldName" -OutFile $oldSetup -MaximumRetryCount 2 -TimeoutSec 120
if ((Get-FileHash $oldSetup).Hash -ne $sha) { throw 'Historical installer hash changed' }
$dir = Join-Path $env:RUNNER_TEMP 'Hub Preview тест'
$exe = Join-Path $dir 'Hub.exe'
Run $oldSetup $(if ($Baseline -eq 'preview-066') { "/silent /dir=`"$dir`"" } else { "/S /D=$dir" }) 0
$oldLink = Assert-Installation $version $exe
$uninstall = Join-Path $dir 'Uninstall.exe'
$oldUninstallerHash = (Get-FileHash $uninstall).Hash
New-Item -ItemType Directory -Force (Split-Path $prefs) | Out-Null
[IO.File]::WriteAllText($prefs,'{"list":true,"alphabetical":true,"automatic":false}')
[IO.File]::WriteAllText((Join-Path $dir 'user.txt'),'не удалять')
$runValue = '"'+$exe+'"'
if(!(Test-Path $run)) { $null=New-Item -Path $run }
$null=New-ItemProperty $run -Name 'native.hub' -PropertyType String -Value $runValue
$before = Snapshot $dir

$wizard = Start-Process $Candidate -PassThru
$hwnd = Wait-ForWindow $wizard
[void][SetupIcons]::SetForegroundWindow($hwnd)
Start-Sleep -Milliseconds 400
if ([SetupIcons]::GetForegroundWindow() -ne $hwnd) { throw 'Commit evidence would capture another window; retry in a fresh runner.' }
$hicons = [SetupIcons]::Read($Candidate,(Resolve-Path assets/mark.ico).Path,$hwnd)
for ($i=0; $i -lt 6; $i+=3) {
    $expectedIcon = IconDigest $hicons[$i+1]
    if ((IconDigest $hicons[$i]) -cne $expectedIcon -or (IconDigest $hicons[$i+2]) -cne $expectedIcon) { throw 'Window/class icon and Hub resource differ' }
}
if ([SetupIcons]::FindWindowW('Shell_TrayWnd',[IntPtr]::Zero) -eq 0) { throw 'Explorer taskbar not available for evidence' }
Capture 'wizard-desktop-and-taskbar-before'
[SetupIcons]::Click($hwnd,2)
if (!$wizard.WaitForExit(12000) -or $wizard.ExitCode) { throw 'Cancel failed' }
if ((Snapshot $dir) -cne $before) { throw 'Simply opening/cancelling the V3 wizard touched the installation.' }

# Hold exactly the installed image instead of forcing an app to exit.
# Holding the file also keeps the baseline deterministic across old UI variants.
$file = [IO.File]::Open($exe,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
try {
    Run $Candidate '/silent /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /RESTARTAPPLICATIONS /S' 1
} finally { $file.Dispose() }
if ((Snapshot $dir) -cne $before) { throw 'Busy refusal changed files, registry, autostart, marker, or profile' }

$wizard = Start-Process $Candidate -PassThru
$hwnd = Wait-ForWindow $wizard
[SetupIcons]::Click($hwnd,1)
for ($i=0; $i -lt 100; $i++) {
    if ($wizard.HasExited) { throw "Setup exited before showing completion: $($wizard.ExitCode)" }
    if ((Get-ItemPropertyValue $key -Name DisplayVersion) -eq '0.6.7' -and [SetupIcons]::IsWindowVisible([SetupIcons]::GetDlgItem($hwnd,2))) { break }
    Start-Sleep -Milliseconds 250
}
if ((Get-ItemPropertyValue $key -Name DisplayVersion) -ne '0.6.7') { throw 'Upgrade never registered; see setup log' }
[SetupIcons]::Click($hwnd,2)
if (!$wizard.WaitForExit(60000) -or $wizard.ExitCode) { throw 'Interactive install did not finish' }
$newLink = Assert-Installation '0.6.7' $exe
if ($newLink -cne $oldLink -or (Get-FileHash $exe).Hash -ne '170A987237EF2BE4FCFDFE0DF46A28FCA1416B913C3364EDF06C342C2EC0EEFB' -or
    (Get-FileHash $uninstall).Hash -eq $oldUninstallerHash -or (Get-ItemPropertyValue $run -Name 'native.hub') -ne $runValue -or
    [IO.File]::ReadAllText($prefs) -cne '{"list":true,"alphabetical":true,"automatic":false}' -or
    [IO.File]::ReadAllText((Join-Path $dir 'user.txt')) -cne 'не удалять') { throw 'Upgrade state differs' }
$app=Start-Process $exe -PassThru
$null=Wait-ForWindow $app
if (!$app.CloseMainWindow() -or !$app.WaitForExit(16000)) { throw 'New Hub did not exit from its normal close path' }
Run $uninstall '/silent' 0
if ((Test-Path $key) -or (Test-Path $exe) -or !(Test-Path $prefs) -or !(Test-Path (Join-Path $dir 'user.txt'))) { throw 'Uninstall failed or deleted user data' }
Write-Host "PASS $Baseline -> Hub 0.6.7 Preview V3: custom path, one ARP and shortcut, busy/refusal+retry, exact binary, transparent branded EXE and window icon, uninstall retains profile and local file."
