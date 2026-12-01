# Installs VeloFM to %LOCALAPPDATA%\VeloFM\velofm.exe and registers it as the
# per-user (HKCU) default Windows File Explorer (Win+E, folders, drives, context menu).
$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$Exe = Join-Path $RepoRoot "target\release\velofm.exe"

if (-not (Test-Path $Exe)) {
    Write-Host "Release binary not found; building VeloFM..." -ForegroundColor Cyan
    Push-Location $RepoRoot
    cargo build --release
    Pop-Location
}

Write-Host "Installing VeloFM as default Windows File Manager..." -ForegroundColor Cyan
& $Exe --install-default
if ($LASTEXITCODE -ne 0) {
    throw "Installation failed with exit code $LASTEXITCODE"
}

Write-Host "Current integration status:" -ForegroundColor Green
& $Exe --status-default
