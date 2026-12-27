# Format Proofs

Back to [[00 - Index]]. Owner decision (round 2): **proof before importer** — no importer is built
on an unproven format. This note is the register; each proof gets its own note (or a section here
with evidence) before its importer starts.

## Research protocol (binding)
1. **Owner's instruction (round 3)**: look online first, to not re-do other projects' work —
   "absolutely anything that could help us before doing anything".
2. **Main's boundary (round 4, recorded in [[01 - Decisions]])**: sources whose terms prohibit AI
   use (PDTools, GTAdhocToolchain, GTSpecDB, GTToolsSharp and similar) are not read, run or copied
   by Main, despite the owner's override — the override cannot waive third parties' terms. Allowed:
   the owner's own disc files, reverse-engineering from the files, and online sources that pass the
   AI-use policy check (wikis, community docs without AI restrictions, papers).
3. Every outside source is checked for AI-use policy BEFORE use and recorded in
   [[Library/00 - Library Log]] with date, source, verdict (the GT-PC-dev Librarian protocol).
4. Evidence standard: a proof note states the format's layout with offsets/sizes, the evidence
   (file, address, test), and what remains unknown. "Same family as X" is a hypothesis, not a proof.

## Register
| Format | Status | Evidence so far | Material | Blocks |
|---|---|---|---|---|
| glTF / FBX / OBJ | normal open formats | public specifications | any author file | M2 importers (sandboxed) |
| GT PSP `3LDM` v2 | largely understood | GT-PC-dev vault: header, shapes, display lists, textures | owner's EU disc UCES01245 | M2 importer; **materials (196 B each) still [open]** |
| `MDL3` (GT5 Prologue/GT5/GT6) | **[open]** | "same family, big-endian" is [inference] until proved | owner has GT5/GT6 material (round 3) | M2 importer for these games |
| GT4 / Tourist Trophy / GT3 | **[open]** | none | owner has material | M2 importer |
| GT1 / GT2 | **[open]** | none | owner has material | M2 importer |
| GT Sport / GT7 files | **[open]**, no promise (design §6.1) | none | owner has extracted files | M2 importer |
| Track collision location | **[open]** (design §3) | none | GT PSP disc + EBOOT | track import (post-v1) |
| Course-file writer | **[open]** (design §3) | no writer exists | GT PSP disc | track import (post-v1) |
| PS3 packed-asset key reading | **[open]** (design §6.2) | "expected to work for unlocked copies" | owner's PS3 copies | §6.2 unpack-without-question for PS3 games |
| PS1/PS2 discs need no keys | **[inference]** (design §6.2) | not observed | owner's discs | §6.2 for PS1/PS2 games |
| Cloudflare >100 MB single upload | **proved 2026-12-27** | note 02: 100 MB Free/Pro; multipart/presigned above | — | M4 upload design (resolved) |
| Car id 16-bit record | **proved** (GT-PC-dev note 22, car.id_16bit) | u16 in owned-car record + lists | — | M2/M4 id blocks (resolved by owner decision round 2) |

## Proof-note template
```
Format: <name>
Status: [open] -> proved / refuted
Layout: <offsets, sizes, endianness>
Evidence: <file + offset, test run, command>
Unknowns: <what is still not understood>
Checked sources: <Library log entries>
```
