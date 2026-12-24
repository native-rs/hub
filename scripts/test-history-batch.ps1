# Run only against real publisher assets on the disposable hosted Windows desktop.
param([Parameter(Mandatory)][string]$HubSetup,[Parameter(Mandatory)][string]$HubBinarySha,
      [Parameter(Mandatory)][ValidateSet('native','inno')][string]$Family,
      [Parameter(Mandatory)][ValidateSet('0.9.9','0.9.10')][string]$ClipOldVersion)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_ACTIONS -cne 'true' -or
   $env:GITHUB_EVENT_NAME -notin @('pull_request','push','workflow_dispatch') -or
   ($env:GITHUB_EVENT_NAME -ne 'pull_request' -and $env:GITHUB_REF -cne 'refs/heads/main') -or
   [Threading.Thread]::CurrentThread.GetApartmentState() -ne 'STA' -or ![Environment]::UserInteractive){throw 'Isolated hosted Windows STA desktop only'}
foreach($v in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN'){if([Environment]::GetEnvironmentVariable($v)){throw 'Only anonymous public updates permitted'}}
$base=$env:LOCALAPPDATA
$evidence=Join-Path $env:RUNNER_TEMP "history-F5-$Family-$ClipOldVersion"
$null=New-Item $evidence -ItemType Directory
$arpBase='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$runRoot='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$clipProfile=Join-Path $base 'Buffer'
$history=Join-Path $clipProfile 'history.dat'
$consent=Join-Path $clipProfile 'use-clip-win-v-v1'
$sysChoice=Join-Path $clipProfile 'keep-system-win-v'
$flowInbox=Join-Path $base 'native\Flow\inbox'
$programs=[Environment]::GetFolderPath('Programs')
$familyNative=$Family -ceq 'native'
if((Test-Path $clipProfile) -or (Test-Path (Join-Path $base 'native')) -or (Get-Process Buffer,Flow,Hub,Shell -ErrorAction SilentlyContinue) -or $env:BUFFER_TEST_DIR){throw 'Require empty disposable application/profile state'}
# Independent test-only receipts from the actual public signed release. The
# runtime sees neither the fixture table nor a built-in per-version allowance.
$published=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'qa-live-binding/public-signed-proofs.json')|ConvertFrom-Json -AsHashtable
$current=$published['native.clip']
if(!$current -or $current.tag -cne 'v0.9.12' -or $current.repo -cne 'native-rs/clip'){throw 'Missing exact current signed release fixture'}
$priorHashes=@{
 '0.9.9'=@{native='c20117c8e910a037913f87cccf65cae86dce2ebce2962dc21abb96fe7a1b2ce2';inno='e647eeda0889e64f675ffea333acb5f3df40c8d17901d8b66e041e6233e90be4'}
 '0.9.10'=@{native='6b5907614214c48703419ef323d35b69eed9b9fa6f063e785ba6ab597524dd73';inno='ee8d9ae18d7469bc00a0ff35aca93348a3bbcfc8e52dad7a8f0277a5cf08ffa9'}
}
if(@((Get-Content assets/runtime-binding.v1.json -Raw|ConvertFrom-Json).rows|Where-Object {$_.component -ceq 'native.clip' -and $_.tag -ceq $current.tag}).Count){throw 'Latest signed Clip is not a dynamic proof if added to static table'}
$newSetup=if($familyNative){$current.setup}else{$current.ordinary.inno.setup}
$newExe=if($familyNative){$current.exe}else{$current.ordinary.inno.exe}
if(!$newSetup -or !$newExe){throw 'Missing exact current installer family and installed PE receipt'}
$specs=@{
 clip=@{
  repo='native-rs/clip';old=$ClipOldVersion;new=$current.tag.Substring(1);exe='Buffer.exe';asset=if($familyNative){"Clip-Preview-Setup-$ClipOldVersion-x64.exe"}else{"Clip-Setup-$ClipOldVersion.exe"}
  sha=$priorHashes[$ClipOldVersion][$Family]
  key=if($familyNative){'native.Clip.Preview_is1'}else{'Buffer.Clipboard_is1'}
  other=if($familyNative){'Buffer.Clipboard_is1'}else{'native.Clip.Preview_is1'}
  dir=if($familyNative){'Programs\native\Clip Preview'}else{'Programs\Buffer'}
  newPE=$newExe.sha;size=$newExe.bytes;newSetup=$newSetup.sha;final=$newSetup.name
 }
 flow=@{
  repo='native-rs/flow';old='0.3.7';new='0.3.8';exe='Flow.exe';asset=if($familyNative){'Flow-Preview-Setup-0.3.7-x64.exe'}else{'Flow-Setup-0.3.7-x64.exe'}
  sha=if($familyNative){'64c338d261175fd7534ef248ec57161cffa0c4aded5e50e63abdddf75839f61d'}else{'9d70030e9611678e4ecb663bd9185b7c753edb44ec2ffcff465e78d3e10309e7'}
  key=if($familyNative){'native.Flow.Preview_is1'}else{'native.Flow_is1'}
  other=if($familyNative){'native.Flow_is1'}else{'native.Flow.Preview_is1'}
  dir=if($familyNative){'Programs\native\Flow Preview'}else{'Programs\native\Flow'}
  newPE='dedbcc1720f56260346270076b3ed862e76bd011df461ca1dfe36dea9021c70f';size=15294464
  newSetup=if($familyNative){'d2036542548c669392188648a0dfca03ce2cb3dbf672ccfd3a9707ebcb2375a4'}else{'53c1bd879d219b59baba7cf5268a2735601b99438c6da572bdbbf956a738be84'}
  final=if($familyNative){'Flow-Preview-Setup-0.3.8-x64.exe'}else{'Flow-Setup-0.3.8-x64.exe'}
 }
}
. "$PSScriptRoot/qa-live-binding/hub-link-menu.ps1"
. "$PSScriptRoot/qa-live-binding/batch-ui.ps1"
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public class HistoryOwner {
 [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h,out uint id);
 [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
 [DllImport("user32.dll")] private static extern void keybd_event(byte key,byte scan,uint flag,UIntPtr tag);
 public static void WinV(){keybd_event(0x5B,0,0,UIntPtr.Zero);keybd_event(0x56,0,0,UIntPtr.Zero);keybd_event(0x56,0,2,UIntPtr.Zero);keybd_event(0x5B,0,2,UIntPtr.Zero);}
 public static uint Owner(IntPtr h){uint pid;GetWindowThreadProcessId(h,out pid);return pid;}
}
'@
function Sha($Path){(Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()}
function Old-Setup($s){
 $file=Join-Path $env:RUNNER_TEMP $s.asset
 Invoke-WebRequest "https://github.com/$($s.repo)/releases/download/v$($s.old)/$($s.asset)" -OutFile $file -TimeoutSec 90 -MaximumRetryCount 2
 if((Sha $file) -cne $s.sha){throw 'Public baseline package fingerprint mismatch'}
 # Check final source, normal release and package identity independently; Hub still obtains the update on its own.
 # The official latest record already supplies the exact tag, release flags and
 # asset digests. Checking the same release through two REST URLs doubles the
 # anonymous runner quota without improving provenance.
 $uri="https://api.github.com/repos/$($s.repo)/releases/latest"
 $http=Invoke-WebRequest -Uri $uri -SkipHttpErrorCheck -TimeoutSec 35
 if($http.StatusCode -ne 200){
   $when='unknown'
   $epoch=0L
   if([long]::TryParse(([string](@($http.Headers['X-RateLimit-Reset'])[0])),[ref]$epoch) -and $epoch -gt 0){$when=[DateTimeOffset]::FromUnixTimeSeconds($epoch).UtcDateTime.ToString('u')}
   throw "Official anonymous metadata returned HTTP $($http.StatusCode) for $($s.repo); API reset UTC: $when. No token, fallback or installation."
 }
 $release=$http.Content|ConvertFrom-Json
 if($release.tag_name -cne "v$($s.new)" -or $release.id -le 0){throw 'Live stable target advanced; review exact cohort before instrumenting its install'}
 $asset=@($release.assets|Where-Object name -ceq $s.final)
 if($release.draft -or $release.prerelease -or $release.tag_name -cne "v$($s.new)" -or $asset.Count -ne 1 -or $asset[0].digest -cne "sha256:$($s.newSetup)" -or
    $asset[0].browser_download_url -cne "https://github.com/$($s.repo)/releases/download/v$($s.new)/$($s.final)"){throw 'Public final release/setup identity mismatch'}
 $flags=if($familyNative){'/silent'}else{'/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /MERGETASKS="!startup,!desktopicon"'}
 $p=Start-Process -FilePath $file -ArgumentList $flags -PassThru
 try{if(!$p.WaitForExit(90000) -or $p.ExitCode){throw 'Baseline installation failed'}}finally{$p.Dispose()}
}
function State([string]$id,[bool]$after){
 $s=$specs[$id];$dir=Join-Path $base $s.dir;$exe=Join-Path $dir $s.exe
 $row=Get-ItemProperty -LiteralPath (Join-Path $arpBase $s.key)
 $version=if($after){$s.new}else{$s.old}
 if($row.DisplayVersion -cne $version -or $row.InstallLocation.TrimEnd('\') -ine $dir -or (Test-Path (Join-Path $arpBase $s.other)) -or
    (Get-Item $exe).VersionInfo.ProductVersion -cne $version -or [IO.File]::ReadAllText((Join-Path $base "native/components/native.$id.path")).Trim() -ine $exe){throw "Wrong $id version/registration/family/path"}
 $sha=Sha $exe
 if($after -and ($sha -cne $s.newPE -or (Get-Item $exe).Length -ne $s.size)){throw "Not exact public final $id PE"}
 $links=@(Get-ChildItem $programs -Filter '*.lnk' -Recurse -File|Where-Object {$script:keyboard.CreateShortcut($_.FullName).TargetPath -ieq $exe})
 if($links.Count -ne 1){throw "Expected one Start shortcut for $id, got $($links.Count)"}
 return [ordered]@{exe=$exe;sha=$sha;link=$links[0].FullName;arp=$s.key;version=$version;uninstall=$row.UninstallString}
}
function Copy-Control($p){
 try{
   $p.Refresh()
   if($p.HasExited){return}
   $handle=$p.MainWindowHandle
   if($handle -eq [IntPtr]::Zero){return}
   $el=[Windows.Automation.AutomationElement]::FromHandle($handle)
   $cond=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::AutomationIdProperty,'copy')
   return $el.FindFirst([Windows.Automation.TreeScope]::Descendants,$cond)
 }catch [Windows.Automation.ElementNotAvailableException]{return}
}
function Idle-Flow($p){
 if(!$p.CloseMainWindow() -or !$p.WaitForExit(10000)){throw 'Idle Flow did not close; do not kill to disguise an update failure'}
}
function Hide-ClipIfVisible($p){
 # Settings/Search consumes the first Esc and returns to history. Only dismiss
 # the actual foreground Clip panel; never activate an unrelated helper HWND
 # returned by EnumWindows, and never send a second Esc to the restored app.
 if([HistoryOwner]::Owner([NativeHubLinkQa]::GetForegroundWindow()) -ne $p.Id){return}
 $script:keyboard.SendKeys('{ESC}');Start-Sleep -Milliseconds 180
 if([HistoryOwner]::Owner([NativeHubLinkQa]::GetForegroundWindow()) -eq $p.Id){
   $script:keyboard.SendKeys('{ESC}')
 }
 Wait-ForHubUi { [HistoryOwner]::Owner([NativeHubLinkQa]::GetForegroundWindow()) -ne $p.Id } 'Escape did not leave actual Clip panel'
}
function Alt-Clip($p){
 Hide-ClipIfVisible $p
 Focus-HubLink $hub
 $script:keyboard.SendKeys('^%v')
 Wait-ForHubUi { [HistoryOwner]::Owner([NativeHubLinkQa]::GetForegroundWindow()) -eq $p.Id } 'Ctrl+Alt+V did not foreground installed resident'
}
function Check-WinV($p,[bool]$opens){
 Hide-ClipIfVisible $p;Focus-HubLink $hub
 # Distinguish an independently opening panel from an effect of Win+V. A
 # failed baseline is a failed test, not permission to assume the chord worked.
 $stableUntil=[DateTime]::UtcNow.AddMilliseconds(500)
 do{
   if([NativeHubLinkQa]::GetForegroundWindow() -ne $hub.Hwnd){throw 'Foreground changed before sending Win+V'}
   Start-Sleep -Milliseconds 35
 }while([DateTime]::UtcNow -lt $stableUntil)
 [HistoryOwner]::WinV()
 if($opens){Wait-ForHubUi { [HistoryOwner]::Owner([NativeHubLinkQa]::GetForegroundWindow()) -eq $p.Id } 'Win+V failed with actual prior consent';Hide-ClipIfVisible $p}
 else{
  $until=[DateTime]::UtcNow.AddMilliseconds(1350)
  do{if([HistoryOwner]::Owner([NativeHubLinkQa]::GetForegroundWindow()) -eq $p.Id){throw 'Clip unexpectedly took Win+V'};Start-Sleep -Milliseconds 35}while([DateTime]::UtcNow -lt $until)
  Focus-HubLink $hub
 }
}
function Choose-ClipPrior($p){
 Alt-Clip $p
 $h=[NativeHubLinkQa]::GetForegroundWindow()
 function Point-Prior($right,$top){
   if([NativeHubLinkQa]::GetForegroundWindow() -ne $h -or [HistoryOwner]::Owner($h) -ne $p.Id){throw 'Refusing click outside the exact Clip panel'}
   $r=[NativeHubLinkQa+Rect]::new();$pt=[NativeHubLinkQa+Point]::new()
   if(![NativeHubLinkQa]::GetClientRect($h,[ref]$r) -or [NativeHubLinkQa]::GetDpiForWindow($h) -ne 96){throw 'Unexpected public baseline window DPI'}
   $pt.X=$r.R-$right;$pt.Y=$top
   if(![NativeHubLinkQa]::ClientToScreen($h,[ref]$pt) -or ![NativeHubLinkQa]::SetCursorPos($pt.X,$pt.Y)){throw 'Client point unavailable'}
   Start-Sleep -Milliseconds 140;[NativeHubLinkQa]::mouse_event(2,0,0,0,[UIntPtr]::Zero);[NativeHubLinkQa]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
 }
 Point-Prior 62 22;Start-Sleep -Milliseconds 250;$script:keyboard.SendKeys('{END}{ENTER}');Start-Sleep -Milliseconds 500;Point-Prior 36 93
 Wait-ForHubUi {Test-Path -LiteralPath $consent -PathType Container} "Actual Clip $ClipOldVersion settings did not grant the local choice"
 Hide-ClipIfVisible $p;Check-WinV $p $true
}
function Gen-Text($v){
 Wait-ForHubUi {try{[Windows.Forms.Clipboard]::SetText($v);return [Windows.Forms.Clipboard]::GetText() -ceq $v}catch{return $false}} 'Cannot set disposable fixture text'
}
function Data-Hash{
 if(Test-Path -LiteralPath $history){try{return Sha $history}catch{return ''}}
 return ''
}
function Batch([string]$phase,[switch]$ExistingOffer){
 Focus-HubLink $hub
 if(!$ExistingOffer){
   $script:keyboard.SendKeys('{ESC}');$script:keyboard.SendKeys('^4');Start-Sleep -Milliseconds 400;$script:keyboard.SendKeys('{F5}')
 }
 # Following a partial batch, use the retry already shown by the Updates page.
 # A redundant F5 greys out that same visible button until the scan completes.
 Wait-ForHubUi { $script:button=Find-Button $w $false '';return $script:button.X -gt 0 } "${phase}: no actionable real Hub batch" 80000
 $frame=Shot $w "$phase-offer";$frame.Dispose();Click $w $script:button
 try{
    Wait-ForHubUi { $script:confirm=Find-Button $w $true '';return $script:confirm.X -gt 0 } "${phase}: no visible batch confirmation after the single click" 6000
 } finally { $frame=Shot $w "$phase-confirm";$frame.Dispose() }
 Click $w $script:confirm
}
function Samples([string]$phase,[int]$count=12){
 Focus-HubLink $hub
 for($i=0;$i -lt $count;$i++){$bmp=Shot $w ("$phase-{0:D2}" -f $i);$bmp.Dispose();Start-Sleep -Milliseconds 300}
}

$report=[ordered]@{result='not reached';family=$Family;run=$env:GITHUB_RUN_ID;os=[Environment]::OSVersion.Version.ToString()}
try{
 $script:keyboard=New-Object -ComObject WScript.Shell
 foreach($k in 'flow','clip'){Old-Setup $specs[$k]}
 $before=@{flow=State 'flow' $false;clip=State 'clip' $false}
 $hubSetupFile=(Get-Item -LiteralPath $HubSetup);if($hubSetupFile.Name -cnotmatch '^Hub-Setup-([0-9]+\.[0-9]+\.[0-9]+)-x64\.exe$'){throw 'Expected normal Hub setup'}
 $hubVersion=$Matches[1];$inst=Start-Process $hubSetupFile.FullName -ArgumentList '/VERYSILENT /NORESTART' -PassThru -Wait
 if($inst.ExitCode){throw 'Hub installation failed'}
 $hubArp=Get-ItemProperty "$arpBase\native.Hub_is1";$hubExe=Join-Path $hubArp.InstallLocation 'Hub.exe'
 if($hubArp.DisplayVersion -cne $hubVersion -or (Sha $hubExe) -ine $HubBinarySha){throw 'Wrong installed Hub'}
 $prefs=Join-Path $base 'native\native.hub\catalog.json'
 $null=New-Item -ItemType Directory -Force (Split-Path $prefs)
 [IO.File]::WriteAllText($prefs,'{"list":true,"alphabetical":false,"automatic":false,"tray":false,"theme":"light"}')
 $prefSha=Sha $prefs
 # Actual 0.3.7 context verb and clipboard selection; no manual draft/JSON construction.
 $dest=(New-Item -ItemType Directory -Path (Join-Path $evidence 'destination')).FullName
 $src=Join-Path $env:RUNNER_TEMP 'native-flow-f5-proof.txt';[IO.File]::WriteAllText($src,'disposable data, copy requires confirmation')
 $files=[Collections.Specialized.StringCollection]::new();[void]$files.Add($src);[Windows.Forms.Clipboard]::SetFileDropList($files)
 $verbSuffix=if($familyNative){'native.Flow.Preview'}else{'native.Flow'}
 $verbKey="HKCU:\Software\Classes\Directory\Background\shell\$verbSuffix\command"
 $verb=Get-ItemPropertyValue $verbKey '(default)'
 if($verb -cne ('"{0}" --paste-here "%V\."' -f $before.flow.exe)){throw 'Wrong installed Flow Explorer verb'}
 $app=Start-Process $before.flow.exe -ArgumentList ('--paste-here "'+$dest+'"') -PassThru
 Wait-ForHubUi { Copy-Control $app } 'Actual Flow 0.3.7 unaccepted draft absent'
 $drafts=@(Get-ChildItem -LiteralPath $flowInbox -Filter '*.json' -File)
 if($drafts.Count -ne 1){throw 'Expected one stored draft before update'}
 $draft=$drafts[0].FullName;$receipt=Get-Content -Raw -LiteralPath $draft|ConvertFrom-Json
 if(@($receipt.sources).Count -ne 1 -or $receipt.sources[0] -ine $src -or $receipt.destination -ine $dest){throw 'Unexpected file or destination in Flow draft'}
 $draftSha=Sha $draft;Idle-Flow $app
 $hub=Open-InstalledHubLink $hubExe $evidence;$script:proc=$hub.Proc;$w=Window
 $a='nativehubkeptalpharecord';$b='nativehubnewerbetarecord'
 $oldClip=Start-Process $before.clip.exe -ArgumentList '--background' -PassThru
 Wait-ForHubUi { !$oldClip.HasExited -and (Get-Process -Id $oldClip.Id).Path -ieq $before.clip.exe } 'Old Clip did not become resident'
 Start-Sleep -Milliseconds 1050
 if((Test-Path $consent) -or (Test-Path $sysChoice)){throw 'Unexpected hotkey setting for a fresh fixture'}
 $priorConsent=$null
 if($familyNative){Choose-ClipPrior $oldClip;$priorConsent=(Get-Item -LiteralPath $consent).CreationTimeUtc.Ticks}
 foreach($id in 'flow','clip'){
   $unsignedNative=($familyNative -and $id -ceq 'clip' -and $ClipOldVersion -ceq '0.9.10')
   Invoke-HubLinkMenu $hub "native.$id" $false "disable-$id" -WaitSigned:$unsignedNative
 }
 $flags=@{};foreach($id in 'clip','flow'){$f=Get-Item (Join-Path $base "native/components/native.$id.off");$flags[$id]=@{sha=Sha $f.FullName;created=$f.CreationTimeUtc.Ticks}}
 # The actual preceding .10 has no signed-release authority (and is NOT
 # entered in the static table). Let its own independent alternate shortcut
 # reconcile the already requested off link. Never credit this to a Hub ACK.
 if($familyNative -and $ClipOldVersion -ceq '0.9.10'){Alt-Clip $oldClip;Hide-ClipIfVisible $oldClip}
 Check-WinV $oldClip $false;Alt-Clip $oldClip;Hide-ClipIfVisible $oldClip
 $startHash=Data-Hash;Gen-Text $a;Wait-ForHubUi {$x=Data-Hash;return $x -and $x -ne $startHash} 'Old Clip did not store A'
 $aHash=Data-Hash;Gen-Text $b;Wait-ForHubUi {$x=Data-Hash;return $x -and $x -ne $aHash} 'Old Clip did not store B'
 if(([bool](Test-Path $consent -PathType Container) -ne $familyNative) -or (Test-Path $sysChoice)){throw 'Turning integration off changed the user hotkey preference'}
 $startup=(Get-ItemProperty -LiteralPath $runRoot -ErrorAction SilentlyContinue).Buffer
 Batch 'first'
 if(!$familyNative){
   # While the old Inno resident holds the PE, Hub must refuse Clip, not fabricate success.
   Wait-ForHubUi { (Get-ItemPropertyValue (Join-Path $arpBase $specs.flow.key) DisplayVersion -ErrorAction SilentlyContinue) -ceq $specs.flow.new } 'Flow did not update in mixed-outcome batch' 210000
   Focus-HubLink $hub
   Wait-ForHubUi { (Find-Button $w $false '').X -gt 0 } 'Hub never exposed retry for running Inno Clip' 100000
   Samples 'running-inno-refusal'
   if($oldClip.HasExited -or (State 'clip' $false).sha -cne $before.clip.sha){throw 'Busy Inno should leave running prior Clip intact'}
   $exit=Start-Process $before.clip.exe -ArgumentList '--exit' -PassThru -Wait
   if($exit.ExitCode -or !$oldClip.WaitForExit(10000)){throw 'Cleanly closing old Clip for retry failed'}
   Batch 'explicit-retry' -ExistingOffer
 }
 # Native setup can write the new ARP version before finishing its Start-menu
 # registration. Wait for the *prior exact shortcuts* to be restored along with
 # both versions; the strict State check below still rejects duplicates,
 # incorrect destinations or any missing shortcut, and actual UI completion
 # must be observed in the OCR gate.
 Wait-ForHubUi {
   foreach($id in 'flow','clip'){
     $version=Get-ItemPropertyValue (Join-Path $arpBase $specs[$id].key) DisplayVersion -ErrorAction SilentlyContinue
     if($version -cne $specs[$id].new -or !(Test-Path -LiteralPath $before[$id].link -PathType Leaf)){return $false}
     try{
       if($script:keyboard.CreateShortcut($before[$id].link).TargetPath -ine $before[$id].exe){return $false}
     } catch {return $false}
   }
   return $true
 } 'Hub never restored the original Start shortcuts and exact public versions in place' 230000
 $after=@{flow=State 'flow' $true;clip=State 'clip' $true}
 foreach($id in 'clip','flow'){
   foreach($p in 'arp','exe','link','uninstall'){if($before[$id][$p] -ine $after[$id][$p]){throw "$id changed its prior $p"}}
   $f=Join-Path $base "native/components/native.$id.off";if(!(Test-Path $f -PathType Leaf) -or (Sha $f) -cne $flags[$id].sha -or (Get-Item -LiteralPath $f).CreationTimeUtc.Ticks -ne $flags[$id].created){throw "Hub re-enabled $id"}
 }
 if((Sha $draft) -cne $draftSha -or (Get-ItemPropertyValue $verbKey '(default)') -cne $verb -or (Sha $prefs) -cne $prefSha){throw 'Update changed real draft, route or settings'}
 if(([bool](Test-Path $consent -PathType Container) -ne $familyNative) -or ($familyNative -and (Get-Item -LiteralPath $consent).CreationTimeUtc.Ticks -ne $priorConsent) -or (Test-Path $sysChoice) -or (Get-ItemProperty -LiteralPath $runRoot -ErrorAction SilentlyContinue).Buffer -ne $startup){throw 'Update changed Clip consent or startup without action'}
 if($familyNative){
   Wait-ForHubUi {$oldClip.Refresh();return $oldClip.HasExited -and @(Get-Process Buffer -ErrorAction SilentlyContinue|Where-Object {$_.Path -ieq $after.clip.exe}).Count -eq 1} 'Native setup did not restore previously running Clip without launching it manually' 20000
 }else{
   if(Get-Process Buffer -ErrorAction SilentlyContinue){throw 'Restarted deliberately stopped Clip'}
 }
 Samples 'completed' 24
 Focus-HubLink $hub;$script:keyboard.SendKeys('{F5}');Start-Sleep -Seconds 14
 for($i=0;$i -lt 10;$i++){
    if((Find-Button $w $false ("rechecked-{0:D2}" -f $i)).X){throw 'Same update offered after success'}
    Start-Sleep -Milliseconds 1100
 }
 if(!$familyNative){Start-Process $after.clip.link}
 Wait-ForHubUi { @(Get-Process Buffer -ErrorAction SilentlyContinue|Where-Object {$_.Path -ieq $after.clip.exe}).Count -eq 1 } 'Expected new Clip resident'
 $newClip=Get-Process Buffer|Where-Object Path -ieq $after.clip.exe
 if(!$familyNative){
   # A normal shortcut launches with no --background; startup posts OPEN
   # asynchronously. Wait for that real OPEN and dismiss it before probing
   # Win+V, rather than misattributing the first-frame focus to a shortcut.
   Wait-ForHubUi { [HistoryOwner]::Owner([NativeHubLinkQa]::GetForegroundWindow()) -eq $newClip.Id } 'The new ordinary Clip shortcut did not show its panel' 20000
   Hide-ClipIfVisible $newClip
 }
 if($familyNative -and $newClip.Id -eq $oldClip.Id){throw 'Old resident still serving after update'}
 Check-WinV $newClip $false;Alt-Clip $newClip
 if([Windows.Forms.Clipboard]::GetText() -cne $b){throw 'Cannot prove retrieval of older item from history: clipboard no longer has B'}
 $script:keyboard.SendKeys('^f');Start-Sleep -Milliseconds 160
 if([HistoryOwner]::Owner([NativeHubLinkQa]::GetForegroundWindow()) -ne $newClip.Id){throw 'Not typing into foreign window'}
 $script:keyboard.SendKeys($a);Start-Sleep -Milliseconds 700
 if([HistoryOwner]::Owner([NativeHubLinkQa]::GetForegroundWindow()) -ne $newClip.Id){throw 'Not submitting to foreign window'}
 $seq=[HistoryOwner]::GetClipboardSequenceNumber();$script:keyboard.SendKeys('{ENTER}')
 Wait-ForHubUi { [HistoryOwner]::GetClipboardSequenceNumber() -ne $seq -and [Windows.Forms.Clipboard]::GetText() -ceq $a } 'Older A not retrieved from actual upgraded Clip history'
 Start-Process $after.flow.link
 Wait-ForHubUi {$script:df=Get-Process Flow -ErrorAction SilentlyContinue|Where-Object Path -ieq $after.flow.exe|Select-Object -First 1;return $script:df -and (Copy-Control $script:df)} 'Old draft not visible in installed Flow after update'
 if((Test-Path (Join-Path $dest (Split-Path -Leaf $src))) -or @(Get-ChildItem (Join-Path $base 'native\Flow\jobs') -Filter '*.json' -File -ErrorAction SilentlyContinue).Count){throw 'Transfer began without consent'}
 Idle-Flow $script:df
 # F5 left the Updates filter open. Return through the real All programs
 # sidebar on the guarded 1024x720, 96-DPI desktop before looking up Clip.
 # The final .off / .on assertion below independently proves the right row.
 Focus-HubLink $hub
 $null=Get-HubOrigin $hub
 $allPrograms=[LiveHubInput+Point]::new();$allPrograms.X=90;$allPrograms.Y=147
 Click $w $allPrograms;Start-Sleep -Milliseconds 350
 if($familyNative){
   # The new signed release must reconcile live through Hub, without an
   # independent Clip open, a restart, or a handwritten static version row.
   Invoke-HubLinkMenu $hub 'native.clip' $true 'after-upgrade-native-clip-on' -WaitSigned;Check-WinV $newClip $true
   Invoke-HubLinkMenu $hub 'native.clip' $false 'after-upgrade-native-clip-off' -WaitSigned;Check-WinV $newClip $false
   if((Get-Item $consent).CreationTimeUtc.Ticks -ne $priorConsent){throw 'Hub cycled the saved choice rather than using prior user consent'}
 }else{
   # The public, valid native signature for the same version cannot
   # authorize this distinct Inno-family process or manufacture consent.
   Invoke-HubLinkMenu $hub 'native.clip' $true 'after-upgrade-inno-clip-on' -WaitSigned;Check-WinV $newClip $false
   Invoke-HubLinkMenu $hub 'native.clip' $false 'after-upgrade-inno-clip-off' -WaitSigned;Check-WinV $newClip $false
   if((Test-Path $consent) -or (Test-Path $sysChoice) -or (Get-Process Buffer).Id -ne $newClip.Id){throw 'An unreviewed Inno owner was changed or restarted'}
 }
 $report.result='PASS';$report.clip_from=$ClipOldVersion;$report.exact_pes=@{clip=$after.clip.sha;flow=$after.flow.sha};$report.release_versions=@{clip=$after.clip.version;flow=$after.flow.version}
 $report.native_clip_resident_restored_without_launch=$familyNative;$report.inno_explicit_refusal_and_retry=!$familyNative
 $report.earlier_history_retrieved=$true;$report.draft_retained_before_consent=$true;$report.preserved_off=$true;$report.no_new_consent=$true;$report.prior_positive_consent_unchanged=$familyNative;$report.clip_live_ack_expected=$familyNative;$report.prior_unsigned_alternate_reconciles=($familyNative -and $ClipOldVersion -ceq '0.9.10');$report.second_check_clean=$true
} catch {
 $report.error=$_.Exception.Message
 $report.failed_at=$_.ScriptStackTrace
 # The runner is disposable, and all fixture payloads are synthetic. Record
 # the visible failure before taking focus or trying further input.
 try{if($w -and $hub -and !$hub.Proc.HasExited){$image=Shot $w 'failure-before-focus';$image.Dispose()}}catch{}
 throw
} finally {
 $report|ConvertTo-Json -Depth 6|Set-Content (Join-Path $evidence 'evidence.json') -Encoding utf8NoBOM
 if($hub -and !$hub.Proc.HasExited){[void]$hub.Proc.CloseMainWindow()}
}
