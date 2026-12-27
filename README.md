# GT Beyond Studio

The mod-making program for GT Beyond: import cars, replace pictures, design menu pages, edit car
data, build championships, write scripts, test in the game, publish to the Workshop. A Tauri app
with a Rust core; every window action also exists as a `gtstudio` command and over a built-in MCP
server, so AI assistants are users of equal rank.

**Status: M0 (spine) in progress.** Design: `docs/plans/2026-12-26-studio.md`. Working notes:
`docs/obsidian/` (start at `docs/obsidian/00 - Index.md`).

This is a free fan project. It is not made, endorsed or supported by Sony Interactive Entertainment
or Polyphony Digital. Gran Turismo and all car, maker and sponsor names and logos belong to their
owners. The Studio ships nothing from any disc and needs an installed GT Beyond with a built game.

## Layout
```
apps/gtstudio/       the command line (JSON on stdout, exit 0/1/2 as gtmod)
crates/studio-core/  project and operations: the one apply path, undo journal
docs/plans/          the agreed design and checklist
docs/obsidian/       working notes: decisions, ground truth, feature matrix, milestone plans
```

Shared code (`gtcore`, `gtmod`, `hdart`) comes from GT-PSP-Decomp as a git dependency pinned to a
release tag. Nothing is copied.

## Build and test
```
cargo test           # workspace tests (CI excludes studio-window: needs libwebkit2gtk-4.1-dev + npm ci in its ui/)
cargo run -p gtstudio -- new /tmp/my-mod --id my-mod --name "My Mod"
cargo run -p gtstudio -- op '{"op":"add_car","id":838,"name":"My Car","brand":"My Brand"}' --project /tmp/my-mod
cargo run -p gtstudio -- check --project /tmp/my-mod
```
`check`/`build` delegate to `gtmod` (pinned `v0.3.0`); the GTTS compiler needs node with the
`typescript` package on PATH (see `docs/obsidian/02 - Ground Truth 0.3.0.md`).

## MCP server (assistants are users of equal rank)
```
gtstudio mcp --project /path/to/my-mod     # MCP over stdio, scoped to the project
```
Tools: `op`, `undo`, `check`, `build`, `project_info`, `render`/`screenshot` (stubs until M2 /
game-control wiring). Rights as the owner decided: full, publishing included; the only limit is
outside (owner approval at the Workshop). See `docs/obsidian/01 - Decisions.md` round 2.

## Window
```
cd apps/studio-window/ui && npm ci && cd ..
cargo run -p studio-window                  # Linux: needs libwebkit2gtk-4.1-dev etc.
```

## Licence
The launcher's licence: `LicenseRef-MITNC-1.0`.
