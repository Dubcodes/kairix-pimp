# Exercise the actual inline steps. A retry checks out the old release tag,
# so these steps cannot rely on helper files added after that release.
$ErrorActionPreference = 'Stop'
$workflow = Get-Content .github/workflows/signed-beta-update.yml -Raw
$root = New-Item -ItemType Directory -Path ".test-tmp/signed-assets-$([guid]::NewGuid())"

function Invoke-AssetStep($title) {
    $step = ($workflow.Split("      - name: $title")[1] -split '      - name: ')[0]
    $code = ($step -split 'run: \|')[1].Replace('${{ steps.identity.outputs.version }}', $version).
        Replace('${{ steps.identity.outputs.channel_target }}', 'development-channel').
        Replace('${{ steps.identity.outputs.classification }}', 'Development').
        Replace('${{ steps.identity.outputs.pub_date }}', '2026-12-14T00:00:00Z').
        Replace('cargo run ', 'Invoke-FixtureVerifier run ').
        Replace('gh release ', 'Invoke-FixtureRelease release ')
    $LASTEXITCODE = 0
    & ([scriptblock]::Create($code))
}

# Stub only the external signature verifier and GitHub. All file operations,
# checksums, filename selection and manifest construction run locally.
function Invoke-FixtureVerifier {
    if ($args -notcontains 'verify_update') { throw 'Unexpected native command' }
    if ((Get-Content -LiteralPath $args[-3] -Raw).Trim() -ne 'fixture-signature') { throw 'Invalid fixture signature' }
}

function Invoke-FixtureRelease {
    switch ($args[1]) {
        'view' {
            $assets = @(Get-ChildItem remote -File | ForEach-Object { @{ name = $_.Name; size = $_.Length } })
            ConvertTo-Json -InputObject @{ assets = $assets }
        }
        'upload' {
            if ($scenario -ne 'new') { throw 'Retry attempted to upload' }
            Copy-Item -LiteralPath $args[3..5] -Destination remote
        }
        'download' {
            for ($i = 3; $i -lt $args.Count - 2; $i += 2) {
                Copy-Item -LiteralPath (Join-Path remote $args[$i + 1]) -Destination $args[-1]
            }
        }
        default { throw 'Unexpected GitHub command' }
    }
}

function Test-AssetScenario($scenario, $version, $expectedError) {
    Push-Location (New-Item -ItemType Directory -Path (Join-Path $root $scenario))
    try {
        $env:RELEASE_TAG = "v$version"
        $env:GITHUB_ENV = "$PWD/runner-env"
        $env:PIMP_UPDATER_PUBLIC_KEY = 'fixture'
        $bundle = 'src-tauri/target/release/bundle'
        $build = "Kairix PIMP_${version}_x64-setup.nsis.zip"
        $name = $build.Replace(' ', '.')
        New-Item -ItemType Directory -Path "$bundle/nsis", 'remote', 'docs' | Out-Null
        Set-Content docs/BETA_RELEASE_NOTES.md 'fixture'
        Set-Content "$bundle/nsis/$build" 'new bytes'
        Set-Content "$bundle/nsis/$build.sig" 'fixture-signature'
        if ($scenario -ne 'new') {
            Set-Content "remote/$name" 'published bytes'
            Set-Content "remote/$name.sig" 'fixture-signature'
            $hash = (Get-FileHash "remote/$name").Hash.ToLowerInvariant()
            $label = if ($scenario -like 'legacy*') { $build } else { $name }
            if ($scenario -ne 'partial') { Set-Content remote/UPDATER-SHA256SUMS.txt "$hash  $label" }
            if ($scenario -eq 'changed') { Set-Content "remote/$name" 'changed bytes' }
            if ($scenario -eq 'invalidSignature') { Set-Content "remote/$name.sig" 'invalid' }
            if ($scenario -eq 'extra') { Set-Content remote/extra.nsis.zip 'other' }
        }
        try {
            Invoke-AssetStep 'Resolve immutable versioned signed assets'
            $env:PIMP_SIGNED_ARTIFACT = (Get-Content $env:GITHUB_ENV).Split('=', 2)[1]
            Invoke-AssetStep 'Verify signature and construct manifest'
            if ($scenario -eq 'readback') { Set-Content "remote/$name.sig" 'substitution' }
            Invoke-AssetStep 'Verify published signed payload before channel promotion'
        } catch {
            if ($expectedError -and $_.Exception.Message.Contains($expectedError)) { return }
            throw
        }
        if ($expectedError) { throw "$scenario should have stopped" }
        $manifest = Get-Content "$bundle/latest.json" -Raw | ConvertFrom-Json
        $url = "https://github.com/Dubcodes/kairix-pimp/releases/download/v$version/$name"
        if ($manifest.platforms.'development-channel'.url -cne $url -or $manifest.size -ne (Get-Item "remote/$name").Length) {
            throw 'Manifest does not identify the published file'
        }
        if ($scenario -eq 'new' -and !(Get-Content remote/UPDATER-SHA256SUMS.txt).EndsWith("  $name")) {
            throw 'Wrong checksum filename'
        }
    } finally {
        Pop-Location
    }
}

Test-AssetScenario new 0.6.2
Test-AssetScenario retry 0.6.2
Test-AssetScenario legacy 0.6.1
Test-AssetScenario legacyWrongVersion 0.6.2 'Existing updater checksum'
Test-AssetScenario partial 0.6.1 'Incomplete or ambiguous'
Test-AssetScenario extra 0.6.1 'Incomplete or ambiguous'
Test-AssetScenario changed 0.6.1 'Existing updater checksum'
Test-AssetScenario invalidSignature 0.6.1 'Invalid fixture signature'
Test-AssetScenario readback 0.6.1 'Published updater assets differ'
Write-Output 'Signed asset workflow fixtures passed.'
