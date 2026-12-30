# Studio release checklist

The release build runs on Linux. It cross-builds the Windows NSIS setup with MinGW-w64 and makes the
Linux AppImage inside Ubuntu 22.04 (glibc 2.35). It does not push, upload, sign a feed or write
`latest.json`.

## 1. Build and check both files

Use a clean, committed Studio checkout and a GT-PSP-Decomp/GT-PC checkout whose `api/` declarations
match `tools/lang/`. The build stops if they differ. Install Docker, MinGW-w64, NSIS (`makensis`),
7z, Node/npm for the build tools, and Rust with both `x86_64-pc-windows-gnu` and
`x86_64-unknown-linux-gnu` targets. Set `NSISDIR` when NSIS is not in its default location. If `7z`
is not on PATH, set `GT_SEVEN_ZIP` to its executable. Build with at most four jobs; `HEAVY` may name
the workspace's heavy-job wrapper.

```sh
export CARGO_BUILD_JOBS=4 JOBS=4
export GT_BEYOND_HOME=/path/to/data/of/a/built/GT-Beyond   # the tests of liveries paint cars of the game
# Optional: export HEAVY=/path/to/heavy.sh GT_SEVEN_ZIP=/path/to/7z NSISDIR=/path/to/nsis
tools/release/release.sh --gt-source /path/to/GT-PSP-Decomp --out /path/to/output
```

While the tag of GT-PSP-Decomp that the Studio needs next does not exist yet, add `--local-patch`: it builds from the
checkout's git-ignored `.cargo/config.toml` `[patch]` paths (whose folders are mounted read-only in
the Ubuntu container), with `--gt-source` pointing at that same checkout. Once the tag is published,
bump the pin in `Cargo.toml` and drop `--local-patch`; nothing else changes. The lock file is
committed without local paths in either case.

The script downloads the two official Node.js archives named in `tools/release/pins.env` and checks
their SHA-256 hashes before unpacking them. TypeScript comes from the source checkout's pinned npm
lockfile. It then:

1. installs the source's script compiler (`npm ci` in its `tools/adhoc`) and runs the tests of liveries, none of which may
   be skipped here;
2. builds `gtstudio` and the window, stages their runtime `kit/`, and makes the NSIS setup;
3. unpacks that setup with 7z, checks the programs, Node, compiler, declarations, TypeScript and
   notices, and runs `public_check.py`;
4. builds and extracts the AppImage in the container, checks the same content and its newest glibc
   requirement, records the Ubuntu source package of every bundled system library, and runs the
   public check again;
5. writes both finished files and `SHA256SUMS` in the output folder.

`public_check.py` also receives the Studio, source and home folders as forbidden builder paths. It
looks for those paths, generic home-folder paths in our programs and scripts, private keys, tokens,
game data and GPL-only libraries. The private update key is neither read nor printed.

## 2. Runtime layout

The window and `gtstudio` look through `GT_STUDIO_KIT`, then for `kit/` beside the program, then in
the AppImage's `usr/lib/gt-beyond-studio/`, and finally in the source checkout.
The kit holds:

```
kit/api/                         GTTS manifest and declarations
kit/tools/gtts/                  compiler used by builds and the language service
kit/tools/adhoc/lib/             compiler support
kit/tools/lang/                  language server and declarations
kit/node_modules/typescript/     pinned TypeScript
kit/node/node.exe                Windows
kit/node/bin/node                Linux
```

`GT_REPO_ROOT`, `GT_NODE` and `NODE_PATH` are set from that kit before worker threads start. A build
therefore needs no Node or GTTS checkout on PATH. `GT_STUDIO_KIT` is the packager/test override.

## 3. Linux acceptance

```sh
tools/release/accept.sh --jammy /path/to/output/GT-Beyond-Studio_0.1.0_amd64.AppImage /path/to/acceptance
```

The clean run container has Xvfb but no Node.js. The script starts the window from an empty home,
extracts the AppImage, creates a project with `gtstudio new-project`, and imports a one-triangle GLB
through the AppImage's own `import-helper`. It repeats that import with the program and kit copied
into an installed Linux folder, then builds the sample with `PATH=/usr/bin:/bin` and no compiler
variables. It checks both models, the compiled artifacts, the bundled Node version and the public
check. Logs, a screenshot and the JSON answers stay in the output folder.

## 4. Windows content acceptance

`release.sh` already does the required 7z unpack and content/public checks. Do not start the setup or
the programs on Windows as part of this lane. A later desktop pass still needs to try installation,
the window, a project build, update and uninstall on Windows; none of those is proved by the
cross-build.

Before publishing, open the window itself on Windows with a project and see a car appear (**Liveries**, or **Cars** and
Import a model). The command line does not prove it: up to 0.2.0 the window could not read a file there.

## 5. Updates and publication (the owner's last steps)

The window calls `update_look`; a newer answer is `{version, notes}`, and no answer is `null`. Its
**Update now** action alone calls `update_install`; **Later** installs nothing. Progress is the
`update-progress` event with `{done, total}` (`total` may be null), and errors are `{code, message}`.
Nothing installs during a build or game, in a development build, or when `GTSTUDIO_NO_UPDATE` is set.
`GTSTUDIO_UPDATE_FEED` replaces the feed address for a signed local test.

Only after both files are published byte for byte, the owner signs the feed with the existing private
key (the release scripts never read it):

```sh
python3 tools/release/make_update_feed.py --notes notes.md \
  --out /path/to/GT-Beyond-Studio/latest.json /path/to/published-files
```

The public half is in `apps/studio-window/tauri.conf.json`; the endpoint is `latest.json` on the
`main` branch of `GT-Beyond-Studio`. Commit and push that feed only as the final publication step.
The updater accepts only a newer version signed for that version by the same key as GT Beyond.
