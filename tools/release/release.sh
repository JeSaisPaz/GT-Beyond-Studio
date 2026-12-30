#!/usr/bin/env bash
# Build both Studio installers, unpack and check them, and write SHA256SUMS. Publishes nothing.
#   release.sh --gt-source /path/to/GT-PSP-Decomp --out /path/to/output [--local-patch]
# --local-patch uses the checkout's git-ignored .cargo/config.toml [patch] paths, for a source tag
# that is not published yet; omit it to build from the pinned tag.
set -euo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
[[ $(uname -s) == Linux ]] || { echo "release: this cross-build script runs on Linux" >&2; exit 2; }
[[ $# -ge 2 ]] || { echo "usage: $0 --gt-source DIR [--out DIR] [--local-patch]" >&2; exit 2; }
patch=()
while [[ $# -gt 0 ]]; do
    case "$1" in
        --gt-source) gt_source=$(realpath -m "$2"); shift 2 ;;
        --out) out=$(realpath -m "$2"); shift 2 ;;
        --local-patch) patch=(--local-patch); shift ;;
        *) echo "release: unknown argument $1" >&2; exit 2 ;;
    esac
done
: "${gt_source:?usage: $0 --gt-source DIR [--out DIR] [--local-patch]}"
if [[ ${#patch[@]} -gt 0 && ! -f $repo/.cargo/config.toml ]]; then
    echo "release: --local-patch needs $repo/.cargo/config.toml" >&2
    exit 2
fi
out=${out:-$repo/work/release}
[[ $out != / && -n $out ]] || { echo "release: unsafe output folder" >&2; exit 2; }
mkdir -p "$out/cache"
[[ -z $(git -C "$repo" status --porcelain) ]] || { echo "release: commit the source first; the public check reads committed files" >&2; exit 1; }
for tool in python3 node npm cargo docker makensis; do
    command -v "$tool" >/dev/null || { echo "release: $tool is needed" >&2; exit 2; }
done
seven=${GT_SEVEN_ZIP:-$(command -v 7z || command -v 7zz || true)}
[[ -n $seven ]] || { echo "release: 7z is needed (or set GT_SEVEN_ZIP)" >&2; exit 2; }
[[ ${CARGO_BUILD_JOBS:-4} -le 4 && ${JOBS:-4} -le 4 ]] || { echo "release: at most four build jobs" >&2; exit 2; }
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} JOBS=${JOBS:-4}

# The commands run in other folders.
[[ -z ${HEAVY:-} ]] || HEAVY=$(realpath -- "$(command -v "$HEAVY")")
[[ -z ${CARGO_TARGET_DIR:-} ]] || CARGO_TARGET_DIR=$(realpath -m -- "$CARGO_TARGET_DIR")
heavy() {
    if [[ -n ${HEAVY:-} ]]; then "$HEAVY" "$@"; else "$@"; fi
}
GT_BEYOND_HOME=$(realpath -- "${GT_BEYOND_HOME:?release: name the data folder of a built GT Beyond; the tests of liveries need its cars}")
export GT_BEYOND_HOME
private=(--private-path "$repo" --private-path "$gt_source" --private-path "$HOME")
python3 "$repo/tools/release/public_check.py" --repo "$repo" "${private[@]}"
python3 "$repo/tools/release/fetch_node.py" "$out/cache"
target_root=${CARGO_TARGET_DIR:-$repo/work/target}

printf '== Liveries on cars of the game\n'
# The build of a mod needs the source's script compiler.
npm ci --no-audit --no-fund --prefix "$gt_source/tools/adhoc"
trap 'git -C "$repo" checkout -q -- Cargo.lock' EXIT  # a [patch] changes it, also when a test fails
# Cargo reads .cargo/config.toml of the folder it runs in.
if [[ ${#patch[@]} -gt 0 ]]; then tests=$repo; else tests=/; fi
(cd "$tests" && CARGO_TARGET_DIR=$target_root/tests GT_ALL_TESTS=1 GT_REPO_ROOT=$gt_source NODE_PATH=$gt_source/tools/adhoc/node_modules heavy cargo test --release \
    --manifest-path "$repo/Cargo.toml" -p studio-app --test liveries)
git -C "$repo" checkout -q -- Cargo.lock
version=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$repo/apps/studio-window/tauri.conf.json")
node_linux=$out/cache/$(sed -n 's/^NODE_LINUX_URL=.*\///p' "$repo/tools/release/pins.env")
node_windows=$out/cache/$(sed -n 's/^NODE_WINDOWS_URL=.*\///p' "$repo/tools/release/pins.env")

setup=$out/GT-Beyond-Studio_${version}_x64-setup.exe
appimage=$out/GT-Beyond-Studio_${version}_amd64.AppImage
printf '== Windows NSIS setup\n'
CARGO_TARGET_DIR=$target_root/windows heavy python3 "$repo/tools/release/bundle.py" --windows \
    "${patch[@]}" --gt-source "$gt_source" --node "$node_windows" --out "$out"
rm -rf "$out/windows-unpacked"
mkdir -p "$out/windows-unpacked"
"$seven" x -y "-o$out/windows-unpacked" "$setup" >"$out/windows-7z.log"
for file in gt-studio.exe gtstudio.exe kit/node/node.exe kit/api/gtts-manifest.json \
    kit/tools/gtts/gtts.mjs kit/tools/lang/server.mjs kit/node_modules/typescript/lib/typescript.js \
    THIRD_PARTY_NOTICES.txt; do
    [[ -f $out/windows-unpacked/$file ]] || { echo "release: Windows setup lacks $file" >&2; exit 1; }
done
# A library of the compiler that is not in the setup: Windows would refuse to start the program.
for exe in "$out"/windows-unpacked/*.exe; do
    for dll in $(x86_64-w64-mingw32-objdump -p "$exe" | sed -n 's/^\s*DLL Name: \(lib.*\)$/\1/p'); do
        [[ -f $out/windows-unpacked/$dll ]] || { echo "release: $(basename "$exe") needs $dll, which the setup lacks" >&2; exit 1; }
    done
done
python3 "$repo/tools/release/public_check.py" --download "$out/windows-unpacked" "${private[@]}"

printf '== Linux AppImage in Ubuntu 22.04\n'
CARGO_TARGET_DIR=$target_root/linux heavy bash "$repo/tools/release/build_jammy.sh" \
    "${patch[@]}" --gt-source "$gt_source" --node "$node_linux" --out "$out"
rm -rf "$out/linux-unpacked"
mkdir -p "$out/linux-unpacked"
(cd "$out/linux-unpacked" && APPIMAGE_EXTRACT_AND_RUN=1 "$appimage" --appimage-extract >/dev/null)
linux=$out/linux-unpacked/squashfs-root
for file in usr/bin/gt-studio usr/bin/gtstudio usr/lib/gt-beyond-studio/kit/node/bin/node \
    usr/lib/gt-beyond-studio/kit/api/gtts-manifest.json usr/lib/gt-beyond-studio/kit/tools/gtts/gtts.mjs \
    usr/lib/gt-beyond-studio/kit/tools/lang/server.mjs \
    usr/lib/gt-beyond-studio/kit/node_modules/typescript/lib/typescript.js \
    usr/lib/gt-beyond-studio/THIRD_PARTY_NOTICES.txt; do
    [[ -f $linux/$file ]] || { echo "release: AppImage lacks $file" >&2; exit 1; }
done
python3 "$repo/tools/release/public_check.py" --download "$linux" "${private[@]}"
for notices in "$out/windows-unpacked/THIRD_PARTY_NOTICES.txt" "$linux/usr/lib/gt-beyond-studio/THIRD_PARTY_NOTICES.txt"; do
    grep -q 'Node.js' "$notices" && grep -q 'TypeScript' "$notices" && grep -q 'tauri-plugin-updater' "$notices" \
        || { echo "release: incomplete notices in $notices" >&2; exit 1; }
done
[[ -z $(git -C "$repo" status --porcelain) ]] || { echo "release: the build changed source files; commit or revert them" >&2; exit 1; }
(cd "$out" && sha256sum "GT-Beyond-Studio_${version}_x64-setup.exe" "GT-Beyond-Studio_${version}_amd64.AppImage" >SHA256SUMS)
printf 'release: finished files and SHA256SUMS in %s; nothing published\n' "$out"
