# Tests a direct upgrade with the latest *installer*. This does NOT click the old
# application's update button; 0.6.0 hides that button without GitHub credentials.
# Run each baseline in a separate disposable Windows job, never on a user's machine.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('nsis-060','nsis-061','preview-065','inno-065','preview-066','inno-066')][string]$Baseline,
    [Parameter(Mandatory)][string]$CandidateDir,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$HubSha256
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Only run on a disposable GitHub-hosted Windows runner'
}
$cases = @{
    'nsis-060'    = @('0.6.0', 'ef471e307c0a4f7d14b7317317200c279f452d399e32605ef80fc8a42baf6150')
    'nsis-061'    = @('0.6.1', 'dbd5369b272ee561bc5a4e1b72ad83bb06e7fce18b9b5a7f8cd82b1a358bc603')
    'preview-065' = @('0.6.5', '3d0be3b3b95d5edb8ca2fc607866833c2815724c113f3647c0fd9303fb16083f')
    'preview-066' = @('0.6.6', '198ba305d25daac4f5e9b673953863c84b9353cf3e94f18aaf109309cbeae8fb')
    'inno-066'    = @('0.6.6', '724dbd79bd7193f303a736bdc39dfbcebe6315f84eb3a400d9c6da19b481a169')
    'inno-065'    = @('0.6.5', '570b81608abb82ee1a2accb4f940265308c4f7d33a72cf55f907c157a4dc4ed8')
}
$old, $digest = $cases[$Baseline]
$new = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
if ([version]$new -le [version]$old) { throw "Expected upgrade, not reinstall: $old -> $new" }

$inno = $Baseline -like 'inno-*'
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
$newSetup = (Get-Item -LiteralPath (Join-Path $CandidateDir "$prefix-$new-x64.exe")).FullName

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
for ($i=0; $i -lt 3; $i++) {
    Invoke-WebRequest -Uri "https://github.com/native-rs/hub/releases/download/v$old/$oldName" -OutFile $oldSetup -Headers @{'Cache-Control'='no-cache'} -MaximumRetryCount 2 -TimeoutSec 120
    if ($digest -cnotmatch '^[0-9a-f]{64}
    if ($received -ieq $digest) { break }
    Write-Host "Rejected $oldName (expected $digest; got $received and $((Get-Item $oldSetup).Length) B)."
    Start-Sleep -Seconds 2
}
if ($received -ine $digest) { throw 'Historical installer hash mismatch' }
Invoke-Installer $oldSetup $legacyFlags
if ($Baseline -notin 'preview-066','inno-066') { throw 'Unexpected family for this QA' }
$expected = @{
    'preview-066' = '285d83e48f1304938eb74d4300b9e8561cfadb11a01ffca062c72a35f4f2cc08'
    'inno-066' = '0941e7185d039964d879ef246b035f0c5ae02bee17287bf5fd599763f73b3588'
}[$Baseline]
if ((Get-FileHash $newSetup).Hash -ine $expected) { throw 'Unexpected candidate SHA-256' }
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

# The initial client is closed; there is no intermediate installer or uninstallation.
Invoke-Installer $newSetup $flags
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
if (!$apps[0].CloseMainWindow() -or !$apps[0].WaitForExit(15000)) { throw 'Upgraded window did not close' }
Write-Host "PASS direct setup: $Baseline $old -> $new; EXE SHA-256, registry, SDK markers, shortcut launch, settings, autostart and user file verified."
) { throw 'The baseline hash pin is malformed.' }
    $received=(Get-FileHash $oldSetup -Algorithm SHA256).Hash
    if ($received -ieq $digest) { break }
    Write-Host "Rejected $oldName (expected $digest; got $received and $((Get-Item $oldSetup).Length) B)."
    Start-Sleep -Seconds 2
}
if ($received -ine $digest) { throw 'Historical installer hash mismatch' }
Invoke-Installer $oldSetup $legacyFlags
if ($Baseline -notin 'preview-066','inno-066') { throw 'Unexpected family for this QA' }
$expected = @{
    'preview-066' = '285d83e48f1304938eb74d4300b9e8561cfadb11a01ffca062c72a35f4f2cc08'
    'inno-066' = '0941e7185d039964d879ef246b035f0c5ae02bee17287bf5fd599763f73b3588'
}[$Baseline]
if ((Get-FileHash $newSetup).Hash -ine $expected) { throw 'Unexpected candidate SHA-256' }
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

# The initial client is closed; there is no intermediate installer or uninstallation.
Invoke-Installer $newSetup $flags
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
if (!$apps[0].CloseMainWindow() -or !$apps[0].WaitForExit(15000)) { throw 'Upgraded window did not close' }
Write-Host "PASS direct setup: $Baseline $old -> $new; EXE SHA-256, registry, SDK markers, shortcut launch, settings, autostart and user file verified."
