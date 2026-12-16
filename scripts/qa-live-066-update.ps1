# Exercises the public, anonymous self-update from exact official Hub 0.6.6 in a disposable Windows job.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('preview-066','inno-066')][string]$Baseline,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$ReleaseSha,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{40}$')][string]$ExpectedTagCommit,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$HubSha256
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_REF -cne 'refs/heads/qa/hub-067-public-self-update') {
    throw 'Only run on a disposable GitHub-hosted Windows runner'
}
$cases = @{
    'preview-066' = @('0.6.6', '198ba305d25daac4f5e9b673953863c84b9353cf3e94f18aaf109309cbeae8fb')
    'inno-066' = @('0.6.6', '724dbd79bd7193f303a736bdc39dfbcebe6315f84eb3a400d9c6da19b481a169')
}
$old, $digest = $cases[$Baseline]
$new = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
if ([version]$new -le [version]$old) { throw "Expected upgrade, not reinstall: $old -> $new" }

$inno = $Baseline -eq 'inno-066'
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
$newName = "$prefix-$new-x64.exe"

function Invoke-Installer([string]$File, [string]$Options) {
    $p = Start-Process -FilePath $File -ArgumentList $Options -PassThru
    $null = $p.Handle
    if (!$p.WaitForExit(180000)) { throw "Timed out: $File" }
    if ($p.ExitCode -ne 0) { throw "Exit code $($p.ExitCode): $File" }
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
if ($digest -cnotmatch '^[0-9a-f]{64}$') { throw 'The baseline hash pin is malformed.' }
for ($i=0; $i -lt 3; $i++) {
    Invoke-WebRequest -Uri "https://github.com/native-rs/hub/releases/download/v$old/$oldName" -OutFile $oldSetup -Headers @{'Cache-Control'='no-cache'} -MaximumRetryCount 2 -TimeoutSec 120
    $received=(Get-FileHash $oldSetup -Algorithm SHA256).Hash
    if ($received -ieq $digest) { break }
    Write-Host "Rejected $oldName (expected $digest; got $received and $((Get-Item $oldSetup).Length) B)."
    Start-Sleep -Seconds 2
}
if ($received -ine $digest) { throw 'Historical installer hash mismatch' }
Write-Host "Verified exact historical package $oldName, SHA-256 $received"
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

$rel=Invoke-RestMethod "https://api.github.com/repos/native-rs/hub/releases/tags/v$new" -Headers @{'User-Agent'='hub-066-public-qa';'Accept'='application/vnd.github+json'}
$tag=Invoke-RestMethod "https://api.github.com/repos/native-rs/hub/commits/v$new" -Headers @{'User-Agent'='hub-066-public-qa';'Accept'='application/vnd.github+json'}
$assets=@($rel.assets | Where-Object { $_.name -ceq $newName -and $_.state -eq 'uploaded' })
if ($rel.prerelease -or $rel.draft -or $tag.sha -cne $ExpectedTagCommit -or $assets.Count -ne 1 -or
    $assets[0].digest -ine "sha256:$ReleaseSha") { throw 'The public .67 release does not match the reviewed assets.' }
$out=(New-Item -ItemType Directory -Force 'hub-gui-evidence').FullName
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class HubUi {
  [StructLayout(LayoutKind.Sequential)] public struct Point {public int X; public int Y;}
  [StructLayout(LayoutKind.Sequential)] public struct Rect {public int Left; public int Top; public int Right; public int Bottom;}
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();

  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd,out uint pid);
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
Start-Process -FilePath $before.Link
$until=[DateTime]::UtcNow.AddSeconds(35)
do {
    Start-Sleep -Milliseconds 400
    $apps=@(Get-Process Hub -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' -and $_.Responding })
} until ($apps.Count -eq 1 -or [DateTime]::UtcNow -gt $until)
if ($apps.Count -ne 1) {throw 'Failed to launch the historical Hub.'}
$app=$apps[0]; $hwnd=$app.MainWindowHandle
[void][HubUi]::ShowWindow($hwnd,3)
$shell=New-Object -ComObject WScript.Shell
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
function Click-Action([int]$X=908,[int]$Y=229) {
    Focus-Hub
    $rect=New-Object HubUi+Rect; $origin=New-Object HubUi+Point
    if (![HubUi]::GetClientRect($hwnd,[ref]$rect) -or ![HubUi]::ClientToScreen($hwnd,[ref]$origin) -or
        $rect.Right -ne 1024 -or $rect.Bottom -ne 720) { throw 'Cannot locate the witnessed Hub update row safely.' }
    [void][HubUi]::SetCursorPos($origin.X+$X,$origin.Y+$Y)
    Start-Sleep -Milliseconds 180
    [HubUi]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [HubUi]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
}

Focus-Hub
$shell.SendKeys('^4')
Start-Sleep -Milliseconds 600
$shell.SendKeys('{F5}')
Start-Sleep -Seconds 30
Screenshot '01-self-update'
Click-Action
$downloads=Join-Path $state 'native.hub/updates'
$until=[DateTime]::UtcNow.AddSeconds(65)
$staged=$false
do {
    Start-Sleep -Milliseconds 600
    $file=@(Get-ChildItem -LiteralPath $downloads -Recurse -Filter $newName -File -ErrorAction SilentlyContinue)
    if ($file.Count -eq 1 -and $file[0].Length -eq $assets[0].size) {
        try {$staged=(Get-FileHash $file[0].FullName).Hash -ieq $ReleaseSha} catch {}
    }
} until($staged -or [DateTime]::UtcNow -gt $until)
if (!$staged) {Screenshot 'failure'; throw '0.6.6 did not stage the exact published installer for this family.'}
Start-Sleep -Seconds 1
Screenshot '02-self-update-verified'
Click-Action
Start-Sleep -Milliseconds 700
Screenshot '03-self-update-confirm'
if ([HubUi]::GetForegroundWindow() -ne $hwnd) {throw 'Wrong confirm window.'}
$shell.SendKeys('{ENTER}')
if (!$app.WaitForExit(15000)) {throw 'Old Hub stayed alive after opening self-update wizard.'}
if ($inno) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Text;
using System.Runtime.InteropServices;
public static class V3Click {
  public delegate bool Each(IntPtr handle, IntPtr param);
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr parent, Each cb, IntPtr param);
  [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr hwnd);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int limit);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, StringBuilder text, int limit);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd,uint msg,IntPtr wp,IntPtr lp);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
  public static IntPtr Button(IntPtr parent) {
    var found = new List<IntPtr>();
    EnumChildWindows(parent,(hwnd,_)=>{
        var text=new StringBuilder(160); var cls=new StringBuilder(128);
        GetWindowText(hwnd,text,text.Capacity); GetClassName(hwnd,cls,cls.Capacity);
        if(cls.ToString()=="TNewButton" && IsWindowEnabled(hwnd) && IsWindowVisible(hwnd)) {
            var label=text.ToString().Replace("&","").Trim().TrimEnd('>').TrimEnd();
            if(label=="Далее" || label=="Установить" || label=="Завершить" || label=="Готово") found.Add(hwnd);
        }
        return true;
    },IntPtr.Zero);
    return found.Count==1 ? found[0] : IntPtr.Zero;
  }
}
'@
    $until=[DateTime]::UtcNow.AddSeconds(50)
    while([DateTime]::UtcNow -lt $until) {
        Start-Sleep -Milliseconds 500
        $front=[HubUi]::GetForegroundWindow()
        [uint32]$owner=0
        [void][V3Click]::GetWindowThreadProcessId($front,[ref]$owner)
        if (!$owner) { continue }
        $proc=Get-Process -Id $owner -ErrorAction SilentlyContinue
        if (!$proc -or !$proc.Path -or $proc.MainWindowTitle -notmatch 'Установка.*Hub') {
            if ((Get-ItemProperty "$uninstall\$arp").DisplayVersion -eq $new) { break }
            continue
        }
        # An Inno child named Setup.tmp is legitimate only for this setup
        # under the staged directory or the installer's own is-*.tmp folder.
        if ($proc.Path -ne $file[0].FullName -and
            !($proc.Path.EndsWith('.tmp',[StringComparison]::OrdinalIgnoreCase) -and $proc.Path.StartsWith("$env:TEMP\is-",[StringComparison]::OrdinalIgnoreCase))) {
            throw 'Unexpected Inno wizard process path.'
        }
        $button=[V3Click]::Button($front)
        if ($button -ne [IntPtr]::Zero) {
            [void][V3Click]::PostMessageW($button,0xF5,[IntPtr]::Zero,[IntPtr]::Zero)
            Start-Sleep -Milliseconds 700
        }
    }
} else {
    $until=[DateTime]::UtcNow.AddSeconds(20)
    do {
        Start-Sleep -Milliseconds 400
        $wizard=Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($newName)) -ErrorAction SilentlyContinue | Where-Object {
            $_.Path -eq $file[0].FullName -and $_.MainWindowHandle
        }
    } until($wizard -or [DateTime]::UtcNow -gt $until)
    if (!$wizard) {throw 'No expected Preview self-update wizard.'}
    [void]$shell.AppActivate($wizard.Id)
    Start-Sleep -Milliseconds 600
    $r=New-Object HubUi+Rect; $origin=New-Object HubUi+Point
    if ([HubUi]::GetForegroundWindow() -ne $wizard.MainWindowHandle -or
        ![HubUi]::GetClientRect($wizard.MainWindowHandle,[ref]$r) -or
        ![HubUi]::ClientToScreen($wizard.MainWindowHandle,[ref]$origin) -or $r.Right -ne 568 -or $r.Bottom -ne 284) {throw 'Unexpected preview wizard geometry.'}
    [void][HubUi]::SetCursorPos($origin.X+$r.Right-80,$origin.Y+$r.Bottom-32)
    [HubUi]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [HubUi]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    $until=[DateTime]::UtcNow.AddSeconds(30)
    while ((Get-ItemProperty "$uninstall\$arp").DisplayVersion -ne $new -and [DateTime]::UtcNow -lt $until) {Start-Sleep -Milliseconds 500}
    Start-Sleep -Seconds 2
    if (!$wizard.HasExited -and [HubUi]::GetForegroundWindow() -eq $wizard.MainWindowHandle) { $shell.SendKeys('{ESC}') }
    if (!$wizard.WaitForExit(9000) -or $wizard.ExitCode) {throw 'Preview update wizard failed.'}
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
[void][HubUi]::ShowWindow($apps[0].MainWindowHandle,3)
$hwnd=$apps[0].MainWindowHandle
$app=$apps[0]
Focus-Hub
Screenshot '04-reopened-067'
if (!$apps[0].CloseMainWindow() -or !$apps[0].WaitForExit(15000)) { throw 'Upgraded window did not close' }
Write-Host "PASS public in-app self-update: $Baseline $old -> $new; EXE SHA-256, registry, SDK markers, shortcut launch, settings, autostart and user file verified."
