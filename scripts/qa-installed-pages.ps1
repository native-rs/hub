# Takes screenshots only of the installed Hub started by windows.yml.
param([Parameter(Mandatory)][Diagnostics.Process]$app)
$ErrorActionPreference='Stop'
if (!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {throw 'Hosted Windows QA only'}
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class HubScreenshot {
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
[void][HubScreenshot]::SetProcessDPIAware()
$shell=New-Object -ComObject WScript.Shell
function Focus-Hub {
    [void]$shell.AppActivate($app.Id); [void][HubScreenshot]::SetForegroundWindow($hwnd)
    Start-Sleep -Milliseconds 400
    if ([HubScreenshot]::GetForegroundWindow() -ne $hwnd) {throw 'Hub is not in the foreground.'}
}
function Frame {
    $r=New-Object HubScreenshot+Rect; $origin=New-Object HubScreenshot+Point
    if (![HubScreenshot]::GetClientRect($hwnd,[ref]$r) -or ![HubScreenshot]::ClientToScreen($hwnd,[ref]$origin) -or $r.Right -ne 1024 -or $r.Bottom -ne 720) {
        throw 'Hub client area must be 1024 × 720 for this smoke.'
    }
    $bitmap=[Drawing.Bitmap]::new($r.Right,$r.Bottom)
    $g=[Drawing.Graphics]::FromImage($bitmap)
    try { $g.CopyFromScreen($origin.X,$origin.Y,0,0,$bitmap.Size) } finally { $g.Dispose() }
    return $bitmap
}


function Click([int]$x,[int]$y) {
    $p=New-Object HubScreenshot+Point
    $p.X=$x;$p.Y=$y
    if(![HubScreenshot]::ClientToScreen($hwnd,[ref]$p)){throw 'Invalid target'}
    if([HubScreenshot]::GetForegroundWindow() -ne $hwnd){throw 'Hub is not in the foreground'}
    [void][HubScreenshot]::SetCursorPos($p.X,$p.Y)
    Start-Sleep -Milliseconds 150
    [HubScreenshot]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [HubScreenshot]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    [void][HubScreenshot]::SetCursorPos(4,4)
}
function Save-View([string]$view) {
    Start-Sleep -Milliseconds 550
    if([HubScreenshot]::GetForegroundWindow() -ne $hwnd){throw "Wrong foreground for $view; refusing to count another app as Hub"}
    $im=Frame
    try{$im.Save((Join-Path $PWD "$view.png"),[Drawing.Imaging.ImageFormat]::Png)}finally{$im.Dispose()}
}
$hwnd = $app.MainWindowHandle
[void][HubScreenshot]::ShowWindow($hwnd,3)
Focus-Hub
Save-View 'desktop'
$shell.SendKeys('^f')
Start-Sleep -Milliseconds 160
$shell.SendKeys('Pack')
Save-View 'filtered'
Click 310 225
Save-View 'details'
$shell.SendKeys('{ESC}')
Save-View 'restored'
$shell.SendKeys('^4')
Save-View 'updates'
Click 90 (720 - 96)
Save-View 'settings'
