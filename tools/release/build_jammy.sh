#!/usr/bin/env bash
# Build the Studio AppImage in Ubuntu 22.04. Arguments are bundle.py's:
#   build_jammy.sh --gt-source DIR --node ARCHIVE --out DIR [--tauri CMD] [--local-patch]
set -euo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
work=$repo/work/jammy
mkdir -p "$work/home" "$repo/work"

docker build -q --target build -t gtstudio-jammy-build - <"$repo/tools/release/jammy.Dockerfile" >/dev/null

argument() {
    local wanted=$1
    shift
    while [[ $# -gt 0 ]]; do
        if [[ $1 == "$wanted" ]]; then
            realpath -m "$2"
            return
        fi
        shift
    done
    echo "build_jammy: missing $wanted" >&2
    exit 2
}

gt_source=$(argument --gt-source "$@")
node_archive=$(argument --node "$@")
out=$(argument --out "$@")
mkdir -p "$out"
target=$(realpath -m "${CARGO_TARGET_DIR:-$repo/work/target}")
mkdir -p "$target"
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
cargo_home=${CARGO_HOME:-$HOME/.cargo}
node_bin=$(dirname "$(node -p process.execPath)")
tauri=$(sed -n 's/^TAURI_CLI_VERSION=//p' "$repo/tools/release/pins.env")
work_real=$(realpath "$repo/work")
patch_mount=()
if [[ " $* " == *" --local-patch "* ]]; then
    patch_root=$(python3 - "$repo/.cargo/config.toml" <<'PY'
import os, re, sys
paths = re.findall(r'path\s*=\s*"([^"]+)"', open(sys.argv[1]).read())
print(os.path.commonpath([os.path.realpath(p) for p in paths]) if paths else "")
PY
    )
    [[ -d $patch_root ]] || { echo "build_jammy: patch folder $patch_root is missing" >&2; exit 2; }
    [[ $patch_root == "$gt_source" || $patch_root == "$gt_source"/* ]] || patch_mount=(-v "$patch_root:$patch_root:ro")
fi

in_jammy() {
    docker run --rm --user "$(id -u):$(id -g)" --shm-size=1g \
        -v "$repo:$repo" -v "$work_real:$work_real" \
        -v "$gt_source:$gt_source:ro" "${patch_mount[@]}" \
        -v "$node_archive:$node_archive:ro" -v "$out:$out" \
        -v "$target:$target" -v "$rustup_home:/rustup:ro" -v "$cargo_home/bin:/cargo/bin:ro" \
        -v "$cargo_home/registry:/cargo/registry" -v "$cargo_home/git:/cargo/git" -v "$node_bin/..:/node:ro" \
        -e HOME="$work/home" -e RUSTUP_HOME=/rustup -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR="$target" \
        -e CARGO_BUILD_BUILD_DIR="$work/build" -e PATH=/cargo/bin:/node/bin:/usr/bin:/bin \
        -e APPIMAGE_EXTRACT_AND_RUN=1 -e CARGO_BUILD_JOBS="${JOBS:-4}" \
        -e NSISDIR="${NSISDIR:-}" -w "$repo" gtstudio-jammy-build "$@"
}

mkdir -p "$cargo_home/git"
in_jammy nice -n 19 python3 tools/release/bundle.py --tauri "npx --yes @tauri-apps/cli@$tauri" "$@"
