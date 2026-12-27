# Open Questions

Back to [[00 - Index]]. Every `[open]` / `[inference]` item from the design and the grilling, who
proves it, and what it blocks. Rule (design marks): **[open] must be proved before anything is
built on it.**

| # | Item | Mark | Who proves | Proof method | Blocks |
|---|---|---|---|---|---|
| 1 | GT PSP `3LDM` v2 materials (196 bytes each) | [open] | Main (RE from owner's disc) | proof note per [[20]] template | M2 GT PSP importer (rest is largely understood) |
| 2 | `MDL3` family (GT5P/GT5/GT6) big-endian | [open] | Main | proof note; owner material available | M2 importer for GT5/GT6 |
| 3 | GT4/TT/GT3 formats | [open] | Main | proof note; owner material available | M2 importer |
| 4 | GT1/GT2 formats | [open] | Main | proof note; owner material available | M2 importer |
| 5 | GT Sport/GT7 extracted files | [open], no promise | Main | proof note; owner files available | M2 importer |
| 6 | Track collision location | [open] | Main (GT Beyond side) | EBOOT/disc RE | track import (post-v1) |
| 7 | Course-file writer | [open] | Main (GT Beyond side) | RE + writer design | track import (post-v1) |
| 8 | PS3 key reading from user's own (unlocked) copy | [open] | Main | test on owner's copy; design §6.2 | §6.2 unpack-without-question for PS3 |
| 9 | PS1/PS2 discs need no keys | [inference] | Main | observe on owner's discs | §6.2 for PS1/PS2 |
| 10 | Per-mod HD picture packs | missing game feature | GT Beyond (§9) | game-side task + tests | M2 Pictures v1 inclusion |
| 11 | Sounds from a mod package | missing game feature | GT Beyond (§9) | game-side task + tests | M3 Sounds v1 inclusion |
| 12 | `gt.car.v1` renderer | missing game feature | GT Beyond (§9) | game-side task + tests | M2 "drive" |
| 13 | Cars above 837 (C8 lift), brands/dealers, hidden cars, modern lighting | missing game features | GT Beyond (§9) | plan tasks C8/C6 + new | M2/M4 car features |
| 14 | Control extensions: reload mod, screenshot, picture-under-mouse | partial (`--control` exists) | GT Beyond (§9) + M1 wiring | control protocol extension | M1 Test workspace, M2 click-to-find |
| 15 | GTTS compiler runtime for the Studio product | **resolved round 6**: require node now + `gtstudio doctor`; bundle node+typescript into the installer at M4 release | Main | doctor command in M1; bundling task in M4 | M1/M4 |
| 16 | Editor completion | missing (no LSP) | Main (Studio) | build over GTTS compiler; source = API manifest (M1b T1) | M1b Script workspace |
| 17 | C20 scan rewrite scope under the owner's new Workshop rule | **resolved round 6**: allow everything — asset formats, asset hashes AND the 71 game scripts; Main's narrower recommendation (scripts protected) recorded in decisions round 6 | owner re-approves at M4 security review | M4 rewrite + review | M4 publish |
| 18 | Breakpoint API location | **resolved round 6**: extend `gtts-vm` in GT-PSP-Decomp; owner approved the repo change; Studio re-pins after | Main implements in gtts-vm | M1b T2 | M1b debugger |
| 19 | Annotation→source mapping API for source-level breakpoints | [open] (round 5) | Main | inspect annotation v2 persisted format (GT-PC-dev note 30) | M1b source-level breakpoints |
| 20 | Git absent on a user machine (versioning) | [open] (round 5) | Main | loud diagnostic + documented requirement; fallback decision | M1b versioning |
| 21 | `gtstudio new` still needs GT_REPO_ROOT or a cargo checkout: gtmod's own `new` reads `api/*.d.ts` from its repo_root before the Studio layer runs (found by implementer-t2, Task 2) | [open] (SDD Task 2, 2026-12-27) | owner approves a GT-PSP-Decomp change (e.g. gtmod accepts an api-dir parameter / GT_API_DIR env) | proposal to owner; doctor's gt_repo + pinned_assets checks surface it loudly meanwhile | v1 foundation (A); check/build env independence |

Resolved during grilling (kept here so they are not re-asked): Cloudflare >100 MB limit (proved,
note 02); car-id allocation (Workshop assigns blocks, round 2); takedown rule (takedown first,
round 3); build gate (lifted, round 1); MCP rights (owner's design stands, round 2); importer
sandbox (sandboxed helper, round 2); release gate (checks only, owner, round 1); AI interactivity
(§2 kept — external assistants over MCP, round 5); debugger shape (headless VM first, round 5);
versioning model (git-based, round 5); M1b placement (round 5); **publish flow (one-click submit,
gated go-live, round 6); C20 scope (allow everything incl. the 71 scripts, round 6); breakpoint API
(extend gtts-vm, round 6); compiler runtime (require node now + doctor, bundle at M4, round 6)**.
