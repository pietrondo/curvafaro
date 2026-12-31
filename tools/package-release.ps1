# Compatibility wrapper: release packaging now uses the launcher bundle.
param([string]$Version = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Version) {
    $Version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
}
$out = Join-Path $root "dist/curvafaro-$Version-windows-x64.zip"
& (Join-Path $PSScriptRoot 'package-recomplauncher.ps1') -Out $out
if ($LASTEXITCODE -ne 0) { throw 'Packaging failed.' }
Write-Output $out
