# GT Beyond Studio: checklist

> Derived by Main on 2026-12-27 from `2026-12-26-studio.md` and grilling rounds 1–4
> (`docs/obsidian/01 - Decisions.md`). The owner's own checklist, if he keeps one, replaces this file.
> Milestone detail lives in `docs/obsidian/10`–`14`; the release instrument is `03 - Feature Matrix.md`.

## M0 — Spine (done 2026-12-27, evidence in `docs/obsidian/10`)
- [x] Repository: workspace, vault, README, CI
- [x] `studio-core`: `Op` enum, typed args, one apply path, undo journal
- [x] Project layout per design §4.1 (`mod.toml`, `studio.toml`, `scripts/`, `cars/`, `pictures/`, `menus/`, `championships/`, `sounds/`, `build/`)
- [x] `gtstudio` CLI: `new`, `check`, `build`, `test`, `publish`, `op`; JSON on stdout; exit 0/1/2 as `gtmod`
- [x] `check`/`build` delegate to `gtmod` (git dependency pinned to `v0.3.0`)
- [x] First ops: `add_car`, `set_car_data` (price, power, weight; defaults marked per §6.4), `undo`
- [x] Tests: layout, ops, undo, malformed-input diagnostics, CLI exit codes
- [x] `test`/`publish` honest stubs (exit 2, JSON diagnostic) until their milestones
- [x] CI workflow file (`.github/workflows/ci.yml`: `cargo test --workspace` on push/PR)

## M1 — Window and MCP (MCP server done; window builds clean 2026-12-27 after owner's pacman install; SDD loop running for remaining tasks)
- [x] Tauri window (pin `=2.13.1` as the launcher), six-workspace shell — builds clean (`cargo build -p studio-window` exit 0); interactive smoke run on the desktop still pending
- [ ] Window calls the same `studio-core` ops as the CLI — commands written and compile; interactive verification pending the smoke run
- [x] `gtstudio mcp`: MCP server over stdio, scoped to the project; rights as owner decided (full, publishing included) — verified end-to-end (tests/mcp.rs)
- [ ] `render` / `screenshot` look-tools for assistants — stubs in place, real implementations M2 / game-control wiring
- [ ] Editor completion over the GTTS compiler (no LSP exists — Main's call; source = API manifest)
- [ ] Pin the Studio's own GTTS declarations + define the compiler runtime (resolves M0 shortcut)
- [ ] `gtstudio doctor`: checks node + typescript + env, explains fixes (round 6, #15)

## M1b — Script Workspace (planned, grilling round 5: AI stays external per §2; headless VM debugger; git-based versioning)
- [ ] Editor completion (source: API manifest) in window + CLI + MCP
- [ ] `gtstudio debug`: headless VM debugger (breakpoints/step/state) over gtts-vm, JSON output + MCP tools
- [ ] Window Debug panel (after the CLI proves the engine slice)
- [ ] Git-based versioning: `gtstudio new` git init + initial commit; log/blame/diff CLI + window views
- [ ] Open items #18–#20 resolved before their tasks (`21 - Open Questions.md`)

## M2 — Cars and Pictures
- [ ] Sandboxed helper process for every importer (owner decision, round 2)
- [ ] Importers: glTF, FBX, OBJ; GT PSP `3LDM` v2
- [ ] Proof note per proprietary format BEFORE its importer (`20 - Format Proofs.md`)
- [ ] Repair, fit, paint ops; automatic simpler versions; Blender round-trip
- [ ] `gt.car.v1` writer (game-side renderer is GT Beyond work, §9)
- [ ] Picture replacement; click-to-find in the running game (needs game-side control extension)

## M3 — Menus, Championships, Sounds
- [ ] Menu page editor over `gtts:ui` page functions (`tools/gtts/page_layout.mjs` ground)
- [ ] Championships over `gtts:career` / `gtts:gameplay` (verified at 0.3.0)
- [ ] Sounds: blocked on game-side mod-sound reading (feature matrix); build-side check exists in `gtmod`

## M4 — Publish and Release
- [ ] **One-click submit, gated go-live (round 6)**: `gtstudio publish` + window button + MCP tool → checks → id block → multipart upload → owner approval queue (`admin approve/reject`)
- [ ] Publish button over the launcher's `publish.rs` ground
- [ ] Workshop assigns car-id blocks above 837 (owner decision, round 2); clash check at build/install
- [ ] Upload in parts above 100 MB (multipart / presigned URLs — Cloudflare facts in note 02)
- [ ] C20 upload scanning rewritten per round 6: **allow everything** (assets AND the 71 game scripts); keep manifest validation, safe extraction, malware scanning; Main's narrower recommendation recorded
- [ ] Bundle node + typescript into the installer at release (round 6, #15)
- [ ] One-command takedown, takedown-first always (owner decision, round 3)
- [ ] Release gate: automated checks only, no owner test (owner decision, round 1); Main's dissent recorded
- [ ] Windows + Linux same day (Linux ships with the same "untested on real desktop" note as the game)
- [ ] English, French, Spanish, Chinese
- [ ] Section 10 success scenario as the acceptance test

## Always
- [ ] Every `[open]` item in `21 - Open Questions.md` proved before anything is built on it
- [ ] Outside sources checked for AI-use policy and recorded in `Library/00 - Library Log.md`
