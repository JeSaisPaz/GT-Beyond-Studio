# Plan M0 — Spine

Back to [[00 - Index]]. Owner decision (round 2): **spine first**. Status: **done 2026-12-27**
(evidence below).

## Goal
The one set of operations exists and is provable from the command line: `studio-core` applies typed
`Op`s with undo; `gtstudio` exposes `new`, `check`, `build`, `test`, `publish`, `op` with JSON on
stdout and exit 0/1/2 as `gtmod`; a project on disk follows design §4.1. Window and MCP (M1) will
call the same functions — that is the point of the spine.

## Tasks
- **T1 Repository.** Cargo workspace (`crates/studio-core`, `apps/gtstudio`), README, `.gitignore`,
  this vault, design doc + checklist under `docs/plans/`. CI: `cargo test` on push (added when the
  public repo exists).
- **T2 Op spine** (spec: [[30 - Operations]]). `Op` enum with typed args (serde JSON), one `apply`
  path, undo journal at `.studio/undo.jsonl`, atomic writes (temp file + rename). M0 ops:
  `add_car`, `set_car_data` (price, power, weight; defaulted-fields marked per design §6.4), `undo`.
- **T3 Project layout.** `gtstudio new` delegates to `gtmod new` (mod.toml, scripts/main.ts,
  tsconfig, types/) then adds the Studio layer: `studio.toml` (format version, open pages),
  `cars/`, `pictures/`, `menus/`, `championships/`, `sounds/`, `build/`, `.studio/`.
- **T4 check/build delegation.** `gtstudio check|build` call `gtmod::execute` (git dependency pinned
  to tag `v0.3.0`, design §4 "shared code, nothing copied"). Known limit recorded in code with a
  `shortcut:` comment: gtmod locates `api/` + `tools/gtts/` via its own checkout or `GT_REPO_ROOT`,
  and the GTTS compiler needs node + `typescript` at runtime. M1 must pin the Studio's own
  declarations copy and define the compiler runtime.
- **T5 Honest stubs.** `test` → exit 2, JSON diagnostic "game-control wiring is M1";
  `publish` → exit 2, "publish is M4". No fake success.
- **T6 Tests.** Layout creation; add_car/set_car_data/undo round trip; defaulted marks; malformed
  `car.toml` → diagnostic, file untouched (trust boundary); missing car → diagnostic; CLI exit codes
  0/1/2 and JSON parseable on stdout; check delegation contract.
- **T7 Sandboxed-helper design note** (owner decision round 2): the helper-process contract is
  written down in [[12 - Plan M2 - Cars and Pictures]] before the first importer exists; no
  importer code in M0.

## Exit criteria
- `cargo test` green in the workspace.
- End-to-end on a scratch project: `gtstudio new` → `op add_car` → `op set_car_data` → `op undo` →
  `gtstudio check`, each printing JSON and exiting 0 (or the documented 1/2), with the project
  folder matching design §4.1.
- Every `[open]` item this milestone touches is either proved or listed in [[21 - Open Questions]].

## Deliberately not in M0 (named, not forgotten)
Window (M1), MCP (M1), any importer or mesh code (M2), menu/championship editors (M3), publish and
Workshop integration (M4), `studio-formats`/`studio-mesh` crates (created when their first user
lands), track import (post-v1, owner).

## Evidence (2026-12-27)
- `cargo test --workspace`: 12 tests green (7 spine + 5 CLI): layout, add_car/set_car_data/undo
  round trip with default marks, malformed `car.toml` byte-identical, missing car diagnostic,
  unknown op/field rejection, u16 id limit, empty-journal undo, CLI exit codes 0/1/2, honest stubs.
- End-to-end on a scratch project (node 22 + `npm ci --prefix tools/adhoc` + `GT_REPO_ROOT` +
  `NODE_PATH`, see note 02): `new` → `op add_car` → `op set_car_data` (price 12000, default mark
  cleared) → `undo` (price 0, mark restored, journal correct) → `check` exit 0 with all checks true
  and `scripts: 1` → `build` exit 0 producing `build/adc/scripts/main.adc` (real GTTS → Adhoc v12
  compilation through the delegated gtmod). `test` stub exits 2 with `E_NOT_IMPLEMENTED`.
- Project tree matches design §4.1 plus gtmod's scaffold files.
