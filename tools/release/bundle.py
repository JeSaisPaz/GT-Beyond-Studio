#!/usr/bin/env python3
"""Build one Studio installer from a GT-PSP-Decomp/GT-PC source checkout.

  bundle.py --gt-source DIR --node ARCHIVE --out DIR [--windows] [--tauri CMD] [--local-patch]

Windows is cross-built with MinGW-w64 and NSIS on Linux. Linux is intended to run inside
jammy.Dockerfile; build_jammy.sh arranges that and finishes the AppImage.

--local-patch applies the checkout's git-ignored .cargo/config.toml [patch] paths. Pass it while the
pinned source tag does not exist yet; omit it to build from the pinned tag with local patches ignored.
"""

import argparse
import hashlib
import json
import os
import platform
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path

if __package__:
    from .appimage import finish_appimage, make_readable
else:
    from appimage import finish_appimage, make_readable

ROOT = Path(__file__).resolve().parents[2]
WINDOW = ROOT / "apps/studio-window"
STAGE = WINDOW / "stage"
KIT = STAGE / "kit"
# Cargo discovers .cargo/config.toml from its working directory, not from --manifest-path.
# A root cwd keeps a developer's local [patch] paths out of the public release and its lockfile.
PUBLIC_CARGO_CWD = Path("/")


def patch_folders():
    """Folders of the local [patch] paths in the git-ignored cargo config."""
    config = ROOT / ".cargo/config.toml"
    if not config.is_file():
        return []
    return [Path(path) for path in re.findall(r'path\s*=\s*"([^"]+)"', config.read_text())]


def run(*command, **kwargs):
    print("+", shlex.join(map(str, command)), flush=True)
    subprocess.run(command, check=True, **kwargs)


def pins():
    return dict(line.split("=", 1) for line in (ROOT / "tools/release/pins.env").read_text().splitlines()
                if line and not line.startswith("#"))


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def clang_headers(env, triple, compiler):
    """bindgen (xatlas) brings no C headers of its own: give it those of the compiler that builds for `triple`."""
    said = subprocess.run([compiler, "-E", "-v", "-xc", os.devnull], capture_output=True, text=True, check=True).stderr
    folders = said.split("#include <...> search starts here:")[1].split("End of search list.")[0].split()
    env.pop("BINDGEN_EXTRA_CLANG_ARGS", None)
    env["BINDGEN_EXTRA_CLANG_ARGS_" + triple.replace("-", "_")] = " ".join(["-nostdinc", *(f"-isystem {f}" for f in folders)])


def static_cpp(env, triple, compiler):
    """The C++ library goes into the programs (xatlas needs it): no Windows PC has the compiler's `libstdc++-6.dll`."""
    env["CXXSTDLIB_" + triple.replace("-", "_")] = "static=stdc++"
    folders = {str(Path(subprocess.run([compiler, f"-print-file-name={name}"], capture_output=True, text=True, check=True)
                        .stdout.strip()).resolve().parent) for name in ("libstdc++.a", "libwinpthread.a")}
    env["RUSTFLAGS"] = " ".join([env.get("RUSTFLAGS", ""), *(f"-Lnative={folder}" for folder in sorted(folders))]).strip()


def without_building_folders(env, folders):
    spellings = {spelled: name for folder, name in folders.items() if folder
                 for spelled in (str(Path(folder)), str(Path(folder).resolve()))}
    maps = sorted(spellings.items(), key=lambda item: len(item[0]))
    rustflags = env.get("CARGO_ENCODED_RUSTFLAGS", "").split("\x1f") if "CARGO_ENCODED_RUSTFLAGS" in env \
        else env.get("RUSTFLAGS", "").split()
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(
        [*filter(None, rustflags), *(f"--remap-path-prefix={old}={name}" for old, name in maps)])


def copy_file(source, relative):
    target = KIT / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, target)


def stage_tools(source):
    """Stage only the compiler/language-service runtime, not tests or game content."""
    for name in ("gtts-manifest.json", "gtts.d.ts", "gtts-lib.d.ts"):
        copy_file(source / "api" / name, Path("api") / name)
        ours = ROOT / "tools/lang" / name
        if ours.read_bytes() != (source / "api" / name).read_bytes():
            raise SystemExit(f"{ours} and {source / 'api' / name} differ; update the Studio declarations first")
        copy_file(ours, Path("tools/lang") / name)
    copy_file(ROOT / "tools/lang/server.mjs", "tools/lang/server.mjs")
    copy_file(source / "tools/gtts/gtts.mjs", "tools/gtts/gtts.mjs")
    for folder in ("compiler", "decompiler"):
        shutil.copytree(source / "tools/gtts" / folder, KIT / "tools/gtts" / folder,
                        ignore=shutil.ignore_patterns("tests", "__pycache__", "*.pyc", "web.mjs"))
    for name in ("check.mjs", "gen.mjs", "manifest.mjs", "types.mjs", "strict-primitives.d.ts"):
        copy_file(source / "tools/gtts/lib" / name, Path("tools/gtts/lib") / name)
    shutil.copytree(source / "tools/adhoc/lib", KIT / "tools/adhoc/lib")
    for name in ("package.json", "package-lock.json"):
        copy_file(source / "tools/adhoc" / name, Path(name))
    copy_file(source / "tools/adhoc/package.json", "tools/adhoc/package.json")
    copy_file(source / "runtime/mod/parts/part.d.ts", "runtime/mod/parts/part.d.ts")
    run("npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund", "--prefix", KIT)


def stage_node(archive, windows):
    expected = pins()["NODE_WINDOWS_SHA256" if windows else "NODE_LINUX_SHA256"]
    if sha256(archive) != expected:
        raise SystemExit(f"{archive} is not the official Node.js build pinned in tools/release/pins.env")
    unpacked = STAGE / "node-unpacked"
    unpacked.mkdir(parents=True)
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as file:
            file.extractall(unpacked)
    else:
        with tarfile.open(archive) as file:
            # The archive hash was verified above against the official Node.js build. Python 3.10's
            # data filter rejects Node's own relative bin/corepack symlink inside its folder.
            file.extractall(unpacked, filter="fully_trusted")
    (top,) = unpacked.iterdir()
    node = top / ("node.exe" if windows else "bin/node")
    destination = KIT / ("node/node.exe" if windows else "node/bin/node")
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(node, destination)
    shutil.copy2(top / "LICENSE", KIT / "NODE_LICENSE.txt")
    shutil.rmtree(unpacked)


def cargo_metadata(env, cwd):
    out = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--manifest-path", ROOT / "Cargo.toml"],
                         check=True, capture_output=True, env=env, cwd=cwd).stdout
    return json.loads(out)


def stage_webview2_loader(env, cwd):
    data = cargo_metadata(env, cwd)
    package = next(p for p in data["packages"] if p["name"] == "webview2-com-sys")
    folder = Path(package["manifest_path"]).parent
    loader = folder / "x64/WebView2Loader.dll"
    if not loader.is_file():
        raise SystemExit(f"WebView2 loader not found at {loader}")
    shutil.copy2(loader, STAGE / "WebView2Loader.dll")


def main():
    pin = pins()
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--gt-source", required=True, type=Path)
    parser.add_argument("--node", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--tauri", default=f"npx --yes @tauri-apps/cli@{pin['TAURI_CLI_VERSION']}")
    parser.add_argument("--windows", action="store_true", help="cross-build the Windows NSIS setup")
    parser.add_argument("--local-patch", action="store_true",
                        help="use the git-ignored .cargo/config.toml [patch] paths (while the pinned source tag is missing)")
    args = parser.parse_args()
    cargo_cwd = ROOT if args.local_patch else PUBLIC_CARGO_CWD

    source = args.gt_source.resolve()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    on_windows = platform.system() == "Windows"
    cross = args.windows and not on_windows
    windows = args.windows or on_windows
    exe = ".exe" if windows else ""
    triple = ("x86_64-pc-windows-gnu" if cross else "x86_64-pc-windows-msvc") if windows else "x86_64-unknown-linux-gnu"
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "work/target"))
    if not target.is_absolute():
        target = ROOT / target
    target = target.resolve()

    shutil.rmtree(STAGE, ignore_errors=True)
    STAGE.mkdir(parents=True)
    stage_node(args.node.resolve(), windows)
    stage_tools(source)

    env = dict(os.environ)
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    folders = {Path.home(): "home", cargo_home: "cargo", ROOT: ".", source: "gt-source",
               target: "target", os.environ.get("CARGO_BUILD_BUILD_DIR"): "build"}
    if args.local_patch:
        folders.update({folder: "gt-source" for folder in patch_folders() if folder.is_dir()})
    if cross:
        static_cpp(env, triple, "x86_64-w64-mingw32-gcc")
    without_building_folders(env, folders)
    if not on_windows:
        clang_headers(env, triple, "x86_64-w64-mingw32-gcc" if cross else "gcc")
    run("cargo", "fetch", "--locked", "--manifest-path", ROOT / "Cargo.toml", "--target", triple, env=env, cwd=cargo_cwd)
    run("cargo", "build", "--locked", "--release", "--manifest-path", ROOT / "Cargo.toml",
        "-p", "gtstudio", "-p", "studio-window", "--target", triple, env=env, cwd=cargo_cwd)
    shutil.copy2(target / triple / f"release/gtstudio{exe}", STAGE / f"gtstudio-{triple}{exe}")
    if cross:
        stage_webview2_loader(env, cargo_cwd)

    if not (WINDOW / "ui/node_modules").is_dir():
        run("npm", "ci", "--no-audit", "--no-fund", "--prefix", WINDOW / "ui", env=env)
    licences = [KIT / "NODE_LICENSE.txt", source / "LICENSE", ROOT / "LICENSE",
                *sorted((ROOT / "tools/release/webview2").iterdir())]
    if not windows:
        licences += sorted((ROOT / "tools/release/appimage-licenses").iterdir())
    for folder in (WINDOW / "ui/fonts", WINDOW / "ui/icons"):
        licences += [file for file in sorted(folder.iterdir())
                     if file.is_file() and ("LICENSE" in file.name or file.name.startswith("OFL"))]
    licences += sorted((WINDOW / "ui/node_modules/three").glob("LICENSE*"))
    nsisdir = os.environ.get("NSISDIR")
    makensis = shutil.which("makensis", path=env.get("PATH"))
    if windows and (nsisdir or makensis):
        base = Path(nsisdir).parent if nsisdir else Path(makensis).parent.parent
        copyright = base / ("doc/nsis/copyright" if nsisdir else "share/doc/nsis/copyright")
        if copyright.is_file():
            licences.append(copyright)
        licences += sorted((Path.home() / ".cache/tauri/NSIS-plugins").glob("*/LICENSE*"))
    run(sys.executable, ROOT / "tools/release/notices.py",
        *(["--local-patch"] if args.local_patch else []),
        STAGE / "THIRD_PARTY_NOTICES.txt", *licences, env=env, cwd=cargo_cwd)
    make_readable(STAGE)

    resources = {
        "stage/kit/": "kit/",
        "stage/THIRD_PARTY_NOTICES.txt": "THIRD_PARTY_NOTICES.txt",
        "../../LICENSE": "LICENSE",
    }
    if cross:
        resources["stage/WebView2Loader.dll"] = "WebView2Loader.dll"
    bundle = {"active": True, "externalBin": ["stage/gtstudio"], "resources": resources}
    (STAGE / "tauri.release.json").write_text(json.dumps({"bundle": bundle}))
    (WINDOW / "ui/dist").mkdir(exist_ok=True)
    command = shlex.split(args.tauri)
    command[0] = shutil.which(command[0], path=env.get("PATH")) or command[0]
    if not windows:
        env["NO_STRIP"] = "1"
        env["APPIMAGE_EXTRACT_AND_RUN"] = "1"
    run(*command, "bundle", "--bundles", "nsis" if windows else "appimage", "--target", triple,
        "--config", "stage/tauri.release.json", cwd=WINDOW, env=env)

    config = json.loads((WINDOW / "tauri.conf.json").read_text())
    version = config["version"]
    bundle_dir = target / triple / "release/bundle"
    if windows:
        found = list((bundle_dir / "nsis").glob("*.exe"))
        if len(found) != 1:
            raise SystemExit(f"expected one NSIS setup in {bundle_dir / 'nsis'}, found {len(found)}")
        destination = out / f"GT-Beyond-Studio_{version}_x64-setup.exe"
        shutil.copy2(found[0], destination)
    else:
        found = list((bundle_dir / "appimage").glob("*.AppImage"))
        if len(found) != 1:
            raise SystemExit(f"expected one AppImage in {bundle_dir / 'appimage'}, found {len(found)}")
        destination = out / f"GT-Beyond-Studio_{version}_amd64.AppImage"
        finish_appimage(found[0], destination, out, ROOT)
    print(destination)


if __name__ == "__main__":
    main()
