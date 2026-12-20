param([Parameter(Mandatory)][ValidateSet('clip','srez','clip-old','srez-old')][string]$Provider,
      [Parameter(Mandatory)][string]$HubSetup,
      [ValidatePattern('^v\d+\.\d+\.\d+
      [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$HubBinarySha)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_ACTIONS -cne 'true'){throw 'Only permitted on the isolated hosted runner'}
$setup=(Resolve-Path -LiteralPath $HubSetup).Path
$table=Get-Content assets/runtime-binding.v1.json -Raw | ConvertFrom-Json
$tool=$Provider.Split('-')[0]
# The previous public version stays an explicit regression input when a newer
# row is approved. A missing version never falls back to the first/latest row.
$baselineTag=if($tool -ceq 'clip'){'v0.9.8'}else{'v0.1.25'}
if(!$ReviewedTag){ $ReviewedTag=$baselineTag }
if($Provider.EndsWith('-old') -and $ReviewedTag -cne $baselineTag){throw 'Historical fixture identity is fixed'}
$binding=@($table.rows|Where-Object { $_.component -ceq "native.$tool" -and $_.tag -ceq $ReviewedTag })
if($binding.Count -ne 1){throw 'Expected exactly one reviewed owner and version'}
$p=$binding[0]
if(!$Provider.EndsWith('-old')){
    $repo=Invoke-RestMethod "https://api.github.com/repos/$($p.repo)" -TimeoutSec 30
    $release=Invoke-RestMethod "https://api.github.com/repos/$($p.repo)/releases/tags/$($p.tag)" -TimeoutSec 30
    $commit=Invoke-RestMethod "https://api.github.com/repos/$($p.repo)/commits/$($p.tag)" -TimeoutSec 30
    if($repo.id -ne $p.repo_id -or $repo.full_name -cne $p.repo -or
       $release.id -ne $p.release_id -or $release.tag_name -cne $p.tag -or $release.draft -or $release.prerelease -or $commit.sha -cne $p.commit){
        throw 'Official repository / release origin does not match the reviewed receipt'
    }
    $asset=@($release.assets|Where-Object name -ceq $p.asset)
    if($asset.Count -ne 1 -or $asset[0].state -cne 'uploaded' -or $asset[0].id -ne $p.asset_id -or $asset[0].size -ne $p.asset_bytes -or $asset[0].digest -cne "sha256:$($p.asset_sha256)"){
        throw 'Published asset does not match the reviewed receipt'
    }
    $pkg=$p.asset; $tag=$p.tag; $pin=$p.asset_sha256; $exactSize=$p.asset_bytes
}else{
    $pkg,$tag,$pin,$exactSize=if($tool -eq 'clip'){
       @('Clip-Preview-Setup-0.9.7-x64.exe','v0.9.7','b133ce508b1912244e7c0c69625ae7b4a63dbfefe08697d6e4f962b5f9885da0',0)
    }else{
       @('Srez-Preview-Setup-0.1.24-x64.exe','v0.1.24','8a5ef1cf576241d120d77398c3921f9d3380ebe02bdf7fbbd137ed3d568e410a',16575131)
    }
}
$file=Join-Path $env:RUNNER_TEMP $pkg
Invoke-WebRequest -Uri "https://github.com/$($p.repo)/releases/download/$tag/$pkg" -OutFile $file -TimeoutSec 120 -MaximumRetryCount 2
if(($exactSize -gt 0 -and (Get-Item -LiteralPath $file).Length -ne $exactSize) -or (Get-FileHash -LiteralPath $file).Hash -ine $pin){throw 'Official installer bytes did not match'}
if(!$Provider.EndsWith('-old')){
  if($tool -eq 'clip') { & "$PSScriptRoot/clip.ps1" -ProviderSetupFile $file -HubSetupFile $setup -ExpectedHubInner $HubBinarySha }
  else { & "$PSScriptRoot/srez.ps1" -Candidate $file -HubSetupFile $setup -ExpectedHubInner $HubBinarySha }
  return
}

# These two official pre-protocol releases keep the old catalogue-only behavior.
function Install([string]$path,[string]$flags){
  $process=Start-Process $path -ArgumentList $flags -PassThru
  try{$null=$process.Handle;if(!$process.WaitForExit(90000) -or $process.ExitCode){throw 'Fixture setup failed'}}finally{$process.Dispose()}
}
Install $file '/silent'
Install $setup '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
$reg='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$hubExe=Join-Path (Get-ItemProperty "$reg\native.Hub_is1").InstallLocation 'Hub.exe'
if((Get-FileHash $hubExe).Hash -ine $HubBinarySha){throw 'Wrong installed Hub executable'}
$old=Get-ItemProperty "$reg\$($p.arp)"
if("v$($old.DisplayVersion)" -cne $tag){throw 'Wrong installed baseline release'}
$app=Join-Path $old.InstallLocation $p.exe
$before=(Get-FileHash $app).Hash
$prefs=Join-Path $env:LOCALAPPDATA 'native/native.hub/catalog.json'
$null=New-Item -ItemType Directory -Force (Split-Path $prefs)
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content -LiteralPath $prefs -Encoding utf8NoBOM
. "$PSScriptRoot/hub-link-menu.ps1"
$out=(New-Item -ItemType Directory -Force "candidate-hub-$Provider-evidence").FullName
$hub=Open-InstalledHubLink $hubExe $out
try{
    Start-Sleep -Milliseconds 4500
    Invoke-HubLinkMenu $hub $p.component $false '01-older-routing-off'
    Invoke-HubLinkMenu $hub $p.component $true '02-older-routing-on'
    if((Get-FileHash $app).Hash -ne $before -or (Get-Process ([IO.Path]::GetFileNameWithoutExtension($p.exe)) -ErrorAction SilentlyContinue)){
        throw 'Routing unnecessarily updated or started an unsupported owner'
    }
}finally{[void]$hub.Proc.CloseMainWindow()}
)][string]$ReviewedTag,
      [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$HubBinarySha)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_ACTIONS -cne 'true'){throw 'Only permitted on the isolated hosted runner'}
$setup=(Resolve-Path -LiteralPath $HubSetup).Path
$table=Get-Content assets/runtime-binding.v1.json -Raw | ConvertFrom-Json
$tool=$Provider.Split('-')[0]
$binding=@($table.rows|Where-Object component -ceq "native.$tool")
if($binding.Count -ne 1){throw 'Expected one known provider'}
$p=$binding[0]
if(!$Provider.EndsWith('-old')){
    $repo=Invoke-RestMethod "https://api.github.com/repos/$($p.repo)" -TimeoutSec 30
    $release=Invoke-RestMethod "https://api.github.com/repos/$($p.repo)/releases/tags/$($p.tag)" -TimeoutSec 30
    $commit=Invoke-RestMethod "https://api.github.com/repos/$($p.repo)/commits/$($p.tag)" -TimeoutSec 30
    if($repo.id -ne $p.repo_id -or $repo.full_name -cne $p.repo -or
       $release.id -ne $p.release_id -or $release.tag_name -cne $p.tag -or $release.draft -or $release.prerelease -or $commit.sha -cne $p.commit){
        throw 'Official repository / release origin does not match the reviewed receipt'
    }
    $asset=@($release.assets|Where-Object name -ceq $p.asset)
    if($asset.Count -ne 1 -or $asset[0].state -cne 'uploaded' -or $asset[0].id -ne $p.asset_id -or $asset[0].size -ne $p.asset_bytes -or $asset[0].digest -cne "sha256:$($p.asset_sha256)"){
        throw 'Published asset does not match the reviewed receipt'
    }
    $pkg=$p.asset; $tag=$p.tag; $pin=$p.asset_sha256; $exactSize=$p.asset_bytes
}else{
    $pkg,$tag,$pin,$exactSize=if($tool -eq 'clip'){
       @('Clip-Preview-Setup-0.9.7-x64.exe','v0.9.7','b133ce508b1912244e7c0c69625ae7b4a63dbfefe08697d6e4f962b5f9885da0',0)
    }else{
       @('Srez-Preview-Setup-0.1.24-x64.exe','v0.1.24','8a5ef1cf576241d120d77398c3921f9d3380ebe02bdf7fbbd137ed3d568e410a',16575131)
    }
}
$file=Join-Path $env:RUNNER_TEMP $pkg
Invoke-WebRequest -Uri "https://github.com/$($p.repo)/releases/download/$tag/$pkg" -OutFile $file -TimeoutSec 120 -MaximumRetryCount 2
if(($exactSize -gt 0 -and (Get-Item -LiteralPath $file).Length -ne $exactSize) -or (Get-FileHash -LiteralPath $file).Hash -ine $pin){throw 'Official installer bytes did not match'}
if(!$Provider.EndsWith('-old')){
  if($tool -eq 'clip') { & "$PSScriptRoot/clip.ps1" -ProviderSetupFile $file -HubSetupFile $setup -ExpectedHubInner $HubBinarySha }
  else { & "$PSScriptRoot/srez.ps1" -Candidate $file -HubSetupFile $setup -ExpectedHubInner $HubBinarySha }
  return
}

# These two official pre-protocol releases keep the old catalogue-only behavior.
function Install([string]$path,[string]$flags){
  $process=Start-Process $path -ArgumentList $flags -PassThru
  try{$null=$process.Handle;if(!$process.WaitForExit(90000) -or $process.ExitCode){throw 'Fixture setup failed'}}finally{$process.Dispose()}
}
Install $file '/silent'
Install $setup '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
$reg='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$hubExe=Join-Path (Get-ItemProperty "$reg\native.Hub_is1").InstallLocation 'Hub.exe'
if((Get-FileHash $hubExe).Hash -ine $HubBinarySha){throw 'Wrong installed Hub executable'}
$old=Get-ItemProperty "$reg\$($p.arp)"
if("v$($old.DisplayVersion)" -cne $tag){throw 'Wrong installed baseline release'}
$app=Join-Path $old.InstallLocation $p.exe
$before=(Get-FileHash $app).Hash
$prefs=Join-Path $env:LOCALAPPDATA 'native/native.hub/catalog.json'
$null=New-Item -ItemType Directory -Force (Split-Path $prefs)
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}' | Set-Content -LiteralPath $prefs -Encoding utf8NoBOM
. "$PSScriptRoot/hub-link-menu.ps1"
$out=(New-Item -ItemType Directory -Force "candidate-hub-$Provider-evidence").FullName
$hub=Open-InstalledHubLink $hubExe $out
try{
    Start-Sleep -Milliseconds 4500
    Invoke-HubLinkMenu $hub $p.component $false '01-older-routing-off'
    Invoke-HubLinkMenu $hub $p.component $true '02-older-routing-on'
    if((Get-FileHash $app).Hash -ne $before -or (Get-Process ([IO.Path]::GetFileNameWithoutExtension($p.exe)) -ErrorAction SilentlyContinue)){
        throw 'Routing unnecessarily updated or started an unsupported owner'
    }
}finally{[void]$hub.Proc.CloseMainWindow()}
