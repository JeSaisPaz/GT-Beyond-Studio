# Plan M4 — Publish and Release

Back to [[00 - Index]]. Owner decisions from grilling rounds 1–3 are binding here; Main's dissents
are recorded in [[01 - Decisions]].

## Publish
- One button sends the mod to the Workshop; ground: the launcher's `publish.rs` (verified).
- **Car-id blocks (owner, round 2)**: at first publish the Workshop assigns the mod a car-id block
  above 837 (u16 space); local base id in `studio.toml` checked at build; launcher refuses/warns on
  clash at install.
- **Upload in parts**: single requests above 100 MB are refused on Free/Pro Cloudflare plans
  (verified, note 02); above ~100 MiB use multipart (parts ≥ 5 MiB) or presigned S3 URLs. 250 MB
  mods (owner) therefore upload in parts; today's limits (64 MiB per file, 256 MiB unpacked) must
  follow (design §8).

## Workshop rule change (owner, round 1) — C20 rewrite
- The owner's new rule wins: Workshop mods may carry console-game assets with the author's source
  statement shown on the mod page; the owner approves each mod personally.
- C20 (GT-PC-dev plan task: upload scanning with game-asset rejection by signature — GT.VOL, ISO,
  TXS3, 3LDM, SpecDB — and hash deny-list) must be **rewritten**: keep manifest validation, safe
  extraction limits, malware scanning; remove game-asset rejection for car formats per the owner's
  rule. Main's dissent (recipes-only) is recorded; the security review of the rewrite should happen
  with the owner explicitly re-approving the reduced scanning.
- Source statement: the author states the source of his models; it is shown on the mod's page
  (design §8, owner).

## Complaints (owner, round 3): takedown first, always
- Any justified complaint → the mod comes down first, owner review after. Overrides design §8.
- Deliverables: contact address on the website, the existing report list (C21 ground), and **one
  command that takes a mod down** (e.g. `gtstudio admin takedown <mod-id>` on the server side).

## Release gate (owner, round 1)
- Published without the owner's test once every check passes. Main's dissent recorded; the §10
  success scenario remains the acceptance target and is automated where possible:
  glTF car → fit → price/brand → drive → publish → install → buy → remove mod (save stays usable,
  car hidden) → reinstall (car back). The hidden-car rules (no selling/trading/overwriting a hidden
  car) are game-side (§9) and need GT Beyond tests.

## Release logistics (Main's calls, [[01 - Decisions]])
- Windows and Linux the same day; Linux ships with the same "not tested on a real desktop" note the
  game carries — not silently.
- English, French, Spanish, Chinese; translation logistics is a release task with the owner.
- The launcher's licence (`LicenseRef-MITNC-1.0`); fan-project disclaimer as in the GT Beyond README.
- First public version = whatever the feature matrix shows green at release time (owner, round 1:
  feature-matrix release), track import excluded (owner, design §3).

## Exit criteria
- The §10 scenario passes end-to-end (automated where possible) on Windows and Linux.
- Takedown command proven on a scratch mod; upload of a >100 MB mod proven in parts.
