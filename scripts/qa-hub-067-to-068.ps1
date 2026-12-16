# Tests a direct upgrade with the latest *installer*. This does NOT click the old
# application's update button; 0.6.0 hides that button without GitHub credentials.
# Run each baseline in a separate disposable Windows job, never on a user's machine.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('preview-067','inno-067')][string]$Baseline,
    [Parameter(Mandatory)][string]$CandidateDir,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$HubSha256
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Only run on a disposable GitHub-hosted Windows runner'
}
$cases = @{
    'preview-067' = @('0.6.7', '6fad51c4d6956f5c1524beb84625ea1ae7104f5bdf43374db3ac105b21fab438')
    'inno-067'    = @('0.6.7', 'd10f45b73d07132644027bb30460f8efb5560109cc182c38ece39c5905c730cd')
}
$old, $digest = $cases[$Baseline]
$new = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
if ([version]$new -le [version]$old) { throw "Expected upgrade, not reinstall: $old -> $new" }

$inno = $Baseline -eq 'inno-067'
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
Invoke-WebRequest -Uri "https://github.com/native-rs/hub/releases/download/v$old/$oldName" -OutFile $oldSetup -MaximumRetryCount 2 -TimeoutSec 120
if ((Get-FileHash $oldSetup -Algorithm SHA256).Hash -ne $digest) { throw 'Historical installer hash mismatch' }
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
