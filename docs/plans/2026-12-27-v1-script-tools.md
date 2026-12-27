# V1 script tools — execution plan (SDD)

Part of the v1 release plan (`2026-12-27-v1-release.md`, sections B and I). SDD format; workflow
`docs/obsidian/40 - Workflow.md`. Branch: `dev/v1-script-tools` (worktree to be created at
dispatch). Depends on: M1-completion Task 2 (declaration pinning) for Task 1's manifest source.

## Global Constraints

- One apply path: every project mutation through `studio_core::op::apply` / `run_op` (design §4).
- JSON on stdout, exit 0/1/2 as `gtmod`; diagnostics reuse `gtmod::json::Diagnostic` shapes.
- Shared code from GT-PSP-Decomp pinned `v0.3.0`; pinned declaration assets from M1-completion
  Task 2 are the data source (no new copies).
- Trust boundary: project files are stranger input; malformed → diagnostic, file untouched.
- Parity rule (design §4/§5): every window action lands as CLI command + MCP tool **within the same
  plan** — tasks may sequence CLI/MCP before window surfaces (Task 3), all on one branch and
  reviewed together at plan end.
- Tests gate everything: `cargo test --workspace --exclude studio-window` green; tests control
  their environment (temp git repos, pinned assets) and never depend on machine state.
- Git absence on a user machine → loud diagnostic with fix hint, never silent (#20).
- Commits on the plan branch only; merge to main asks the owner first. No subagents inside
  subagents.

---

## Task 1: completion engine (CLI + MCP)

---

Source: the pinned `gtts-manifest.json` (M1-completion Task 2 assets) — module ids (`gtts:*`),
exported types/functions, event names (`gtmod::paths::ApiManifest` ground).

1. `studio-core` completion query: given a prefix (and optional module context), return ranked
   candidates `{ label, kind, detail }` as JSON. Reads the pinned manifest via the Task-2 assets
   function; no network, no machine state.
2. `gtstudio complete <prefix>` CLI command: JSON candidates on stdout, exit 0/2.
3. MCP tool `complete` (same query) — assistants are users of equal rank.
4. Tests: candidates from the pinned manifest (module ids, a known function name, event names);
   empty prefix behavior defined; unknown module context → empty list, not an error; manifest
   missing → diagnostic, exit 1.

---

## Task 2: git versioning CLI

---

Git-based versioning (owner decision, round 5): the project folder is a plain git-readable folder
(design §4.1); the CLI wraps git with JSON output.

1. `gtstudio new` initializes a git repo in the new project and makes an initial scaffold commit
   (Main's call, round 5 — owner can override). If git is absent: project still created, loud
   diagnostic naming the missing git (#20).
2. `gtstudio log [--project DIR]` — commit history as JSON (`git log` wrapper).
3. `gtstudio blame <file> [--project DIR]` — per-line blame as JSON.
4. `gtstudio diff [--project DIR]` — working-tree diff as JSON/text.
5. Tests: temp git repos (init, commits) — history/blame/diff shapes; git-absent simulation
   (PATH without git) → diagnostic, exit 1, project still created for `new`.

---

## Task 3: window surfaces (after Tasks 1–2)

---

1. Script workspace completion popup (vanilla TS, accept with Tab) calling `complete`.
2. History panel: git log view; blame view on file select; diff view — calling the Task-2 commands.
3. Window build verification (`cargo build -p studio-window`) + tsc frontend check.

## Open items carried
- #19 annotation→source mapping (debugger follow-up, separate plan).
- #20 git-absence fallback beyond the loud diagnostic (owner can amend).
