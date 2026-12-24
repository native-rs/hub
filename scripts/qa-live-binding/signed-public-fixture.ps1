# Test-only public receipts for the currently reviewed signed packages. The Hub
# runtime never reads this file. We independently pin package/manifest/bundle
# bytes from the real published releases before any fixture EXE is executed.
function Get-VerifiedSignedFixture([ValidateSet('clip','srez')][string]$Tool,[string]$Tag,[ValidateSet('native','msi','exe')][string]$Family='native'){
    if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
       $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_ACTIONS -cne 'true'){throw 'Disposable hosted Windows only'}
    foreach($name in 'GH_TOKEN','GITHUB_TOKEN','NATIVE_GITHUB_TOKEN'){
        if([Environment]::GetEnvironmentVariable($name)){throw 'Only anonymous public release metadata'}
    }
    $id="native.$Tool"
    $table=Get-Content assets/runtime-binding.v1.json -Raw|ConvertFrom-Json
    if(@($table.rows|Where-Object {$_.component -ceq $id -and $_.tag -ceq $Tag}).Count){
        throw 'Signed-path fixture is not dynamic if its version appears in static authority'
    }
    $fixture=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'public-signed-proofs.json')|ConvertFrom-Json -AsHashtable
    $p=$fixture[$id]
    $repo="native-rs/$Tool"
    if(!$p -or $p.tag -cne $Tag -or $p.repo -cne $repo){throw 'Missing exact independently checked signed public receipt'}
    $release=Invoke-RestMethod "https://api.github.com/repos/$repo/releases/tags/$Tag" -TimeoutSec 35
    if($release.tag_name -cne $Tag -or $release.target_commitish -cne $p.commit -or
       $release.id -ne $p.release_id -or $release.draft -or $release.prerelease -or !$release.published_at){
        throw 'Public signed release does not match the reviewed final publication'
    }
    $ref=Invoke-RestMethod "https://api.github.com/repos/$repo/git/ref/tags/$Tag" -TimeoutSec 35
    if($ref.ref -cne "refs/tags/$Tag" -or $ref.object.type -cne 'commit' -or $ref.object.sha -cne $p.commit){
        throw 'Exact public tag reference changed or is not a lightweight commit tag'
    }
    function Fetch-Exact([string]$Name,$Expected){
        $asset=@($release.assets|Where-Object name -ceq $Name)
        $url="https://github.com/$repo/releases/download/$Tag/$Name"
        if($asset.Count -ne 1 -or $asset[0].id -ne $Expected.id -or $asset[0].size -ne $Expected.bytes -or
           $asset[0].digest -cne "sha256:$($Expected.sha)" -or $asset[0].state -cne 'uploaded' -or $asset[0].browser_download_url -cne $url){
            throw "Published file changed: $Name"
        }
        $file=Join-Path $env:RUNNER_TEMP $Name
        Invoke-WebRequest $url -OutFile $file -TimeoutSec 120 -MaximumRetryCount 2
        if((Get-Item -LiteralPath $file).Length -ne $Expected.bytes -or (Get-FileHash -LiteralPath $file).Hash -ine $Expected.sha){
            throw "Anonymous downloaded bytes do not match exact public receipt: $Name"
        }
        return $file
    }
    $manifest=Fetch-Exact 'native.binding-release.v1.json' $p.manifest
    $bundle=Fetch-Exact 'native.binding-release.v1.sigstore.json' $p.bundle
    $m=Get-Content -Raw -LiteralPath $manifest|ConvertFrom-Json
    $q=$m.proof
    if($m.schema -cne 'native.binding-release.v1' -or $q.tag -cne $Tag -or $q.component -cne $id -or
       $q.repo -cne $repo -or $q.repo_id -ne $p.repo_id -or $q.release_id -ne $p.release_id -or $q.commit -cne $p.commit -or
       $q.family -cne 'native-setup' -or $q.asset -cne $p.setup.name -or $q.asset_id -ne $p.setup.id -or
       $q.asset_sha256 -cne $p.setup.sha -or $q.asset_bytes -ne $p.setup.bytes -or
       $q.exe_sha256 -cne $p.exe.sha -or $q.exe_bytes -ne $p.exe.bytes -or $q.attestation_attempt -le 0 -or
       $q.stage_job -ne $p.stage.job -or $q.stage_artifact -ne $p.stage.artifact -or
       $q.stage_sha256 -cne $p.stage.sha -or $q.stage_receipt_sha256 -cne $p.stage.receipt_sha -or
       $q.stage_job -eq $q.attestation_job -or $q.stage_artifact -eq $q.attestation_artifact){
        throw 'Actual signed manifest does not describe the independently checked package/evidence'
    }
    if($Family -ceq 'native'){
        $asset=Fetch-Exact $p.setup.name $p.setup
        return @{manifest=$manifest;bundle=$bundle;setup=$asset}
    }
    # The SAME signed release also distributes MSI and ordinary wizard
    # installers. Independently exact-pinned ordinary assets must remain
    # link-only; the verified native manifest cannot attest their PE/ARP.
    if($Tool -cne 'srez' -or !$p.ordinary -or !$p.ordinary[$Family]){throw 'Missing independent ordinary signed-release family receipt'}
    $ordinary=$p.ordinary[$Family]
    if($ordinary.setup.id -eq $p.setup.id -or
       $ordinary.arp -notmatch '^\{[0-9A-Fa-f-]{36}\}$'){throw 'Ordinary family identity must be distinct'}
    $asset=Fetch-Exact $ordinary.setup.name $ordinary.setup
    return @{manifest=$manifest;bundle=$bundle;setup=$asset;ordinary=$ordinary}
}
