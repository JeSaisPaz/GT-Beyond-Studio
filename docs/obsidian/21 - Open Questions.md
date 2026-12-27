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
| 15 | GTTS compiler runtime for the Studio product (pin declarations + define runtime) | dev runtime **defined and verified** (note 02); product pinning open | Main (M1 task) | pin declarations + define runtime | M1 editor/check off the dev machine |
| 16 | Editor completion | missing (no LSP) | Main (Studio) | build over GTTS compiler | M1 Script workspace |
| 17 | C20 scan rewrite scope under the owner's new Workshop rule | decided in principle (round 1) | owner re-approves the rewrite | security review with owner | M4 publish |
| 18 | Breakpoint API location: extend `gtts-vm` (GT-PSP-Decomp) vs Studio-side wrapper | [open] (round 5) | Main proposes, owner approves the repo change | recommendation recorded in [[11b - Plan M1b - Script Workspace]] T2: extend gtts-vm | M1b debugger |
| 19 | Annotation→source mapping API for source-level breakpoints | [open] (round 5) | Main | inspect annotation v2 persisted format (GT-PC-dev note 30) | M1b source-level breakpoints |
| 20 | Git absent on a user machine (versioning) | [open] (round 5) | Main | loud diagnostic + documented requirement; fallback decision | M1b versioning |

Resolved during grilling (kept here so they are not re-asked): Cloudflare >100 MB limit (proved,
note 02); car-id allocation (Workshop assigns blocks, round 2); takedown rule (takedown first,
round 3); build gate (lifted, round 1); MCP rights (owner's design stands, round 2); importer
sandbox (sandboxed helper, round 2); release gate (checks only, owner, round 1).
