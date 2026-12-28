#!/usr/bin/env bash
# Fresh-home Studio acceptance. --jammy uses a clean Ubuntu 22.04 container and its own Xvfb;
# no Node.js is installed or present on PATH. The CLI must use the Node beside the AppImage's kit.
#   accept.sh --jammy APPIMAGE OUT
#   DISPLAY=:N accept.sh APPIMAGE OUT
set -euo pipefail

release_dir=$(cd "$(dirname "$0")" && pwd)
if [[ ${1:-} == --jammy ]]; then
    shift
    [[ $# == 2 ]] || { echo "usage: $0 --jammy APPIMAGE OUT" >&2; exit 2; }
    app=$(realpath "$1") out=$(realpath -m "$2")
    mkdir -p "$out"
    docker build -q --target run -t gtstudio-jammy-run - <"$release_dir/jammy.Dockerfile" >/dev/null
    exec docker run --rm --init --user "$(id -u):$(id -g)" --shm-size=1g \
        -v "$release_dir:$release_dir:ro" -v "$app:$app:ro" -v "$out:$out" \
        -e APPIMAGE_EXTRACT_AND_RUN=1 gtstudio-jammy-run \
        bash -c 'Xvfb :99 -screen 0 1280x800x24 -nolisten tcp >/dev/null 2>&1 & sleep 2; DISPLAY=:99 exec bash "$0" "$@"' \
        "$release_dir/accept.sh" "$app" "$out"
fi
[[ $# == 2 ]] || { echo "usage: DISPLAY=:N $0 APPIMAGE OUT" >&2; exit 2; }
app=$(realpath "$1") out=$(realpath -m "$2")
: "${DISPLAY:?run on a hidden display}"
[[ $out != / && -n $out ]] || { echo "accept: unsafe output folder" >&2; exit 2; }
work=$out/work
rm -rf "$work"
mkdir -p "$work/home" "$work/unpacked"
export HOME=$work/home GDK_BACKEND=x11 GTSTUDIO_NO_UPDATE=1 APPIMAGE_EXTRACT_AND_RUN=1 PATH=/usr/bin:/bin
unset WAYLAND_DISPLAY XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME XDG_RUNTIME_DIR
unset GT_REPO_ROOT GT_NODE NODE_PATH GTSTUDIO_UPDATE_FEED
! command -v node >/dev/null || { echo "accept: another Node is on PATH" >&2; exit 1; }

setsid "$app" >"$out/window.log" 2>&1 &
pid=$!
trap 'kill -KILL -- -$pid 2>/dev/null || true' EXIT
window=
for _ in $(seq 1 90); do
    window=$(xdotool search --name '^GT Beyond Studio$' 2>/dev/null | tail -1 || true)
    [[ -z $window ]] || break
    kill -0 $pid 2>/dev/null || { echo "accept: the window ended; see $out/window.log" >&2; exit 1; }
    sleep 1
done
[[ -n $window ]] || { echo "accept: no Studio window after 90 s" >&2; exit 1; }
import -window root "$out/window.png"
kill -TERM -- -$pid 2>/dev/null || true
wait $pid 2>/dev/null || true
trap - EXIT
printf 'accept: fresh window started\n'

(cd "$work/unpacked" && "$app" --appimage-extract >/dev/null)
root=$work/unpacked/squashfs-root
cli=$root/usr/bin/gtstudio
node=$root/usr/lib/gt-beyond-studio/kit/node/bin/node
[[ -x $cli && -x $node ]] || { echo "accept: gtstudio or bundled Node is missing" >&2; exit 1; }
version=$(sed -n 's/^NODE_VERSION=//p' "$release_dir/pins.env")
[[ $("$node" --version) == "v$version" ]] || { echo "accept: wrong bundled Node" >&2; exit 1; }
project=$work/sample-mod
run_cli() {
    env -u GT_REPO_ROOT -u GT_NODE -u NODE_PATH -u GTSTUDIO_UPDATE_FEED \
        HOME=$work/home PATH=/usr/bin:/bin "$cli" "$@"
}
mark_car() {
    local car=$1 spec slot x z part value
    for spec in 'fl 0.8 1.3 wheel_fl' 'fr -0.8 1.3 wheel_fr' 'rl 0.8 -1.3 wheel_rl' 'rr -0.8 -1.3 wheel_rr'; do
        set -- $spec
        slot=$1 x=$2 z=$3 part=$4
        value=$(printf '{"centre":[%s,0.3,%s],"radius":0.3,"width":0.2,"parts":["%s"]}' "$x" "$z" "$part")
        run_cli --project "$project" set --file "cars/$car/car.toml" --key "[\"wheels\",\"$slot\"]" --value "$value" \
            >"$out/set-$car-$slot.json" || { cat "$out/set-$car-$slot.json"; exit 1; }
    done
    run_cli --project "$project" set --file "cars/$car/car.toml" --key '["colours"]' \
        --value '[{"name":"Red","colour":"#b01020"}]' >"$out/set-$car-colour.json" \
        || { cat "$out/set-$car-colour.json"; exit 1; }
}
python3 - "$work/triangle.glb" <<'PY'
import json
from pathlib import Path
import struct
import sys
nodes = [{"name": "body", "mesh": 0}]
for name, x, z in [("wheel_fl", 0.8, 1.3), ("wheel_fr", -0.8, 1.3), ("wheel_rl", 0.8, -1.3), ("wheel_rr", -0.8, -1.3)]:
    nodes.append({"name": name, "mesh": 0, "translation": [x, 0.3, z]})
root = {
    "scene": 0, "scenes": [{"nodes": list(range(5))}],
    "nodes": nodes,
    "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
    "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
    "bufferViews": [{"buffer": 0, "byteLength": 36}],
    "buffers": [{"byteLength": 36}],
    "asset": {"version": "2.0"},
}
binary = struct.pack("<9f", -1, 0, -2, -1, 0, 2, 1, 0, -2)
text = json.dumps(root, separators=(",", ":")).encode()
text += b" " * ((-len(text)) % 4)
total = 28 + len(text) + len(binary)
Path(sys.argv[1]).write_bytes(
    struct.pack("<5I", 0x46546C67, 2, total, len(text), 0x4E4F534A) + text
    + struct.pack("<2I", len(binary), 0x004E4942) + binary
)
PY
run_cli new-project --folder "$project" --id acceptance --name Acceptance --author Acceptance >"$out/new.json" || { cat "$out/new.json"; exit 1; }
run_cli --project "$project" add_car --id fox --name Fox --like s2000_99 >"$out/add-car.json" || { cat "$out/add-car.json"; exit 1; }
run_cli --project "$project" import_model --car fox --source "$work/triangle.glb" >"$out/import.json" || { cat "$out/import.json"; exit 1; }
mark_car fox
printf 'accept: AppImage imported a small GLB through its helper\n'

# The same program in an installed Linux folder, not in an AppImage mount.
mkdir -p "$work/installed/bin" "$work/installed/lib/gt-beyond-studio"
cp "$root/usr/bin/gtstudio" "$work/installed/bin/gtstudio"
cp -a "$root/usr/lib/gt-beyond-studio/kit" "$work/installed/lib/gt-beyond-studio/kit"
cli=$work/installed/bin/gtstudio
run_cli --project "$project" add_car --id installed --name Installed --like s2000_99 >"$out/add-installed.json" || { cat "$out/add-installed.json"; exit 1; }
run_cli --project "$project" import_model --car installed --source "$work/triangle.glb" >"$out/import-installed.json" || { cat "$out/import-installed.json"; exit 1; }
mark_car installed
printf 'accept: installed folder imported a small GLB through its helper\n'
cli=$root/usr/bin/gtstudio
run_cli --project "$project" build >"$out/build.json" || { cat "$out/build.json"; exit 1; }
python3 - "$out/new.json" "$out/import.json" "$out/import-installed.json" "$out/build.json" "$project" <<'PY'
import json
from pathlib import Path
import sys
for name in sys.argv[1:5]:
    reply = json.load(open(name))
    assert reply.get("ok") is True, (name, reply)
project = Path(sys.argv[5])
for car in ("fox", "installed"):
    model = project / "cars" / car / "model.glb"
    data = model.read_bytes()
    assert data[:4] == b"glTF" and int.from_bytes(data[8:12], "little") == len(data), model
build = json.load(open(sys.argv[4]))
folder = Path(build["value"]["folder"])
scripts = list(folder.glob("build/adc/**/*.adc"))
assert scripts, build
assert all(path.stat().st_size > 0 for path in scripts)
print(f"accept: new project, two helper imports and {len(scripts)} compiled script(s), using only bundled Node")
PY
python3 "$release_dir/public_check.py" --download "$root"
printf 'accept: green; logs and JSON in %s\n' "$out"
