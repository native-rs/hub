# Fresh runner only. Preserve the exact old package and its uninstaller pair.
param([Parameter(Mandatory)][string]$Payload)
$ErrorActionPreference='Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Only run on a disposable GitHub-hosted Windows runner.'
}
$root=(New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP 'native-hub-066-legacy-uninstall')).FullName
$dir=Join-Path $root 'Приложения\Тест Hub'
$file=Join-Path $root 'Hub-Setup-0.6.6-x64.exe'
$hub=Join-Path $dir 'Hub.exe'
$oldUninstaller=Join-Path $dir 'unins000.exe'
$oldLog=Join-Path $dir 'unins000.dat'
$arp='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$key=Join-Path $arp 'native.Hub_is1'
$otherKey=Join-Path $arp 'native.Hub.Preview_is1'
$run='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$native=Join-Path $env:LOCALAPPDATA 'native'
$marker=Join-Path $native 'components\native.hub.path'
$expectedOldSetup='724dbd79bd7193f303a736bdc39dfbcebe6315f84eb3a400d9c6da19b481a169'
$expectedOldHub='ee55ab788b0ea3ba8aeb772c53a4eda0b5056fd2fc84d9f8e461803113f111d0'
$expectedOldRemover='aaa19444ac060e159d5e4d91dfbf0f27255888877512f886867dc22a52df7fbe'
$expectedPayload='170a987237ef2be4fcfdfe0df46a28fca1416b913c3364edf06c342c2ec0eefb'
$out=(New-Item -ItemType Directory -Path 'hub-original-uninstaller-evidence').FullName
$removeLog=Join-Path $out 'old-uninstaller.log'
function Sha($path) {
    if(Test-Path -LiteralPath $path -PathType Leaf){(Get-FileHash -LiteralPath $path).Hash}
}
$Payload=(Resolve-Path -LiteralPath $Payload).Path
if ((Sha $Payload) -ne $expectedPayload) { throw 'New payload hash differs from stable Hub.exe' }
if ((Test-Path $native) -or (Test-Path $key) -or (Test-Path $otherKey) -or (Get-Process Hub -ErrorAction SilentlyContinue)) {
    throw 'Expected a clean isolated Windows user.'
}
function Invoke-Owned([string]$program,[string]$arguments) {
    $p=Start-Process -FilePath $program -ArgumentList $arguments -PassThru
    $null=$p.Handle
    if (!$p.WaitForExit(90000)) { throw 'Installer did not exit; no process will be force-terminated by this fixture.' }
    $p.ExitCode
}
function InnoAppId($path) {
    $b=[IO.File]::ReadAllBytes($path)
    if($b.Length -lt 192 -or [Text.Encoding]::ASCII.GetString($b,0,64).TrimEnd([char]0) -ne 'Inno Setup Uninstall Log (b) 64-bit') { return }
    [Text.Encoding]::ASCII.GetString($b,64,128).TrimEnd([char]0)
}
function VerifyOldIdentity {
    $row=Get-ItemProperty -LiteralPath $key
    if ((Test-Path $otherKey) -or $row.Publisher -ne 'native.' -or $row.DisplayVersion -ne '0.6.6' -or
       $row.InstallLocation.TrimEnd('\') -ne $dir -or $row.UninstallString -ne ('"'+$oldUninstaller+'"') -or
       (Sha $oldUninstaller) -ne $expectedOldRemover -or (InnoAppId $oldLog) -ne 'native.Hub' -or
       [IO.File]::ReadAllText($marker) -ne $hub) { throw 'Original AppId/registration/pinned uninstaller pairing not confirmed' }
}
Invoke-WebRequest 'https://github.com/native-rs/hub/releases/download/v0.6.6/Hub-Setup-0.6.6-x64.exe' -OutFile $file -TimeoutSec 120 -MaximumRetryCount 2
if ((Sha $file) -ne $expectedOldSetup) { throw 'Wrong 0.6.6 asset digest' }
$installFlags='/SP- /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /DIR="__DIR__"'.Replace('__DIR__',$dir)
if ((Invoke-Owned $file $installFlags) -ne 0) { throw 'Could not load original pinned fixture' }
VerifyOldIdentity
if ((Sha $hub) -ne $expectedOldHub) { throw 'Original app hash differs' }
$link=@(Get-ChildItem -LiteralPath ([Environment]::GetFolderPath('Programs')) -Filter 'Hub.lnk' -Recurse -File)
if($link.Count -ne 1){throw 'Expected exactly one old shortcut'}
if (!(Test-Path $run)) { $null=New-Item -Path $run }
$ownRun='"'+$hub+'"'
$foreignRun='"'+(Join-Path $root 'InertOtherApp.exe')+'"'
$null=New-ItemProperty -LiteralPath $run -Name 'native.hub' -PropertyType String -Value $ownRun
$null=New-ItemProperty -LiteralPath $run -Name 'NativeQaUnrelated' -PropertyType String -Value $foreignRun
$protected=[ordered]@{
    HubProfile=(Join-Path $native 'native.hub\catalog.json')
    SharedCore=(Join-Path $native 'core\settings.v1.json')
    OtherComponentMarker=(Join-Path $native 'components\native.flow.path')
    LocalNote=(Join-Path $dir 'user.txt')
    ForeignSentinel=(Join-Path $dir 'foreign.exe')
    NestedSentinel=(Join-Path $dir 'docs\retained.txt')
}
foreach($entry in $protected.GetEnumerator()){
    $null=New-Item -ItemType Directory -Force -Path (Split-Path $entry.Value)
    [IO.File]::WriteAllText($entry.Value,"inert fixture: $($entry.Key)")
}
function Read-ExactRun([string]$name) {
    $subkey=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Run')
    if ($subkey) {
        try { $subkey.GetValue($name,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) }
        finally { $subkey.Dispose() }
    }
}
function Snapshot {
    $row=if(Test-Path -LiteralPath $key){Get-ItemProperty -LiteralPath $key | Select-Object DisplayVersion,InstallLocation,UninstallString,Publisher}
    $guard=[ordered]@{}
    foreach($e in $protected.GetEnumerator()){$guard[$e.Key]=Sha $e.Value}
    [ordered]@{
        Registry=$row; OldRemover=Sha $oldUninstaller; OldLog=Sha $oldLog
        Hub=Sha $hub; OwnedLicense=Sha (Join-Path $dir 'gpui-apache.txt')
        Marker=Sha $marker; Link=Sha $link[0].FullName
        OwnRun=(Read-ExactRun 'native.hub')
        OtherRun=(Read-ExactRun 'NativeQaUnrelated')
        Protected=$guard
    }
}
$before=Snapshot
# Model the committed payload only. No installer API, marker or registry migration.
Copy-Item -LiteralPath $Payload -Destination $hub -Force
$swapped=Snapshot
VerifyOldIdentity
$expected=[ordered]@{}
foreach($item in $before.GetEnumerator()){$expected[$item.Key]=$item.Value}
$expected.Hub=$expectedPayload.ToUpperInvariant()
if (($swapped | ConvertTo-Json -Depth 6 -Compress) -cne ($expected | ConvertTo-Json -Depth 6 -Compress)) {
    throw 'Fixture did not preserve the old pair or changed more than Hub.exe'
}
if (Get-Process Hub -ErrorAction SilentlyContinue) { throw 'No copy of the app should run during this fixture' }
$flags='/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG="__LOG__"'.Replace('__LOG__',$removeLog)
# Only invoke the independently confirmed old uninstaller at its exact file path.
$exit=Invoke-Owned $oldUninstaller $flags
for ($i=0; $i -lt 40 -and (Test-Path -LiteralPath $oldUninstaller);$i++){ Start-Sleep -Milliseconds 250 }
$after=Snapshot
$markerDisposition=if($null -eq $after.Marker){'removed'}elseif($after.Marker -eq $before.Marker -and !(Test-Path -LiteralPath $hub)){'stale_exact_old_marker'}else{'unverified'}
[ordered]@{ Exit=$exit; AppId='native.Hub'; OldInnoPairPreservedUntilUninstall=$true
    MarkerDisposition=$markerDisposition; Before=$before; AfterFixtureSwap=$swapped; AfterUninstall=$after
} | ConvertTo-Json -Depth 12 | Tee-Object -FilePath (Join-Path $out 'evidence.json')
if ($exit -ne 0 -or $null -ne $after.Hub -or $null -ne $after.Registry -or $null -ne $after.Link -or
    $null -ne $after.OldRemover -or $null -ne $after.OldLog -or $null -ne $after.OwnedLicense -or
    $null -ne $after.OwnRun -or $after.OtherRun -ne $foreignRun) { throw 'Old uninstaller failed exact owned cleanup or touched unrelated Run entry' }
if (($before.Protected | ConvertTo-Json -Compress) -cne ($after.Protected | ConvertTo-Json -Compress)) {
    throw 'Old uninstaller touched a user, unrelated, or shared sentinel'
}
if ($markerDisposition -eq 'unverified') { throw 'Unowned or changed component marker after removal' }
Write-Host "Original uninstaller removed exact new payload and preserved all sentinels. MarkerDisposition=$markerDisposition. This is not a staged installer implementation."
