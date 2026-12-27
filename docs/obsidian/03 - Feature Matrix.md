# Feature Matrix

Back to [[00 - Index]].

The release instrument (owner decision, round 1: **feature-matrix release**). The first public
version holds whatever the game can actually read at release time; each area unlocks when its
game-side ground lands. "Ground" columns are verified facts from [[02 - Ground Truth 0.3.0]] unless
marked [open]/[inference]. Game-side items belong to GT Beyond (design §9), not to this repo.

**Game-side prerequisites are tracked in GT-Beyond issue #2**
(https://github.com/JeSaisPaz/GT-Beyond/issues/2, filed 2026-12-27, label `enhancement`) —
priorities P0–P4, including the owner-approved `gtts-vm` breakpoint API (P0, in GT-PSP-Decomp).

| Area (design §3) | Studio side ground at 0.3.0 | Game side at 0.3.0 | Still missing | Unlocks when | Milestone |
|---|---|---|---|---|---|
| Scripts | `gtmod` check/build, GTTS compiler, manifest api 1.2.0 | GTTS VM runs mods | editor completion (no LSP exists) | M0 spine + M1 editor | M0/M1 |
| Car data | `gtts:data` (build path) declared; `gtmod data.rs` | record-level table patches at load | tuning-parts surface, table/form UI | M0 ops + M1 Data workspace | M0/M1 |
| Pictures | `gtmod pictures.rs`: SVG→PNG at build, game reads PNG | game reads HD packs by hash | pack per mod; click-to-find needs control extension | game-side per-mod packs + control "which picture is under the mouse" | M2 (blocked on game) |
| Menus | `tools/gtts/page_layout.mjs`, `gtts:ui openPage` | main menu has multiple pages (0.3.0) | mouse placement editor, real-result preview wiring | M1 window + editor over page functions | M3 |
| Championships | `gtts:career`, `gtts:gameplay` declared with examples | career scripts run | rounds/courses/opponents/prizes UI without programming | M3 editor over verified modules | M3 |
| Sounds | `gtmod sounds.rs` build-side check | plays player's own files from data `music/` | **game cannot take sounds from a mod package** | game-side mod-sound reading (GT Beyond §9) | M3 (blocked on game) |
| Cars | `3LDM` v2 largely understood (GT-PC-dev vault); glTF/FBX/OBJ normal | — | `gt.car.v1` + renderer, car id lift >837 (C8), dealers/brands, hidden cars, modern lighting, repair/fit/paint, LODs | proof notes ([[20]]) + game-side §9 items | M2 (blocked on game) |
| Test | launch contract + `--control` in `gtcore/src/launch.rs` | control socket exists | reload-a-mod, screenshot, picture-under-mouse over control | M1 wiring + game-side control extensions | M1/M2 |
| Publish | launcher `publish.rs` exists | Workshop approval flow | id blocks, upload in parts, C20 rewrite, takedown command | M4 tasks | M4 |
| Tracks | pictures replaceable (same as Pictures) | — | course-file writer, collision location [open] | after first version (owner) | post-v1 |

## Reading the matrix
- An area is **in v1** only when both its Studio side and its game side are green at release time.
- "Blocked on game" areas are scheduled in the Studio plan but their v1 inclusion depends on GT
  Beyond shipping the named game-side feature; the matrix is re-checked at every release candidate.
- The §10 success scenario (glTF car → fit → price/brand → drive → publish → install/remove/
  reinstall) can only pass when Cars + Publish + the game-side car features are all green.
