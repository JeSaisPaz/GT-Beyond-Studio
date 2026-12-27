# Plan M1 — Window and MCP

Back to [[00 - Index]]. Builds on the M0 spine ([[10 - Plan M0 - Spine]]); nothing here may create a
second mutation path — the window and the MCP server call `studio_core::apply` ([[30 - Operations]]).

**Status 2026-12-27: MCP server done and verified; window BUILDS — `cargo build -p studio-window`
exit 0 after the owner's pacman install (`webkit2gtk-4.1` + `libayatana-appindicator`); binary
`target/debug/gt-studio`. Desktop smoke run offered, not yet done. SDD loop running for the M1
completion tasks (plan `docs/plans/2026-12-27-m1-completion.md`, branch `dev/m1`, workflow note 40).**

## Gap decisions (Main's calls, closing the five M1 gaps — recorded in [[01 - Decisions]])
1. **Frontend stack**: vanilla TypeScript + HTML/CSS, `tsc` alone, no bundler/framework — follows the
   launcher (`rust/launcher/ui`, "compiled by tsc alone, no bundler", verified 2026-12-27).
2. **MCP SDK**: `rmcp` 3.x (official Rust SDK, modelcontextprotocol/rust-sdk, Apache-2.0, no AI-use
   restriction found — Library log). Lean features: no chrono (RUSTSEC-2026-0543), `transport-io`,
   `schemars`. Hand-rolling JSON-RPC was rejected: real assistants connect, protocol compliance
   matters more than the dependency.
3. **IPC shape**: Tauri commands in `apps/studio-window/src/commands.rs` are thin wrappers returning
   the same JSON strings the CLI prints; the frontend holds the project path and passes it per call.
   One apply path, no second mutation route.
4. **Editor completion mechanism**: M1 delivers errors from `gtmod check` in the Script workspace;
   completion source = the API manifest (`gtts-manifest.json` modules/types/functions, already
   machine-readable) — full completion lands with the editor task below, not in the shell.
5. **Compiler runtime pinning**: still open within M1 — pin the Studio's own copy of `api/*.d.ts` +
   manifest from the pinned gtmod tag, and define the node/typescript runtime contract (env
   `GT_NODE`/`NODE_PATH` today, bundled later). Tracked in [[21 - Open Questions]] #15.

## Window (Tauri)
- Tauri pin `=2.13.1` exactly as the launcher (verified, note 02); Rust for the work, TypeScript for
  the surface (design §4, owner).
- Shell with the six workspaces of design §7: Car, Pictures, Menu, Data, Script, Test. Fusion 360
  layout: big view centre, project tree left, properties right, tool bar per task on top, history at
  the bottom. Look: Adobe-flat calm surfaces, GT PSP ~2010 colours/type/dark metal (owner).
- The window renders project state from the same ops the CLI applies; an assistant's MCP work shows
  in the window at once (design §4).
- Script workspace: editor with errors from `gtmod check` and **completion built by the Studio over
  the GTTS compiler** (Main's call; no LSP exists, note 02).
- 3D view drawn by the Studio itself, WebGL2 in the window (Main's call, design §4); the truth is
  the picture from the running game, one button away.
- Pin the Studio's own copy of the GTTS declarations (`api/*.d.ts`) and define the compiler runtime
  (node + `typescript`, or a native compiler binary) — resolves the M0 `shortcut:` limit (T4).

## MCP server
- `gtstudio mcp [--project DIR]`: MCP over stdio, scoped to the project directory (local only by
  construction; the window-spawned token variant comes with the window task). **Done 2026-12-27.**
- Tools: `op` (any Op JSON), `undo`, `check`, `build`, `project_info` (path, mod.toml, studio.toml,
  car list with default marks), `render` and `screenshot` (honest not-implemented results until M2 /
  game-control wiring). All mutations through `studio_core::op::apply`.
- **Rights as the owner decided (round 2): full, publishing included; the only limit is outside
  (owner approval at the Workshop); no Studio-side guard.** Main's dissent (scoped token + publish
  confirmation) is recorded in [[01 - Decisions]]; the prompt-injection-through-mod-files risk is
  accepted by the owner. If the owner ever reconsiders, the guard design is one paragraph in the
  decisions note.
- Verified end-to-end 2026-12-27 (`apps/gtstudio/tests/mcp.rs`): a JSON-RPC client over stdio —
  initialize (serverInfo `gtstudio`, tools capability), tools/list (7 tools), tools/call
  op add_car → set_car_data → undo (price restored on disk), project_info (car list), check
  (gtmod JSON shape), failing op → isError. 13 workspace tests green.

## Window (Tauri)
- Scaffold done 2026-12-27: `apps/studio-window` (bin `gt-studio`), tauri `=2.13.1` pinned as the
  launcher, `tauri.conf.json` + capabilities mirroring launcher conventions, icons copied from the
  launcher (own project assets), build.rs compiles `ui/` with `tsc` alone into `ui/dist` (launcher
  pattern; `npm ci` in `ui/` first).
- Frontend verified: `tsc -p ui/tsconfig.json` compiles clean (`ui/src/main.ts` → `ui/dist/main.js`).
  Shell implements design §7: tool bar with the six workspaces on top, project tree left, view
  centre, properties right, history bottom; GT PSP dark-metal palette (roots: `page_layout.mjs`
  INK/BLUE/DARK). Functional M1 slice: open/new project, Data workspace car table with
  price/power/weight edits through `op`, Script workspace with check/build output, history log.
- **Rust build VERIFIED 2026-12-27**: after the owner ran `sudo pacman -S --needed webkit2gtk-4.1
  libayatana-appindicator` on his CachyOS machine, `cargo build -p studio-window` finishes exit 0
  (1m23s; binary `target/debug/gt-studio`). The earlier block (sandbox missing libwebkit2gtk-4.1,
  agent-typed sudo refused by harness policy) is resolved. Interactive smoke run on the desktop
  (DISPLAY=:0) offered to the owner, not yet done. CI excludes studio-window until it installs
  those deps (`ci.yml` comment).

## Game-control wiring (Test workspace)
- One button starts the game with the mod and shows its log, over the existing launch contract and
  `--control` (verified: `gtcore/src/launch.rs`). Extensions needed game-side (GT Beyond §9):
  reload a mod, picture of the game, which picture is under the mouse.

## Exit criteria
- A user can create a project, edit car data in the Data workspace, run check, and see the same
  result from `gtstudio` CLI on the same folder.
- An assistant can drive the same project over `gtstudio mcp` with no window open.
