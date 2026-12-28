#!/usr/bin/env python3
"""Signs finished Studio installers and writes latest.json for the Studio's manual updater.

  make_update_feed.py --notes NOTES.md --out latest.json [--key FILE] [--tauri CMD] FOLDER

FOLDER holds `GT-Beyond-Studio_<version>_x64-setup.exe` and `_amd64.AppImage` of the version in
apps/studio-window/tauri.conf.json, byte for byte as published. The key defaults to the game's
~/.config/gt-beyond/update.key. Publish the files first and this feed last; this script never pushes.
"""
import argparse
import base64
import datetime
import json
import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RELEASES = "https://github.com/JeSaisPaz/GT-Beyond-Studio/releases/download"
# What the Studio looks for (os-arch), and how the build names the file.
PLATFORMS = {"windows-x86_64": "x64-setup.exe", "linux-x86_64": "amd64.AppImage"}
NOTE_LINES = 5


def first_lines(markdown):
    """The first lines of the release's text, without its markup: the page shows them as they are."""
    lines = []
    for line in markdown.splitlines():
        line = re.sub(r"\[([^]]+)\]\([^)]*\)", r"\1", line.strip())
        line = re.sub(r"^(#+|[-*]) +", "", line).replace("**", "").replace("`", "")
        if line:
            lines.append(line)
    return "\n".join(lines[:NOTE_LINES])


def key_id(minisign):
    """Which key a public key or a signature is of: bytes 2 to 10 of its second line."""
    return base64.b64decode(base64.b64decode(minisign).decode().splitlines()[1])[2:10]


def sign(tauri, key, version, file, public):
    # The version goes into the signature: a feed cannot pass an old file off as a new version.
    # Its output is kept to itself, but for an error.
    done = subprocess.run([*tauri, "signer", "sign", "--private-key-path", str(key), "--password", "",
                           "--app-version", version, str(file)], capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"signing {file.name} failed:\n{done.stderr}")
    written = file.with_name(file.name + ".sig")
    signature = written.read_text().strip()
    written.unlink()
    if key_id(signature) != key_id(public):
        sys.exit(f"{key} is not the key the Studio knows (apps/studio-window/tauri.conf.json): no player could update")
    if f"\tversion:{version}" not in base64.b64decode(signature).decode():
        sys.exit(f"the signature of {file.name} does not name version {version}")
    return signature


def main():
    pins = dict(line.split("=", 1) for line in (ROOT / "tools/release/pins.env").read_text().splitlines()
                if line and not line.startswith("#"))
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("folder", type=Path)
    ap.add_argument("--notes", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("--key", type=Path, default=Path.home() / ".config/gt-beyond/update.key")
    ap.add_argument("--tauri", default=f"npx --yes @tauri-apps/cli@{pins['TAURI_CLI_VERSION']}")
    ap.add_argument("--base-url", help="where the files are had, for a test (the release on GitHub)")
    args = ap.parse_args()

    config = json.loads((ROOT / "apps/studio-window/tauri.conf.json").read_text())
    version, public = config["version"], config["plugins"]["updater"]["pubkey"]
    if not args.key.is_file():
        sys.exit(f"no key at {args.key}")
    tauri = shlex.split(args.tauri)
    tauri[0] = shutil.which(tauri[0]) or tauri[0]

    files = {}
    for platform, ending in PLATFORMS.items():
        found = [f for f in args.folder.iterdir() if f.name in
                 (f"GT Beyond Studio_{version}_{ending}", f"GT-Beyond-Studio_{version}_{ending}",
                  f"GT Beyond_{version}_{ending}", f"GT-Beyond_{version}_{ending}")]
        if len(found) != 1:
            sys.exit(f"{args.folder} needs one GT-Beyond-Studio_{version}_{ending}, and has {len(found)}")
        files[platform] = found[0]
    base = args.base_url or f"{RELEASES}/v{version}"
    feed = {
        "version": version,
        "notes": first_lines(args.notes.read_text(encoding="utf-8")),
        "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": {
            platform: {"url": f"{base}/{file.name.replace('GT Beyond Studio_', 'GT-Beyond-Studio_').replace('GT Beyond_', 'GT-Beyond_')}",
                       "signature": sign(tauri, args.key, version, file, public)}
            for platform, file in files.items()
        },
    }
    args.out.write_text(json.dumps(feed, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"{args.out}: {version}\n{feed['notes']}")


if __name__ == "__main__":
    main()
