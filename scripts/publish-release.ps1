<#
.SYNOPSIS
    Verifies, builds, packages, and publishes a VeloFM GitHub Release from a clean repo.
.PARAMETER Version
    Target release version (without leading 'v'). Defaults to the version in Cargo.toml.
.PARAMETER DryRun
    Runs all checks, builds, and packages artifacts in a temp staging folder without tagging, pushing, or creating a GitHub release.
.PARAMETER Prerelease
    Marks the GitHub Release as a pre-release (also inferred automatically if Version contains '-').
#>
param(
    [string]$Version = "",
    [switch]$DryRun,
    [switch]$Prerelease
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot

Push-Location $RepoRoot
try {
    $cargoToml = Get-Content -Raw -Path (Join-Path $RepoRoot "Cargo.toml")
    if ($cargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
        throw "Could not parse package version from Cargo.toml"
    }
    $cargoVersion = $Matches[1].Trim()

    if ([string]::IsNullOrWhiteSpace($Version)) {
        $Version = $cargoVersion
    } else {
        $Version = $Version.Trim().TrimStart('v', 'V')
        if ($Version -ne $cargoVersion) {
            throw "Requested -Version '$Version' does not match Cargo.toml version '$cargoVersion'."
        }
    }
    $Tag = "v$Version"

    Write-Host "==> Checking git working tree cleanliness..." -ForegroundColor Cyan
    $dirty = git status --porcelain
    if ($LASTEXITCODE -ne 0) {
        throw "git status failed"
    }
    if (-not [string]::IsNullOrWhiteSpace(($dirty | Out-String))) {
        throw "Working tree is not clean. Commit or stash your changes before publishing a release."
    }

    Write-Host "==> Running cargo clippy..." -ForegroundColor Cyan
    cargo clippy --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed" }

    Write-Host "==> Running cargo test..." -ForegroundColor Cyan
    cargo test
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }

    Write-Host "==> Building release binary..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

    $targetBase = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
        $env:CARGO_TARGET_DIR
    } else {
        Join-Path $RepoRoot "target"
    }
    $builtExe = Join-Path $targetBase "release\velofm.exe"
    if (-not (Test-Path $builtExe)) {
        throw "Built release binary not found at $builtExe"
    }

    $stamp = [guid]::NewGuid().ToString("N").Substring(0, 8)
    $stageRoot = Join-Path ([System.IO.Path]::GetTempPath()) "velofm-release-$Tag-$stamp"
    $zipStage = Join-Path $stageRoot "_zip"
    New-Item -ItemType Directory -Force -Path $stageRoot | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $zipStage "scripts") | Out-Null

    $exeName = "velofm-v$Version-windows-x64.exe"
    $setupName = "VeloFM-Setup-v$Version-windows-x64.exe"
    $zipName = "VeloFM-v$Version-windows-x64.zip"
    $exeOut = Join-Path $stageRoot $exeName
    $setupOut = Join-Path $stageRoot $setupName
    $zipOut = Join-Path $stageRoot $zipName
    $sumsOut = Join-Path $stageRoot "SHA256SUMS.txt"

    Copy-Item -LiteralPath $builtExe -Destination $exeOut -Force
    Copy-Item -LiteralPath $builtExe -Destination $setupOut -Force
    Copy-Item -LiteralPath $builtExe -Destination (Join-Path $zipStage "velofm.exe") -Force
    Copy-Item -LiteralPath (Join-Path $RepoRoot "README.md") -Destination (Join-Path $zipStage "README.md") -Force
    Copy-Item -LiteralPath (Join-Path $RepoRoot "scripts\install-default-explorer.ps1") -Destination (Join-Path $zipStage "scripts\install-default-explorer.ps1") -Force
    Copy-Item -LiteralPath (Join-Path $RepoRoot "scripts\restore-windows-explorer.ps1") -Destination (Join-Path $zipStage "scripts\restore-windows-explorer.ps1") -Force

    Compress-Archive -Path (Join-Path $zipStage "*") -DestinationPath $zipOut -CompressionLevel Optimal
    Remove-Item -LiteralPath $zipStage -Recurse -Force

    $exeHash = (Get-FileHash -LiteralPath $exeOut -Algorithm SHA256).Hash.ToLowerInvariant()
    $setupHash = (Get-FileHash -LiteralPath $setupOut -Algorithm SHA256).Hash.ToLowerInvariant()
    $zipHash = (Get-FileHash -LiteralPath $zipOut -Algorithm SHA256).Hash.ToLowerInvariant()
    $sumsContent = "$exeHash  $exeName`n$setupHash  $setupName`n$zipHash  $zipName`n"
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($sumsOut, $sumsContent, $utf8NoBom)

    Write-Host "==> Staged artifacts in ${stageRoot}:" -ForegroundColor Green
    Get-ChildItem -LiteralPath $stageRoot | Select-Object Name, Length | Format-Table -AutoSize
    Write-Host $sumsContent

    if ($DryRun) {
        Write-Host "[DryRun] Skipping git tag, git push, and gh release create for $Tag." -ForegroundColor Yellow
        return
    }

    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
        throw "GitHub CLI ('gh') is required to publish releases."
    }

    $existingTag = git tag --list $Tag
    if ([string]::IsNullOrWhiteSpace($existingTag)) {
        Write-Host "==> Creating git tag $Tag..." -ForegroundColor Cyan
        git tag -a $Tag -m "VeloFM $Tag"
        if ($LASTEXITCODE -ne 0) { throw "git tag failed" }
    } else {
        Write-Host "==> Using existing git tag $Tag..." -ForegroundColor Yellow
    }

    Write-Host "==> Pushing main and $Tag to origin..." -ForegroundColor Cyan
    git push origin main
    if ($LASTEXITCODE -ne 0) { throw "git push origin main failed" }
    git push origin $Tag
    if ($LASTEXITCODE -ne 0) { throw "git push origin $Tag failed" }

    $isPre = $Prerelease -or ($Version -match '-')
    $releaseExists = $false
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $null = gh release view $Tag 2>$null
        $releaseExists = ($LASTEXITCODE -eq 0)
    }
    finally {
        $ErrorActionPreference = $prevEap
    }
    if ($releaseExists) {
        Write-Host "==> Updating existing GitHub release $Tag..." -ForegroundColor Cyan
        gh release upload $Tag $exeOut $setupOut $zipOut $sumsOut --clobber
        if ($LASTEXITCODE -ne 0) { throw "gh release upload failed" }
    } else {
        Write-Host "==> Creating GitHub release $Tag..." -ForegroundColor Cyan
        $ghArgs = @("release", "create", $Tag, $exeOut, $setupOut, $zipOut, $sumsOut, "--title", "VeloFM $Tag", "--generate-notes")
        if ($isPre) {
            $ghArgs += "--prerelease"
        }
        & gh @ghArgs
        if ($LASTEXITCODE -ne 0) { throw "gh release create failed" }
    }

    Write-Host "==> Release $Tag published successfully!" -ForegroundColor Green
}
finally {
    Pop-Location
}
