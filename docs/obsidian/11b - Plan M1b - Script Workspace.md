# Plan M1b — Script Workspace

Back to [[00 - Index]]. **Status: planned** (grilling round 5, 2026-12-27 — owner asked for "an
editor/compiler/debugger with AI interactivity like Gemini in VS Code, plus versioning like
GitLens"; decisions recorded in [[01 - Decisions]] round 5). Runs after M1.

## Owner decisions (round 5)
1. **AI stays external** — design §2 [owner] ("No AI built in. An assistant connects from outside")
   stands. External assistants connect over the built-in MCP server (verified end-to-end
   2026-12-27); an assistant in VS Code or any MCP client can already write/check/build mods.
   No built-in AI panel, no provider keys, no vendor lock-in.
2. **Debugger: headless VM debugger first** — breakpoints, step, inspect over `gtts-vm`; works
   without the game. In-game debugging deferred (needs GT Beyond §9 control extensions).
3. **Versioning: git-based, GitLens-style** — the window shells out to git on the plain project
   folder (design §4.1); `gtstudio new` initializes a git repo. The undo journal stays undo-only.
4. **Placement: this milestone (M1b)** — completion + debugger + versioning as one coherent
   milestone; M1 (window + MCP) stays shippable now.

## Ground (verified 2026-12-27)
- **Compiler**: `gtsc` exists and is delegated through `gtmod check`/`build` (M0, E2E-verified —
  GTTS compiles to `build/adc/scripts/main.adc`).
- **VM stepping**: `gtts-vm` exposes `step_thread(id, budget, host) -> VmResult<ThreadState>`,
  `run_thread`, and a `trace` module (`rust/gtts-vm/src/thread.rs`, `trace.rs`). **No breakpoint
  API yet.**
- **Source mapping**: annotation v2 persisted format maps bytecode to TypeScript source
  (GT-PC-dev note 30) — source-level breakpoints are possible through it [open: exact API, #19].
- **Projects**: plain folders, git-readable by design (§4.1).

## Tasks
- **T1 Editor completion.** Pin a manifest copy (shared with #15); `studio-core` completion query
  over the API manifest (module ids `gtts:*`, exported functions, event names — `gtmod::paths::
  ApiManifest` ground); `gtstudio complete` CLI + MCP tool + window popup in the Script workspace
  (vanilla TS, no bundler). CLI/window/MCP parity per design §4/§5.
- **T2 Debugger CLI.** `gtstudio debug run|break|step|state` over `gtts-vm` (git dep): run a
  compiled module headless, set breakpoints, step with `step_thread`, print `ThreadState`/trace as
  JSON. Tests with a fixture module. **Breakpoint API location resolved (round 6): extend `gtts-vm`
  in GT-PSP-Decomp — owner approved the repo change; the Studio re-pins its git dependency after.**
- **T3 Debugger surface.** MCP tools (`debug_run`, `debug_step`, `debug_state` — assistants are
  users of equal rank) and the window Debug panel, once the CLI proves the engine slice.
- **T4 Git versioning.** `gtstudio new` initializes a git repo with an initial scaffold commit
  (Main's call — owner can override); `gtstudio log`, `gtstudio blame <file>`, `gtstudio diff`
  wrap git with JSON output (CLI parity); window History/blame/diff views shell out to the same
  commands. Git absent on a user machine → loud diagnostic, never silent (#20).
- **T5 Completion UX.** Popup in the Script workspace editor, accept with Tab; candidates from T1.

## Open items (in [[21 - Open Questions]])
#19 annotation→source mapping API · #20 git-absence fallback · #15 runtime pinning (resolved
round 6: doctor now, bundle at M4 — the doctor command itself is an M1 task).

## Exit criteria
- Completion works in the window Script workspace, the CLI and over MCP.
- A fixture GTTS module runs headless under `gtstudio debug` with a breakpoint, steps, and prints
  state as JSON — same over MCP.
- `gtstudio new` produces a git repository; blame/log/diff work in the window and the CLI.

## Deliberately not in M1b
Built-in AI (owner kept §2 — external assistants over MCP), in-game debugging (GT Beyond §9),
a full LSP, journal-based version storage (rejected: duplicates git).
