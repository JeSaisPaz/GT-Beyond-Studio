#!/usr/bin/env python3
"""Finish a Tauri AppDir: system-library notices, a fresh AppImage, and its glibc ceiling."""

import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path



def make_readable(folder):
    """Give every staged file enough permissions for another user to run the installed copy."""
    for current, folders, files in os.walk(folder):
        for name in folders:
            path = Path(current) / name
            if not path.is_symlink():
                path.chmod(path.stat().st_mode | 0o755)
        for name in files:
            path = Path(current) / name
            if path.is_symlink():
                continue
            mode = path.stat().st_mode
            path.chmod(mode | 0o644 | (0o111 if mode & 0o111 else 0))


def run(*command, **kwargs):
    print("+", " ".join(map(str, command)), flush=True)
    subprocess.run(command, check=True, **kwargs)


def appimagetool(folder):
    plugin = Path.home() / ".cache/tauri/linuxdeploy-plugin-appimage-x86_64/linuxdeploy-plugin-appimage.AppImage"
    if not plugin.is_file():
        raise SystemExit(f"Tauri's AppImage plugin is missing at {plugin}")
    env = dict(os.environ, APPIMAGE_EXTRACT_AND_RUN="1")
    run(plugin, "--appimage-extract", cwd=folder, env=env, stdout=subprocess.DEVNULL)
    return folder / "squashfs-root/usr/bin/appimagetool"


def check_glibc(appimage, out):
    with tempfile.TemporaryDirectory(prefix="gt-studio-glibc-", dir=appimage.parent) as temporary:
        folder = Path(temporary)
        env = dict(os.environ, APPIMAGE_EXTRACT_AND_RUN="1")
        run(appimage, "--appimage-extract", cwd=folder, env=env, stdout=subprocess.DEVNULL)
        root = folder / "squashfs-root"
        rows = []
        for file in root.rglob("*"):
            if not file.is_file() or file.is_symlink():
                continue
            with file.open("rb") as stream:
                if stream.read(4) != b"\x7fELF":
                    continue
            dynamic = subprocess.run(["objdump", "-T", file], capture_output=True, text=True).stdout
            versions = set(re.findall(r"GLIBC_([0-9][0-9.]*)", dynamic))
            for version in versions:
                rows.append((version, file.relative_to(root).as_posix()))
        rows.sort(key=lambda row: (tuple(map(int, row[0].split("."))), row[1]))
        (out / "glibc.txt").write_text("".join(f"{version} {path}\n" for version, path in rows))
        if not rows:
            raise SystemExit("appimage: no ELF program found")
        newest = rows[-1][0]
        if tuple(map(int, newest.split("."))) > (2, 35):
            raise SystemExit(f"appimage: {rows[-1][1]} asks for glibc {newest}, above Ubuntu 22.04's 2.35")
        print(f"appimage: newest glibc asked for: {newest}, of {len({path for _, path in rows})} versioned ELF files")


def finish_appimage(appimage, destination, out, root):
    appdirs = list(appimage.parent.glob("*.AppDir"))
    if len(appdirs) != 1:
        raise SystemExit(f"expected one AppDir beside {appimage}, found {len(appdirs)}")
    appdir = appdirs[0]
    notices = list((appdir / "usr/lib").rglob("THIRD_PARTY_NOTICES.txt"))
    if len(notices) != 1:
        raise SystemExit(f"expected one bundled THIRD_PARTY_NOTICES.txt, found {len(notices)}")
    resource = notices[0].parent
    # Tauri 2.13 uses the display productName verbatim as the Linux resource folder. The Studio's
    # kit lookup and the release checks use the lowercase kebab name, so move the folder before repack.
    target = appdir / "usr/lib/gt-beyond-studio"
    if resource != target:
        if target.exists():
            shutil.rmtree(target)
        resource.rename(target)
        resource = target
        notices = [target / notices[0].name]

    libraries = out / "LIBRARIES-x86_64-unknown-linux-gnu.txt"
    run("python3", root / "tools/release/libraries.py", appdir, libraries)
    shutil.copy2(libraries, resource / "LIBRARIES.txt")
    with notices[0].open("a", encoding="utf-8") as out_notices:
        for copyright in sorted((appdir / "usr/share/doc").glob("*/copyright")):
            out_notices.write(f"\n\n{'=' * 70}\nUbuntu package {copyright.parent.name}: copyright\n\n")
            out_notices.write(copyright.read_text(encoding="utf-8", errors="replace"))

    make_readable(appdir)
    with tempfile.TemporaryDirectory(prefix="gt-studio-appimagetool-", dir=appimage.parent) as temporary:
        tool = appimagetool(Path(temporary))
        replacement = appimage.with_name(appimage.name + ".new")
        env = dict(os.environ, ARCH="x86_64", APPIMAGE_EXTRACT_AND_RUN="1")
        run(tool, "--no-appstream", appdir, replacement, env=env)
        replacement.replace(appimage)
    shutil.copy2(appimage, destination)
    check_glibc(destination, out)
