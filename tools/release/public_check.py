#!/usr/bin/env python3
"""Fails when a repository holds something that must not be published: game data, raw Ghidra
output, game screenshots, tokens, private keys or a public IP address.

    public_check.py [--history] [--repo DIR]
    public_check.py --download DIR

Without --history it checks the tracked files (the index); with it, every file of every commit
of every ref. --download checks every file of an unpacked download instead (an AppImage's
squashfs-root, an installed Windows folder), and that none of our own programs names a folder of
the building PC. Findings are read from content; names are a second net. Exit code 1 on findings.
"""
import argparse
import collections
import fnmatch
import hashlib
import io
import ipaddress
import json
import os
import re
import struct
import subprocess
import sys
import threading
import zipfile
from pathlib import Path

# SHA-256 of the files of the owner's own disc (hashes only; also used by the mod server).
KNOWN_HASHES = Path(__file__).resolve().parents[2] / "tools/release/known_hashes.json"

# What is ours although a rule would catch it: rule -> path patterns ('*' also crosses '/').
# A file whose hash is on the disc list is never allowed.
ALLOW = {
    # Scripts compiled by our own GTTS compiler from our own sources.
    "compiled-script": (
        "mods/samples/*",
        "mods/fixtures/*",
        "runtime/adhoc/tests/fixtures/*",
        "runtime/mod/tests/fixtures/*",
        "tests/gtts/bench/fixtures/*",
        "crates/studio-debug/tests/fixtures/*",
    ),
    # Our fonts in the PSP's format, made by tools/fonts/make_pgf.py.
    "game-data": ("runtime/fonts/*.pgf",),
    "game-name": ("runtime/fonts/*.pgf",),
    # Bytes of fonts and vector icons read as addresses.
    "ip-address": ("tools/fonts/src/*.ttf", "apps/studio-window/ui/icons/*.svg", "apps/studio-window/ui/dist/icons/*.svg",
                   "apps/studio-window/ui/fonts/*", "apps/studio-window/ui/dist/fonts/*"),
    # Our own icons and UI pictures. A picture of the PSP screen's size is flagged even here.
    "image": (
        "rust/launcher/icons/*", "rust/launcher/ui/*", "apps/studio-window/icons/*", "apps/studio-window/ui/*",
        "mods/samples/*/icon.png", "mods/samples/*/logo.png", "mods/samples/*/pictures/*.png",
        "runtime/mod/gtts/pictures/*.png", "runtime/mod/parts/*/pictures/*.png", "tools/gtts/live/tests/*/pictures/*.png",
    ),
    # A hand-made mod that overrides a file of the volume.
    "disc-path": ("rust/gtcore/tests/fixtures/*",),
}

# A download carries programs: ours, the compiler and the libraries it needs. Paths as in an
# AppImage's squashfs-root and an installed Windows folder. A file of the disc by its hash is
# never allowed.
_THIRD_PARTY = ("usr/lib/*.so", "usr/lib/*.so.*", "*zig/lib/*", "*.dll",
                "*node/bin/node", "*node/node.exe", "*NODE_LICENSE.txt")
_PROGRAMS = (
    "AppRun", "AppRun.wrapped", "usr/bin/*", "usr/lib/x86_64-linux-gnu/webkit2gtk-4.1/*", "*zig/zig",
    "*zig/zig.exe", "*game-source/host/*", "*.exe",
)
# Our fonts, made by tools/fonts/make_pgf.py.
_FONTS = ("*game-source/data/game/fonts/*.pgf",)
DOWNLOAD_ALLOW = {
    "binary": _PROGRAMS + _THIRD_PARTY,
    "game-data": _FONTS,
    "game-name": _FONTS,
    "image": ("GT Beyond Studio.png", "gt-studio.png", "usr/share/icons/*", "$PLUGINSDIR/*.bmp"),  # the last: NSIS's own
    # Object identifiers and key-file headers read as addresses and keys in other people's code.
    # Node's own zlib notice has a dotted version that looks like an address.
    "ip-address": _THIRD_PARTY + ("THIRD_PARTY_NOTICES.txt", "usr/lib/gt-beyond-studio/THIRD_PARTY_NOTICES.txt",
                                  "usr/lib/gt-beyond-studio/LIBRARIES.txt"),
    "secret": _THIRD_PARTY,
}

# Our own archive, the game's drawings packed by the host's build: its files are checked in its place,
# and nothing in it is allowed to be what a rule catches.
DOWNLOAD_ARCHIVES = ("*game-source/host/*/hdart.zip",)

# What we build ourselves. It must not name a folder of the building PC; the compiler and the system's
# libraries we carry name their own authors'.
_OURS = (
    "AppRun.wrapped", "usr/bin/gt-studio", "usr/bin/gtstudio", "gt-studio.exe", "gtstudio.exe",
    "kit/tools/*", "kit/api/*", "usr/lib/gt-beyond-studio/kit/tools/*", "usr/lib/gt-beyond-studio/kit/api/*",
)
HOME_PATH = re.compile(rb"(?:/home/|/Users/|[A-Za-z]:[\\/]Users[\\/])[A-Za-z0-9._-]+[\\/]")

# Libraries under the GPL: a download must not carry them beside the MITNC-1.0 launcher.
GPL_LIBRARIES = ("libjbig.so*", "libjbig85.so*", "libreadline.so*", "libgdbm.so*")

# Signatures at the start of a file.
GAME_MAGIC = {
    b"\xf3\x19\xd3\x71": "GT.VOL volume",
    b"~PSP": "encrypted PSP module",
    b"\x00PBP": "PBP package",
    b"\x7fELF": "ELF binary",
    b"3SXT": "TXS3 texture",
    b"TXS3": "TXS3 texture",
    b"Tpp1": "menu picture",
    b"3LDM": "3D model",
    b"MDL3": "3D model",
    b"3bpg": "menu image container",
    b"RT03": "game text table",
    b"SGXD": "sound bank",
    b"ESGX": "engine sound",
    b"GTDB": "SpecDB table",
    b"GTID": "SpecDB index",
    b"GTST": "SpecDB strings",
    b"PSMF": "PSP movie",
    b"\x00PSF": "PARAM.SFO",
    b"CISO": "compressed disc image",
    b"MZ\x90\x00": "Windows binary",
}
ARCHIVE_MAGIC = (b"PK\x03\x04", b"\x1f\x8b\x08", b"7z\xbc\xaf", b"Rar!", b"\xfd7zXZ", b"\x28\xb5\x2f\xfd", b"BZh9")
GAME_SUFFIXES = (
    ".iso", ".cso", ".vol", ".pbp", ".prx", ".elf", ".at3", ".pmf", ".psmf", ".pgf", ".gpb", ".rt2", ".sgd", ".txs3",
    ".adc",
)
DISC_FOLDERS = re.compile(r"(^|/)(GT\.VOL|PSP_GAME|SAVEDATA)/", re.I)
DECOMPILER_FOLDERS = re.compile(r"^(decomp|ghidra)/")

# Written so that no pattern below matches this file itself.
_DASHES = "-" * 5
SECRETS = {
    "private key": re.compile((_DASHES + r"BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?" + _DASHES).encode()),
    "GitHub token": re.compile(rb"\b(?:gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{60,})"),
    "AWS key": re.compile(rb"\bAKIA[0-9A-Z]{16}\b"),
    "Google key": re.compile(rb"\bAIza[0-9A-Za-z_-]{35}"),
    "Slack token": re.compile(rb"\bxox[abprs]-[0-9A-Za-z-]{20,}"),
    "API key": re.compile(rb"\bsk-(?:ant-|proj-)?[A-Za-z0-9_-]{40,}"),
    "signed token": re.compile(rb"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{20,}"),
    "password on a command line": re.compile(rb"\bsshpass\s+-p\s*\S"),
    "password in the source": re.compile(
        rb"(?i)\b(?:password|passwd|api_?key|secret|token)[\"']?\s*[:=]\s*[\"'][^\"'\s$<>{}()]{12,}[\"']"
    ),
}
IPV4 = re.compile(rb"(?<![\w.-])(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)(?![\w.-]*\d)(?!\w)")
IPV6 = re.compile(rb"(?<![\w:.])[23][0-9a-fA-F]{3}:(?:[0-9a-fA-F]{0,4}:){1,6}[0-9a-fA-F]{0,4}(?![\w:])")

# Ghidra's own comments, and the code its decompiler writes: it declares its generated locals and
# types unknown values. Prose that only mentions such a name is our analysis, not output.
GHIDRA_WARNING = re.compile(
    rb"/\* WARNING: (?:Subroutine does not return|Removing |Globals starting with|Could not |Unknown calling|"
    rb"Treating indirect|Control flow|Type propagation|Bad instruction)"
)
GHIDRA_DECLARATION = re.compile(
    rb"(?m)^[ \t]*(?:[A-Za-z_]\w*[ \t*]+){1,3}(?:[a-z]{1,3}Var\d+|local_[0-9a-f]{1,4}|extraout_[A-Za-z]\w*)"
    rb"(?:[ \t]*\[\d+\])?;"
)
GHIDRA_UNKNOWN = re.compile(rb"\bundefined[1248]?[ \t*]+(?:(?:thunk_)?FUN_0[0-9a-f]{7}|param_\d+)\b")
GHIDRA_NAME = re.compile(rb"\b(?:FUN|DAT|LAB|PTR)_(?:FUN_)?0[0-9a-f]{7}\b")
DATA_SUFFIXES = (".json", ".jsonl", ".csv", ".tsv", ".txt")


def image_size(data):
    """(width, height) for a picture or video, (0, 0) when the size is not read, None otherwise."""
    if data.startswith(b"\x89PNG\r\n\x1a\n"):
        return struct.unpack(">II", data[16:24]) if len(data) >= 24 else (0, 0)
    if data.startswith(b"BM") and len(data) >= 26 and data[6:10] == b"\0\0\0\0":
        w, h = struct.unpack("<ii", data[18:26])
        return w, abs(h)
    if data.startswith((b"GIF87a", b"GIF89a")):
        return struct.unpack("<HH", data[6:10]) if len(data) >= 10 else (0, 0)
    if data.startswith(b"\xff\xd8\xff"):
        at = 2
        while at + 9 <= len(data) and data[at] == 0xFF:
            if data[at + 1] in (0xC0, 0xC1, 0xC2):
                h, w = struct.unpack(">HH", data[at + 5 : at + 9])
                return w, h
            at += 2 + struct.unpack(">H", data[at + 2 : at + 4])[0]
        return 0, 0
    if (data[:4] == b"RIFF" and data[8:12] in (b"WEBP", b"AVI ")) or data[4:8] == b"ftyp":
        return 0, 0
    if data.startswith((b"\x1a\x45\xdf\xa3", b"\x00\x00\x01\x00", b"DDS ")):
        return 0, 0
    return None


def psp_screen(size):
    return any(size == (480 * n, 272 * n) for n in range(1, 5))


def content_findings(data, known):
    """(rule, message) for what the bytes alone say."""
    found = []
    if len(data) >= 16 and hashlib.sha256(data).hexdigest() in known:
        found.append(("disc-file", "a file of the game disc"))
    kind = GAME_MAGIC.get(data[:4])
    if kind:
        rule = "binary" if kind in ("ELF binary", "Windows binary") else "game-data"
        found.append((rule, f"game data or binary: {kind}"))
    elif data[4:8] == b"PGF0":
        found.append(("game-data", "game data: PGF font"))
    elif data[0x8001:0x8006] == b"CD001":
        found.append(("game-data", "game data: disc image"))
    elif data[:4] == b"RIFF" and data[8:16] == b"WAVEfmt " and data[20:22] in (b"\xfe\xff", b"\x70\x02"):
        found.append(("game-data", "game data: ATRAC audio"))
    elif data[:4] == b"ADCH":
        found.append(("compiled-script", "compiled Adhoc script"))
    if data.startswith(ARCHIVE_MAGIC):
        found.append(("archive", "archive: its content cannot be checked"))
    size = image_size(data)
    if size is not None:
        if psp_screen(size):
            found.append(("screenshot", f"picture of the PSP screen's size {size[0]}x{size[1]}"))
        else:
            found.append(("image", "picture or video (game screenshot or art?)"))
    for name, pattern in SECRETS.items():
        if pattern.search(data):
            found.append(("secret", name))
    for pattern in (IPV4, IPV6):
        for match in pattern.finditer(data):
            try:
                address = ipaddress.ip_address(match.group().decode())
            except ValueError:
                continue
            # 6.0.0.0 is the version of the common controls in every Windows program's manifest.
            if address.is_global and not address.is_multicast and str(address) != "6.0.0.0":
                found.append(("ip-address", f"public IP address {address}"))
                break
    if GHIDRA_WARNING.search(data) or len(GHIDRA_DECLARATION.findall(data)) >= 2 or GHIDRA_UNKNOWN.search(data):
        found.append(("ghidra", "raw Ghidra output"))
    return found


def path_findings(path):
    found = []
    if path.lower().endswith(GAME_SUFFIXES):
        rule = "compiled-script" if path.lower().endswith(".adc") else "game-name"
        found.append((rule, "name of a game data file"))
    if DISC_FOLDERS.search(path):
        found.append(("disc-path", "inside a folder of the game disc"))
    if DECOMPILER_FOLDERS.search(path):
        found.append(("ghidra", "decompiler folder"))
    return found


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True).stdout


def tracked_blobs(repo, history):
    """blob id -> the paths it has, in the index or anywhere in history."""
    blobs = collections.defaultdict(set)
    if history:
        # Every (blob, path) any commit introduced, merges included.
        log = git(repo, "log", "--all", "--root", "-m", "--raw", "-z", "--no-renames", "--abbrev=64", "--format=")
        fields = log.split(b"\0")
        at = 0
        while at + 1 < len(fields):
            meta = fields[at].lstrip(b"\n")
            if not meta.startswith(b":"):
                at += 1
                continue
            _, mode, _, blob, status = meta.split()
            if status != b"D" and mode != b"160000":
                blobs[blob.decode()].add(fields[at + 1].decode("utf-8", "replace"))
            at += 2
    for entry in git(repo, "ls-files", "-s", "-z").split(b"\0")[:-1]:
        meta, path = entry.split(b"\t", 1)
        mode, blob, _ = meta.split()
        if mode != b"160000":
            blobs[blob.decode()].add(path.decode("utf-8", "replace"))
    return blobs


def read_blobs(repo, ids):
    """(id, bytes) of each object, through one `git cat-file`."""
    command = ["git", "-C", str(repo), "cat-file", "--batch"]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as process:

        def feed():
            process.stdin.write("".join(i + "\n" for i in ids).encode())
            process.stdin.close()

        writer = threading.Thread(target=feed, daemon=True)
        writer.start()
        for wanted in ids:
            header = process.stdout.readline().split()
            if len(header) != 3:
                raise SystemExit(f"public_check: object {wanted} is missing")
            data = process.stdout.read(int(header[2]))
            process.stdout.read(1)
            yield wanted, data
        writer.join()


def file_findings(path, data, content, allow):
    """(rule, message) of one file that no pattern of `allow` excuses."""
    found = content + path_findings(path)
    # A data file full of Ghidra's names is an export of the analysis.
    if path.endswith(DATA_SUFFIXES) and len(GHIDRA_NAME.findall(data)) >= 100:
        found.append(("ghidra", "export of Ghidra's analysis"))
    return [
        (rule, message) for rule, message in found
        if not any(fnmatch.fnmatchcase(path, pattern) for pattern in allow.get(rule, ()))
    ]


def known_disc_hashes(known_hashes):
    path = Path(known_hashes)
    return set(json.loads(path.read_text())["hashes"]) if path.is_file() else set()


def private_findings(data, roots):
    found = []
    for root in roots:
        raw = os.fsencode(root)
        if raw and (raw in data or raw.replace(b"/", b"\\") in data):
            found.append(("home-path", "a folder of the building PC"))
            break
    return found


def check(repo, history=False, known_hashes=KNOWN_HASHES, private_paths=()):
    """Sorted (path, rule, message) findings of the repository."""
    known = known_disc_hashes(known_hashes)
    blobs = tracked_blobs(repo, history)
    findings = set()
    for blob, data in read_blobs(repo, sorted(blobs)):
        content = content_findings(data, known)
        for path in blobs[blob]:
            found = file_findings(path, data, content, ALLOW) + private_findings(data, private_paths)
            findings.update((path, *item) for item in found)
    return sorted(findings)


def check_download(folder, known_hashes=KNOWN_HASHES, private_paths=()):
    """Sorted (path, rule, message) findings of every file under `folder`."""
    known = known_disc_hashes(known_hashes)
    findings = []
    for file in sorted(Path(folder).rglob("*")):
        if file.is_file() and not file.is_symlink():
            data = file.read_bytes()
            path = file.relative_to(folder).as_posix()
            if any(fnmatch.fnmatchcase(file.name, pattern) for pattern in GPL_LIBRARIES):
                findings.append((path, "gpl-library", "a GPL library"))
            ours = any(fnmatch.fnmatchcase(path, pattern) for pattern in _OURS)
            parts, allow = [(path, data)], DOWNLOAD_ALLOW
            if any(fnmatch.fnmatchcase(path, pattern) for pattern in DOWNLOAD_ARCHIVES) and zipfile.is_zipfile(file):
                with zipfile.ZipFile(io.BytesIO(data)) as archive:
                    parts = [(f"{path}!{name}", archive.read(name)) for name in archive.namelist()]
                allow = {}
            for name, part in parts:
                found = file_findings(name, part, content_findings(part, known), allow)
                home = HOME_PATH.search(part) if ours else None
                if home:
                    found.append(("home-path", f"a folder of the building PC: {home.group().decode()}"))
                found += private_findings(part, private_paths)
                findings += [(name, *item) for item in found]
    return findings


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--history", action="store_true", help="check every commit, not only the tracked files")
    parser.add_argument("--repo", default=".", help="repository to check (default: the current folder)")
    parser.add_argument("--download", metavar="DIR", help="check every file of an unpacked download instead")
    parser.add_argument("--private-path", action="append", default=[], help="building folder that must not appear (repeatable)")
    args = parser.parse_args(argv)
    findings = check_download(args.download, private_paths=args.private_path) if args.download \
        else check(args.repo, args.history, private_paths=args.private_path)
    for path, rule, message in findings:
        print(f"{path}: [{rule}] {message}")
    rules = collections.Counter(rule for _, rule, _ in findings)
    summary = ", ".join(f"{rule} {count}" for rule, count in sorted(rules.items()))
    print(f"public_check: {len(findings)} findings ({summary})" if findings else "public_check: nothing found")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
