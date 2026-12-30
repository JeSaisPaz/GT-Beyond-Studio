#!/usr/bin/env python3
"""Writes THIRD_PARTY_NOTICES.txt for a Studio download: this project's summary, every
linked crate's licence, TypeScript's notices, and the extra licence files passed after OUT.

    notices.py [--local-patch] OUT [LICENCE_FILE...]
"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
STAGE = ROOT / "apps/studio-window/stage"
NAMES = ("LICENSE*", "LICENCE*", "COPYING*", "NOTICE*", "COPYRIGHT*", "UNLICENSE*", "*-LICENSE*", "OFL*")


def licence_files(folder):
    return sorted({f for pattern in NAMES for f in folder.glob(pattern) if f.is_file()})


def linked_crates(local_patch):
    """The packages the download's programs link: their normal dependencies, transitively."""
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--manifest-path", str(ROOT / "Cargo.toml")],
        check=True,
        capture_output=True,
        cwd=ROOT if local_patch else "/",  # without --local-patch, ignore a developer's local patches
    ).stdout
    data = json.loads(out)
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    todo = [i for i, p in packages.items() if p["name"] in ("gtstudio", "studio-window")]
    seen = set()
    while todo:
        current = todo.pop()
        if current in seen:
            continue
        seen.add(current)
        todo += [d["pkg"] for d in nodes[current]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return sorted((packages[i] for i in seen if packages[i]["source"]), key=lambda p: (p["name"], p["version"]))


def main():
    args = sys.argv[1:]
    local_patch = "--local-patch" in args
    args = [arg for arg in args if arg != "--local-patch"]
    parts = [(ROOT / "THIRD_PARTY.md").read_text(encoding="utf-8")]

    def add(title, files):
        for f in files:
            parts.append(f"{'=' * 70}\n{title}: {f.name}\n\n{f.read_text(encoding='utf-8', errors='replace')}")

    for crate in linked_crates(local_patch):
        folder = Path(crate["manifest_path"]).parent
        files = licence_files(folder)
        if not files and (folder.parent.parent / "LICENSE").is_file():
            files = [folder.parent.parent / "LICENSE"]
        add(f"{crate['name']} {crate['version']} ({crate['license']})", files)
        if not files:
            parts.append(f"{crate['name']} {crate['version']}: {crate['license']} (the crate carries no licence file)")
        if crate["name"] == "carpaint":
            add("DejaVu Sans", licence_files(folder / "assets"))
            add("xatlas", licence_files(folder.parent.parent / "third_party/xatlas"))
    typescript = STAGE / "kit/node_modules/typescript"
    add("TypeScript", [typescript / "LICENSE.txt", typescript / "ThirdPartyNoticeText.txt"])
    for f in map(Path, args[1:]):
        add(f.parent.name, [f])
    Path(args[0]).write_text("\n\n".join(parts), encoding="utf-8")


if __name__ == "__main__":
    main()
