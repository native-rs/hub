
$ErrorActionPreference='Stop'
if($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_REF -cne 'refs/heads/qa/public-hub-srez-0126-verification'){throw 'Only permitted on the isolated hosted runner'}
foreach($token in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN'){if([Environment]::GetEnvironmentVariable($token)){throw 'Must verify the public release without credentials'}}
$table=Get-Content assets/runtime-binding.v1.json -Raw | ConvertFrom-Json
$old=@($table.rows|Where-Object {$_.component -ceq 'native.srez' -and $_.tag -ceq 'v0.1.25'})
$new=@($table.rows|Where-Object {$_.component -ceq 'native.srez' -and $_.tag -ceq 'v0.1.26'})
if($old.Count -ne 1 -or $new.Count -ne 1){throw 'Missing reviewed release provenance'}
$old=$old[0];$new=$new[0]
if($old.release_id -ne 488984907 -or $old.asset_id -ne 905470740 -or $old.asset_sha256 -cne '22c6bd08f4126dc5ebfb48a1509062ca7e8a325c345c0640dd0ac59f24b4f672' -or
   $new.release_id -ne 490083387 -or $new.asset_id -ne 910976015 -or $new.asset_sha256 -cne '0c13849d57fc374f4abb91d6716a009c241fb4003eea8e1f3bb312b12c4d5ace'){throw 'Wrong immutable Srez release target'}

$repo=Invoke-RestMethod 'https://api.github.com/repos/native-rs/srez' -TimeoutSec 30
if($repo.id -ne $new.repo_id -or $repo.full_name -cne 'native-rs/srez'){throw 'Wrong Srez repository'}
$latest=Invoke-RestMethod 'https://api.github.com/repos/native-rs/srez/releases/latest' -TimeoutSec 30
if($latest.id -ne $new.release_id -or $latest.tag_name -cne $new.tag){throw 'Staged or stale public Latest, not a genuine update test'}

function Pick($r,[string]$name) {
 $result=@($r.assets|Where-Object {$_.name -cin $name,"$name.sha256"}|Select-Object id,name,size,digest,state,browser_download_url)
 if($result.Count -ne 2){throw 'Unexpected public official installer and sidecar'}
 $result
}
function SrezFacts($p){
 $r=Invoke-RestMethod "https://api.github.com/repos/native-rs/srez/releases/tags/$($p.tag)" -TimeoutSec 30
 $commit=Invoke-RestMethod "https://api.github.com/repos/native-rs/srez/commits/$($p.tag)" -TimeoutSec 30
 if($r.id -ne $p.release_id -or $r.tag_name -cne $p.tag -or $r.draft -or $r.prerelease -or $commit.sha -cne $p.commit){throw 'Unexpected public Srez source'}
 return @{id=$r.id;tag_name=$r.tag_name;commit=$commit.sha;assets=@(Pick $r $p.asset)}
}
$hrel=Invoke-RestMethod 'https://api.github.com/repos/native-rs/hub/releases/latest' -TimeoutSec 30
if($hrel.id -ne 490148620 -or $hrel.tag_name -cne 'v0.6.14' -or $hrel.draft -or $hrel.prerelease -or $hrel.target_commitish -cne '2bb65d77b4a263356e3af1228b842482e7f99aac'){throw 'Not exact current public Hub'}
@{srez_latest=$latest.id;srez=@{'0.1.25'=(SrezFacts $old);'0.1.26'=(SrezFacts $new)};hub_release=$hrel.id;
  hub=@{id=$hrel.id;tag_name=$hrel.tag_name;target_commitish=$hrel.target_commitish;prerelease=$hrel.prerelease;draft=$hrel.draft;assets=@(Pick $hrel 'Hub-Setup-0.6.14-x64.exe')}} | ConvertTo-Json -Depth 6 | Set-Content public-receipt.json
