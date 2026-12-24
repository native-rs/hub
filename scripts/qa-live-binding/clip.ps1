# Verify actual Hub card integration against the exact Windows Clip payload.
param([Parameter(Mandatory)][string]$ProviderSetupFile,[Parameter(Mandatory)][string]$HubSetupFile,[ValidatePattern('^v\d+\.\d+\.\d+$')][string]$ReviewedTag='v0.9.8',[Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedHubInner,[string]$SignedManifest)
$ErrorActionPreference='Stop'
if($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_ACTIONS -cne 'true'){throw 'Disposable Windows fixture only'}
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
public static class ClipConsentQa {
    [StructLayout(LayoutKind.Sequential)] public struct Point {public int x,y;}
    [StructLayout(LayoutKind.Sequential)] public struct Rect {public int l,t,r,b;}
    [StructLayout(LayoutKind.Sequential)] struct Event {public uint vk,scan,flags,time;public UIntPtr extra;}
    [StructLayout(LayoutKind.Sequential)] struct Key {public ushort vk,scan;public uint flags,time;public UIntPtr extra;}
    [StructLayout(LayoutKind.Sequential)] struct Mouse {public int x,y;public uint data,flags,time;public UIntPtr extra;}
    [StructLayout(LayoutKind.Explicit)] struct Device {[FieldOffset(0)]public Key key;[FieldOffset(0)]public Mouse mouse;}
    [StructLayout(LayoutKind.Sequential)] struct Input {public uint kind; public Device device;}
    delegate IntPtr Proc(int code,IntPtr wp,IntPtr lp);
    delegate bool EnumProc(IntPtr hwnd,IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc fn,IntPtr param);
    public static int WindowCount(uint pid) {
        int count=0;
        EnumWindows((hw,_)=>{if(Owner(hw)==pid) ++count;return true;},IntPtr.Zero);
        return count;
    }
    static readonly Proc CountTestV=Count;
    static IntPtr hook;
    const uint Tag=0x6E617469;
    public static int VDown,VUp;
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern IntPtr GetModuleHandle(string name);
    [DllImport("user32.dll",SetLastError=true)] static extern IntPtr SetWindowsHookEx(int type,Proc proc,IntPtr module,uint thread);
    [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr hook,int code,IntPtr wp,IntPtr lp);
    [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(IntPtr hook);
    [DllImport("user32.dll",SetLastError=true)] static extern uint SendInput(uint count,Input[] inputs,int size);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out uint pid);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr hwnd,ref Point point);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd,out Rect rect);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls,string title);
    public static IntPtr Controller() { return FindWindow("Buffer.Clipboard.Panel",null); }
    public static uint Owner(IntPtr hwnd) {uint pid; GetWindowThreadProcessId(hwnd,out pid); return pid;}
    public static void Begin() {
        hook=SetWindowsHookEx(13,CountTestV,GetModuleHandle(null),0);
        if(hook==IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
    }
    public static void End() {if(hook!=IntPtr.Zero) UnhookWindowsHookEx(hook);}
    static IntPtr Count(int code,IntPtr wp,IntPtr lp) {
        if(code==0) {
            var evt=Marshal.PtrToStructure<Event>(lp);
            if(evt.vk==0x56 && evt.extra.ToUInt64()==Tag) {
                if((evt.flags & 128)!=0) ++VUp; else ++VDown;
            }
        }
        // This observer never retains input and never consumes it.
        return CallNextHookEx(hook,code,wp,lp);
    }
    static void Emit(Input[] inputs) {
        if(Marshal.SizeOf<Input>()!=40 || SendInput((uint)inputs.Length,inputs,40)!=inputs.Length)
            throw new Win32Exception(Marshal.GetLastWin32Error());
    }
    static Input Keyboard(int code,bool up) {return new Input{kind=1,device=new Device{key=new Key{vk=(ushort)code,flags=up?2U:0U,extra=(UIntPtr)Tag}}};}
    public static void Chord(int key,int[] mods) {
        var items=new List<Input>();
        foreach(var m in mods) items.Add(Keyboard(m,false));
        items.Add(Keyboard(key,false));items.Add(Keyboard(key,true));
        for(int i=mods.Length-1;i>=0;--i) items.Add(Keyboard(mods[i],true));
        Emit(items.ToArray());
    }
    public static void Click(IntPtr hwnd,int xFromRight,int y) {
        Rect rect; if(!GetClientRect(hwnd,out rect)) throw new Win32Exception();
        double scale=GetDpiForWindow(hwnd)/96.0; if(scale==0) throw new Win32Exception();
        var pt=new Point{x=rect.r-(int)Math.Round(scale*xFromRight),y=(int)Math.Round(scale*y)};
        if(!ClientToScreen(hwnd,ref pt) || !SetCursorPos(pt.x,pt.y)) throw new Win32Exception();
        // Match the shipped Clip fixture: let the pointer enter the client before pressing.
        System.Threading.Thread.Sleep(120);
        Emit(new Input[]{new Input{kind=0,device=new Device{mouse=new Mouse{flags=2}}},new Input{kind=0,device=new Device{mouse=new Mouse{flags=4}}}});
    }
}
'@
function Await([scriptblock]$Condition,[string]$Description,[int]$Millis=8000) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        [Windows.Forms.Application]::DoEvents()
        if (& $Condition) {return}
        Start-Sleep -Milliseconds 25
    } while($clock.ElapsedMilliseconds -lt $Millis)
    throw $Description
}
function Run-Setup([string]$Exe,[string[]]$CommandArgs) {
    $p=Start-Process $Exe -ArgumentList $CommandArgs -PassThru
    try {
        $null=$p.Handle
        if (!$p.WaitForExit(90000) -or $p.ExitCode) {throw "$Exe did not succeed: $($p.ExitCode)"}
    } finally { $p.Dispose() }
}

. "$PSScriptRoot/hub-link-menu.ps1"
$profile=Join-Path $env:RUNNER_TEMP 'Clip-Hub-Legacy-Negative'
$env:BUFFER_TEST_DIR=$profile
$choice=Join-Path $profile 'use-clip-win-v-v1'
$exe=Join-Path $env:LOCALAPPDATA 'Programs/native/Clip Preview/Buffer.exe'
$hubSetup=(Resolve-Path $HubSetupFile).Path
$clipSetup=(Resolve-Path $ProviderSetupFile).Path
$out=(New-Item -ItemType Directory -Force candidate-hub-clip-evidence).FullName
if (Test-Path (Join-Path $env:LOCALAPPDATA 'native')) {throw 'Expected clean hosted fixture'}
# Only a unique release already present in the compiled review table is eligible.
$signed=[bool]$SignedManifest
$proof=@((Get-Content assets/runtime-binding.v1.json -Raw|ConvertFrom-Json).rows|Where-Object {$_.component -ceq 'native.clip' -and $_.tag -ceq $ReviewedTag})
if($signed){
    if($proof.Count){throw 'Signed-path fixture must NOT be authorized by the static runtime table'}
    $m=Get-Content -Raw -LiteralPath $SignedManifest|ConvertFrom-Json
    if($m.schema -cne 'native.binding-release.v1' -or $m.proof.component -cne 'native.clip' -or $m.proof.tag -cne $ReviewedTag){throw 'Wrong test manifest'}
    $proof=@($m.proof)
}
if ($proof.Count -ne 1 -or (Get-Item $clipSetup).Length -ne $proof[0].asset_bytes -or (Get-FileHash $clipSetup -Algorithm SHA256).Hash -ine $proof[0].asset_sha256) { throw 'Wrong Clip artifact' }
Run-Setup $clipSetup @('/silent')
if ((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Clip.Preview_is1').DisplayVersion -cne $ReviewedTag.Substring(1) -or (Get-Item $exe).Length -ne $proof[0].exe_bytes -or (Get-FileHash $exe -Algorithm SHA256).Hash -ine $proof[0].exe_sha256) {throw 'Wrong installed Clip'}
Run-Setup $hubSetup @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART')
$arp='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Hub_is1'
$hubExe=Join-Path (Get-ItemProperty $arp).InstallLocation 'Hub.exe'
if ((Get-FileHash $hubExe -Algorithm SHA256).Hash -ine $ExpectedHubInner) {throw 'Hub installer did not contain the exact built binary'}
$native=Join-Path $env:LOCALAPPDATA 'native'
if ([IO.File]::ReadAllText((Join-Path $native 'components/native.hub.path')) -ne $hubExe) {throw 'Incorrect installed Hub marker'}
$prefs=Join-Path $native 'native.hub/catalog.json'
$null=New-Item -ItemType Directory -Force (Split-Path $prefs)
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content -LiteralPath $prefs -Encoding utf8NoBOM
$fixture=[Windows.Forms.Form]::new()
$fixture.Text='Clip synthetic test window'
$fixture.ShowInTaskbar=$false
$fixture.Show()
function Focus-Fixture {
    $fixture.Activate()
    [void][ClipConsentQa]::SetForegroundWindow($fixture.Handle)
    Await { [ClipConsentQa]::GetForegroundWindow() -eq $fixture.Handle } 'Could not focus synthetic input recipient'
}
function Open-Standalone {
    $script:App=Start-Process $exe -ArgumentList '--background' -PassThru
    Await { [ClipConsentQa]::Owner([ClipConsentQa]::Controller()) -eq $App.Id -and [ClipConsentQa]::WindowCount($App.Id) -ge 2 } "Installed Clip did not open hidden controller (PID=$($App.Id), exited=$($App.HasExited))"
    Start-Sleep -Milliseconds 650  # GPUI registers keys after creating the hidden controller
}
function Exit-Clip {
    Run-Setup $exe @('--exit')
    Await { $App.HasExited } 'Clip did not exit'
}
function Is-ClipForeground { [ClipConsentQa]::Owner([ClipConsentQa]::GetForegroundWindow()) -eq $App.Id }
function Probe-Key([int[]]$Mods,[bool]$ExpectClip,[bool]$ExpectPassed,[string]$Phase) {
    Focus-Fixture
    [ClipConsentQa]::VDown=0; [ClipConsentQa]::VUp=0
    [ClipConsentQa]::Chord(0x56,$Mods)
    if($ExpectClip){Await { Is-ClipForeground } "$Phase did not open the installed Clip (tagged V $([ClipConsentQa]::VDown)/$([ClipConsentQa]::VUp))"}
    if($ExpectPassed){Await { [ClipConsentQa]::VDown -eq 1 -and [ClipConsentQa]::VUp -eq 1 } "$Phase did not pass the chord to Windows hook chain"}
    Start-Sleep -Milliseconds 400
    [Windows.Forms.Application]::DoEvents()
    if((Is-ClipForeground) -ne $ExpectClip){throw "$Phase unexpected Clip focus"}
    if(!$ExpectPassed -and ([ClipConsentQa]::VDown -ne 0 -or [ClipConsentQa]::VUp -ne 0)){throw "$Phase leaked a handled shortcut"}
    Write-Host "PASS $Family $Phase Clip=$ExpectClip observer=$([ClipConsentQa]::VDown)/$([ClipConsentQa]::VUp)"
}
function Close-Panel {
    [ClipConsentQa]::Chord(0x1B,@())
    Start-Sleep -Milliseconds 100
    if(Is-ClipForeground){[ClipConsentQa]::Chord(0x1B,@())}
    Await { !(Is-ClipForeground) } 'Escape did not close the panel'
}
function Save-ClipSettingsFrame([IntPtr]$Hwnd,[string]$Label) {
    # This script runs only on a fresh isolated hosted Windows desktop.
    $bounds=[Windows.Forms.Screen]::FromHandle($Hwnd).Bounds
    $bmp=[Drawing.Bitmap]::new($bounds.Width,$bounds.Height)
    $paint=[Drawing.Graphics]::FromImage($bmp)
    try {
        $paint.CopyFromScreen($bounds.Left,$bounds.Top,0,0,$bmp.Size)
        $bmp.Save((Join-Path $out "$Label.png"),[Drawing.Imaging.ImageFormat]::Png)
    } finally { $paint.Dispose(); $bmp.Dispose() }
}
function Toggle-Setting([bool]$Enabled,[switch]$LegacyFormat,[switch]$AlreadyInSettings) {
    # These use the actual More menu, Preferences, and GPUI toggle switch at current DPI.
    $hwnd=[ClipConsentQa]::GetForegroundWindow()
    if(!(Is-ClipForeground)){throw 'Expected actual panel focused before settings'}
    if(!$AlreadyInSettings){
        [ClipConsentQa]::Click($hwnd,62,22)
        Start-Sleep -Milliseconds 250
        [ClipConsentQa]::Chord(0x23,@()) # End selects Preferences in the actual menu
        [ClipConsentQa]::Chord(0x0D,@())
        Start-Sleep -Milliseconds 500
    }
    Save-ClipSettingsFrame $hwnd "settings-before-$Enabled"
    if ([ClipConsentQa]::GetForegroundWindow() -ne $hwnd) {throw 'Preferences changed foreground before clicking'}
    # Use the exact released first row, not the old position inside the new
    # section heading. Never write the consent marker to make this pass.
    switch -CaseSensitive ($ReviewedTag) {
        'v0.9.8' { [ClipConsentQa]::Click($hwnd,35,69) }
        'v0.9.9' { [ClipConsentQa]::Click($hwnd,36,93) }
        'v0.9.10' { [ClipConsentQa]::Click($hwnd,36,93) }
        'v0.9.12' { [ClipConsentQa]::Click($hwnd,36,93) }
        default { throw "No reviewed preferences layout for $ReviewedTag" }
    }
    if($LegacyFormat){
        Await { (Test-Path -LiteralPath $legacy -PathType Leaf) -eq (!$Enabled) } "Legacy Settings did not save off=$(!$Enabled)"
    }else{
        try {
            Await { (Test-Path -LiteralPath $choice -PathType Container) -eq $Enabled } "Settings did not persist opt-in=$Enabled"
        } catch { Save-ClipSettingsFrame $hwnd "settings-failed-$Enabled"; throw }
    }
}

try {
    [ClipConsentQa]::Begin()
    $hub=Open-InstalledHubLink $hubExe $out
    Start-Sleep -Milliseconds 4500
    if($ReviewedTag -ceq 'v0.9.9' -or $signed){
        # A foreign publisher on this disposable fixture must never get a live ACK.
        $key='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Clip.Preview_is1'
        $pub=(Get-ItemProperty -LiteralPath $key).Publisher
        try{
            Set-ItemProperty -LiteralPath $key -Name Publisher -Value 'QA mismatch'
            Invoke-HubLinkMenu $hub 'native.clip' $false '05-rejected-owner-mismatch' -WaitSigned:$signed
            if(Get-Process Buffer -ErrorAction SilentlyContinue){throw 'Mismatch unexpectedly started a provider'}
        }finally{Set-ItemProperty -LiteralPath $key -Name Publisher -Value $pub}
        Invoke-HubLinkMenu $hub 'native.clip' $true '06-restored-registration' -WaitSigned:$signed
    }
    $lock=[IO.File]::Open($exe,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::None)
    try{
      Invoke-HubLinkMenu $hub 'native.clip' $false '00-closed-owner-locked' -WaitSigned:$signed
      if (Get-Process Buffer -ErrorAction SilentlyContinue) {throw 'Hub launched a blocked owner'}
    }finally{$lock.Dispose()}
    Invoke-HubLinkMenu $hub 'native.clip' $true '00-restored-on-closed' -WaitSigned:$signed
    Invoke-HubLinkMenu $hub 'native.clip' $false '01-off-with-no-process' -WaitSigned:$signed
    if (Get-Process Buffer -ErrorAction SilentlyContinue) { throw 'Hub launched Clip while deferring a request for a non-running owner' }

    Open-Standalone
    $ownerPid=$App.Id
    Probe-Key @(0x5B) $false $true 'cold off before any Bridge participant runs'
    Invoke-HubLinkMenu $hub 'native.clip' $true '02-on-with-no-consent' -WaitSigned:$signed
    if (Test-Path -LiteralPath $choice) {throw 'Hub granted local consent'}
    Probe-Key @(0x5B) $false $true 'Hub enable without consent retains stock Windows chord'
    Probe-Key @(0x11,0x12) $true $true 'standalone receives alternate Ctrl+Alt+V'
    Toggle-Setting $true
    Close-Panel
    $consent=(Get-Item -LiteralPath $choice).CreationTimeUtc
    Probe-Key @(0x5B) $true $false 'explicit local consent alone takes Win+V'
    Close-Panel

    Invoke-HubLinkMenu $hub 'native.clip' $false '03-off-releases-live' -WaitSigned:$signed
    # No read-ack, reconcile or direct IPC outside the real app.
    Probe-Key @(0x5B) $false $true 'real Hub OFF releases an already-owned Win+V in the same process'
    Probe-Key @(0x11) $false $true 'Ctrl+V is unaffected by integration'
    Probe-Key @(0x11,0x12) $true $true 'standalone alternative survives the Hub action'
    Close-Panel
    if ((Get-Item -LiteralPath $choice).CreationTimeUtc -ne $consent) {throw 'Hub changed saved opt-in'}
    if ($App.HasExited -or $App.Id -ne $ownerPid) {throw 'Hub restarted Clip instead of live reconcile'}

    Invoke-HubLinkMenu $hub 'native.clip' $true '04-on-reacquires-live' -WaitSigned:$signed
    Probe-Key @(0x5B) $true $false 'real Hub ON reacquires Win+V using pre-existing local consent'
    Toggle-Setting $false
    Close-Panel
    Probe-Key @(0x5B) $false $true 'withdrawing in Clip immediately returns the Windows chord'
    if ($App.HasExited -or $App.Id -ne $ownerPid) {throw 'Clip is not the same owner after live reconciliation'}
    Exit-Clip
    [void]$hub.Proc.CloseMainWindow()
    'PASS normal Hub Start menu shortcut + Link menu; exact native installations; independent actual Win+V key delivery.'
} finally {
    if($App -and !$App.HasExited){$App.Kill();$App.WaitForExit()}
    if($hub -and !$hub.Proc.HasExited){[void]$hub.Proc.CloseMainWindow()}
    [ClipConsentQa]::End()
    $fixture.Dispose()
}
