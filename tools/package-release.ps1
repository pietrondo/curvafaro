# Impacchetta la build Windows x64 come la vuole RecompLauncher: una cartella
# portatile, un solo programma, `recomplauncher.json` in cima. Nessun MSI,
# nessun setup.exe, nessun file del gioco.
param([string]$Version = '')

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if (-not $Version) {
        $Version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
    }
    cargo build --release

    $stage = Join-Path $root "dist/recomp-gt-$Version-Windows-x64"
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null
    Copy-Item 'target/release/segagt.exe', 'recomplauncher.json', 'README.md', 'LICENSE', 'NOTICE', 'CREDITS.md' -Destination $stage

    $forbidden = Get-ChildItem $stage -Recurse -File | Where-Object {
        $_.Extension -match '^\.(nrg|gdi|cdi|chd|iso|bin|dat|elf|gdr|cue|mdf|mds)$'
    }
    if ($forbidden) {
        throw "Game data or a dump ended up in the package: $($forbidden.Name -join ', ')"
    }

    $zip = "$stage.zip"
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path $stage -DestinationPath $zip
    Write-Output "Windows package: $zip"
} finally {
    Pop-Location
}
