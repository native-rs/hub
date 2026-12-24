param([Parameter(Mandatory)][ValidateSet('native','msi','exe')][string]$Family,
      [Parameter(Mandatory)][string]$HubSetupFile,
      [ValidateSet('v0.1.26','v0.1.27','v0.1.30')][string]$ReviewedTag='v0.1.26',
      [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedHubInner,[switch]$SignedFixture)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or !(($env:GITHUB_EVENT_NAME -ceq 'pull_request') -or ($env:GITHUB_EVENT_NAME -in 'push','workflow_dispatch' -and $env:GITHUB_REF -ceq 'refs/heads/main'))){throw 'Only permitted on the isolated candidate runner'}
foreach($token in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN'){if([Environment]::GetEnvironmentVariable($token)){throw 'Credential must not be present when running product binaries'}}
$work=Join-Path $env:RUNNER_TEMP 'hub-exact-staged-srez'
if($SignedFixture){
    if($Family -ceq 'native' -or $ReviewedTag -cne 'v0.1.30'){throw 'Only independently reviewed signed-release ordinary families'}
    . "$PSScriptRoot/signed-public-fixture.ps1"
    $f=Get-VerifiedSignedFixture 'srez' $ReviewedTag $Family
    $row=$f.ordinary
    $evidence=[pscustomobject]@{
        asset_name=$row.setup.name;asset_bytes=$row.setup.bytes;asset_sha256=$row.setup.sha
        installed_exe_bytes=$row.exe.bytes;installed_exe_sha256=$row.exe.sha;arp_identity=$row.arp
    }
    $file=$f.setup
}else{
    if($ReviewedTag -ceq 'v0.1.30'){throw 'Do not use the historical staged recipe for a signed release'}
    $evidence=Get-Content (Join-Path $work 'proof.json') -Raw | ConvertFrom-Json
    $file=(Get-Item -LiteralPath (Join-Path $work $evidence.asset_name)).FullName
}
$version=$ReviewedTag.Substring(1)
$expectedFile=switch($Family){native{"Srez-Preview-Setup-$version-x64.exe"};msi{"Srez-$version-x64.msi"};exe{"SrezSetup-$version-x64.exe"}}
if($evidence.asset_name -cne $expectedFile){throw 'Reviewed provider family or version does not match the authorized package'}
if((Get-Item $file).Length -ne $evidence.asset_bytes -or (Get-FileHash $file).Hash -ine $evidence.asset_sha256){throw 'Staged asset changed after verification'}
if($Family -ceq 'native'){
    & "$PSScriptRoot/srez.ps1" -Candidate $file -HubSetupFile $HubSetupFile -ExpectedHubInner $ExpectedHubInner -ReviewedTag $ReviewedTag
    return
}
. "$PSScriptRoot/hub-link-menu.ps1"
$dir=Join-Path $env:LOCALAPPDATA 'Programs/Srez'
$installed=Join-Path $dir 'Srez.exe'
$arp='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
if((Test-Path $dir) -or (Test-Path "$arp\native.Srez.Preview_is1") -or (Get-Process Srez -ErrorAction SilentlyContinue)){throw 'Expected a separate clean consumer profile'}
function Run-Setup([string]$bin,[string]$arguments) {
    $p=Start-Process $bin -ArgumentList $arguments -PassThru
    try { $null=$p.Handle; if(!$p.WaitForExit(150000) -or $p.ExitCode -notin 0,3010){throw 'Installer did not complete successfully'} }finally{$p.Dispose()}
}
if($Family -ceq 'msi'){
    Run-Setup msiexec.exe ('/i "'+$file+'" /qn /norestart INSTALLFOLDER="'+$dir+'" ADDLOCAL=Core SREZAUTORUN=0')
}else{
    # Ordinary SrezSetup is a real graphical MSI wrapper, not the native-setup /silent family.
    $wizard=Start-Process $file -PassThru
    try{
        Wait-ForHubUi { $wizard.Refresh(); !$wizard.HasExited -and $wizard.MainWindowHandle -ne [IntPtr]::Zero } 'Missing actual setup wizard'
        $h=$wizard.MainWindowHandle
        Wait-ForHubUi { [void][NativeHubLinkQa]::SetForegroundWindow($h); [NativeHubLinkQa]::GetForegroundWindow() -eq $h } 'Not in foreground'
        $r=[NativeHubLinkQa+Rect]::new();$p=[NativeHubLinkQa+Point]::new()
        if(![NativeHubLinkQa]::GetClientRect($h,[ref]$r)){throw 'Cannot determine actual wizard rectangle'}
        $p.X=[int]($r.R*422/518);$p.Y=[int]($r.B*363/404)
        if(![NativeHubLinkQa]::ClientToScreen($h,[ref]$p) -or ![NativeHubLinkQa]::SetCursorPos($p.X,$p.Y)){throw 'Cannot reach actual install button'}
        [NativeHubLinkQa]::mouse_event(2,0,0,0,[UIntPtr]::Zero);[NativeHubLinkQa]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
        Wait-ForHubUi { (Test-Path $installed) -and (Get-Item $installed).VersionInfo.ProductVersion -ceq $version } 'Wizard did not install expected version' 80000
        Wait-ForHubUi { $wizard.Refresh(); if(!$wizard.HasExited){[void]$wizard.CloseMainWindow()};$wizard.HasExited } 'Wizard did not close normally'
    }finally{$wizard.Dispose()}
}
if((Test-Path "$arp\native.Srez.Preview_is1") -or !(Test-Path $installed) -or
   (Get-Item $installed).Length -ne $evidence.installed_exe_bytes -or (Get-FileHash $installed).Hash -ine $evidence.installed_exe_sha256){throw 'Wrong ordinary-family installation'}
$wi=New-Object -ComObject WindowsInstaller.Installer
function Read-MsiProperty([string]$name,[object[]]$argsForMsi){ $wi.GetType().InvokeMember($name,[Reflection.BindingFlags]::GetProperty,$null,$wi,$argsForMsi) }
if((Read-MsiProperty 'ProductState' @($evidence.arp_identity)) -ne 5 -or (Read-MsiProperty 'ProductInfo' @($evidence.arp_identity,'VersionString')) -cne $version -or
   [IO.Path]::GetFullPath((Read-MsiProperty 'ProductInfo' @($evidence.arp_identity,'InstallLocation'))).TrimEnd('\') -ine $dir){throw 'Ordinary MSI/EXE registration did not match the published product identity'}
Run-Setup $HubSetupFile '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
$hubExe=Join-Path (Get-ItemProperty "$arp\native.Hub_is1").InstallLocation 'Hub.exe'
if((Get-FileHash $hubExe).Hash -ine $ExpectedHubInner){throw 'Wrong installed Hub'}
$prefs=Join-Path $env:LOCALAPPDATA 'native/native.hub/catalog.json'
$null=New-Item -ItemType Directory -Force (Split-Path $prefs)
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content -LiteralPath $prefs -Encoding utf8NoBOM
$out=(New-Item -ItemType Directory -Force "candidate-hub-$Family-evidence").FullName
$hub=Open-InstalledHubLink $hubExe $out
try{
    Start-Sleep -Milliseconds 4500
    Invoke-HubLinkMenu $hub 'native.srez' $false '01-older-routing-off' -WaitSigned:$SignedFixture
    Invoke-HubLinkMenu $hub 'native.srez' $true '02-older-routing-on' -WaitSigned:$SignedFixture
    if((Get-FileHash $installed).Hash -ine $evidence.installed_exe_sha256 -or (Get-Process Srez -ErrorAction SilentlyContinue)){throw 'Unsupported family not left alone'}
}finally{[void]$hub.Proc.CloseMainWindow()}
