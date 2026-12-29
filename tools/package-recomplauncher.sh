#!/bin/sh
# Linux x86-64 RecompLauncher development bundle (portable tar.gz).
# Mirrors tools/package-recomplauncher.ps1 from a clean source checkout.
set -eu
out=${1:?usage: package-recomplauncher.sh <out.tar.gz>}
root=$(cd "$(dirname "$0")/.." && pwd)
if [ -d "$root/src/gen" ]; then
    echo "Package from a clean source checkout without an AOT module." >&2
    exit 1
fi
case "$out" in
    /*) out_path="$out" ;;
    *)  out_path="$(pwd)/$out" ;;
esac
if [ -e "$out_path" ]; then
    echo "Choose a new archive path." >&2
    exit 1
fi

stage=$(mktemp -d "${TMPDIR:-/tmp}/segagt-portable-XXXXXX")
trap 'rm -rf "$stage"' EXIT
payload="$stage/payload"
target="$stage/target"
mkdir -p "$payload"

CARGO_TARGET_DIR="$target" cargo build \
    --manifest-path "$root/crates/curvafaro-launcher/Cargo.toml" \
    --release --locked

while IFS= read -r rel; do
    rel=$(printf '%s' "$rel" | tr -d '\r')
    case "$rel" in
        ""|\#*|src/gen/*|*..*) continue ;;
    esac
    case "$rel" in
        src/*.rs|Cargo.toml|Cargo.lock|build.rs|functions.extra|README.md|LICENSE|NOTICE|CREDITS.md|RELEASE-ALLOWLIST.txt|recomplauncher.json|assets/branding/curvafaro.png)
            mkdir -p "$payload/$(dirname "$rel")"
            cp "$root/$rel" "$payload/$rel"
            ;;
    esac
done < "$root/RELEASE-ALLOWLIST.txt"

cp "$target/release/curvafaro-launcher" "$payload/curvafaro-launcher"
chmod +x "$payload/curvafaro-launcher"

mkdir -p "$(dirname "$out_path")"
tar -czf "$out_path" -C "$payload" .
sh "$root/tools/audit-archive.sh" --allow-bootstrap "$out_path"
printf '%s\n' "$out_path"
