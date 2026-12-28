#!/usr/bin/env python3
"""Download the two official Node.js archives named in pins.env and verify their SHA-256."""

import hashlib
import shutil
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def pins():
    return dict(line.split("=", 1) for line in (ROOT / "tools/release/pins.env").read_text().splitlines()
                if line and not line.startswith("#"))


def file_sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch(url, expected, destination):
    if destination.is_file():
        if file_sha256(destination) == expected:
            print(f"node: verified {destination.name}")
            return
        destination.unlink()
    partial = destination.with_suffix(destination.suffix + ".part")
    print(f"node: downloading {url}")
    with urllib.request.urlopen(url, timeout=120) as response, partial.open("wb") as out:
        shutil.copyfileobj(response, out, 1024 * 1024)
    if file_sha256(partial) != expected:
        partial.unlink()
        raise SystemExit(f"node: SHA-256 mismatch for {url}")
    partial.rename(destination)
    print(f"node: verified {destination.name}")


def main():
    if len(sys.argv) != 2:
        raise SystemExit(f"usage: {sys.argv[0]} CACHE_DIR")
    cache = Path(sys.argv[1])
    cache.mkdir(parents=True, exist_ok=True)
    pin = pins()
    for system in ("LINUX", "WINDOWS"):
        url = pin[f"NODE_{system}_URL"]
        fetch(url, pin[f"NODE_{system}_SHA256"], cache / url.rsplit("/", 1)[1])


if __name__ == "__main__":
    main()
