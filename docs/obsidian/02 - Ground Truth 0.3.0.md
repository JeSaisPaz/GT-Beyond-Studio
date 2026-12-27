# Ground Truth 0.3.0

Back to [[00 - Index]]. What Main verified to exist on 2026-12-27, with sources. Everything here is
**[verified]** against the named source; anything not listed here is not assumed.

## Releases
- GT-PSP-Decomp `v0.3.0` and GT-Beyond `v0.3.0` released 2026-12-27 ~15:40 UTC (pre-releases).
  `gh release list --repo JeSaisPaz/GT-PSP-Decomp` / `--repo JeSaisPaz/GT-Beyond`.
- GT-PSP-Decomp HEAD == tag `v0.3.0` (commit `8f626d5` "GT Beyond 0.3.0").

## GTTS at 0.3.0 (the "big GTTS version")
- `gtts/lib/manifest.json`: `apiVersion 1.2.0`, 16 modules: `gtts:events`, `gtts:ui`, `gtts:cars`,
  `gtts:hud`, `gtts:career`, `gtts:gameplay`, `gtts:time`, `gtts:input`, `gtts:json`, `gtts:mods`,
  `gtts:devtools`, `gtts:physics`, `gtts:camera`, `gtts:scene`, `gtts:data` (path `build`),
  `gtts:save`, `gtts:sound`. Examples exist per module under `gtts/lib/examples/`.
- Menu page functions exist: `tools/gtts/page_layout.mjs` — "The layout of the page a mod opens
  (`gtts:ui openPage`, `ask`) as a menu project of the game", pieces like the game's garage and
  options pages.
- 0.3.0 release notes (GT-Beyond): "New: more pages in the main menu" (the second menu page);
  for mod authors `gtts:ui` gained a time bar, picture-button rows, a settings page; `gtts:sound`
  plays the player's own files (needs `api = "^1.2"`).
- **No LSP/completion** in `tools/gtts` (grep for completion/lsp/diagnostic matches only bench
  files). Editor completion is Studio work (Main's call, [[01 - Decisions]]).
- The GTTS compiler is JavaScript: `tools/gtts/gtts.mjs` requires the `typescript` npm package and
  imports `tools/adhoc/lib/*`. Running `gtmod check` on scripts needs node + `typescript` installed.

## gtmod / gtcore / launcher ground
- `rust/gtmod` is a library: `gtmod::execute(argv) -> (stdout_json, exit_code)`; commands `new`,
  `build`, `check`, `pack`, `unpack`, `admin`; exit codes 0 ok / 1 check-build failure / 2 usage.
  Modules: `admin, budget, build, check, data, json, new, pack, paths, pictures, sounds, texts`.
- `gtmod new <dir> --id <id> [--name] [--author]`: writes `mod.toml` (id, name, version 0.1.0,
  author, `game = "UCES01245@2.00"`, `api = "^1"`), `scripts/main.ts`, `tsconfig.json`,
  `types/gtts-lib.d.ts`, `types/gtts.d.ts` (copied from `repo_root()/api/`).
- `gtmod check [dir]... [--mod <dir>] [--budget-us N]`.
- `gtmod` finds its repo files via `GT_REPO_ROOT` env or its own `CARGO_MANIFEST_DIR/../..`
  (`paths.rs repo_root()`): `api/gtts-manifest.json`, `api/*.d.ts`, `tools/gtts/gtts.mjs`.
- `gtmod/src/pictures.rs`: an SVG in `pictures/` becomes a PNG beside it at build; the player's game
  reads PNG only, never the SVG (design §4.2 ground exists build-side).
- `gtmod/src/sounds.rs`: check tells what the game would refuse in `sounds/` (build-side check exists).
- GT-Beyond (public game repo): `rust/launcher/src/publish.rs` exists; `rust/gtcore/src/launch.rs`
  implements the launch contract with `--control` (test ground, design §3).
- Launcher stack: `tauri = "=2.13.1"` pinned exactly, `tauri-plugin-opener =2.7.3`, frontend in
  `rust/launcher/ui/`. Workspace licence `LicenseRef-MITNC-1.0`, edition 2024, rust-version 1.99.

## Proved game limits (GT-PC-dev `22 - Limits.md`, cross-vault)
- `car.id_16bit`: owned-car record and list entries store u16 car_id; ids > 0xFFFF not representable
  in vanilla save/list records; lift = widen + extended-save sidecar (plan tasks C8/C6).
- 837 GENERIC_CAR rows; enumeration is a dynamic HArray (no fixed 837 array in the list path).
- 10 owned copies per car-colour max; record 0x22 B; 30,000 B vanilla save payload bound (sidecar
  beyond it, C6/C9).

## Cloudflare upload limits (resolves design §8 [open])
Verified by web search 2026-12-27 (sources: Cloudflare R2 docs "Upload objects", fast.io R2 limits
summary, Reddit r/CloudFlare): single-request upload limit 100 MB on Free/Pro (Workers Paid 100 MB,
Business 200 MB); above ~100 MiB use multipart (parts ≥ 5 MiB) or presigned S3 URLs, which bypass
Worker request-size limits. Consequence: 250 MB mods upload in parts (M4 task).

## Toolchain in this environment (2026-12-27)
- cargo/rustc 1.101.0 available. node/npm/pnpm were NOT installed; node v22.14.0 installed to
  `~/.local/node-v22.14.0-linux-x64` (symlinks in `~/.local/bin`) for GTTS compiler runs.
- Local clones: `~/sandbox/GT-PC/GT-Beyond` (full), `~/sandbox/GT-PC/GT-PSP-Decomp` (sparse:
  docs, gtts, tools, rust, api, tools/adhoc), `~/sandbox/GT-PC/GT-PC-dev` (sparse: obsidian, limits).
- **Compiler runtime verified end-to-end 2026-12-27** (M0 evidence, note 10): node 22 on PATH (or
  `GT_NODE`), `npm ci --prefix tools/adhoc` in the GT-PSP-Decomp root (installs typescript 6.0.3),
  `GT_REPO_ROOT` pointing at that checkout, `NODE_PATH=<root>/tools/adhoc/node_modules` (gtmod
  passes NODE_PATH through, `paths.rs`). With these, `gtstudio check`/`build` compile GTTS scripts
  to `build/adc/scripts/main.adc`, exit 0. Documented setup: `docs/modding.md` ("You need GT Beyond
  with your game built, Rust 1.99 and Node 22… `npm ci --prefix tools/adhoc`").
- **Window build verified 2026-12-27**: the machine is CachyOS (pacman); the owner ran
  `sudo pacman -S --needed webkit2gtk-4.1 libayatana-appindicator` (webkit2gtk-4.1 2.54.6-1, extra;
  gtk3/libsoup3/librsvg were already present). After that, `cargo build -p studio-window` exits 0
  and produces `target/debug/gt-studio`. DISPLAY=:0 (live desktop) — interactive smoke run offered,
  not yet done.
## Still missing game-side at 0.3.0 (inputs to [[03 - Feature Matrix]])
- Sounds from a mod package (0.3.0 plays music from the data folder `music/`, not from mods).
- Per-mod HD picture packs (game reads HD packs by hash; no pack per mod yet).
- `gt.car.v1` format + renderer; cars above 837 (C8); brands/dealers; hidden cars; modern lighting
  setting; track collision location; course-file writer.
