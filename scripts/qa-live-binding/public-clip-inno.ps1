# Regression for the ordinary installer of the SAME version as a reviewed native owner.
# This is a negative test: an official package / PE alone must never authorise live ACK.
param([Parameter(Mandatory)][string]$HubSetupFile,
      [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedHubInner,
      [Parameter(Mandatory)][ValidatePattern('^v\d+\.\d+\.\d+$')][string]$ReviewedTag)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_ACTIONS -cne 'true'){throw 'Only permitted on the isolated hosted runner'}
foreach($token in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN'){if([Environment]::GetEnvironmentVariable($token)){throw 'No credential should be present when executing official packages'}}
$rows=@((Get-Content assets/runtime-binding.v1.json -Raw|ConvertFrom-Json).rows | Where-Object { $_.component -ceq 'native.clip' -and $_.tag -ceq $ReviewedTag })
$neg=@((Get-Content "$PSScriptRoot/clip-inno-receipts.json" -Raw|ConvertFrom-Json) | Where-Object tag -ceq $ReviewedTag)
if($rows.Count -ne 1 -or $neg.Count -ne 1){throw 'Require an exact reviewed current native owner and a separate ordinary package'}
$p=$rows[0];$other=$neg[0];$v=$ReviewedTag.Substring(1);$name="Clip-Setup-$v.exe"
$repo=Invoke-RestMethod 'https://api.github.com/repos/native-rs/clip' -TimeoutSec 30
$release=Invoke-RestMethod "https://api.github.com/repos/native-rs/clip/releases/tags/$ReviewedTag" -TimeoutSec 30
$commit=Invoke-RestMethod "https://api.github.com/repos/native-rs/clip/commits/$ReviewedTag" -TimeoutSec 30
$url="https://github.com/native-rs/clip/releases/download/$ReviewedTag/$name"
$a=@($release.assets|Where-Object name -ceq $name)
if($p.repo -cne 'native-rs/clip' -or $repo.id -ne $p.repo_id -or $repo.full_name -cne $p.repo -or
   $release.draft -or $release.prerelease -or $release.tag_name -cne $ReviewedTag -or $release.id -ne $p.release_id -or
   $commit.sha -cne $p.commit -or $a.Count -ne 1 -or $a[0].state -cne 'uploaded' -or $a[0].id -ne $other.asset_id -or
   $a[0].id -eq $p.asset_id -or $a[0].size -ne $other.asset_bytes -or $a[0].digest -cne "sha256:$($other.asset_sha256)" -or
   $a[0].browser_download_url -cne $url){throw 'Ordinary published installer does not match the reviewed release'}
$pkg=Join-Path $env:RUNNER_TEMP $name
Invoke-WebRequest -Uri $url -OutFile $pkg -TimeoutSec 120 -MaximumRetryCount 2
if((Get-Item $pkg).Length -ne $other.asset_bytes -or (Get-FileHash $pkg).Hash -ine $other.asset_sha256){throw 'Ordinary package bytes changed'}
function Install-Quiet([string]$path){
  $pr=Start-Process $path -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru
  try{$null=$pr.Handle;if(!$pr.WaitForExit(90000) -or $pr.ExitCode){throw 'Official installer failed'}}finally{$pr.Dispose()}
}
$arp='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$root=[IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA 'Programs/Buffer'))
$exe=Join-Path $root 'Buffer.exe'
if((Test-Path $root) -or (Test-Path "$arp\Buffer.Clipboard_is1") -or (Test-Path "$arp\native.Clip.Preview_is1")){throw 'Not a clean consumer runner'}
Install-Quiet $pkg
$row=Get-ItemProperty "$arp\Buffer.Clipboard_is1"
$marker=Join-Path $env:LOCALAPPDATA 'native/components/native.clip.path'
if($row.DisplayVersion -cne $v -or $row.Publisher -cne 'native.' -or $row.InstallLocation.TrimEnd('\') -ine $root -or
   !(Test-Path $exe -PathType Leaf) -or (Test-Path "$arp\native.Clip.Preview_is1") -or
   [IO.File]::ReadAllText($marker).TrimEnd() -ine $exe){throw 'Wrong parent installation, family, version or path'}
$before=(Get-FileHash $exe).Hash
if($other.exe_sha256 -and ($before -ine $other.exe_sha256 -or (Get-Item $exe).Length -ne $other.exe_bytes)){throw "Ordinary Clip did not install its independently witnessed PE"}
Install-Quiet $HubSetupFile
$hubExe=Join-Path (Get-ItemProperty "$arp\native.Hub_is1").InstallLocation 'Hub.exe'
if((Get-FileHash $hubExe).Hash -ine $ExpectedHubInner){throw 'Wrong candidate Hub'}
$prefs=Join-Path $env:LOCALAPPDATA 'native/native.hub/catalog.json'
$null=New-Item -ItemType Directory -Force (Split-Path $prefs)
'{"automatic":false,"alphabetical":false,"list":true,"theme":"light"}'|Set-Content -LiteralPath $prefs -Encoding utf8NoBOM
. "$PSScriptRoot/hub-link-menu.ps1"
$out=(New-Item -ItemType Directory -Force candidate-hub-clip-inno-evidence).FullName
$hub=Open-InstalledHubLink $hubExe $out
try{
  Start-Sleep -Milliseconds 4500
  Invoke-HubLinkMenu $hub 'native.clip' $false '01-older-routing-off'
  Invoke-HubLinkMenu $hub 'native.clip' $true '02-older-routing-on'
  if((Get-FileHash $exe).Hash -cne $before -or (Test-Path "$arp\native.Clip.Preview_is1") -or (Get-Process Buffer -ErrorAction SilentlyContinue)){throw 'Hub changed or started an unreviewed installation'}
  @{tag=$ReviewedTag;family='inno';arp='Buffer.Clipboard_is1';setupSha256=$other.asset_sha256;installedSha256=$before;bytes=(Get-Item $exe).Length}|ConvertTo-Json|Set-Content "$out/clip-inno.json"
}finally{[void]$hub.Proc.CloseMainWindow()}
