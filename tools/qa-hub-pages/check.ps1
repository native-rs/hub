param([Parameter(Mandatory)][string]$CandidateDir)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_REF -cne 'refs/heads/qa/verified-hub-pages-0610'){throw 'Only isolated hosted QA'}
$root=Join-Path $env:LOCALAPPDATA 'native'
if(Test-Path $root){throw 'Expected fresh test profile'}
$out=(New-Item -ItemType Directory -Force screen-evidence).FullName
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
$shell=New-Object -ComObject WScript.Shell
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


function Click([int]$x,[int]$y) {
    $p=New-Object SpinnerUi+Point
    $p.X=$x;$p.Y=$y
    if(![SpinnerUi]::ClientToScreen($hwnd,[ref]$p)){throw 'Invalid target'}
    if([SpinnerUi]::GetForegroundWindow() -ne $hwnd){throw 'Hub is not in the foreground'}
    [void][SpinnerUi]::SetCursorPos($p.X,$p.Y)
    Start-Sleep -Milliseconds 150
    [SpinnerUi]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [SpinnerUi]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    [void][SpinnerUi]::SetCursorPos(4,4)
}
function Save-View([string]$view) {
    Start-Sleep -Milliseconds 550
    if([SpinnerUi]::GetForegroundWindow() -ne $hwnd){throw "Wrong foreground for $view; refusing to count another app as Hub"}
    $im=Frame
    try{$im.Save((Join-Path $out "$label-$view.png"),[Drawing.Imaging.ImageFormat]::Png)}finally{$im.Dispose()}
}
$prev=Join-Path $env:RUNNER_TEMP 'native-hub-0.6.9.exe'
Invoke-WebRequest -Uri 'https://github.com/native-rs/hub/releases/download/v0.6.9/Hub-Setup-0.6.9-x64.exe' -OutFile $prev -MaximumRetryCount 2 -TimeoutSec 120
$next=(Get-Item (Join-Path $CandidateDir 'Hub-Setup-0.6.10-x64.exe')).FullName
foreach($fixture in @(@('release','0.6.9',$prev,'ff6fe9aa8d5547e2123a51cf2fc5b5ea7911c1ac18cfc611c4bbba1f6acec8f1'),@('candidate','0.6.10',$next,'991007b497a09a815fc50aa41db545b635fd79e07ab583b3651ba3d6bbf87912'))){
    $label,$ver,$setup,$digest=$fixture
    if((Get-FileHash $setup).Hash -ine $digest){throw 'Unexpected installer'}
    $p=Start-Process $setup -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru
    try{$null=$p.Handle;if(!$p.WaitForExit(90000) -or $p.ExitCode){throw 'Install failed'}}finally{$p.Dispose()}
    $record=Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Hub_is1'
    if($record.DisplayVersion -ne $ver){throw 'Wrong installed product'}
    $exe=Join-Path $record.InstallLocation 'Hub.exe'
    if([IO.File]::ReadAllText((Join-Path $root 'components/native.hub.path')) -ne $exe){throw 'Unexpected executable'}
    $prefs=Join-Path $root 'native.hub/catalog.json'
    $null=New-Item -ItemType Directory -Path (Split-Path $prefs) -Force
    [IO.File]::WriteAllText($prefs,'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}')
    $app=Start-Process -FilePath $exe -PassThru
    try {
        $end=[DateTime]::UtcNow.AddSeconds(35)
        do{Start-Sleep -Milliseconds 250;$app.Refresh()}while(!$app.HasExited -and !$app.MainWindowHandle -and [DateTime]::UtcNow -lt $end)
        if($app.HasExited -or !$app.MainWindowHandle -or $app.MainWindowTitle -ne 'native. / Hub'){throw 'Missing real Hub HWND'}
        $hwnd=$app.MainWindowHandle
        [void][SpinnerUi]::ShowWindow($hwnd,3);Focus-Hub
        $shell.SendKeys('^f');Start-Sleep -Milliseconds 160;$shell.SendKeys('Pack')
        Save-View 'filtered'
        Click 310 225
        Save-View 'details'
        $shell.SendKeys('{ESC}')
        Save-View 'restored'
        Click 90 (720 - 96)
        Save-View 'settings'
        [ordered]@{version=$ver;label=$label;pid=$app.Id;foreground_same_window=$true;size='1024x720'}|ConvertTo-Json|Set-Content (Join-Path $out "$label.json")
    }finally{if(!$app.HasExited -and (!$app.CloseMainWindow() -or !$app.WaitForExit(12000))){throw 'Hub did not close'};$app.Dispose()}
}
