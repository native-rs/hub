# Same disposable, credential-free Windows session as test-batch-receipt.ps1.
# Exactly one full Path identity, no light Path or Shell dependency.
function Confirm-PublicFullPath([string]$Version,$Reviewed) {
    $file="Path-Rebuilt-Preview-Setup-$Version.exe"
    $root='https://github.com/native-rs/path/releases/download'
    $release=Invoke-RestMethod "https://api.github.com/repos/native-rs/path/releases/tags/v$Version" -TimeoutSec 35
    $assets=@($release.assets|Where-Object name -ceq $file)
    $side=@($release.assets|Where-Object name -ceq "$file.sha256")
    $url="$root/v$Version/$file"
    if($release.tag_name -cne "v$Version" -or $release.draft -or $release.prerelease -or $assets.Count -ne 1 -or $side.Count -ne 1 -or
       $assets[0].state -cne 'uploaded' -or $assets[0].size -ne $Reviewed.setupSize -or $assets[0].digest -cne "sha256:$($Reviewed.setupSha)" -or
       $assets[0].browser_download_url -cne $url -or $side[0].browser_download_url -cne "$url.sha256"){
       throw "Official public full Path $Version package does not match the reviewed final candidate"
    }
    # This independent public read never launches the new installer: F5 must do the real work.
    $sandbox=Join-Path $env:RUNNER_TEMP "independent-public-full-path-$Version"
    $null=New-Item $sandbox -ItemType Directory
    $pkg=Join-Path $sandbox $file
    Invoke-WebRequest $url -OutFile $pkg -TimeoutSec 120 -MaximumRetryCount 2
    Invoke-WebRequest "$url.sha256" -OutFile "$pkg.sha256" -TimeoutSec 60 -MaximumRetryCount 2
    $pair=@(([IO.File]::ReadAllText("$pkg.sha256").Trim()) -split '\s+')
    if((Get-Item $pkg).Length -ne $Reviewed.setupSize -or (Sha $pkg) -cne $Reviewed.setupSha -or $pair.Count -ne 2 -or
       $pair[0] -cne $Reviewed.setupSha -or $pair[1].TrimStart('*') -cne $file){throw "Public Path setup/sidecar mismatch for $Version"}
}
function Get-InstalledFullPath([string]$Version,[string]$ExpectedPayload) {
    $id='native.Path.Rebuilt.Preview_is1'
    $r=Get-ItemProperty -LiteralPath (Join-Path $arpBase $id)
    $keys=@(Get-ChildItem -LiteralPath $arpBase | Where-Object { $_.PSChildName -eq $id -or $_.GetValue('DisplayName') -ceq 'Path' })
    $dir=[IO.Path]::GetFullPath((Join-Path $base 'Programs/native Path Rebuilt Preview'))
    $exe=[IO.Path]::GetFullPath((Join-Path $dir 'current/Path.exe'))
    $cfg=Join-Path $dir 'data/settings.toml'
    $marker=Join-Path $base 'native/components/native.path.path'
    if($r.DisplayVersion -cne $Version -or $r.InstallLocation.TrimEnd('\') -ine $dir -or $keys.Count -ne 1 -or
       (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -cne $Version -or (Sha $exe) -ine $ExpectedPayload -or
       [IO.File]::ReadAllText($marker).TrimEnd() -ine $exe -or !(Test-Path -LiteralPath $cfg -PathType Leaf)){
        throw 'Full Path installed identity, binary, marker or settings missing/mismatch'
    }
    $programs=[Environment]::GetFolderPath('Programs');$shell=New-Object -ComObject WScript.Shell
    $links=@(Get-ChildItem $programs -Filter 'Path.lnk' -Recurse -File|Where-Object {$shell.CreateShortcut($_.FullName).TargetPath -ieq $exe})
    if($links.Count -ne 1){throw "Expected one Start menu link to exact Path.exe; got $($links.Count)"}
    $name=[IO.Path]::GetRelativePath($programs,$links[0].FullName).Replace('/','\')
    if($name -inotmatch '^native\.?\\Path\.lnk$'){throw "Unexpected Start menu Path location: $name"}
    return @{exe=$exe;dir=$dir;shortcut=$links[0].FullName;settings=$cfg;marker=$marker}
}
