# GT Beyond Studio

Make mods for [GT Beyond](https://github.com/JeSaisPaz/GT-Beyond) without writing code.

**[Website and tutorials](https://gtbeyond.android-dev-network.win/studio) · [Discord](https://discord.gg/bjzzBpYZb8) · [Download](https://github.com/JeSaisPaz/GT-Beyond-Studio/releases) · [The game](https://github.com/JeSaisPaz/GT-Beyond)**

- **Cars:** bring in a 3D model (.glb, .gltf, .fbx, .obj) or start from a car of your own game. The Studio finds the wheels, puts the
  car on the ground, repairs it and makes the simpler versions the game shows from far away. Files made from a game disc or a disc image
  are refused in import and build.
- **Paint:** up to 32 colours for each car, with pictures, stripes, shapes and text placed right on the body.
- **Liveries:** paint the cars of the game and of installed mods. The mod holds only your painting; every player's own game gives the cars.
- **Tracks:** bring a `.glb` from Blender; the Studio finds the road, walls, start line, racing line, cameras, lamps and times of day,
  checks faults with their place, shows the cost, and **Test in the game** starts a race on it in the game.
- **Menus, pictures, sounds, music, car data and championships:** each has a page of its own. Scripts are there too, with a debugger.
- **Test:** start the real game with your mod and see changes without leaving it.
- **Publish:** save a mod file to share, or send the mod to the Workshop with one button. Others see it once it has been approved.

## Install
Get the setup (Windows) or the AppImage (Linux) from the [releases](https://github.com/JeSaisPaz/GT-Beyond-Studio/releases). You need
the newest version of GT Beyond, with your own disc set up in it. The programs are not signed, so Windows may warn at the first start.

## First steps
The [tutorials](https://gtbeyond.android-dev-network.win/studio) show each step in short clips. In short:

1. **New mod:** give it a name.
2. **Add a car**, choose the car of the game it should drive like, then **Import a model** and **Set up**.
3. Look at the four wheels and the name, then open **Test** and start the game.
4. In **Publish**, say where the model comes from. Only publish models you made or are allowed to share.

Everything the window does can also be done from the command line with `gtstudio`, and by AI assistants (`gtstudio mcp`).

This is a free fan project. It is not made, endorsed or supported by Sony Interactive Entertainment
or Polyphony Digital. Gran Turismo and all car, maker and sponsor names and logos belong to their
owners. The Studio ships nothing from any disc.

# For developers
How it is built and how an area plugs in: `docs/obsidian/30 - Operations.md`. Other notes: `docs/obsidian/00 - Index.md`.

## Layout
```
apps/studio-window/  the window (Tauri; the page is TypeScript in ui/)
apps/gtstudio/       every command without a window, and the connection for AI assistants
crates/studio-app/   the commands, one file for each area; finished mod, test in the game
crates/studio-core/  project folder, its files, undo
crates/studio-*/     what an area can do, without window and commands
docs/                design, notes, plans
```
Shared code (`gtcore`, `gtmod`) comes from GT-PSP-Decomp, pinned to a release tag in `Cargo.toml`.

## Build and test
Needs Rust, Node 22 and `libclang`, on Linux also `libwebkit2gtk-4.1-dev`. Scripts are compiled by `gtmod`'s checkout, which needs
`npm ci --prefix tools/adhoc` once (or `NODE_PATH` with `typescript`).
```
(cd apps/studio-window/ui && npm ci && npm test)
cargo test --workspace
cargo run -p studio-window -- /path/to/my-mod
cargo run -p gtstudio -- help
```
`check` and `build` use `gtmod`, pinned in `Cargo.toml`. Development uses node with the `typescript`
package on PATH (see `docs/obsidian/02 - Ground Truth 0.3.0.md`); installers carry Node, TypeScript,
the GTTS compiler and declarations in `kit/`, so players need none of them installed.

## Without a window
```
gtstudio new-project --folder my-mod --id my-mod --name "My mod" --author me
gtstudio --project my-mod add_car --id fox --name Fox --like s2000_99
gtstudio --project my-mod check
gtstudio --project my-mod mcp        # AI assistant over stdio: each command is a tool
```

## Release
`docs/release-checklist.md` builds and checks the Windows NSIS setup and Ubuntu 22.04 AppImage,
then runs the clean-container acceptance. The release script writes files and checksums only; it
publishes nothing. The window offers signed updates only when the player chooses **Update now**.

## Licence
The launcher's licence: `LicenseRef-MITNC-1.0`. Third-party notices are in `THIRD_PARTY.md` and in
each installer's `THIRD_PARTY_NOTICES.txt`.
