param([Parameter(Mandatory)][ValidateSet('none','sdk032','sdk033','inno010')][string]$Case)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or
    $env:GITHUB_REF -cne 'refs/heads/qa/hub-067-final-gui') { throw 'Disposable hosted GUI QA only.' }
$out = (New-Item -ItemType Directory -Force 'hub-gui-evidence').FullName
$work = (New-Item -ItemType Directory (Join-Path $env:RUNNER_TEMP ('hub-gui-'+$Case))).FullName
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$native = Join-Path $env:LOCALAPPDATA 'native'
if (Test-Path -LiteralPath $native) { throw 'Expected no native profile on the clean hosted runner.' }
function Get-Setup([string]$Repository, [string]$Tag, [string]$Name, [long]$Bytes, [string]$Digest) {
    $outFile = Join-Path $work $Name
    Invoke-WebRequest -Uri "https://github.com/native-rs/$Repository/releases/download/$Tag/$Name" -OutFile $outFile -MaximumRetryCount 2 -TimeoutSec 90
    if ((Get-Item -LiteralPath $outFile).Length -ne $Bytes -or (Get-FileHash -LiteralPath $outFile -Algorithm SHA256).Hash -ine $Digest) {
        throw "$Name does not match the approved public asset."
    }
    return $outFile
}
function Run-Setup([string]$Exe,[string[]]$Options) {
    $info = [Diagnostics.ProcessStartInfo]::new($Exe)
    $info.UseShellExecute = $false
    foreach ($arg in $Options) { $info.ArgumentList.Add($arg) }
    $p=[Diagnostics.Process]::Start($info)
    try {
        if (!$p.WaitForExit(90000)) { $p.Kill(); throw "Timed out: $Exe" }
        if ($p.ExitCode -ne 0) { throw "Setup exit $($p.ExitCode): $Exe" }
    } finally { $p.Dispose() }
}
$h = Get-Setup 'hub' 'v0.6.6' 'Hub-Preview-Setup-0.6.6-x64.exe' 19083331 '198ba305d25daac4f5e9b673953863c84b9353cf3e94f18aaf109309cbeae8fb'
Run-Setup $h @('/silent')
$hubKey = Get-ItemProperty -LiteralPath "$uninstall\native.Hub.Preview_is1"
$hubExe = Join-Path $hubKey.InstallLocation 'Hub.exe'
if ($hubKey.DisplayVersion -ne '0.6.6' -or !(Test-Path $hubExe)) { throw 'Exact Hub setup was not installed.' }
$upgrade=(Get-Item hub-setup/Hub-Preview-Setup-0.6.7-x64.exe).FullName
Run-Setup $upgrade @('/silent')
$hubKey = Get-ItemProperty -LiteralPath "$uninstall\native.Hub.Preview_is1"
if ($hubKey.DisplayVersion -ne '0.6.7' -or
    (Join-Path $hubKey.InstallLocation 'Hub.exe') -ne $hubExe -or !(Test-Path $hubExe)) {
    throw 'Hub did not upgrade cleanly from 0.6.6'
}
# Install the same known Path baseline as on the user's Updates tab.
$ph = Get-Setup 'path' 'v0.3.71' 'Path-Rebuilt-Preview-Setup-0.3.71.exe' 48407253 'e2cc293a1d19fb71b0a9265a306454028a1331c354077e10dcdc50b5fd8e3a7c'
Run-Setup $ph @('/silent',("/DIR="+(Join-Path $work 'Path QA Test')))
if ($Case -eq 'sdk032') {
    $p = Get-Setup 'pack' 'v0.3.2' 'Pack-Preview-Setup-0.3.2-x64.exe' 6417381 'e04de2a32be7d714ed7dca974d6b81cbbf81728db570108d6be4ecc074a0a5a7'
    Run-Setup $p @('/silent',("/DIR="+(Join-Path $work 'Pack Test папка')))
} elseif ($Case -eq 'sdk033') {
    $p = Get-Setup 'pack' 'v0.3.3' 'Pack-Preview-Setup-0.3.3-x64.exe' 6418909 'e528a38ea638c616c8686befec27c2b64707552396ebd7527ea4acd3c60ba184'
    Run-Setup $p @('/silent')
} elseif ($Case -eq 'inno010') {
    $p = Get-Setup 'pack' 'v0.1.0-preview' 'Pack-Setup-0.1.0-x64.exe' 6212351 '8ed4c540ba998e13ad9d3286c3467ba8fc749285f43805256c897b09236c6c2a'
    Run-Setup $p @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART')
}
$marker = Join-Path $native 'components\native.pack.path'
$selection = @(foreach ($id in 'native.Pack_is1','native.Pack.Preview_is1','native.Path.Rebuilt.Preview_is1') {
    $arp = Get-ItemProperty -LiteralPath (Join-Path $uninstall $id) -ErrorAction SilentlyContinue
    if ($arp) { @{ id=$id; version=$arp.DisplayVersion; location=$arp.InstallLocation
                   executable_exists=Test-Path -LiteralPath (Join-Path $arp.InstallLocation 'Pack.exe')
                   path_current_exists=Test-Path -LiteralPath (Join-Path $arp.InstallLocation 'current\Path.exe') } }
})
$packRow = @($selection | Where-Object { $_.id -like 'native.Pack*' })
$expectedVersion = @{ none=''; sdk032='0.3.2'; sdk033='0.3.3'; inno010='0.1.0' }[$Case]
if (($Case -eq 'none' -and $packRow.Count) -or ($Case -ne 'none' -and
    ($packRow.Count -ne 1 -or $packRow[0].version -ne $expectedVersion -or !$packRow[0].executable_exists))) {
    $selection | ConvertTo-Json -Depth 4 | Write-Host
    throw 'Unexpected Pack baseline: do not infer GUI evidence.'
}
$prefs=Join-Path $native 'native.hub\catalog.json'
$null=New-Item -ItemType Directory -Force (Split-Path $prefs)
# Disable automatic launch-time checks so F5 is unambiguously the manual entry point.
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content -LiteralPath $prefs -Encoding utf8NoBOM
$installed = @{
    case=$Case; version=$hubKey.DisplayVersion; apps=$selection; os=[Environment]::OSVersion.VersionString;
    marker=if(Test-Path $marker){(Get-Content -LiteralPath $marker -Raw).Trim()}else{$null}
}
$installed | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $out 'baseline.json') -Encoding utf8NoBOM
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
$start=[Environment]::GetFolderPath('Programs')
$link = @(Get-ChildItem -LiteralPath $start -Filter 'Hub Preview.lnk' -File -Recurse)
$shell=New-Object -ComObject WScript.Shell
if ($link.Count -ne 1 -or $shell.CreateShortcut($link[0].FullName).TargetPath -ne $hubExe) { throw 'Unexpected Start menu Hub entry.' }
Start-Process -FilePath $link[0].FullName
$app=$null
$end=[DateTime]::UtcNow.AddSeconds(35)
do {
    Start-Sleep -Milliseconds 500
    $apps=@(Get-Process Hub -ErrorAction SilentlyContinue | Where-Object {
        $_.Path -eq $hubExe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' -and $_.Responding
    })
    if ($apps.Count -eq 1) { $app=$apps[0]; break }
} until([DateTime]::UtcNow -gt $end)
if (!$app) { throw 'Hub did not launch into its actual UI.' }
$hwnd=$app.MainWindowHandle
[void][HubUi]::ShowWindow($hwnd,3)
function Focus-Hub {
    [void]$shell.AppActivate($app.Id); [void][HubUi]::SetForegroundWindow($hwnd)
    Start-Sleep -Milliseconds 400
    if ([HubUi]::GetForegroundWindow() -ne $hwnd) { throw 'Hub is not in the foreground.' }
}
function Screenshot([string]$Name) {
    $r=New-Object HubUi+Rect; $origin=New-Object HubUi+Point
    if (![HubUi]::GetClientRect($hwnd,[ref]$r) -or ![HubUi]::ClientToScreen($hwnd,[ref]$origin) -or $r.Right -lt 400) {
        throw 'Hub client area is not available.'
    }
    $bitmap=[Drawing.Bitmap]::new($r.Right,$r.Bottom)
    $g=[Drawing.Graphics]::FromImage($bitmap)
    try {
        $g.CopyFromScreen($origin.X,$origin.Y,0,0,$bitmap.Size)
        $bitmap.Save((Join-Path $out "$Name.png"),[Drawing.Imaging.ImageFormat]::Png)
    } finally { $g.Dispose(); $bitmap.Dispose() }
}
function Click-PackAction {
    Focus-Hub
    $rect=New-Object HubUi+Rect; $origin=New-Object HubUi+Point
    if (![HubUi]::GetClientRect($hwnd,[ref]$rect) -or ![HubUi]::ClientToScreen($hwnd,[ref]$origin) -or
        $rect.Right -ne 1024 -or $rect.Bottom -ne 720) { throw 'Cannot locate the witnessed Pack row safely.' }
    [void][HubUi]::SetCursorPos($origin.X+908,$origin.Y+285)
    Start-Sleep -Milliseconds 180
    [HubUi]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [HubUi]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
}
try {
    Focus-Hub
    Screenshot '00-catalog-before'
    $shell.SendKeys('^4')
    Start-Sleep -Milliseconds 600
    Screenshot '01-updates-before'
    $shell.SendKeys('{F5}')
    Start-Sleep -Seconds 20
    Screenshot '02-updates-after-f5'
    Start-Sleep -Seconds 12
    Screenshot '03-updates-settled'
    if ($Case -in 'none','sdk033') {
        $shell.SendKeys('^f')
        Start-Sleep -Milliseconds 400
        $shell.SendKeys('Pack')
        Start-Sleep -Milliseconds 700
        Screenshot '04-pack-search'
        [void]$app.CloseMainWindow()
        if (!$app.WaitForExit(15000)) { throw 'Hub did not close when asked.' }
        return
    }
    Click-PackAction
    $end=[DateTime]::UtcNow.AddSeconds(35)
    $downloads=Join-Path $native 'native.hub\updates'
    $staged=$false
    do {
        Start-Sleep -Seconds 1
        $asset=@(Get-ChildItem -LiteralPath $downloads -Recurse -Filter 'Pack-Preview-Setup-0.3.3-x64.exe' -ErrorAction SilentlyContinue)
        if ($asset.Count -eq 1 -and $asset[0].Length -eq 6418909) {
            $staged = (Get-FileHash -LiteralPath $asset[0].FullName -Algorithm SHA256).Hash -ieq 'e528a38ea638c616c8686befec27c2b64707552396ebd7527ea4acd3c60ba184'
        }
    } until($staged -or [DateTime]::UtcNow -gt $end)
    if (!$staged) { Screenshot '04-download-not-found'; throw 'Did not find checked Pack DLL/EXE after clicking the Pack row.' }
    Start-Sleep -Seconds 2
    Screenshot '04-checked'
    Click-PackAction
    Start-Sleep -Milliseconds 900
    Screenshot '05-confirmation'
    if ($Case -eq 'inno010' -and ((Test-Path -LiteralPath "$uninstall\native.Pack.Preview_is1") -or
        (Get-ItemProperty -LiteralPath "$uninstall\native.Pack_is1").DisplayVersion -ne '0.1.0')) {
        throw 'Approaching the confirmation changed an installation.'
    }

    $before=$packRow[0].location
    $oldHash=(Get-FileHash (Join-Path $before 'Pack.exe')).Hash
    if ([HubUi]::GetForegroundWindow() -ne $hwnd) { throw 'Hub not in foreground' }
    $shell.SendKeys('{ENTER}')
    $end=[DateTime]::UtcNow.AddSeconds(25)
    do {
        Start-Sleep -Milliseconds 400
        $wizard=Get-Process -Name 'Pack-Preview-Setup-0.3.3-x64' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $asset[0].FullName -and $_.MainWindowHandle }
    } until ($wizard -or [DateTime]::UtcNow -gt $end)
    if (!$wizard) { throw 'No Pack wizard after confirmation' }
    [void]$shell.AppActivate($wizard.Id)
    Start-Sleep -Milliseconds 700
    if ([HubUi]::GetForegroundWindow() -ne $wizard.MainWindowHandle) { throw 'Wrong foreground setup.' }
    Screenshot '06-wizard'
    $origin=New-Object HubUi+Point
    if (![HubUi]::ClientToScreen($hwnd,[ref]$origin) -or [HubUi]::GetForegroundWindow() -ne $wizard.MainWindowHandle) {
        throw 'Expected the inspected V3 setup window'
    }
    [void][HubUi]::SetCursorPos($origin.X+716,$origin.Y+482)
    Start-Sleep -Milliseconds 180
    [HubUi]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [HubUi]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    $end=[DateTime]::UtcNow.AddSeconds(30)
    $sdk="$uninstall\native.Pack.Preview_is1"
    while ((Get-ItemProperty $sdk -ErrorAction SilentlyContinue).DisplayVersion -ne '0.3.3' -and [DateTime]::UtcNow -lt $end) {Start-Sleep -Milliseconds 300}
    Start-Sleep -Seconds 2
    Screenshot '07-done'
    if (!$wizard.HasExited -and [HubUi]::GetForegroundWindow() -eq $wizard.MainWindowHandle) { $shell.SendKeys('{ESC}') }
    if (!$wizard.WaitForExit(6000) -or $wizard.ExitCode) { throw 'Wizard did not finish normally' }
    Start-Sleep -Seconds 2
    Focus-Hub; Screenshot '08-back-in-hub'
    $current=Get-ItemProperty $sdk
    $newExe=Join-Path $current.InstallLocation 'Pack.exe'
    if ($current.DisplayVersion -ne '0.3.3' -or (Get-Content $marker -Raw).Trim() -ne $newExe -or !(Test-Path $newExe)) {
        throw 'Missing Pack SDK registration'
    }
    if ($Case -eq 'inno010') {
        if ($before -eq $current.InstallLocation -or $oldHash -ne (Get-FileHash (Join-Path $before 'Pack.exe')).Hash -or
          (Get-ItemProperty "$uninstall\native.Pack_is1").DisplayVersion -ne '0.1.0') { throw 'Unexpected change to Inno' }
    } elseif ($before -ne $current.InstallLocation -or $oldHash -eq (Get-FileHash $newExe).Hash) {
        throw 'SDK upgrade did not replace Pack in the same folder'
    }
    @{old=$before; location=$current.InstallLocation; version=$current.DisplayVersion; marker=$newExe; hash=(Get-FileHash $newExe).Hash} |
        ConvertTo-Json | Set-Content (Join-Path $out 'pack-after.json')


    Focus-Hub
    $shell.SendKeys('{F5}')
    Start-Sleep -Seconds 20
    Screenshot '09-checked-again'
    [void]$app.CloseMainWindow()
    if (!$app.WaitForExit(15000)) { throw 'Hub did not close when asked.' }
} catch { Screenshot 'failure'; throw } finally {
    if (!$app.HasExited) { [void]$app.CloseMainWindow() }
}
