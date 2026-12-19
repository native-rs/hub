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
$out=(New-Item -ItemType Directory -Force shared-ui-evidence).FullName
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

$fixture=Join-Path $env:RUNNER_TEMP 'Hub-stable-0.6.9.exe'
Invoke-WebRequest -Uri 'https://github.com/native-rs/hub/releases/download/v0.6.9/Hub-Setup-0.6.9-x64.exe' -OutFile $fixture -MaximumRetryCount 2 -TimeoutSec 120
if ((Get-Item -LiteralPath $fixture).Length -ne 7167109 -or (Get-FileHash $fixture).Hash -ine 'ff6fe9aa8d5547e2123a51cf2fc5b5ea7911c1ac18cfc611c4bbba1f6acec8f1') {throw 'Wrong public baseline'}
$version=(Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
$next=(Get-Item -LiteralPath (Join-Path $CandidateDir "Hub-Setup-$version-x64.exe")).FullName
Setup-Fixture 'pack' '0.3.2' 'Pack-Preview-Setup-0.3.2-x64.exe' 6417381 'e04de2a32be7d714ed7dca974d6b81cbbf81728db570108d6be4ecc074a0a5a7'
$samples=(New-Item -ItemType Directory -Force (Join-Path $env:RUNNER_TEMP 'native-hub-ui-comparison')).FullName
$packOff=Join-Path $native 'components/native.pack.off'
$prefs=Join-Path $native 'native.hub/catalog.json'
$null=New-Item -ItemType Directory -Force (Split-Path $prefs)
$arp='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Hub_is1'
function Capture([string]$run,[string]$expectedVersion,[bool]$disabled,[string]$theme) {
    $record=Get-ItemProperty -LiteralPath $arp
    if($record.DisplayVersion -ne $expectedVersion){throw 'Wrong installed product'}
    $exe=Join-Path $record.InstallLocation 'Hub.exe'
    if($run -eq 'candidate' -and (Get-FileHash -LiteralPath $exe).Hash -ine $HubSha256){throw 'Wrong candidate binary'}
    if([IO.File]::ReadAllText((Join-Path $native 'components/native.hub.path')) -ne $exe){throw 'Wrong registration'}
    [IO.File]::WriteAllText($prefs,('{"automatic":false,"alphabetical":false,"list":true,"theme":"'+$theme+'"}'))
    if($disabled){[IO.File]::WriteAllText($packOff,'')}elseif(Test-Path -LiteralPath $packOff){Remove-Item -LiteralPath $packOff}
    $app=Start-Process -FilePath $exe -PassThru
    try {
        $end=[DateTime]::UtcNow.AddSeconds(35)
        do{Start-Sleep -Milliseconds 250;$app.Refresh()}while(!$app.HasExited -and !$app.MainWindowHandle -and [DateTime]::UtcNow -lt $end)
        if($app.HasExited -or !$app.MainWindowHandle -or $app.MainWindowTitle -ne 'native. / Hub'){throw 'Missing real Hub HWND'}
        $hwnd=$app.MainWindowHandle
        [void][SpinnerUi]::ShowWindow($hwnd,3);Focus-Hub
        [void][SpinnerUi]::SetCursorPos(4,4)
        $shell.SendKeys('^f');Start-Sleep -Milliseconds 125;$shell.SendKeys('Pack')
        Start-Sleep -Milliseconds 1100
        $im=Frame
        $state=if($disabled){'off'}else{'on'}
        $name="$run-$theme-$state"
        try{
            $im.Save((Join-Path $out "$name.png"),[Drawing.Imaging.ImageFormat]::Png)
            $rect=[Drawing.Rectangle]::new(0,0,$im.Width,$im.Height)
            $bits=$im.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
            try{
                if($bits.Stride -ne 4096){throw 'Expected packed top-down 1024px BGRA'}
                $bytes=[byte[]]::new($bits.Stride*$im.Height)
                [Runtime.InteropServices.Marshal]::Copy($bits.Scan0,$bytes,0,$bytes.Length)
                [IO.File]::WriteAllBytes((Join-Path $samples "$name.bgra"),$bytes)
            }finally{$im.UnlockBits($bits)}
        }finally{$im.Dispose()}
        if((Test-Path -LiteralPath $packOff) -ne $disabled){throw 'Hub changed participant preference'}
        if(Get-Process Pack -ErrorAction SilentlyContinue){throw 'Reading Pack state started Pack'}
    }finally{if(!$app.HasExited -and (!$app.CloseMainWindow() -or !$app.WaitForExit(15000))){throw 'Hub did not close'};$app.Dispose()}
}
Motion $false
try {
    foreach($line in @('released','candidate')){
        $setup=if($line -eq 'released'){$fixture}else{$next}
        $v=if($line -eq 'released'){'0.6.9'}else{$version}
        Run-Setup $setup '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
        foreach($th in @('light','dark')){foreach($off in @($false,$true)){Capture $line $v $off $th}}
    }
    python scripts/compare-shared-layout.py $samples $out
    if($LASTEXITCODE){throw 'Desktop layout differs'}
}finally{Motion ([bool]$originalMotion)}
