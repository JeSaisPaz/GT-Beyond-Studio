# Plan M1 — Window and MCP

Back to [[00 - Index]]. Builds on the M0 spine ([[10 - Plan M0 - Spine]]); nothing here may create a
second mutation path — the window and the MCP server call `studio_core::apply` ([[30 - Operations]]).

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
- `gtstudio mcp`: MCP over stdio; the window can open one for the project it shows, on this computer
  only, with a token (design §5).
- **Rights as the owner decided (round 2): full, publishing included; the only limit is outside
  (owner approval at the Workshop); no Studio-side guard.** Main's dissent (scoped token + publish
  confirmation) is recorded in [[01 - Decisions]]; the prompt-injection-through-mod-files risk is
  accepted by the owner. If the owner ever reconsiders, the guard design is one paragraph in the
  decisions note.
- Look-tools for assistants: `render` (picture of the model or page) and `screenshot` (from the
  running game) — design §5.

## Game-control wiring (Test workspace)
- One button starts the game with the mod and shows its log, over the existing launch contract and
  `--control` (verified: `gtcore/src/launch.rs`). Extensions needed game-side (GT Beyond §9):
  reload a mod, picture of the game, which picture is under the mouse.

## Exit criteria
- A user can create a project, edit car data in the Data workspace, run check, and see the same
  result from `gtstudio` CLI on the same folder.
- An assistant can drive the same project over `gtstudio mcp` with no window open.
