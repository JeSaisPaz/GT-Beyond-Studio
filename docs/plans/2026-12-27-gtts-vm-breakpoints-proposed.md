# Proposed: gtts-vm breakpoint API (GT-PSP-Decomp) — issue #2 P0

Status: **proposed 2026-12-27** — owner approved extending `gtts-vm` (decisions round 6, #18
resolved). This plan lives in the Studio vault until the owner confirms the branch/workflow for
GT-PSP-Decomp; no changes have been made to that repo. Tracked publicly in GT-Beyond issue #2 (P0).
Unblocks: Studio M1b debugger (`gtstudio debug`, v1 plan section B).

## Ground (verified 2026-12-27)
- `rust/gtts-vm/src/thread.rs`: `step_thread(id, budget, host) -> VmResult<ThreadState>`,
  `run_thread`, `run_group` — budgeted stepping already exists; single-step = budget 1.
- `rust/gtts-vm/src/trace.rs`, `scheduler.rs`, `opcodes.rs` — trace and scheduling ground.
- No breakpoint API yet. Annotation v2 persisted format maps bytecode to TS source (GT-PC-dev
  note 30) — source-level breakpoints are follow-up #19.

## Proposed API (Main's sketch — owner can amend)
- `Breakpoint { id, pc, enabled }`; set/clear/list on the VM or scheduler.
- Hit reporting: a `ThreadState` variant (e.g. `BreakpointHit { thread, pc }`) or a Host callback —
  **open detail, Main's call at implementation**; must not alter execution semantics when no
  breakpoints are set (vanilla-equivalence test, per the repo's differential-test culture, note 55).
- Single-step via existing `step_thread` budget=1; state inspection via existing `ThreadState`/`trace`.

## Tasks (SDD format when executed in GT-PSP-Decomp)
- **T1**: API + unit tests in `gtts-vm`; vanilla-equivalence test (no breakpoints → identical
  execution/trace).
- **T2** (Studio repo, M1b T2): re-pin the Studio's gtmod/gtts-vm git dependency; `gtstudio debug
  run|break|step|state` CLI over the new API, JSON output, fixture-module tests.
- **T3** (Studio repo, M1b T3): MCP debug tools + window Debug panel.

## Open
- Hit-reporting shape (state variant vs Host callback) — Main's call at implementation.
- #19 annotation→source mapping for source-level breakpoints (follow-up).
