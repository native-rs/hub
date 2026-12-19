param([Parameter(Mandatory)][string]$Group)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_REPOSITORY -cne 'native-rs/hub' -or $env:GITHUB_ACTIONS -cne 'true'){throw 'GitHub-hosted fixture only'}
$selected=$Group.Split(',')
$table=Get-Content -LiteralPath 'scripts/fixtures/removal.json' -Raw | ConvertFrom-Json
foreach($case in $selected){
    $items=@($table|Where-Object case -ceq $case)
    if($items.Count -ne 1){throw "Unknown or duplicate case $case"}
    $a=$items[0]
    if($a.repo -cnotmatch '^(clip|flow|pack|path|run|shell|srez)$' -or
       $a.tag -cnotmatch '^(light-)?v\d+\.\d+\.\d+$' -or
       $a.asset -cnotmatch '^[A-Za-z0-9.-]+\.exe$' -or $a.digest -cnotmatch '^[a-f0-9]{64}$'){
        throw "Expected an exact official fixture, not an arbitrary downloader: $case"
    }
    $p=Join-Path $env:RUNNER_TEMP $a.asset
    Invoke-WebRequest "https://github.com/native-rs/$($a.repo)/releases/download/$($a.tag)/$($a.asset)" -OutFile $p -MaximumRetryCount 2 -TimeoutSec 120
    if((Get-FileHash -LiteralPath $p).Hash -ine $a.digest){throw "Unrecognized published setup for $case"}
    $env:HUB_REMOVAL_FIXTURE=$case
    & "$PWD/verified-tests/hub-removal-tests.exe" real_published_component_removal --ignored --nocapture
    if($LASTEXITCODE){throw "Failed official fixture $case"}
}
