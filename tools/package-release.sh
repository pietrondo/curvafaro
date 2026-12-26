#!/bin/sh
# Linux x64: tarball della cartella portatile e, se appimagetool c'e', AppImage
# dello stesso AppDir. `recomplauncher.json` sta nella radice dell'AppDir, il
# programma in usr/bin, e tutto gira scompattato: nessun APPIMAGE, nessun mount.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
version=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)}
cargo build --release

stage="dist/recomp-gt-$version-Linux-x64"
rm -rf "$stage"
mkdir -p "$stage/usr/bin"
cp target/release/segagt "$stage/usr/bin/segagt"
cp recomplauncher.json README.md LICENSE NOTICE CREDITS.md "$stage/"
cp tools/segagt.desktop "$stage/segagt.desktop"
cp tools/icon.png "$stage/segagt.png"

cat > "$stage/AppRun" <<'EOF'
#!/bin/sh
exec "$(dirname "$0")/usr/bin/segagt" "$@"
EOF
chmod +x "$stage/AppRun" "$stage/usr/bin/segagt"

tar -czf "$stage.tar.gz" -C dist "recomp-gt-$version-Linux-x64"
echo "Linux package: $stage.tar.gz"

if command -v appimagetool >/dev/null 2>&1; then
    ARCH=x86_64 appimagetool --no-appstream "$stage" "$stage.AppImage"
    echo "AppImage: $stage.AppImage"
else
    echo "appimagetool not found: AppImage not built (the tarball is complete)"
fi
