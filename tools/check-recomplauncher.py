"""Validate the development Easy Setup profile and optional ZIP."""
import argparse
import json
from pathlib import Path
import zipfile

from jsonschema.validators import validator_for

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--schema", type=Path, required=True)
parser.add_argument("--zip", type=Path)
args = parser.parse_args()
schema = json.loads(args.schema.read_text(encoding="utf-8"))
manifest = json.loads((root / "recomplauncher.json").read_text(encoding="utf-8"))
validator_for(schema)(schema).validate(manifest)
assert manifest["repo"] == "pietrondo/curvafaro"
assert manifest["inputs"][0]["formats"] == [{"type": "file", "extensions": ["nrg"]}]
assert manifest["prepare"]["args"] == ["--launcher-prepare", "--disc={input:game}"]
assert manifest["start"]["args"] == ["--launcher-start", "--disc={input:game}"]
assert manifest["prepare"]["program"] == manifest["start"]["program"] == ["segagt.exe"]
allowed = {line for line in (root / "RELEASE-ALLOWLIST.txt").read_text().splitlines()
           if line and not line.startswith("#")}
if args.zip:
    with zipfile.ZipFile(args.zip) as package:
        members = [name for name in package.namelist() if not name.endswith("/")]
        assert len(set(members)) == len(members)
        assert set(members) <= allowed | {"segagt.exe"}
        assert all(not name.startswith("src/gen/") for name in members)
        assert {"segagt.exe", "recomplauncher.json", "Cargo.toml", "Cargo.lock",
                "src/main.rs", "src/gen.rs", "functions.extra", "assets/branding/curvafaro.png"} <= set(members)
        assert json.loads(package.read("recomplauncher.json")) == manifest
print("Sega GT Easy Setup contract checks passed")
