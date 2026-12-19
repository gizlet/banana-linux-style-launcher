#!/usr/bin/env python3
"""Packs a handheld build into dist/<id>-<version>-<target>-<tier>.gzl.

Usage:
  pack.py ROOT STAGE DIST

ROOT holds gizlet.toml and store assets; STAGE holds the built binary, runtime
assets, and license notices. Writes manifest.json (with icon, platform, and
permissions matching gizlet.toml), bundles icon.png plus optional offline
detail assets (cover.png, screenshots/, about/), and generates CHECKSUMS.
Requires Python 3.11+ (tomllib).
"""

import hashlib
import json
import os
import shutil
import sys
import tomllib
import zipfile
from pathlib import Path

COPIED = (
    "names",
    "description",
    "descriptions",
    "color",
    "category",
    "platform",
    "background",
    "permissions",
)


def main(root: Path, stage: Path, dist: Path) -> Path:
    spec = tomllib.loads((root / "gizlet.toml").read_text(encoding="utf-8"))
    package = spec["packages"][0]
    needs_schema3 = "platform" in spec or any(
        k in package for k in ("runner", "runtimes", "args", "payload", "mount_names")
    )
    manifest = {
        "schema": 3 if needs_schema3 else 1,
        "id": spec["id"],
        "name": spec["name"],
        "version": spec["version"],
        "runtime": spec.get("runtime", 1),
        "target": package["target"],
        "tier": package["tier"],
        "entry": package["entry"],
    }
    if needs_schema3:
        manifest["kind"] = spec.get("kind", "app")
    manifest.update({key: spec[key] for key in COPIED if spec.get(key)})

    # Bundle the package icon so Gizlet OS renders it in Apps, Details, and the Launcher picker.
    icon_rel = spec.get("icon")
    if icon_rel:
        icon_src = root / icon_rel
        if not icon_src.is_file():
            sys.exit(f"pack.py: declared icon {icon_rel} not found under {root}")
        shutil.copyfile(icon_src, stage / "icon.png")
        manifest["icon"] = "icon.png"

    # Bundle compact offline presentation assets (supported by Gizlet OS storage-v2).
    cover_rel = spec.get("cover")
    if cover_rel and (root / cover_rel).is_file():
        shutil.copyfile(root / cover_rel, stage / "cover.png")

    screenshots = spec.get("screenshots") or []
    if screenshots:
        shots_dir = stage / "screenshots"
        shots_dir.mkdir(parents=True, exist_ok=True)
        for shot_rel in screenshots:
            src = root / shot_rel
            if src.is_file():
                shutil.copyfile(src, shots_dir / src.name)

    about = spec.get("about") or {}
    if isinstance(about, dict) and about:
        about_dir = stage / "about"
        about_dir.mkdir(parents=True, exist_ok=True)
        for lang, rel in about.items():
            src = root / rel
            if src.is_file():
                shutil.copyfile(src, about_dir / f"{lang}.md")

    if not (stage / package["entry"]).is_file():
        sys.exit(f"pack.py: {package['entry']} is not in {stage}")

    files = {
        path.relative_to(stage).as_posix(): path
        for path in sorted(stage.rglob("*"))
        if path.is_file()
    }
    data = {name: path.read_bytes() for name, path in files.items()}
    data["manifest.json"] = (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode(
        "utf-8"
    )
    checksums = "".join(
        f"{hashlib.sha256(body).hexdigest()}  {name}\n" for name, body in sorted(data.items())
    )
    data["CHECKSUMS"] = checksums.encode("utf-8")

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
