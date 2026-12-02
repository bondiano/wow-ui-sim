#!/usr/bin/env python3
"""Stage the fork's pinned original Forever UI into a new runtime AddOns directory."""
import argparse
import filecmp
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
UPSTREAM = "https://github.com/Gethe/wow-ui-source.git"


def stage(destination, source=None):
    pin = json.loads((ROOT / "data/blizzard-ui-builds/wowforever.json").read_text())
    manifest = (ROOT / "data/blizzard-ui-files/wowforever.txt").read_bytes()
    expected = manifest.decode().splitlines()
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        work = Path(tmp)
        if source is None:
            source = work / "source"
            subprocess.run(["git", "init", "--bare", "--quiet", source], check=True)
            subprocess.run(["git", "-C", source, "fetch", "--quiet", "--depth=1", UPSTREAM,
                            pin["gethe_revision"]], check=True)
        git = ["git", "-C", source]
        revision = subprocess.check_output(git + ["rev-parse", pin["gethe_revision"] + "^{commit}"],
                                           text=True).strip()
        version = subprocess.check_output(git + ["show", revision + ":version.txt"], text=True).strip()
        if (revision, version) != (pin["gethe_revision"], pin["version"]):
            raise ValueError(f"Unexpected Forever UI source: {revision} {version}")
        tree = revision + ":Interface/AddOns"
        paths = subprocess.check_output(git + ["ls-tree", "-r", "--name-only", tree],
                                        text=True).splitlines()
        if sorted(paths) != sorted(expected):
            raise ValueError(f"Forever {version} tree differs from the committed manifest")
        staged = work / "AddOns"
        staged.mkdir()
        archive = work / "AddOns.tar"
        subprocess.run(git + ["archive", "--format=tar", "-o", archive, tree], check=True)
        subprocess.run(["tar", "-xf", archive, "-C", staged], check=True)
        for name in paths:
            path = staged / name
            if path.is_symlink() or not path.is_file():
                raise ValueError(f"Missing regular UI source file: {name}")
        fields = {"schema": "1", "profile": "wowforever", "product": "wowf", "version": version,
                  "source": "gethe", "gethe_revision": revision,
                  "manifest_sha256": hashlib.sha256(manifest).hexdigest(), "fallback": "none"}
        (staged / ".wow-ui-sim-blizzard-ui-provenance").write_text(
            "".join(f"{key}={value}\n" for key, value in fields.items()))
        (staged / ".wow-ui-sim-blizzard-ui-complete").write_text("ok\n")
        if destination.exists() and any(destination.iterdir()):
            expected_files = {p.relative_to(staged) for p in staged.rglob("*") if p.is_file()}
            actual_files = {p.relative_to(destination) for p in destination.rglob("*") if p.is_file()}
            if (actual_files != expected_files or
                    any((destination / p).is_symlink() or
                        not filecmp.cmp(staged / p, destination / p, shallow=False) for p in expected_files)):
                raise ValueError(f"{destination} contains a different UI cache; select an empty directory")
        else:
            staged.rename(destination)
        print(f"Staged {len(paths)} original Forever {version} files ({revision}) at {destination}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="New or empty AddOns directory.")
    parser.add_argument("--source", type=Path, help="Existing Git repository containing the pinned revision.")
    args = parser.parse_args()
    stage(args.destination, args.source)
