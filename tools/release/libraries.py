#!/usr/bin/env python3
"""Lists the system libraries an unpacked Studio AppImage carries with the Ubuntu source package and
version each came from: what the source offer in THIRD_PARTY.md points at. Run it on the build system.

    libraries.py APPDIR OUT

Fails when a library of usr/lib belongs to no installed package and is not one we build.
"""
import subprocess
import sys
from fnmatch import fnmatch
from pathlib import Path

# No library is built by the Studio release itself.
OURS = ()
# Programs the AppImage takes from the system besides libraries.
PROGRAMS = ("WebKitNetworkProcess", "WebKitWebProcess", "xdg-open")


def run(*command):
    # dpkg -S exits 1 when any of its patterns matches nothing; the others are still printed.
    return subprocess.run(command, capture_output=True, text=True).stdout


def main():
    appdir, out = Path(sys.argv[1]), Path(sys.argv[2])
    names = sorted({f.name for f in (appdir / "usr").rglob("*")
                    if (".so" in f.name or f.name in PROGRAMS) and "zig" not in f.parts and "game-source" not in f.parts
                    and not any(fnmatch(f.name, p) for p in OURS)})
    if not names:
        sys.exit(f"libraries: no library under {appdir}/usr")
    owner = {}
    for line in run("dpkg", "-S", *(f"*/{n}" for n in names)).splitlines():
        package, _, path = line.partition(": ")
        owner.setdefault(path.rpartition("/")[2], package.split(",")[0])
    missing = [n for n in names if n not in owner]
    if missing:
        sys.exit("libraries: no package owns " + " ".join(missing))
    packages = sorted(set(owner.values()))
    source = {}
    for line in run("dpkg-query", "-W", "-f", "${binary:Package}\t${source:Package}\t${source:Version}\n",
                    *packages).splitlines():
        package, src, version = line.split("\t")
        source[package] = (src, version)
    rows = [f"{n}\t{source[owner[n]][0]}\t{source[owner[n]][1]}" for n in names]
    out.write_text("# Shared libraries and programs of the system inside the AppImage.\n"
                   "# Source of each: https://launchpad.net/ubuntu/+source/<source package>/<version>\n"
                   "# file\tsource package\tversion\n" + "\n".join(rows) + "\n")
    print(f"libraries: {len(names)} files from {len({s for s, _ in source.values()})} source packages -> {out}")


if __name__ == "__main__":
    main()
