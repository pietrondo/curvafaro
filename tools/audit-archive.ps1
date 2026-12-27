# Controlla un archivio di release: ogni file deve essere nell'elenco
# esplicito RELEASE-ALLOWLIST.txt e nessuno deve essere un dump, un asset o
# codice generato dal gioco. Esce con 1 se qualcosa non va.
param([Parameter(Mandatory = $true)][string]$Archive, [switch]$AllowBootstrap)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$allow = @{}
Get-Content (Join-Path $root 'RELEASE-ALLOWLIST.txt') | ForEach-Object {
    $line = $_.Trim()
    if ($line -and -not $line.StartsWith('#')) {
        $allow[$line.Replace('\', '/')] = $true
    }
}

$forbiddenExt = @('nrg','gdi','cdi','chd','iso','bin','dat','raw','elf','gdr','cue','mdf','mds','7z','rar','zip')
function Test-Forbidden([string]$n) {
    $lower = $n.ToLowerInvariant()
    $name = ($lower -split '/')[-1]
    if ($name -eq 'dc_boot.bin' -or $name -eq 'dc_flash.bin') { return 'BIOS o flash' }
    $ext = $name.Split('.')[-1]
    if ($forbiddenExt -contains $ext) { return 'dump o archivio' }
    if ($lower.StartsWith('src/gen/part_') -or $lower -eq 'src/gen/generated.rs' -or
        $lower -eq 'src/gen/stamp.txt' -or $lower.Contains('godot-remake')) { return 'codice generato dal gioco' }
    return $null
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $Archive))
$bad = 0
try {
    foreach ($entry in $zip.Entries) {
        if ($entry.FullName.EndsWith('/')) { continue }
        $name = $entry.FullName.Replace('\', '/')
        if ($AllowBootstrap -and ($name -ceq 'segagt.exe' -or $name -ceq 'diag.exe' -or $name -ceq 'curvafaro-launcher.exe')) { continue }
        $why = Test-Forbidden $name
        if ($why) {
            Write-Host "VIETATO ($why): $name"
            $bad++
            continue
        }
        $base = ($name -split '/', 2)[-1]
        if (-not ($allow.ContainsKey($name) -or $allow.ContainsKey($base))) {
            Write-Host "NON AMMESSO: $name"
            $bad++
        }
    }
} finally {
    $zip.Dispose()
}

if ($bad -gt 0) {
    Write-Host "PUBBLICAZIONE BLOCCATA: $bad file non ammessi nell'archivio."
    exit 1
}
Write-Host "Archivio consentito: nessun dump, asset o modulo generato."
