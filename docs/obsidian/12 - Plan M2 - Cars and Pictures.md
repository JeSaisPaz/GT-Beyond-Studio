# Plan M2 — Cars and Pictures

Back to [[00 - Index]]. The riskiest milestone; owner decision (round 2): **proof before importer**
— no importer is built on an unproven format (register: [[20 - Format Proofs]]).

## Sandboxed helper (owner decision, round 2 — design before code)
Every importer (glTF, FBX, OBJ, SVG, TGA, JPEG, WAV, OGG, FLAC, proprietary GT formats) runs in a
helper process with: no network, file access limited to the input file and the output directory,
and a whitelisted SVG subset. Ground: the owner's 173-byte SVG test of 26 December read another
file; the same hole would exist on the author's machine, not only in the game (design §4.2).
Contract to write before the first importer: spawn rules, capability flags, crash isolation
(a panicking parser never takes the Studio down), size/time limits, and the diagnostic shape.

## Importers (in order)
1. **glTF, FBX, OBJ** — normal formats; sandboxed helper from day one.
2. **GT PSP `3LDM` v2** — header, shapes, display lists, textures understood in large part
   (GT-PC-dev vault); materials (196 bytes each) not understood [open] — proof note first.
3. **MDL3 (GT5 Prologue/GT5/GT6)**, **GT4/TT/GT3**, **GT1/GT2**, **GT Sport/GT7 files** — each
   [open]; owner has material for all families (round 3); proof note with evidence before each
   importer; GT Sport/GT7 carries "no promise" (design §6.1).

## Car operations (design §6.3, §6.4)
- Repair: holes, flipped faces, double points, broken normals; one click, with a list of what
  changed (owner).
- Fit: size, position, wheels, lights, windows, number plate, driver (owner).
- Paint and materials: colours, metal, glass, chrome, stickers (owner).
- Simpler versions (LODs) made automatically (owner).
- Blender send/take-back, names and materials kept (owner).
- Driving data: from a similar game car or from zero; from zero the Studio fills drivable values
  and marks defaults (extends the M0 `defaulted` mechanism, §6.4); imported GT car data taken over
  where readable.
- `studio-mesh` crate is created here, when repair/fit first need it (not before).

## gt.car.v1 (design §4.2)
Writer in the Studio: one file per car, vertex/index buffers, materials, LODs, fixed layout, every
offset checked. The renderer is GT Beyond work (§9) — the feature matrix gates "drive" on it.
Modern lighting: setting "Car lighting: Original / Modern", Original default for original cars
(Main's call so nobody's game changes by an update); imported cars always Modern (owner).

## Pictures
- Replacement of car paint, track, menu, logo pictures; build-side ground exists (`gtmod
  pictures.rs`, SVG→PNG).
- Per-mod packs and click-to-find in the running game are **blocked on game-side** work (§9):
  pack-per-mod reading, control extension "which picture is under the mouse" (feature matrix).

## Car ids
Workshop assigns blocks above 837 at first publish (owner decision round 2); local base id declared
in `studio.toml`, clash checked at build; launcher refuses/warns at install. The 16-bit record limit
is proved (GT-PC-dev note 22, car.id_16bit); the C8/C6 lift is GT Beyond work.

## Exit criteria
- A free glTF car imports through the sandboxed helper, is repaired/fitted/painted, gets price and
  brand through ops, and builds into a package with a checked `gt.car.v1`.
- Every importer used has a proof note (or is a normal open format) and runs sandboxed.
