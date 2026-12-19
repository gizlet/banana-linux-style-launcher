#!/usr/bin/env python3
"""Packs a handheld build into dist/<id>-<version>-<target>-<tier>.gzl.

Usage:
  pack.py ROOT STAGE DIST
"""

import hashlib
import json
import os
import sys
import tomllib
import zipfile
from pathlib import Path

COPIED = ("names", "description", "descriptions", "color", "category", "background", "permissions")


def main(root: Path, stage: Path, dist: Path) -> Path:
    spec = tomllib.loads((root / "gizlet.toml").read_text(encoding="utf-8"))
    package = spec["packages"][0]
    manifest = {
        "schema": 1,
        "id": spec["id"],
        "name": spec["name"],
        "version": spec["version"],
        "runtime": spec.get("runtime", 1),
        "target": package["target"],
        "tier": package["tier"],
        "entry": package["entry"],
    }
    manifest.update({key: spec[key] for key in COPIED if spec.get(key)})
    if not (stage / package["entry"]).is_file():
        sys.exit(f"pack.py: {package['entry']} is not in {stage}")
    files = {
        path.relative_to(stage).as_posix(): path
        for path in sorted(stage.rglob("*"))
        if path.is_file()
    }
    data = {name: path.read_bytes() for name, path in files.items()}
    data["manifest.json"] = (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode()
    checksums = "".join(
        f"{hashlib.sha256(body).hexdigest()}  {name}\n" for name, body in sorted(data.items())
    )
    data["CHECKSUMS"] = checksums.encode()
    dist.mkdir(parents=True, exist_ok=True)
    out = dist / f"{spec['id']}-{spec['version']}-{package['target']}-{package['tier']}.gzl"
    with zipfile.ZipFile(out, "w") as archive:
        for name in ["manifest.json", "CHECKSUMS", *sorted(files)]:
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            executable = name in files and os.access(files[name], os.X_OK)
            info.external_attr = (0o100755 if executable else 0o100644) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, data[name])
    return out


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit("usage: pack.py ROOT STAGE DIST")
    print(main(*(Path(arg) for arg in sys.argv[1:])))
