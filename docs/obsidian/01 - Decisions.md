# Decisions

Back to [[00 - Index]].

Grilling rounds 1–4 with the owner on 2026-12-27, on the design of `docs/plans/2026-12-26-studio.md`
(itself agreed 2026-12-26 in four rounds). Format follows the GT-PC-dev vault: owner decisions marked
**[owner]**, Main's calls **[Main]**, dissents recorded where Main advised against and the owner
decided otherwise. Questions were put with Main's recommendation marked; the owner's answer is
quoted where it matters.

## Round 1

1. **Gate lifted; build now [owner]**. The design's order ("nothing of the Studio is built before the
   big GTTS version and the second menu page are out") is overridden. Owner: *"The 0.3.0 is already
   out so GTTS already meets our necessities I believe, and we will start building with mistral, it
   will work as a showcase for mistral's power in real conditions."*
   - Main verified both gate conditions shipped in v0.3.0 (2026-12-27): the GTTS manifest at api
     1.2.0 declares 16 modules including `gtts:career`, `gtts:gameplay`, `gtts:data`, `gtts:ui`,
     `gtts:sound`; the 0.3.0 release notes ship "more pages in the main menu" (the second menu page).
     See [[02 - Ground Truth 0.3.0]]. "Meets our necessities" holds for the script-side ground; the
     game-side gaps (sounds from a mod, `gt.car.v1`, car id lift…) remain and are tracked in
     [[03 - Feature Matrix]], not assumed away.
2. **Vault location [owner]**: `ModStudio/docs/obsidian` — this vault. (Alternatives: the private
   GT-PC-dev vault, or public from day one. Main recommended this vault; owner chose it.)
3. **Workshop content rule — the owner's new rule wins [owner]**. The design §6.1/§6.2/§8 (import cars
   from GT5/GT6/GT4…, repack into a mod, publish; author states the source; owner approves each mod)
   overrides the earlier rounds 3–4 decision *"shared mods never carry Sony/Polyphony assets"* and
   task C20's upload scanning as written (game-asset rejection by signature and hash deny-list).
   Consequences, accepted by the owner: C20 must be rewritten (M4 task); ripped console assets may
   sit on the owner's server with his personal approval; legal exposure rises. **Main's dissent**
   (recorded, not acted on): Main recommended recipes-only for the Workshop, or deferring other-GT
   import pending legal review.
4. **Sequencing [owner]: feature-matrix release.** v1 scope = whatever the game can actually read at
   release time; each Studio area unlocks when its game-side feature lands. Instrument:
   [[03 - Feature Matrix]]. (Alternatives rejected: section 3 as a fixed contract; thin slice only.)
5. **Release gate [owner]: keep the design's decision** — published without the owner's test once
   every check passes. **Main's dissent** (recorded): Main recommended at least one human run of the
   §10 success scenario by someone who did not build it; the §10 scenario remains the acceptance
   target and is automated where possible (M4).

## Round 2

1. **First milestone [owner]: spine first.** M0 = repository + vault + CI + the operation spine
   (`studio-core`, typed `Op`, undo) + `gtstudio` CLI (`new`, `check`, `build`, `test`, `publish`,
   `op`; JSON; exit 0/1/2) covering scripts + car data; project layout per design §4.1. Window and
   MCP come at M1 on the stable spine. Plan: [[10 - Plan M0 - Spine]].
2. **MCP rights [owner]: keep as designed.** A connected assistant may do everything, publishing
   included; the only limit is outside (owner approval at the Workshop); no Studio-side guard.
   **Main's dissent** (recorded): Main recommended a project-scoped token plus a window confirmation
   for MCP-originated publish/test, because mod files are stranger-controlled input and prompt
   injection through them reaches an assistant holding full rights on the author's machine. The owner
   accepted this risk knowingly.
3. **Format proofs [owner]: proof before importer.** v1 importers: glTF/FBX/OBJ + GT PSP `3LDM` v2.
   Every other proprietary format gets a vault proof note with evidence BEFORE its importer is
   built. Register: [[20 - Format Proofs]].
4. **Car-id allocation [owner]: the Workshop assigns blocks.** At first publish the Workshop assigns
   the mod a car-id block above 837 (inside u16 space; the 16-bit record limit is proved, GT-PC-dev
   `22 - Limits.md` car.id_16bit); the launcher refuses or warns on clash at install; local
   development declares a base id in `studio.toml`, checked at build.
5. **Importer sandbox [owner]: sandboxed helper process.** All importers (SVG, FBX, OBJ, glTF, TGA,
   WAV/FLAC, proprietary GT formats) run in a helper process with no network and file access limited
   to the input file and output directory; SVG through a whitelisted subset. Ground: the owner's own
   173-byte SVG test of 26 December read another file.

## Round 3

1. **Material availability [owner]**: material for all listed families can be made available —
   GT5/GT6, GT4/TT/GT3, GT1/GT2, GT Sport/GT7 files, GT PSP — plus the instruction: *"Look online to
   not re-do any other projects or documentation, absolutely anything that could help us before doing
   anything."* The online-research half of this answer conflicted with the standing AI-restriction
   rule; see round 4.
2. **Complaints [owner]: takedown first, always.** Overrides design §8 (owner reviews first, mod
   stays online). Any justified complaint → the mod comes down first, owner review after. The
   one-command takedown tool is an M4 deliverable ([[14 - Plan M4 - Publish and Release]]). Main's
   original advice accepted.

## Round 4

1. **AI-restriction rule — owner overrode it [owner]**, asked directly: *"Does that rule still bind my
   online research for the format proof notes?"* Answer: **"Override the rule"** (the option that
   allowed reading AI-restricted sources such as Nenkai's PDTools, GTAdhocToolchain, GTSpecDB,
   GTToolsSharp, whose licences/AGENTS.md prohibit AI reading, processing or use).
   **Main's boundary** (recorded, mirrors the project's existing pattern "Main told the owner so and
   does not do it"): Main will not read, run or copy sources whose terms prohibit AI use. The owner's
   override is his decision for his project, but it cannot waive third parties' terms, and Main is
   the agent that would perform the reading. Format research therefore uses: the owner's own disc
   files, reverse-engineering from the files, and online sources that pass the AI-use policy check
   (wikis, community documentation without AI restrictions, papers), each recorded in
   [[Library/00 - Library Log]]. This still serves the owner's goal — not re-doing existing work —
   through allowed sources. If the owner wants a restricted source consulted, he reads it himself.

## Main's calls (owner left these open) [Main]

- **Undo scope**: every file-mutating `Op` is undoable through the journal (`.studio/undo.jsonl`);
  `build/` outputs are regenerable and not undoable; `check`/`test` change nothing.
- **Undo journal location**: `<project>/.studio/undo.jsonl` (design §4.1 has no slot for it;
  `studio.toml` holds format version and open pages only, per design).
- **Editor completion**: built by the Studio over the GTTS compiler; no LSP exists in `tools/gtts`
  (verified 2026-12-27).
- **Upload design**: above 100 MB per request, multipart or presigned S3 URLs (Cloudflare limits,
  verified 2026-12-27, sources in [[02 - Ground Truth 0.3.0]]).
- **i18n**: English, French, Spanish, Chinese at release; translation logistics is a release task (M4).
- **Linux same day**: ships with the same "not tested on a real desktop" note the game itself carries
  (0.3.0 known problems), not silently.
- **Disclaimer**: same fan-project disclaimer style as the GT Beyond README.
- **M0 delegation**: `check`/`build` delegate to `gtmod` as a git dependency pinned to tag `v0.3.0`
  (design §4 "shared code"). Known limit, recorded with a `shortcut:` comment in code: gtmod finds
  its repo files (`api/`, `tools/gtts/`) through its own checkout path or `GT_REPO_ROOT`, and the
  GTTS compiler needs node + the `typescript` npm package at runtime; M1 must give the Studio its own
  pinned copy of the declarations and a defined compiler runtime.
- **`test`/`publish` in M0**: honest stubs — exit 2 with a JSON diagnostic naming the milestone that
  implements them (M1 game-control wiring, M4 publish). No fake success.

## Main's calls added 2026-12-27 (M1 gap closing, owner approved "close gaps + build M1")

- **M1 frontend stack**: vanilla TS + HTML/CSS, `tsc` alone, no bundler — follows the launcher.
- **M1 MCP SDK**: rmcp 3.x (official, Apache-2.0; Library log). Lean features, no chrono.
- **M1 IPC shape**: Tauri commands are thin wrappers over studio-core returning CLI JSON strings.
- **M1 completion source**: the API manifest (machine-readable); full editor completion is a task.
- **M1 compiler runtime pinning**: still open ([[21 - Open Questions]] #15); env contract today.
- **MCP server scope**: stdio server bound to `--project` at startup; no per-call project override
  (smaller surface, matches "the project it shows"). Token variant comes with the window task.

## Round 5 (2026-12-27 — script-workspace branch: editor, debugger, versioning, AI interactivity)

Owner asked for "an editor/compiler/debugger with AI interactivity (like Gemini in VS Code) for
users to write their GTTS mods, also versioning like GitLens". Grilled in one round; facts verified
first (gtts-vm `step_thread`/`ThreadState`/`trace` exist, no breakpoint API; compiler `gtsc`
delegated and E2E-verified in M0; annotation v2 format exists per GT-PC-dev note 30).

1. **AI interactivity [owner]: keep §2** — "No AI built in. An assistant connects from outside"
   stands. External assistants connect over the built-in MCP server (verified end-to-end); an
   assistant in VS Code or any MCP client can already write/check/build mods against a project.
   No built-in AI panel, no provider keys, no vendor lock-in. Main recommended keeping §2; owner
   accepted. (Built-in AI and hybrid one-click-MCP options were put and declined.)
2. **Debugger [owner]: headless VM debugger first** — breakpoints/step/inspect over `gtts-vm`;
   works without the game, testable now. In-game debugging deferred (needs GT Beyond §9 control
   extensions); diagnostics-only rejected.
3. **Versioning [owner]: git-based, GitLens-style** — window shells out to git on the plain
   project folder (design §4.1); `gtstudio new` initializes a git repo. Journal-based version
   store rejected (duplicates git); `.studio/undo.jsonl` stays undo-only.
4. **Placement [owner]: new milestone M1b** ("Script workspace") after M1 — completion + debugger
   + versioning as one milestone. Plan: [[11b - Plan M1b - Script Workspace]]. Folding into M1 or
   pushing to M2+ were put and declined.
5. **webkit blocker [owner]: owner runs the install himself** —
   `sudo apt-get update && sudo apt-get install -y libwebkit2gtk-4.1-dev librsvg2-dev libayatana-appindicator3-dev`.
   The sandbox policy refuses agent-typed sudo passwords (agents never type passwords); passwordless
   sudo for apt was offered and declined. Window Rust build verification pending his run.

## Round 6 (2026-12-27 — open questions + seamless publish)

1. **Publish flow [owner]: one-click submit, gated go-live.** `gtstudio publish` / window button /
   MCP tool runs all checks, assigns the car-id block, uploads in parts, and files the mod into the
   owner's approval queue with a pending status; one click for the owner to approve or reject.
   Reconciles "simple and seamless to publish" with §8 ("nothing goes live without him"): the gate
   stays, the submission is one click. Auto go-live and trusted-author fast lane were put and
   declined. Spec: [[14 - Plan M4 - Publish and Release]].
2. **C20 rewrite scope [owner]: allow everything.** All game-content rejection removed — asset
   formats, asset hash deny-list AND the 71 shipped game scripts (.adc). Main's recommendation was
   narrower (assets allowed with source statement, script deny-list kept — code vs content); the
   owner chose the broader rule. Recorded as his decision; the M4 security review should look at
   script redistribution explicitly. Resolves #17. Spec: [[14 - Plan M4 - Publish and Release]].
3. **Breakpoint API [owner]: extend `gtts-vm`** in GT-PSP-Decomp — approved change to that repo;
   the Studio re-pins its git dependency after. Resolves #18. Spec: [[11b - Plan M1b - Script Workspace]] T2.
4. **Compiler runtime [owner]: require node now, bundle at release.** `gtstudio doctor` checks
   node + typescript + env and explains fixes; node + typescript get bundled into the Studio
   installer at the M4 public release so non-programmers install seamlessly. Resolves #15.
5. **webkit install [owner]: owner runs it himself as a copy-paste one-liner** —
   `sudo pacman -S --needed webkit2gtk-4.1 libayatana-appindicator` (machine verified as CachyOS:
   webkit2gtk-4.1 2.54.6-1 in extra; gtk3/libsoup3/librsvg already present, so these two packages
   are the whole gap). Window Rust build verification pending his run. The agent-typed-password
   route remains closed by harness policy — the credentials he offered cannot be used by the agent.

## Overrides of earlier project decisions (summary)

| Earlier decision | Source | Override | Round |
|---|---|---|---|
| Studio build gate (big GTTS + second menu page) | design §1 [owner] | Gate lifted; build now | R1.1 |
| "Shared mods never carry Sony/Polyphony assets"; C20 game-asset rejection | GT-PC-dev decisions rounds 3–4; plan task C20 | Owner's new Workshop rule wins; C20 to be rewritten | R1.3 |
| §8 complaints: owner first, mod stays online | design §8 [owner] | Takedown first, always | R3.2 |
| AI-restricted sources never read | GT-PC-dev decisions 2026-12-16 [Main's call]; design §6.1 | Owner overrode; Main's boundary: Main does not read them | R4.1 |
