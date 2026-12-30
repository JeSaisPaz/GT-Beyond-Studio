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
| GT PSP cars (`3LDM` v2 with `3SXT`, `CAR4`) | **proved 2026-12-28**, see below | read from the files and the game's own code; all 837 cars converted and measured | owner's EU disc UCES01245 | nothing: `crates/studio-psp` |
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

## GT PSP cars: `3LDM` version 2, `3SXT`, `CAR4`
Status: **proved** for cars, wheels and interiors, 2026-12-28 (lane psp). Reader: `rust/carread` of GT-PSP-Decomp.
Checked sources: only the files of the owner's disc and the game's own code (`decomp/c`, addresses below). The older
vault notes were not opened. All numbers are little-endian, all offsets count from the start of the file.

### Which files a car has
`FUN_000982c0` loads them by the names in `FUN_0009cdd4`: `/car/hq/%s` with `/wheel/hq/%s` in the menus, `/car/race/%s`
with `/wheel/race/%s` on the course, `/car/interior/%s`, `/car/info/%s`. The name is the text number `VARIATION + 0` in
`UnistrDB.sdb`. `VARIATION` has one row for each colour: `+4` its number from 1 (the rows are **not** in that order),
`+12` its name, `+20` red, green, blue. 837 cars of `GENERIC_CAR` give 837 different names, each with all six files.

### `3LDM`
| At | What | Evidence |
|---|---|---|
| 0 / 4 / 8 / 12 | `3LDM`, size, address it was made for (0), version 2 | same in all 4,185 files; 8: `FUN_002f58f0` |
| 0x10 (u16), 0x30 | nodes, 0x30 bytes each; `+0x18` its program | `FUN_0043f6f4` |
| 0x14 (u16), 0xA8 | shapes, 0x20 bytes each | `FUN_002f4eb4`, `FUN_002f4bb4` |
| 0x48 | pictures (`3SXT`); 0 in interiors, which take the ones of the body in `car/race` | `FUN_00096100` |
| 0x84 | materials: offset, u16 per colour, u16 colours; 0x1C bytes each, colour after colour | `FUN_002f945c` |

**Nodes** of a body: 0 the car, 1 to 4 its shadows, 5 the simpler car (`car/race` only; `FUN_00097ab0` draws 5 in place
of 0 from afar). Of a wheel file: front left, front right, rear left, rear right (`FUN_000963c0`). Of an interior: 0 the
cabin, 3 and 4 the outside mirrors, drawn with a picture the game makes. The cabin is **a black shell around the
driver, with a bonnet of its own; the game draws it in place of the body** from the driver's seat.

**Programs** are bytes, run by `FUN_0043e6a0`. Used in cars: `00` end, `03 n` / `04 nn` draw a shape, `05 id n jumps`
choose by a state of the car (id 0: 1 while braking, `FUN_00096d18`), `08` choose by distance, `09` / `0A` jump, `0E` /
`0F` keep and restore the matrix, `10` / `11` matrix, `12` move, `13` scale, `44` move and scale, `41` blending. The rest
are colours, moving parts and chip settings; the lengths of all are in `model.rs`.

**Shapes:** `+0` list of the graphics chip (GE), `+4` fixes, `+8` size of the list with its points, `+12` (u16) fixes. A
fix is {place in the list << 8 | kind, value}, applied by `FUN_0034f258`: kind 0 address of points (from the list's
start), 1 material, 2 picture, 0x80 / 0x81 lights. All triangles are strips. Points: ten kinds occur; mostly u16 u/v
(/32768, **unsigned**), i8 normal, i16 position (/32768, scaled by the node). A few hold each point twice (moving
parts); the first is the one at rest. Where the list sets texture mapping to 2, the same strips are drawn again with a
picture of the surroundings: those are the shining surfaces, and no geometry of their own.

**Materials** are GE commands without their command bytes, which `FUN_0034e730` adds: glow, ambient, ambient alpha,
diffuse, specular, exponent (a float without its low byte), end.

**Pictures (`3SXT`):** `+0x14` / `+0x18` entries of 0x98 bytes, `+0x16` / `+0x1C` images of 0x20 (`+0` offset), `+0x26` /
`+0x2C` palettes of 12 (`+1` format, `+2` count, `+4` offset), `+0x30` the table of colours: u16 count, then one i16
palette for each picture and colour (`FUN_002f2dcc`). An entry has scale and offset of u/v at `+8`, GE words C2, C3, C5,
C7 at `+0x20`, `+0x24`, `+0x2C`, `+0x34`, dots a line at `+0x4C`, width and height as powers of two at `+0x4E` / `+0x4F`,
palette `+0x8A` when there is no table, image `+0x8E` (`FUN_0034e40c`). Formats in cars: 4 and 8 bit with palettes of
32-bit colours, 32 bit, DXT1, DXT5. Blend mode 0x76 takes the alpha twice: 0x80 is solid.

### `CAR4`
`+0x10` main part. In it `+0x40` / `+0x44` cameras of 0x20 bytes, each beginning with **minus** its position; number 26
is the driver's eye. `+0x58` / `+0x5C` the height the tops of the front and rear tyres never pass (`FUN_00096b88`).

### Space and wheels
A file's car drives towards -Z, +Y up, +X right, metres, ground at 0, the middle between the axles at 0. The Studio's
space is that turned half round. The right wheels are the left ones turned half round (`FUN_00097394`). Where the wheels
stand is **not** in the car's files: `CHASSIS + 4` is the wheelbase, `RACINGMODIFY + 2` and `+ 4` the track, in mm.

### Evidence by measure (all 837 cars, `work/lanes/v040/psp/`)
- Every file is read to the end of what it draws, no error, near, far and with interior; from the folder, `GT.VOL` and
  the disc image with equal results (three cars compared byte for byte).
- Front and rear overhang against `MODEL_INFO + 12` / `+ 16`: half of the cars within 0.1 mm, nine of ten within 10 mm.
  Height against `MODEL_INFO + 8`: half within 12 mm; the large differences looked at are open doors, wings, aerials.
- The free room at the wheel arches gives, without any table, the wheelbase of `CHASSIS`: half of the cars within
  53 mm, nine of ten within 140 mm. That is also what `read_car` uses when nobody gives it the tables. Every wheel stands inside its body.
- 16 cars drawn by a renderer that shares no code with the reader (`render.py`), next to `car/thumbnail_L`: same car, same
  colours, same details; colour number n is picture `.0(n-1)`.
- 6,000 damaged versions of real files, and every byte of a small car spoilt: no panic; the slowest took 0.5 s.

### Unknowns
- What the fields at `3LDM + 0x94`, shape `+0x0E` to `+0x1C` and `CAR4`'s other parts mean; no triangle depends on them.
- Moving parts (pop-up lights, wings) are read at rest only.
- Which other lights are which. Told by the files: brake lights (they change while braking) in about half of the cars.
  Guessed by place: glass low at the front or rear covers a light. Indicators and plates are part of the body's picture.
