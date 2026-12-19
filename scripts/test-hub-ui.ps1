# Real GUI acceptance of the release build. Network and package identities are pinned;
# never run against an existing Windows user profile.
param(
    [Parameter(Mandatory)][string]$CandidateDir,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$HubSha256
)
$ErrorActionPreference='Stop'
if (!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_EVENT_NAME -cne 'pull_request') {
    throw 'Only run on the disposable hosted Windows machine.'
}
$native=Join-Path $env:LOCALAPPDATA 'native'
if (Test-Path $native) {throw 'Expected a fresh profile.'}
$out=(New-Item -ItemType Directory -Force spinner-evidence).FullName
function Run-Setup([string]$File, [string]$Flags) {
    $p=Start-Process $File -ArgumentList $Flags -PassThru
    try {
        $null=$p.Handle
        if (!$p.WaitForExit(90000) -or $p.ExitCode) {throw "Setup failed: $File"}
    } finally { $p.Dispose() }
}
function Setup-Fixture([string]$Repo,[string]$Version,[string]$Name,[long]$Length,[string]$Hash) {
    $file=Join-Path $env:RUNNER_TEMP $Name
    Invoke-WebRequest "https://github.com/native-rs/$Repo/releases/download/v$Version/$Name" -OutFile $file -MaximumRetryCount 2 -TimeoutSec 90
    if ((Get-Item $file).Length -ne $Length -or (Get-FileHash $file).Hash -ine $Hash) {throw "Unverified fixture $Name"}
    Run-Setup $file '/silent'
}
Setup-Fixture 'pack' '0.3.2' 'Pack-Preview-Setup-0.3.2-x64.exe' 6417381 'e04de2a32be7d714ed7dca974d6b81cbbf81728db570108d6be4ecc074a0a5a7'
$version=(Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
$setup=(Get-Item -LiteralPath (Join-Path $CandidateDir "Hub-Setup-$version-x64.exe")).FullName
Run-Setup $setup '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
$uninstall='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$hubArp=Get-ItemProperty -LiteralPath "$uninstall\native.Hub_is1"
$exe=Join-Path $hubArp.InstallLocation 'Hub.exe'
$hubMarker=Join-Path $native 'components/native.hub.path'
if ($hubArp.DisplayVersion -ne $version -or
    [IO.File]::ReadAllText($hubMarker) -ne $exe -or (Get-FileHash $exe).Hash -ine $HubSha256) {
    throw 'Hub was not installed from the exact standard build.'
}
$prefs=Join-Path $native 'native.hub/catalog.json'
$null=New-Item -ItemType Directory -Force (Split-Path $prefs)
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content -LiteralPath $prefs -Encoding utf8NoBOM
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SpinnerUi {
  [StructLayout(LayoutKind.Sequential)] public struct Point {public int X; public int Y;}
  [StructLayout(LayoutKind.Sequential)] public struct Rect {public int Left; public int Top; public int Right; public int Bottom;}
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd,int cmd);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
  [DllImport("user32.dll")] public static extern IntPtr GetShellWindow();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd,out uint pid);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint x,uint y,uint data,UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point p);
  [DllImport("user32.dll", EntryPoint="SystemParametersInfoW")] public static extern bool ReadPreference(uint action,uint param,out int flag,uint change);
  [DllImport("user32.dll", EntryPoint="SystemParametersInfoW")] public static extern bool SetPreference(uint action,uint param,IntPtr flag,uint change);
}
'@
[void][SpinnerUi]::SetProcessDPIAware()
[int]$originalMotion=0
if (![SpinnerUi]::ReadPreference(0x1042,0,[ref]$originalMotion,0)) {throw 'Cannot read runner motion preference.'}
function Motion([bool]$Enable) {
    if (![SpinnerUi]::SetPreference(0x1043,0,[IntPtr][int]$Enable,0)) {throw 'Cannot set runner motion fixture.'}
    [int]$value=0
    if (![SpinnerUi]::ReadPreference(0x1042,0,[ref]$value,0) -or [bool]$value -ne $Enable) {throw 'Runner motion fixture did not take effect.'}
}
$shell=New-Object -ComObject WScript.Shell
$start=[Environment]::GetFolderPath('Programs')
$link=@(Get-ChildItem -LiteralPath $start -Filter 'Hub.lnk' -File -Recurse)
if ($link.Count -ne 1 -or $shell.CreateShortcut($link[0].FullName).TargetPath -ne $exe) {
    throw 'Installed Hub Start menu shortcut mismatch.'
}
function Open-Hub([string]$PendingProxy='') {
    if (!$PendingProxy) {
        Start-Process -FilePath $link[0].FullName
    } else {
        # Per-process only. Use the same hash-checked installed executable; never
        # change the system proxy, the endpoints the program trusts, or TLS.
        $launch=[Diagnostics.ProcessStartInfo]::new($exe)
        $launch.UseShellExecute=$false
        $launch.Environment['HTTPS_PROXY']=$PendingProxy
        $launch.Environment.Remove('NO_PROXY') | Out-Null
        $started=[Diagnostics.Process]::Start($launch)
        $started.Dispose()
    }
    $end=[DateTime]::UtcNow.AddSeconds(35)
    do {
        Start-Sleep -Milliseconds 400
        $matches=@(Get-Process Hub -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' })
        if ($matches.Count -eq 1) {return $matches[0]}
    } until([DateTime]::UtcNow -gt $end)
    throw 'Could not open Hub.'
}
function Focus-Hub {
    [void]$shell.AppActivate($app.Id); [void][SpinnerUi]::SetForegroundWindow($hwnd)
    Start-Sleep -Milliseconds 400
    if ([SpinnerUi]::GetForegroundWindow() -ne $hwnd) {throw 'Hub is not in the foreground.'}
}
function Frame {
    $r=New-Object SpinnerUi+Rect; $origin=New-Object SpinnerUi+Point
    if (![SpinnerUi]::GetClientRect($hwnd,[ref]$r) -or ![SpinnerUi]::ClientToScreen($hwnd,[ref]$origin) -or $r.Right -ne 1024 -or $r.Bottom -ne 720) {
        throw 'Hub client area must be 1024 × 720 for this smoke.'
    }
    $bitmap=[Drawing.Bitmap]::new($r.Right,$r.Bottom)
    $g=[Drawing.Graphics]::FromImage($bitmap)
    try { $g.CopyFromScreen($origin.X,$origin.Y,0,0,$bitmap.Size) } finally { $g.Dispose() }
    return $bitmap
}
function Ck-Region([Drawing.Bitmap]$Bitmap,[Drawing.Rectangle]$Rect) {
    $slice=$Bitmap.Clone($Rect,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $stream=[IO.MemoryStream]::new()
    try {
        $slice.Save($stream,[Drawing.Imaging.ImageFormat]::Png)
        return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream.ToArray()))
    } finally { $slice.Dispose(); $stream.Dispose() }
}
function Is-Ring([Drawing.Bitmap]$Bitmap) {
    $dark=0
    for ($y=383;$y -lt 423;$y++) {
        for ($x=596;$x -lt 631;$x++) {
            if ($Bitmap.GetPixel($x,$y).R -lt 140) { $dark++ }
        }
    }
    return $dark -ge 10
}
function Watch-Ring {
    $end=[DateTime]::UtcNow.AddSeconds(3)
    do {
        $shot=Frame
        if (Is-Ring $shot) {return $shot}
        $shot.Dispose(); Start-Sleep -Milliseconds 30
    } until([DateTime]::UtcNow -gt $end)
    $shot=Frame
    $shot.Save((Join-Path $out 'first-ring-failure.png'),[Drawing.Imaging.ImageFormat]::Png)
    $shot.Dispose()
    throw 'The first-check ring was not visible.'
}
function Wait-Settled {
    $end=[DateTime]::UtcNow.AddSeconds(100)
    do {
        Start-Sleep -Milliseconds 400
        $shot=Frame
        if (!(Is-Ring $shot)) {return $shot}
        $shot.Dispose()
    } until([DateTime]::UtcNow -gt $end)
    throw 'The first-check ring did not stop.'
}
$rect=[Drawing.Rectangle]::new(596,383,35,40)
$rows=[Drawing.Rectangle]::new(237,201,550,56)
# Hold only the test child's first connection on loopback. We do not forward,
# parse, or answer it. The regular checks below still use the real GitHub feed.
function Check-BusyRing([bool]$Animated) {
    $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
    $peer=$null; $app=$null
    try {
        $listener.Start()
        $accept=$listener.AcceptTcpClientAsync()
        Motion $Animated
        $app=Open-Hub "http://127.0.0.1:$($listener.LocalEndpoint.Port)"
        $hwnd=$app.MainWindowHandle
        [void][SpinnerUi]::ShowWindow($hwnd,3)
        Focus-Hub
        [void][SpinnerUi]::SetCursorPos(5,5)
        $shell.SendKeys('^4'); Start-Sleep -Milliseconds 350
        $shell.SendKeys('{F5}')
        $a=Watch-Ring
        try {
            if (!$accept.Wait(3000)) {throw 'Hub did not reach the pending-check fixture.'}
            $peer=$accept.GetAwaiter().GetResult()
            $name=if ($Animated) {'01-first.png'} else {'05-reduced-motion.png'}
            $a.Save((Join-Path $out $name),[Drawing.Imaging.ImageFormat]::Png)
            $fingerprint=Ck-Region $a $rect
            $changed=$false
            # Compare the ring only, not the mouse/background; keep the exact
            # same checks for both Windows motion preferences.
            for ($frame=1; $frame -le 3; $frame++) {
                Start-Sleep -Milliseconds 90
                $b=Frame
                try {
                    if (!(Is-Ring $b)) {throw 'The ring disappeared while the fixture was still holding the request.'}
                    if ((Ck-Region $b $rect) -ne $fingerprint) {
                        if (!$Animated) {
                            $b.Save((Join-Path $out '05b-motion-violation.png'),[Drawing.Imaging.ImageFormat]::Png)
                            throw 'The indicator changed while Windows animation effects were off.'
                        }
                        if (!$changed) {$b.Save((Join-Path $out '02-rotated.png'),[Drawing.Imaging.ImageFormat]::Png)}
                        $changed=$true
                    }
                    if (!$Animated -and $frame -eq 3) {
                        $b.Save((Join-Path $out '05b-reduced-motion-last.png'),[Drawing.Imaging.ImageFormat]::Png)
                    }
                } finally { $b.Dispose() }
            }
            if ($Animated -and !$changed) {throw 'No visible rotation across four busy frames.'}
        } finally { $a.Dispose() }
    } finally {
        if ($peer) {$peer.Dispose()}
        $listener.Stop()
        if ($app -and !$app.HasExited -and (!$app.CloseMainWindow() -or !$app.WaitForExit(15000))) {
            throw 'The motion fixture Hub did not close.'
        }
    }
}

$app=$null
try {
    Check-BusyRing $true
    Check-BusyRing $false
    Motion $true
    $app=Open-Hub; $hwnd=$app.MainWindowHandle
    [void][SpinnerUi]::ShowWindow($hwnd,3)
    Focus-Hub
    [void][SpinnerUi]::SetCursorPos(5,5)
    $shell.SendKeys('^4'); Start-Sleep -Milliseconds 350
    $shell.SendKeys('{F5}')
    $settled=Wait-Settled
    try {
        $settled.Save((Join-Path $out '03-finished.png'),[Drawing.Imaging.ImageFormat]::Png)
        $expected=Ck-Region $settled $rows
        $shell.SendKeys('{F5}')
        Start-Sleep -Milliseconds 220
        $again=Frame
        try {
            $again.Save((Join-Path $out '04-repeat.png'),[Drawing.Imaging.ImageFormat]::Png)
            if ((Ck-Region $again $rows) -ne $expected -or (Is-Ring $again)) {throw 'A repeat moved or hid the previously listed row.'}
        } finally { $again.Dispose() }
    } finally { $settled.Dispose() }
    if (!$app.CloseMainWindow() -or !$app.WaitForExit(15000)) {throw 'Hub did not close.'}
    'Windows F5: first-check ring animates and disappears; repeat preserves rendered update row; Windows animations off makes the ring static.'
} finally {
    if ($app -and !$app.HasExited) { [void]$app.CloseMainWindow(); $null=$app.WaitForExit(15000) }
    Motion ([bool]$originalMotion)
}

# The fixture is a public release with the exact installed binary checked before
# probing its fixed product status protocol. Do not execute registry commands.
Setup-Fixture 'shell' '0.1.0' 'ShellSetup-0.1.0-x64.exe' 5669474 '2a0283861c95badc1ba7d92d8f134afc6272521c3b3c73f2fd8f10ff31d81ebc'
$shellExe=Join-Path $env:LOCALAPPDATA 'Programs/native/Shell/Shell.exe'
$shellArp=Get-ItemProperty -LiteralPath "$uninstall\native.Shell_is1"
$shellMarker=Join-Path $native 'components/native.shell.path'
if ($shellArp.DisplayVersion -ne '0.1.0' -or [IO.File]::ReadAllText($shellMarker).Trim() -ne $shellExe -or
    (Get-FileHash $shellExe).Hash -ine '9e0df09e8dcc8a6f2a4a750aa69bd18d0f138da426f5cffd2ef2722710aeec2c') {
    throw 'Unexpected installed Shell identity.'
}
function Stock-Desktop {
    $window=[SpinnerUi]::GetShellWindow()
    [uint32]$owner=0
    [void][SpinnerUi]::GetWindowThreadProcessId($window,[ref]$owner)
    if (!$owner -or (Get-Process -Id $owner).ProcessName -ne 'explorer') {throw 'Expected Explorer on the runner'}
    return "$window/$owner"
}
function Assert-Panel([int]$ExitCode) {
    $deadline=[DateTime]::UtcNow.AddSeconds(12)
    do {
        $probe=Start-Process $shellExe -ArgumentList '--status' -PassThru
        try {
            $null=$probe.Handle
            if (!$probe.WaitForExit(6000)) {throw 'Shell status timed out'}
            if ($probe.ExitCode -notin @(0,3)) {throw "Unexpected Shell status $($probe.ExitCode)"}
            if ($probe.ExitCode -eq $ExitCode) {
                if ((Stock-Desktop) -ne $originalDesktop) {throw 'Explorer desktop changed'}
                return
            }
        } finally { $probe.Dispose() }
        Start-Sleep -Milliseconds 500
    } until ([DateTime]::UtcNow -gt $deadline)
    throw "Expected Shell status $ExitCode"
}
function Save-PanelFrame([string]$Name) {
    [void][SpinnerUi]::SetCursorPos(5,5)
    Start-Sleep -Milliseconds 200
    $bitmap=Frame
    try { $bitmap.Save((Join-Path $out "$Name.png"),[Drawing.Imaging.ImageFormat]::Png) }
    finally { $bitmap.Dispose() }
}
function Click-Panel {
    Focus-Hub
    $origin=New-Object SpinnerUi+Point
    $client=New-Object SpinnerUi+Rect
    if (![SpinnerUi]::ClientToScreen($hwnd,[ref]$origin) -or ![SpinnerUi]::GetClientRect($hwnd,[ref]$client) -or
        $client.Right -ne 1024 -or $client.Bottom -ne 720) {throw 'Unexpected GUI target size.'}
    # Hit the new wide left-side text area, not the old short button or menu.
    [void][SpinnerUi]::SetCursorPos($origin.X+834,$origin.Y+229)
    Start-Sleep -Milliseconds 150
    [SpinnerUi]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [SpinnerUi]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
}
$originalDesktop=Stock-Desktop
$app=$null
try {
    Assert-Panel 3
    $app=Open-Hub; $hwnd=$app.MainWindowHandle
    [void][SpinnerUi]::ShowWindow($hwnd,3)
    Focus-Hub
    $shell.SendKeys('^f')
    Start-Sleep -Milliseconds 350
    $shell.SendKeys('shell')
    Start-Sleep -Milliseconds 700
    Save-PanelFrame '06-Shell-show'
    Click-Panel; Assert-Panel 0
    Start-Sleep -Milliseconds 1400
    Focus-Hub
    Save-PanelFrame '07-Shell-hide'
    Click-Panel; Assert-Panel 3
    Start-Sleep -Milliseconds 1000
    Save-PanelFrame '08-Shell-hidden'
    if ((Get-FileHash $shellExe).Hash -ine '9e0df09e8dcc8a6f2a4a750aa69bd18d0f138da426f5cffd2ef2722710aeec2c' -or
        !(Test-Path -LiteralPath "$uninstall\native.Shell_is1")) {throw 'Panel control removed the installation.'}
    [ordered]@{ hub=$version; hub_sha256=$HubSha256; first_f5_animated=$true;
        repeat_list_preserved=$true; reduced_motion_static=$true; shell_states=@(3,0,3);
        shell_remains_installed=$true; explorer_unchanged=$true } | ConvertTo-Json |
        Set-Content -LiteralPath (Join-Path $out 'proof.json') -Encoding utf8NoBOM
    'Windows Shell: show/hide from the standard Hub release build, own panel only, Explorer unchanged.'
} finally {
    if ($app -and !$app.HasExited) { [void]$app.CloseMainWindow() }
}
