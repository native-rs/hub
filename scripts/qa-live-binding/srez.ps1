# Combined installed Hub / Srez owner QA. Synthetic input tests only the independent fallback.
param(
    [Parameter(Mandatory)][string]$Candidate,
    [Parameter(Mandatory)][string]$HubSetupFile,
    [ValidateSet('v0.1.25','v0.1.26','v0.1.27','v0.1.30')][string]$ReviewedTag='v0.1.25',
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedHubInner,
    [string]$SignedManifest
)
$ErrorActionPreference='Stop'
if($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_ACTIONS -cne 'true'){throw 'Disposable Windows fixture only'}
$native=$true
$Family='native'
$new=(Resolve-Path $Candidate).Path

$dir=if($native){Join-Path $env:LOCALAPPDATA 'Programs/native/Srez Preview'}else{Join-Path $env:LOCALAPPDATA 'Srez binding fixture'}
$conf=Join-Path $env:LOCALAPPDATA 'Srez/settings.json'
$policy='HKCU:\Software\Policies\Microsoft\TabletPC'
$owner='HKCU:\Software\Srez\Snipping'
$start='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$catalog=Join-Path $env:LOCALAPPDATA 'native/components'
$exe=Join-Path $dir 'Srez.exe'
if((Test-Path $dir) -or (Test-Path $conf)){throw 'Expected fresh test profile'}
foreach($id in 'hub','shell','clip','path'){if(Test-Path (Join-Path $catalog "native.$id.path")){throw "Not a standalone fixture: $id"}}
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SrezShortcutCheck {
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls,string title);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [StructLayout(LayoutKind.Sequential)] struct Point {public int X,Y;}
    [StructLayout(LayoutKind.Sequential)] struct Rect {public int L,T,R,B;}
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h,out Rect r);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h,ref Point p);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags,uint dx,uint dy,uint data,UIntPtr ext);
    public static void Click(IntPtr h,int x,int y,int width,int height) {
        Rect r; if(!GetClientRect(h,out r)) throw new InvalidOperationException();
        var p=new Point{X=r.R*x/width,Y=r.B*y/height};
        if(!ClientToScreen(h,ref p)||!SetCursorPos(p.X,p.Y))throw new InvalidOperationException();
        mouse_event(2,0,0,0,UIntPtr.Zero);
        mouse_event(4,0,0,0,UIntPtr.Zero);
    }
}
'@

function Read-RegistryValue([string]$path,[string]$name) {
    $key=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($path.Substring(6))
    if($null -eq $key){return $null}
    try {return $key.GetValue($name)} finally {$key.Close()}
}
function State {
    return [ordered]@{
        policy=(Read-RegistryValue $policy 'DisableSnippingTool')
        owner=(Read-RegistryValue $owner 'PolicyOwned')
        start=(Read-RegistryValue $start 'Srez')
    }
}
function Exec($path,$params) {
    $proc=Start-Process $path -ArgumentList $params -Wait -PassThru
    if($proc.ExitCode -notin 0,3010){throw "$path exited $($proc.ExitCode)"}
}
function Wait-Until([scriptblock]$test,[string]$why) {
    for($i=0;$i -lt 100;$i++){
        if(&$test){return}
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 100
    }
    throw $why
}
function Key($seq) {
    [Windows.Forms.SendKeys]::SendWait($seq)
    Start-Sleep -Milliseconds 120
}


function Settings {
    if($app -and !$app.HasExited){Exec $exe '--settings'}else{
        $script:app=Start-Process $exe -ArgumentList '--settings' -PassThru
    }
    Wait-Until { $app.Refresh(); $app.MainWindowHandle -ne [IntPtr]::Zero -and ($app.MainWindowTitle -like '*Настройки*') } 'No real settings window'
    $script:window=$app.MainWindowHandle
    Wait-Until { [void][SrezShortcutCheck]::SetForegroundWindow($window); [SrezShortcutCheck]::GetForegroundWindow() -eq $window } 'Settings not in foreground'
}
function Choice {
    return (Get-Content $conf -Raw | ConvertFrom-Json).take_snipping_shortcut
}
function Ensure-Choice([bool]$value) {
    if((Choice) -eq $value){return}
    1..3 | ForEach-Object { Key '{TAB}' }
    Key '{ENTER}' # Windows tab
    Key '{TAB}'   # Autorun
    Key '{TAB}'   # Win+Shift+S
    Key ' '       # local consent only
    Wait-Until { (Choice) -eq $value } "Real settings did not save Win+Shift+S=$value"
}
function Quit-Srez {
    [SrezShortcutCheck]::Click($window,65,412,608,440)
    Wait-Until { $app.HasExited } 'Normal exit from Settings failed'
}
function Check-Fallback {
    Key '{ESC}'
    Wait-Until { ![SrezShortcutCheck]::IsWindowVisible($window) -and !$app.HasExited } 'Settings did not close normally'
    $form.Activate()
    [void][SrezShortcutCheck]::SetForegroundWindow($form.Handle)
    Wait-Until { [SrezShortcutCheck]::GetForegroundWindow() -eq $form.Handle } 'Could not focus synthetic target'
    Key '^+{F8}'
    $overlay=[SrezShortcutCheck]::FindWindow('SrezWindow','Срез · Захват')
    Wait-Until { $overlay -ne [IntPtr]::Zero -and [SrezShortcutCheck]::IsWindowVisible($overlay) } 'Independent Ctrl+Shift+F8 did not open the actual capture overlay'
    Write-Host "PASS $Family independent Ctrl+Shift+F8 opens real capture while Windows binding is not owned"
    [void][SrezShortcutCheck]::SetForegroundWindow($overlay)
    Key '{ESC}'
    Wait-Until { ![SrezShortcutCheck]::IsWindowVisible($overlay) } 'Esc did not leave capture overlay'
}
$form=[Windows.Forms.Form]::new()
$form.Text='Synthetic shortcut target'
$form.ShowInTaskbar=$false
$app=$null
. "$PSScriptRoot/hub-link-menu.ps1"
$out=(New-Item -ItemType Directory -Force candidate-hub-srez-evidence).FullName
try {
    Exec $new '/silent'
    $signed=[bool]$SignedManifest
    $proof=@((Get-Content assets/runtime-binding.v1.json -Raw|ConvertFrom-Json).rows|Where-Object {$_.component -ceq 'native.srez' -and $_.tag -ceq $ReviewedTag})
    if($signed){
        if($proof.Count){throw 'Signed-path fixture must NOT be authorized by the static runtime table'}
        $m=Get-Content -Raw -LiteralPath $SignedManifest|ConvertFrom-Json
        if($m.schema -cne 'native.binding-release.v1' -or $m.proof.component -cne 'native.srez' -or $m.proof.tag -cne $ReviewedTag){throw 'Wrong test manifest'}
        $proof=@($m.proof)
    }
    $arpKey='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Srez.Preview_is1'
    if($proof.Count -ne 1 -or (Get-ItemProperty $arpKey).DisplayVersion -cne $ReviewedTag.Substring(1) -or
       (Get-Item $exe).Length -ne $proof[0].exe_bytes -or (Get-FileHash $exe -Algorithm SHA256).Hash -ine $proof[0].exe_sha256){throw 'Wrong installed Srez provider'}
    $before=State
    Exec (Resolve-Path $HubSetupFile).Path '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
    $hubExe=Join-Path (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Hub_is1').InstallLocation 'Hub.exe'
    if ((Get-FileHash $hubExe -Algorithm SHA256).Hash -ine $ExpectedHubInner) {throw 'Hub installer did not contain exact built binary'}
    $prefs=Join-Path $env:LOCALAPPDATA 'native/native.hub/catalog.json'
    $null=New-Item -ItemType Directory -Force (Split-Path $prefs)
    '{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content -LiteralPath $prefs -Encoding utf8NoBOM
    $hub=Open-InstalledHubLink $hubExe $out
    Start-Sleep -Milliseconds 4500
    if($ReviewedTag -cin @('v0.1.26','v0.1.27') -or $signed){
        # A local ownership-record mismatch is not authority for an ACK.
        $pub=(Get-ItemProperty $arpKey).Publisher
        try {
            Set-ItemProperty -LiteralPath $arpKey -Name Publisher -Value 'QA mismatch'
            Invoke-HubLinkMenu $hub 'native.srez' $false '05-rejected-owner-mismatch' -WaitSigned:$signed
            if(Get-Process Srez -ErrorAction SilentlyContinue){throw 'Mismatch unexpectedly started a provider'}
        } finally { Set-ItemProperty -LiteralPath $arpKey -Name Publisher -Value $pub }
        Invoke-HubLinkMenu $hub 'native.srez' $true '06-restored-registration' -WaitSigned:$signed
    }
    $lock=[IO.File]::Open($exe,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::None)
    try{
      Invoke-HubLinkMenu $hub 'native.srez' $false '00-closed-owner-locked' -WaitSigned:$signed
      if (Get-Process Srez -ErrorAction SilentlyContinue) {throw 'Hub launched a blocked owner'}
    }finally{$lock.Dispose()}
    Invoke-HubLinkMenu $hub 'native.srez' $true '00-restored-on-closed' -WaitSigned:$signed
    Invoke-HubLinkMenu $hub 'native.srez' $false '01-off-with-no-process' -WaitSigned:$signed
    if (Get-Process Srez -ErrorAction SilentlyContinue) {throw 'Hub launched a stopped Srez'}
    $form.Show()
    [Windows.Forms.Application]::DoEvents()
    Settings
    if(Choice){throw 'Fresh Srez consent unexpectedly on'}
    $ownerPid=$App.Id
    Invoke-HubLinkMenu $hub 'native.srez' $true '02-on-with-no-consent' -WaitSigned:$signed
    if(Choice){throw 'Hub granted local consent'}
    Settings
    Ensure-Choice $true
    $saved=(Get-FileHash $conf -Algorithm SHA256).Hash
    Invoke-HubLinkMenu $hub 'native.srez' $false '03-off-releases-live' -WaitSigned:$signed
    if((Get-FileHash $conf -Algorithm SHA256).Hash -ne $saved){throw 'Hub changed local consent'}
    if ($App.HasExited -or $App.Id -ne $ownerPid) {throw 'Hub restarted Srez rather than live reconciliation'}
    Settings
    Check-Fallback
    Invoke-HubLinkMenu $hub 'native.srez' $true '04-on-reacquires-live' -WaitSigned:$signed
    if(!(Choice)){throw 'Hub changed affirmative consent'}
    if ($App.HasExited -or $App.Id -ne $ownerPid) {throw 'Hub restarted Srez rather than live reconciliation'}
    Settings
    Ensure-Choice $false
    Check-Fallback
    if(($before | ConvertTo-Json -Compress) -cne ((State) | ConvertTo-Json -Compress)){throw 'Hub changed global policies or autorun'}
    Settings
    Quit-Srez
    [void]$hub.Proc.CloseMainWindow()
    'PASS normal Hub Start menu shortcut + Link menu; opt-in intact; no restart/policy edits; actual independent Ctrl+Shift+F8 with UI evidence.'
} finally {
    if($App -and !$App.HasExited){$App.Kill();$App.WaitForExit()}
    if($hub -and !$hub.Proc.HasExited){[void]$hub.Proc.CloseMainWindow()}
    $form.Dispose()
}
