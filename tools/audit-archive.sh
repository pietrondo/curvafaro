#!/bin/sh
# Controlla un archivio di release contro RELEASE-ALLOWLIST.txt.
# Uso: tools/audit-archive.sh [--allow-bootstrap] <archivio.zip|tar.gz|tgz>
set -eu
allow_bootstrap=0
if [ "${1:-}" = "--allow-bootstrap" ]; then
  allow_bootstrap=1
  shift
fi
archive=${1:?uso: audit-archive.sh [--allow-bootstrap] <archivio>}
root=$(cd "$(dirname "$0")/.." && pwd)
allow=$(mktemp)
list=$(mktemp)
trap 'rm -f "$allow" "$list"' EXIT

grep -v '^[[:space:]]*#' "$root/RELEASE-ALLOWLIST.txt" | grep -v '^[[:space:]]*$' | tr -d '\r' | sed 's|\\|/|g' | sort -u > "$allow"
if [ "$allow_bootstrap" -eq 1 ]; then
  printf 'curvafaro-launcher\ncurvafaro-launcher.exe\n' >> "$allow"
fi

case "$archive" in
  *.zip) unzip -Z1 "$archive" > "$list" ;;
  *)     tar -tf "$archive" | sed 's|^\./||' > "$list" ;;
esac

bad=0
while IFS= read -r n; do
  [ -n "$n" ] || continue
  case "$n" in */) continue ;; esac
  n=$(printf '%s' "$n" | sed 's|\\|/|g')
  lower=$(printf '%s' "$n" | tr '[:upper:]' '[:lower:]')
  case "$lower" in
    *.nrg|*.gdi|*.cdi|*.chd|*.iso|*.bin|*.dat|*.raw|*.elf|*.gdr|*.cue|*.mdf|*.mds|*.7z|*.rar|*.zip|*dc_boot.bin|*dc_flash.bin)
      echo "VIETATO (dump/BIOS): $n"; bad=1; continue ;;
  esac
  case "$lower" in
    src/gen/part_*|src/gen/generated.rs|src/gen/stamp.txt|*godot-remake*)
      echo "VIETATO (codice generato): $n"; bad=1; continue ;;
  esac
  base=${n#*/}
  if grep -qxF "$n" "$allow" || grep -qxF "$base" "$allow"; then
    :
  else
    echo "NON AMMESSO: $n"; bad=1
  fi
done < "$list"

if [ "$bad" -ne 0 ]; then
  echo "PUBBLICAZIONE BLOCCATA: file non ammessi nell'archivio."
  exit 1
fi
echo "Archivio consentito: nessun dump, asset o modulo generato."
