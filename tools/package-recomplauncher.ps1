# Windows RecompLauncher development bundle, never a playable release.
param([Parameter(Mandatory = $true)][string]$Out)
$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'Only the Windows preview has a window backend.'
}
$root = Split-Path -Parent $PSScriptRoot
if (Test-Path -LiteralPath (Join-Path $root 'src/gen')) {
    throw 'Package from a clean source checkout without an AOT module.'
}
$outPath = [IO.Path]::GetFullPath($Out)
if (Test-Path -LiteralPath $outPath) { throw 'Choose a new ZIP path.' }
$stage = Join-Path ([IO.Path]::GetTempPath()) ('segagt-portable-' + [guid]::NewGuid())
$payload = Join-Path $stage 'payload'
$target = Join-Path $stage 'target'
New-Item -ItemType Directory -Path $payload | Out-Null
$env:CARGO_TARGET_DIR = $target
& cargo build --manifest-path (Join-Path $root 'Cargo.toml') --release --locked --offline
if ($LASTEXITCODE -ne 0) { throw 'The clean bootstrap build failed.' }
& cargo build --manifest-path (Join-Path $root 'crates/curvafaro-launcher/Cargo.toml') --release --locked
if ($LASTEXITCODE -ne 0) { throw 'The launcher GUI build failed.' }
$allow = Get-Content -LiteralPath (Join-Path $root 'RELEASE-ALLOWLIST.txt')
foreach ($rel in $allow) {
    if ($rel -notmatch '^(src/[A-Za-z0-9_/.]+\.rs|Cargo\.toml|Cargo\.lock|build\.rs|functions\.extra|README\.md|LICENSE|NOTICE|CREDITS\.md|RELEASE-ALLOWLIST\.txt|recomplauncher\.json|assets/branding/curvafaro\.png)$' -or
        $rel -match '^src/gen/|\.\.') {
        continue
    }
    $src = Join-Path $root $rel
    $dst = Join-Path $payload $rel
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
    Copy-Item -LiteralPath $src -Destination $dst
}
Copy-Item -LiteralPath (Join-Path $target 'release/segagt.exe') -Destination $payload
if (Test-Path -LiteralPath (Join-Path $target 'release/diag.exe')) {
    Copy-Item -LiteralPath (Join-Path $target 'release/diag.exe') -Destination $payload
}
Copy-Item -LiteralPath (Join-Path $target 'release/curvafaro-launcher.exe') -Destination $payload
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $outPath) | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($payload, $outPath)
& (Join-Path $PSScriptRoot 'audit-archive.ps1') -Archive $outPath -AllowBootstrap
if ($LASTEXITCODE -ne 0) { throw 'The ZIP did not pass its file audit.' }
Write-Output $outPath
