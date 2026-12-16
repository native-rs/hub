# Windows-hosted fixture only. Two exact published assets, no candidate
# or release edits. No terminating processes or attempting recovery writes.
$ErrorActionPreference='Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This fixture is only for clean GitHub-hosted Windows runners.'
}
$root = Join-Path $env:RUNNER_TEMP 'native-hub-inno-rollback-probe'
$null=New-Item -ItemType Directory -Path $root
$dir=Join-Path $root 'Установленный Hub'
$arp='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\native.Hub_is1'
$profile=Join-Path $env:LOCALAPPDATA 'native\native.hub\catalog.json'
$marker=Join-Path $env:LOCALAPPDATA 'native\components\native.hub.path'
$run='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$exe=Join-Path $dir 'Hub.exe'
$stableHash='170A987237EF2BE4FCFDFE0DF46A28FCA1416B913C3364EDF06C342C2EC0EEFB'
$out=New-Item -ItemType Directory 'hub-rollback-evidence'
$logs=Join-Path $out.FullName 'inno-067.log'
if ((Test-Path $arp) -or (Test-Path $profile) -or (Test-Path $marker)) { throw 'Expected a clean runner' }

function Pinned([string]$version,[string]$sha) {
    $name="Hub-Setup-$version-x64.exe"
    $dest=Join-Path $root $name
    Invoke-WebRequest "https://github.com/native-rs/hub/releases/download/v$version/$name" -OutFile $dest -TimeoutSec 120 -MaximumRetryCount 2
    if ((Get-FileHash $dest).Hash -ne $sha) { throw 'Unexpected asset SHA-256' }
    $dest
}
$old=Pinned '0.6.6' '724DBD79BD7193F303A736BDC39DFBCEBE6315F84EB3A400D9C6DA19B481A169'
$new=Pinned '0.6.7' 'd10f45b73d07132644027bb30460f8efb5560109cc182c38ece39c5905c730cd'
$flags='/SP- /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /NOFORCECLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /RESTARTEXITCODE=3010 /DIR="__DIR__"'.Replace('__DIR__',$dir)
function Run([string]$command,[string]$arguments) {
    $p=Start-Process $command -ArgumentList $arguments -PassThru
    $null=$p.Handle
    if (!$p.WaitForExit(90000)) { throw 'Installer did not exit; no process will be force-terminated by the fixture.' }
    $p.ExitCode
}
if ((Run $old $flags) -ne 0) { throw 'Pinned baseline failed to install' }
$links=@(Get-ChildItem -LiteralPath ([Environment]::GetFolderPath('Programs')) -Filter 'Hub.lnk' -Recurse -File)
if ($links.Count -ne 1 -or (Get-ItemPropertyValue $arp -Name 'DisplayVersion') -ne '0.6.6' -or [IO.File]::ReadAllText($marker) -ne $exe) {
    throw 'Wrong fixture; declining to do anything.'
}
$link=$links[0].FullName
$note=Join-Path $dir 'user.txt'
[IO.File]::WriteAllText($note,'fixture: retain')
$null=New-Item -ItemType Directory -Force (Split-Path $profile)
[IO.File]::WriteAllText($profile,'{"list":false,"alphabetical":true,"automatic":false}')
if (!(Test-Path $run)) { $null=New-Item $run }
$null=New-ItemProperty $run -Name 'native.hub' -PropertyType String -Value ('"'+$exe+'"')

function Hash($path) {
    if(Test-Path -LiteralPath $path -PathType Leaf){(Get-FileHash -LiteralPath $path).Hash}
}
function Snapshot {
    $r=if(Test-Path $arp){Get-ItemProperty $arp | Select-Object DisplayVersion,InstallLocation,UninstallString,Publisher}
    [ordered]@{
        Registry=$r; StartMenu=(Hash $link); Hub=(Hash $exe)
        UninstallExe=(Hash (Join-Path $dir 'unins000.exe')); UninstallLog=(Hash (Join-Path $dir 'unins000.dat'))
        Profile=(Hash $profile); UserFile=(Hash $note); Marker=(Hash $marker)
        Autostart=(Get-ItemPropertyValue $run -Name 'native.hub' -ErrorAction SilentlyContinue)
    }
}
$before=Snapshot
if ($before.Hub -eq $stableHash) { throw 'Wrong published binary installed' }
# Permit reading the compatible existing log, but not appending it.
# Inno 6.7.1 CanAppend reads it first; final Save is after [Files].
$logTarget=Join-Path $dir 'unins000.dat'
$lock=[IO.File]::Open($logTarget,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
try {
    $exit=Run $new ($flags+(' /LOG="__LOG__"'.Replace('__LOG__',$logs)))
} finally { $lock.Dispose() }
$after=Snapshot
$unchanged = ($before | ConvertTo-Json -Depth 6 -Compress) -ceq ($after | ConvertTo-Json -Depth 6 -Compress)
$result = [ordered]@{ Exit=$exit; Match=$unchanged; Before=$before; After=$after; UpdatedExe=($after.Hub -eq $stableHash); FailureStage= @((Select-String -LiteralPath $logs -Pattern 'Saving uninstall|Dest filename:.*Hub\.exe|Creating the shortcut|Error creating|Rolling back|Setup aborted|Sharing violation').Line) }
$result | ConvertTo-Json -Depth 8 | Tee-Object -FilePath (Join-Path $out.FullName 'rollback-proof.json')
if ($exit -eq 0) { throw 'Injection did not produce a nonzero exit; cannot make a rollback claim.' }
if ($before.Profile -ne $after.Profile -or $before.UserFile -ne $after.UserFile -or $before.Autostart -ne $after.Autostart) {
    throw 'A profile or unrelated file changed; review impact in the disposable fixture.'
}
if ($unchanged) {
    throw 'State matched, but a write of the new payload before abort must still be proven from the install log.'
}
if (!$result.UpdatedExe) { throw 'A mismatch exists, but this test did not preserve the new EXE after abort.' }
Write-Host 'REPRODUCED: exact published Inno backend returned nonzero after changing Hub.exe; its internal rollback did not restore the preimage.'
