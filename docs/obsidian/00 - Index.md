# GT Beyond Studio — vault index

Working notes of GT Beyond Studio (`GT-Beyond-Studio`), the mod-making program for GT Beyond.
Design: `docs/plans/2026-12-26-studio.md`. This vault follows the conventions of the GT-PC-dev
vault (`GT-PC-dev/obsidian`): numbered notes, `[[wiki links]]` inside this vault, plain paths for
cross-vault references.

Marks: **[owner]** decided by the owner. **[Main]** decided by Main where the owner left it open.
**[open]** must be proved before anything is built on it. **[inference]** not observed.
**[verified]** checked by Main against a source on 2026-12-27 (source named).

## Notes
- [[01 - Decisions]] — grilling rounds 1–4 (2026-12-27), owner decisions, overrides, Main's dissents and calls
- [[02 - Ground Truth 0.3.0]] — what is verified to exist at GT Beyond / GT-PSP-Decomp v0.3.0, with sources
- [[03 - Feature Matrix]] — the release instrument: each design §3 area × ground × unlock condition × milestone
- [[10 - Plan M0 - Spine]] — milestone M0: repository, Op spine, `gtstudio` CLI (in progress)
- [[11 - Plan M1 - Window and MCP]] — Tauri window, workspaces, MCP server (MCP done; window build pending webkit)
- [[11b - Plan M1b - Script Workspace]] — editor completion, headless VM debugger, git versioning (planned, grilling round 5)
- [[12 - Plan M2 - Cars and Pictures]] — importers, repair/fit/paint, `gt.car.v1`, pictures
- [[13 - Plan M3 - Menus Championships Sounds]] — menu editor, championships, sounds
- [[14 - Plan M4 - Publish and Release]] — publish, Workshop id blocks, upload, takedown, release gate
- [[20 - Format Proofs]] — proof-note register per import format; research protocol
- [[21 - Open Questions]] — every `[open]` / `[inference]` item, who proves it, what it blocks
- [[30 - Operations]] — the `Op` spine specification (M0 core)
- [[40 - Workflow]] — subagent-driven development: branches/worktrees, dispatch, review gates, ledger (adopted 2026-12-27)

## Plans (docs/plans/)
- `2026-12-26-studio.md` — the agreed design · `2026-12-26-studio-checklist.md` — milestone checklist
- `2026-12-27-m1-completion.md` — SDD execution plan (doctor, declaration pinning; branch dev/m1)
- `2026-12-27-v1-release.md` — **v1 release plan: scope, per-item checklists, execution queue, release gate**
- `2026-12-27-v1-script-tools.md` — SDD plan: completion engine, git versioning CLI, window surfaces
- `2026-12-27-gtts-vm-breakpoints-proposed.md` — proposed gtts-vm breakpoint API (issue #2 P0, owner-approved)

## Library
- [[Library/00 - Library Log]] — outside-source protocol and answers (AI-use policy check per source)

## Cross-vault references (GT-PC-dev/obsidian, private)
- `01 - Decisions.md` — project-wide owner decisions (2026-12-16…17), AI-restriction rule, milestones M0–M4
- `21 - Mod Platform Plan.md` — phases A–D, G, N; tasks C8/C15/C17/C19/C20/C21, G7–G14
- `22 - Limits.md` — proved game limits (car.id_16bit, 837 rows, save payload bound…)
- `55 - GTTS Libraries and VM.md` — GTTS design (shipped at 0.3.0)
