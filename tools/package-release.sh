#!/bin/sh
# Compatibility wrapper: release packaging now uses the launcher bundle.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
version=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)}
out="dist/curvafaro-${version}-linux-x86_64.tar.gz"
sh tools/package-recomplauncher.sh "$out"
printf '%s\n' "$out"
