$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_REF -cne 'refs/heads/qa/hub-owned-lifecycle-observations') {
    throw 'Only run pinned fixtures on the disposable hosted Windows machine.'
}
$native=Join-Path $env:LOCALAPPDATA 'native'
if (Test-Path $native) {throw 'Expected a fresh profile.'}
$out=(New-Item -ItemType Directory -Force lifecycle-evidence).FullName
function Setup-Fixture([string]$Repo,[string]$Version,[string]$Name,[long]$Length,[string]$Hash) {
    $file=Join-Path $env:RUNNER_TEMP $Name
    Invoke-WebRequest "https://github.com/native-rs/$Repo/releases/download/v$Version/$Name" -OutFile $file -MaximumRetryCount 2 -TimeoutSec 90
    if ((Get-Item $file).Length -ne $Length -or (Get-FileHash $file).Hash -ine $Hash) {throw "Unverified fixture $Name"}
    $p=Start-Process $file -ArgumentList '/silent' -PassThru
    if (!$p.WaitForExit(90000) -or $p.ExitCode) {throw "Fixture setup failed: $Name"}
}
Setup-Fixture 'shell' '0.1.0' 'ShellSetup-0.1.0-x64.exe' 5669474 '2a0283861c95badc1ba7d92d8f134afc6272521c3b3c73f2fd8f10ff31d81ebc'
Setup-Fixture 'pack' '0.3.3' 'Pack-Preview-Setup-0.3.3-x64.exe' 6418909 'e528a38ea638c616c8686befec27c2b64707552396ebd7527ea4acd3c60ba184'
$exe=(Resolve-Path 'target/debug/Hub.exe').Path
$marker=Join-Path $native 'components/native.shell.path'
$prefs=Join-Path $native 'native.hub/catalog.json'
$null=New-Item -ItemType Directory -Force (Split-Path $prefs)
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content -LiteralPath $prefs -Encoding utf8NoBOM
$installed = @(
    (Join-Path $env:LOCALAPPDATA 'Programs/native/Shell/Shell.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs/native/Shell/Uninstall.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs/native/Pack Preview/Pack.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs/native/Pack Preview/Uninstall.exe')
)
$before = @(Get-FileHash -LiteralPath $installed | Select-Object -ExpandProperty Hash)
cargo +1.100.1 test --locked --features owned-lifecycle-review hosted_receipts -- --ignored --nocapture
if ($LASTEXITCODE) {exit $LASTEXITCODE}
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ObserverUi {
  [StructLayout(LayoutKind.Sequential)] public struct Point {public int X; public int Y;}
  [StructLayout(LayoutKind.Sequential)] public struct Rect {public int Left; public int Top; public int Right; public int Bottom;}
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern IntPtr GetShellWindow();
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd,int cmd);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint x,uint y,uint data,UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point p);
}
'@
[void][ObserverUi]::SetProcessDPIAware()
$stock=[ObserverUi]::GetShellWindow()
if ($stock -eq [IntPtr]::Zero) {throw 'Expected the hosted Windows desktop.'}
$app=Start-Process $exe -PassThru
$end=[DateTime]::UtcNow.AddSeconds(35)
do {
    Start-Sleep -Milliseconds 400
    $app.Refresh()
} until (($app.MainWindowHandle -and $app.MainWindowTitle -eq 'native. / Hub') -or $app.HasExited -or [DateTime]::UtcNow -gt $end)
if ($app.HasExited -or !$app.MainWindowHandle -or $app.MainWindowTitle -ne 'native. / Hub') {
    $app=Get-Process Hub -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' }
    if (!($app -is [Diagnostics.Process])) {throw 'Could not identify the review Hub window.'}
}
$hwnd=$app.MainWindowHandle
[void][ObserverUi]::ShowWindow($hwnd,3)
$shell=New-Object -ComObject WScript.Shell
function Focus-Hub {
    [void]$shell.AppActivate($app.Id); [void][ObserverUi]::SetForegroundWindow($hwnd)
    Start-Sleep -Milliseconds 400
    if ([ObserverUi]::GetForegroundWindow() -ne $hwnd) {throw 'Hub is not in the foreground.'}
}
function Capture([string]$Name) {
    $r=New-Object ObserverUi+Rect; $origin=New-Object ObserverUi+Point
    if (![ObserverUi]::GetClientRect($hwnd,[ref]$r) -or ![ObserverUi]::ClientToScreen($hwnd,[ref]$origin) -or $r.Right -ne 1024 -or $r.Bottom -ne 720) {
        throw 'Hub client area must be 1024 × 720 for this smoke.'
    }
    $bitmap=[Drawing.Bitmap]::new($r.Right,$r.Bottom)
    $g=[Drawing.Graphics]::FromImage($bitmap)
    try {
        $g.CopyFromScreen($origin.X,$origin.Y,0,0,$bitmap.Size)
        $bitmap.Save((Join-Path $out "$Name.png"),[Drawing.Imaging.ImageFormat]::Png)
    } finally { $g.Dispose(); $bitmap.Dispose() }
}
function Click-In-Hub([int]$X,[int]$Y) {
    $origin=New-Object ObserverUi+Point
    if ([ObserverUi]::GetForegroundWindow() -ne $hwnd -or ![ObserverUi]::ClientToScreen($hwnd,[ref]$origin)) {throw 'Hub focus changed.'}
    [void][ObserverUi]::SetCursorPos($origin.X+$X,$origin.Y+$Y)
    Start-Sleep -Milliseconds 200
    [ObserverUi]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [ObserverUi]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 700
}
function Observe([string]$Term,[string]$Name) {
    Focus-Hub
    $shell.SendKeys('^f')
    Start-Sleep -Milliseconds 350
    $shell.SendKeys('^a')
    $shell.SendKeys($Term)
    Start-Sleep -Milliseconds 700
    Capture "$Name-row"
    Click-In-Hub 910 229
    Capture "$Name-before"
    $shell.SendKeys('{TAB}')
    Start-Sleep -Milliseconds 300
    $shell.SendKeys('{ENTER}')
    Start-Sleep -Seconds 2
    Capture "$Name-result"
    $shell.SendKeys('{ESC}')
    Start-Sleep -Milliseconds 450
}
$original=[IO.File]::ReadAllBytes($marker)
try {
    Observe 'shell' '01-shell'
    Observe 'pack' '02-pack'
    [IO.File]::WriteAllText($marker,'C:\wrong\Shell.exe')
    Observe 'shell' '03-invalid-shell'
    if ((Get-Process Shell,Pack -ErrorAction SilentlyContinue) -or [ObserverUi]::GetShellWindow() -ne $stock) {
        throw 'Inspecting altered application state.'
    }
    if ($app.HasExited -or !$app.CloseMainWindow() -or !$app.WaitForExit(15000)) {throw 'Failed to close review Hub.'}
    cargo +1.100.1 test --locked --features owned-lifecycle-review hosted_broken_marker -- --ignored --nocapture
    if ($LASTEXITCODE) {exit $LASTEXITCODE}
} finally {
    [IO.File]::WriteAllBytes($marker,$original)
}
$after = @(Get-FileHash -LiteralPath $installed | Select-Object -ExpandProperty Hash)
if (($after -join ',') -ne ($before -join ',')) {throw 'An application file changed.'}
Write-Host 'Completed the same Hub UI path for Shell, Pack and a contradictory Shell marker. No app process was started.'
