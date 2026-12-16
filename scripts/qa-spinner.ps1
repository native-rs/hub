$ErrorActionPreference='Stop'
if (!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_REF -cne 'refs/heads/qa/hub-update-spinner') {
    throw 'Only run on the disposable hosted Windows machine.'
}
$native=Join-Path $env:LOCALAPPDATA 'native'
if (Test-Path $native) {throw 'Expected a fresh profile.'}
$out=(New-Item -ItemType Directory -Force spinner-evidence).FullName
function Setup-Fixture([string]$Repo,[string]$Version,[string]$Name,[long]$Length,[string]$Hash) {
    $file=Join-Path $env:RUNNER_TEMP $Name
    Invoke-WebRequest "https://github.com/native-rs/$Repo/releases/download/v$Version/$Name" -OutFile $file -MaximumRetryCount 2 -TimeoutSec 90
    if ((Get-Item $file).Length -ne $Length -or (Get-FileHash $file).Hash -ine $Hash) {throw "Unverified fixture $Name"}
    $p=Start-Process $file -ArgumentList '/silent' -PassThru
    if (!$p.WaitForExit(90000) -or $p.ExitCode) {throw "Fixture setup failed: $Name"}
}
Setup-Fixture 'pack' '0.3.2' 'Pack-Preview-Setup-0.3.2-x64.exe' 6417381 'e04de2a32be7d714ed7dca974d6b81cbbf81728db570108d6be4ecc074a0a5a7'
$exe=(Resolve-Path 'target/debug/Hub.exe').Path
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
function Open-Hub {
    $p=Start-Process $exe -PassThru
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
$app=$null
try {
    Motion $true
    $app=Open-Hub; $hwnd=$app.MainWindowHandle
    [void][SpinnerUi]::ShowWindow($hwnd,3)
    Focus-Hub
    [void][SpinnerUi]::SetCursorPos(5,5)
    $shell.SendKeys('^4'); Start-Sleep -Milliseconds 350
    $shell.SendKeys('{F5}')
    $a=Watch-Ring
    try {
        $a.Save((Join-Path $out '01-first.png'),[Drawing.Imaging.ImageFormat]::Png)
        Start-Sleep -Milliseconds 285
        $b=Frame
        try {
            $b.Save((Join-Path $out '02-rotated.png'),[Drawing.Imaging.ImageFormat]::Png)
            if (!(Is-Ring $b) -or (Ck-Region $a $rect) -eq (Ck-Region $b $rect)) {throw 'No visible rotation across two busy frames.'}
        } finally { $b.Dispose() }
    } finally { $a.Dispose() }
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
    Motion $false
    $app=Open-Hub; $hwnd=$app.MainWindowHandle
    [void][SpinnerUi]::ShowWindow($hwnd,3)
    Focus-Hub
    $shell.SendKeys('^4'); Start-Sleep -Milliseconds 350
    $shell.SendKeys('{F5}')
    $a=Watch-Ring
    try {
        $a.Save((Join-Path $out '05-reduced-motion.png'),[Drawing.Imaging.ImageFormat]::Png)
        Start-Sleep -Milliseconds 320
        $b=Frame
        try { if (!(Is-Ring $b) -or (Ck-Region $a $rect) -ne (Ck-Region $b $rect)) {throw 'Animation ran when Windows animation effects were off.'} }
        finally { $b.Dispose() }
    } finally { $a.Dispose() }
    'Windows F5: first-check ring animates and disappears; repeat preserves rendered update row; Windows animations off makes the ring static.'
} finally {
    if ($app -and !$app.HasExited) { [void]$app.CloseMainWindow() }
    Motion ([bool]$originalMotion)
}
