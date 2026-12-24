$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$exe = (Get-Command betterleaks -ErrorAction SilentlyContinue).Source
if (-not $exe) {
    $gopath = go env GOPATH
    $exe = Join-Path $gopath "bin\betterleaks.exe"
}
if (-not (Test-Path $exe)) {
    throw "betterleaks not found. Install it with: go install github.com/betterleaks/betterleaks/v2@latest"
}

& $exe fs $root --config (Join-Path $root ".betterleaks.toml") --redact --no-banner
exit $LASTEXITCODE
