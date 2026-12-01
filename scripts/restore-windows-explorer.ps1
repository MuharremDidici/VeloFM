# Restores Windows default File Explorer cleanly by removing HKCU VeloFM overrides.
$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$Exe = Join-Path $RepoRoot "target\release\velofm.exe"
$LocalExe = Join-Path $env:LOCALAPPDATA "VeloFM\velofm.exe"

if (Test-Path $LocalExe) {
    & $LocalExe --uninstall-default
    & $LocalExe --uninstall-context-menu
} elseif (Test-Path $Exe) {
    & $Exe --uninstall-default
    & $Exe --uninstall-context-menu
} else {
    # Fallback direct HKCU cleanup if binaries were already deleted
    Remove-Item -Path "HKCU:\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path "HKCU:\Software\Classes\Folder\shell\open" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path "HKCU:\Software\Classes\Directory\shell\open" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path "HKCU:\Software\Classes\Directory\shell\VeloFM" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path "HKCU:\Software\Classes\Directory\Background\shell\VeloFM" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path "HKCU:\Software\Classes\Drive\shell\VeloFM" -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "Windows default File Explorer has been restored." -ForegroundColor Green
