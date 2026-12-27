# M1 completion — execution plan (subagent-driven development)

Execution plan for the remaining M1 work, in SDD format (Global Constraints + numbered Task
sections). Spec authority: `docs/plans/2026-12-26-studio.md`, `docs/obsidian/01 - Decisions.md`,
`docs/obsidian/11 - Plan M1 - Window and MCP.md`, `docs/obsidian/30 - Operations.md`.
Branch: `dev/m1` (worktree `../ModStudio-m1`). Ledger: `.superpowers/sdd/2026-12-27-m1-completion/progress.md`.
Workflow: `docs/obsidian/40 - Workflow.md`.

## Global Constraints

- **One apply path**: every project mutation goes through `studio_core::op::apply` / `run_op`
  (design §4). No second mutation route, in any surface.
- **Output contract**: JSON on stdout, exit 0 ok / 1 failure / 2 usage — as `gtmod` (design §5).
  Diagnostics reuse `gtmod::json::Diagnostic` shapes and codes.
- **Shared code**: `gtcore`/`gtmod`/`hdart` come from GT-PSP-Decomp as a git dependency pinned to
  tag `v0.3.0`; nothing is copied (design §4). Declaration *data* files (`api/*.d.ts`,
  `gtts-manifest.json`) may be pinned into the Studio repo deliberately, with the re-pin procedure
  documented (Task 2).
- **Trust boundary**: project files are stranger-controlled input; a malformed file yields a
  diagnostic and stays byte-identical.
- **Tests gate everything**: `cargo test --workspace --exclude studio-window` must stay green
  (the window package needs webkit + `npm ci` in its `ui/`; CI excludes it). New logic gets tests;
  tests must not depend on machine state (control env in the test).
- **Honest stubs only**: anything unimplemented exits 2 with `E_NOT_IMPLEMENTED` naming the
  milestone. No fake success.
- **Commits**: on `dev/m1` only, with the standing commit format (Mistral Vibe suffix). Merge to
  `main` asks the owner first.
- **No subagents inside subagents** (implementer contract).

---

## Task 1: `gtstudio doctor`

---

Add a `doctor` command to `apps/gtstudio` (round-6 decision, open question #15): it checks the
machine's GTTS toolchain and explains how to fix what is missing.

Checks, each reported as `{ name, ok, detail, fix }`:
1. `node` — on `PATH` or at `GT_NODE`; report the version; fix hint if missing (node 22+ required,
   per GT-PSP-Decomp `docs/modding.md`).
2. `typescript` — resolvable for the GTTS compiler: `NODE_PATH` set and containing a `typescript`
   package, or resolvable from the GT repo root (`tools/adhoc/node_modules`); fix hint:
   `npm ci --prefix tools/adhoc` in the GT-PSP-Decomp root + `NODE_PATH` export.
3. `gt_repo` — `GT_REPO_ROOT` set and containing `api/gtts-manifest.json` and `tools/gtts/gtts.mjs`;
   if unset, report that `gtmod` falls back to its own cargo git checkout (works on this machine,
   fragile elsewhere) with the fix hint.
4. `git` — on `PATH` (needed by M1b versioning); fix hint if missing.

Output: JSON `{ ok, command: "doctor", checks: [...], diagnostics: [] }` on stdout; exit 0 when
every check is ok, 1 when any check fails (fix hints in `detail`/`fix`), 2 on usage errors.
Files: `apps/gtstudio/src/doctor.rs` (new), one command arm in `apps/gtstudio/src/main.rs`,
`apps/gtstudio/tests/doctor.rs` (new). Tests control the environment (e.g. a `PATH` without node)
so they pass on any machine; assert JSON shape, per-check `ok` values and exit codes. Do not
depend on this machine's actual node/GT_REPO_ROOT state.

---

## Task 2: pin the GTTS declarations into the Studio

---

Resolve the M0 `shortcut:` limit for `gtstudio new` (it currently relies on `gtmod` finding
`api/` through its cargo git checkout or `GT_REPO_ROOT`).

1. Commit the declaration data files from the pinned `v0.3.0` tag into the Studio repo at
   `apps/gtstudio/assets/api/`: `gtts-lib.d.ts`, `gtts.d.ts`, `gtts-manifest.json` (data files,
   not code — design §4 "nothing is copied" covers `gtcore`/`gtmod`/`hdart` code). Document the
   re-pin procedure in `apps/gtstudio/assets/api/README.md`: on every gtmod tag bump, re-copy from
   the new tag and commit together with the Cargo pin change.
2. `gtstudio new` writes the project's `types/` from these pinned assets (after the `gtmod new`
   delegation), so scaffolding works without `GT_REPO_ROOT`. Keep delegating the rest of `new` to
   `gtmod` unchanged.
3. Add a `studio-core` (or gtstudio) function returning the pinned asset bytes/paths for reuse
   (completion engine M1b T1 will read the manifest from here).
4. Extend `doctor` (Task 1) with a fifth check `pinned_assets`: the committed assets match the
   pinned gtmod tag's `api/` files (compare against `gtmod::paths::repo_root()` when available;
   if the repo root is unavailable, report `ok: false` with a fix hint, never silently pass).
5. Tests: assets exist and parse; `new` on a machine-state-independent env produces `types/`
   matching the pinned assets; the assets-match check fails loudly when the pinned tag moves
   (simulate by pointing at a temp dir with a modified file).

Interface note for the preflight: Task 2 extends Task 1's `doctor` — sequential tasks on one
branch, Task 2 builds on Task 1's commit.
