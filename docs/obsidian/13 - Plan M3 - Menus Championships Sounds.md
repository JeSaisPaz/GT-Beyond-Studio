# Plan M3 — Menus, Championships, Sounds

Back to [[00 - Index]]. All three areas build on verified 0.3.0 ground (note 02) and on the M1
window; their v1 inclusion still follows the feature matrix ([[03 - Feature Matrix]]).

## Menus
- Ground: `tools/gtts/page_layout.mjs` (page layout pieces like the game's garage/options pages,
  filled by `runtime/mod/gtts/pages.ts`), `gtts:ui openPage`/`ask`, main menu with multiple pages
  since 0.3.0.
- Studio work: place the game's building blocks with the mouse, own pictures and colours, the real
  result as preview (design §3). Menu pages compile to GTTS scripts so the sandbox's rules hold for
  them too (design §4.2). `menus/<page>.toml` on disk (design §4.1).
- Preview truth: the running game's picture, one button away (design §4).

## Championships
- Ground: `gtts:career` and `gtts:gameplay` declared at api 1.2.0 with examples (verified).
- Studio work: rounds, courses, opponents, prizes without programming (design §3);
  `championships/<id>.toml` on disk; compile to GTTS scripts (design §4.2).

## Sounds
- Build-side ground exists: `gtmod sounds.rs` checks what the game would refuse in `sounds/`;
  design §4.2 target format is OGG Vorbis (WAV/OGG/FLAC in).
- **Blocked on game-side**: the game cannot take sounds from a mod package at 0.3.0 (it plays the
  player's own files from the data folder `music/`). The Sounds workspace ships in v1 only if GT
  Beyond ships mod-sound reading (feature matrix); otherwise it is labelled "coming with the game"
  in the window rather than faked.

## Exit criteria
- A menu page and a championship are authored without programming, compile to GTTS, and run in the
  game with the mod active.
- Sounds either work end-to-end from the mod package or are explicitly marked blocked-on-game in
  the window and the release notes.
