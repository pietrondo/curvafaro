"""Validate the development Easy Setup profile and optional ZIP or tar.gz archive."""
import argparse
import json
from pathlib import Path
import tarfile
import zipfile

from jsonschema.validators import validator_for

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--schema", type=Path, required=True)
parser.add_argument("--zip", "--archive", dest="archive", type=Path)
args = parser.parse_args()
schema = json.loads(args.schema.read_text(encoding="utf-8"))
manifest = json.loads((root / "recomplauncher.json").read_text(encoding="utf-8"))
validator_for(schema)(schema).validate(manifest)
assert manifest["repo"] == "pietrondo/curvafaro"
assert manifest["inputs"][0]["formats"] == [{"type": "file", "extensions": ["nrg", "cdi"]}]
assert len(manifest["inputs"][0].get("dumps", [])) == 2
assert manifest["prepare"]["program"] == ["curvafaro-launcher.exe", "curvafaro-launcher"]
assert manifest["prepare"]["args"] == ["prepare", "--disc={input:game}"]
assert manifest["start"]["program"] == ["curvafaro-launcher.exe", "curvafaro-launcher"]
assert manifest["start"]["args"] == ["play", "--disc={input:game}"]
assert manifest["start"]["opens"] == "game"
assert manifest["config"][0]["format"] == "toml"
assert manifest["config"][0]["game_path"] == "disc_path"
assert "{data}/saves" in manifest["saves"]
allowed = {line.strip() for line in (root / "RELEASE-ALLOWLIST.txt").read_text().splitlines()
           if line.strip() and not line.strip().startswith("#")}
if args.archive:
    archive_path = args.archive
    if archive_path.suffix == ".zip":
        with zipfile.ZipFile(archive_path) as package:
            members = [name for name in package.namelist() if not name.endswith("/")]
            embedded_manifest = json.loads(package.read("recomplauncher.json"))
            expected_exe = "curvafaro-launcher.exe"
    else:
        with tarfile.open(archive_path, "r:*") as package:
            members = [
                m.name.lstrip("./")
                for m in package.getmembers()
                if m.isfile()
            ]
            f = package.extractfile("./recomplauncher.json") or package.extractfile("recomplauncher.json")
            assert f is not None, "recomplauncher.json missing from archive"
            embedded_manifest = json.loads(f.read().decode("utf-8"))
            expected_exe = "curvafaro-launcher"
    assert len(set(members)) == len(members)
    assert set(members) <= allowed | {expected_exe}
    assert all(not name.startswith("src/gen/") for name in members)
    assert "segagt.exe" not in members and "segagt" not in members
    assert "diag.exe" not in members and "diag" not in members
    assert {
        expected_exe,
        "recomplauncher.json",
        "Cargo.toml",
        "Cargo.lock",
        "src/main.rs",
        "src/gen.rs",
        "functions.extra",
        "assets/branding/curvafaro.png",
    } <= set(members)
    assert embedded_manifest == manifest
print("Sega GT Easy Setup contract checks passed")
