# Operations and extension points

Back to [[00 - Index]]. Contract of `studio-core` and `studio-app` (0.4.0). Window, command line and AI connection run
the same commands; a crate of another area plugs in as described under "How a crate plugs in".

## Principles
1. **One way to change a project.** `studio_core::history::commit(project, what, about, Vec<Change>)`; a `Change` is a
   file with its whole new content, or without one to take it out. Commands reach it as `studio.commit(...)`.
2. **Undo for free.** Every step keeps the earlier bytes of each file it changes in `.studio/history/`. `undo` and
   `redo` put them back, whatever crate made the change. `build/` is made anew each time and is not kept.
3. **Whole files, atomically.** Temporary file beside the target, then rename.
4. **Files come from strangers.** A file that cannot be read gives a problem with its place and stays as it is, byte
   for byte. Every path in an operation is relative, with `/`, and may not leave the project.
   What another program changes is seen (the window looks every 1.5 s) and kept as a step of its own before an undo.
5. **Answers are JSON**, exit code 0 ok, 1 the project or the action has a problem, 2 wrong use.

## The project folder
```
my-mod/
  mod.toml              the mod's manifest (gtcore)
  studio.toml           format version; nothing a build needs
  scripts/**/*.ts       the author's scripts; each file with an exported main() is started by the game
  cars/<car id>/car.toml, model.glb, model.lod1.glb ... model.lod3.glb, *.png
  brands/<brand id>.toml  name, country, logo, every_days of a new brand
  data/cars.toml        changes of the game's own cars
  menus/<page>.toml
  championships/<id>.toml
  page.toml  page/*.png the mod's page on the Workshop: bio, accent, videos, repository, shots; not in the mod
  pictures/  pictures/replace/<key>.png
  sounds/    sounds/replace/<name>.ogg
  media/                originals of pictures and sounds; not in the mod
  build/mod/            the finished mod folder that `gtmod` builds and the game loads, made by the Studio
  .studio/              history of changes, caches; not in git
```
A build copies the author's files to `build/mod/` and adds what the Studio makes: `scripts/studio/<area>.ts`,
`cars/<id>.gtcar`, `scripts/data.ts`. So the author's folder never holds generated files.

### `cars/<car id>/car.toml`
```toml
format = 1
[car]
name = "My Roadster"
like = "s2000_99"        # the game's car whose driving data and interior it has
maker = "my-brand"       # optional; brand of the game or a new one
price = 32000            # optional, as year: absent = as `like`
year = 2026
replaces = false         # true: `like` gets this model, no new car
[fit]                    # applied to model.glb by the view and by the build; the GLB itself is not changed
scale = 1.0
turn = [0, 0, 0]         # degrees; turned about x first, then y, then z
move = [0, 0, 0]         # metres
[wheels.fl]              # fl fr rl rr, in the finished space (metres, +Y up, +Z forward, +X = the car's left, origin on the ground)
centre = [0.74, 0.31, 1.2]
radius = 0.31
width = 0.2
parts = ["wheel_fl"]     # node names in model.glb
[parts]                  # node name in model.glb = what it is
"windscreen" = "glass"   # body wheel glass head_light tail_light brake_light reverse_light indicator plate
                         # interior steering_wheel needle_speed needle_rpm hidden
[materials."Paint"]      # material name in model.glb; absent = as in the GLB
kind = "paint"           # paint metal chrome glass rubber plastic light
colour = "#b01020"
rough = 0.3
metal = 0.6
[turns."needle"]          # steering wheel and needles
axis = [0, 0, 1]
angles = [0, 240]        # degrees away from how the model stands, at the two values
values = [0, 320]        # km/h, turns per minute, or -1 and 1 for the front wheels fully right and left
[[colours]]
name = "Red"
colour = "#b01020"
metallic = 0.5
pearl = 0.0
[data]                   # driving values that differ from `like`: power (PS), weight (kg), drive, take, tables
power = 300
```
A node or material without a name in the GLB is called `node_<n>` and `material_<n>` by its place in the file.
`crates/studio-core/src/car.rs` has every field and limit.

## How a crate plugs in
A crate of an area (`crates/studio-<area>`) has **no window code, does not print, does not depend on `studio-core`**
and gives plain functions:

1. **Data** are owned structs with `serde::{Serialize, Deserialize}`, field names in snake_case. The window gets them
   as JSON just so.
2. **Text in, text out.** `parse(text: &str) -> Result<T, Vec<Problem>>` and `render(old_text: &str, &T) -> String`
   that keeps comments and order. (Functions on `&Path` beside them are fine; the Studio uses the text forms, so that a
   file is checked before it is saved.)
3. **It never writes into the project.** It returns the new content or writes to the `out: &Path` it is given (a
   temporary file). The core puts it in place, with undo.
4. **Problems**: a struct with the fields `code: String` (stable, `E_...`), `message: String` (one plain English
   sentence for people), and optional `file`, `line`, `column` (from 1), `key` (dotted, `rounds.2.laps`),
   `severity` (`error` | `warning`, absent = error). The window shows `problem.<code>` in the user's language if there
   is such a text, else `message`.
5. **Long work** takes `progress: &mut dyn FnMut(f32, &str) -> bool`: 0 to 1 and one or two words; `false` = the user
   stopped it. Work under a second needs none.
6. **Paths of tools** (node, git, Blender, the installed game) come from the caller, `None` = look yourself.
7. Everything is `Send`; sessions (language service, debugger) are structs with `&self`/`&mut self` methods that never
   block longer than a time limit they are given.

### What each area is expected to give
| Crate | Functions the Studio calls |
|---|---|
| `studio-import` | `import(source: &Path, out_glb: &Path) -> Result<Report, ImportError>` (starts the helper), and `helper_main(args) -> i32` that `gtstudio import-helper ...` and the window's own program call first thing in `main`; the helper is `std::env::current_exe()` |
| `studio-psp` | `list_cars(source) -> Vec<..>`, `to_glb(..) -> Vec<u8>` |
| `studio-mesh` | on GLB bytes: `repair(&[u8]) -> (Vec<u8>, RepairReport)`, `simplify(&[u8], triangles) -> Vec<u8>`, `make_lods(&[u8]) -> [Vec<u8>; 3]`, `fit(&[u8], &FitWish) -> Fit { scale, turn, move }` in the terms of `[fit]`, `guess_wheels(&[u8]) -> Wheels` in the terms of `[wheels]` with `confidence`, `guess_parts(&[u8]) -> map node name -> kind`, `split(&[u8], node, how) -> Vec<u8>`. Pictures, names and unknown data of the GLB survive |
| `studio-menus` | `parse`, `render`, `check(&Page)`, `to_script(&[Page]) -> String` = one complete file `scripts/studio/menus.ts` with its own exported `main()` (the game starts each file that has one, nothing must be joined), `permissions(&[Page]) -> Vec<String>`, `layout(&Page) -> Vec<Rect>` |
| `studio-champ` | the same with `championships/<id>.toml` and `scripts/studio/championships.ts`, `courses() -> Vec<Course>` |
| `studio-data` | `catalogue(game_data: &Path) -> Vec<GameCar>`, `fields() -> Vec<Field>`, `parse`/`render`/`check` for `data/cars.toml`, `to_script(..) -> String` = the statements for the data entry, `nearest(&[GameCar], weight, power, drive) -> GameCar` |
| `studio-lang` | `LanguageClient::start(paths, project)`, `complete/hover/signature/definition/rename/errors(file, text, offset, time_limit)`; results as plain data; edits as `{file, start, end, text}`, applied by the core |
| `studio-git` | `status`, `commit`, `log`, `diff`, `blame`, `init`, `restore` on `(project: &Path, git: Option<&Path>)` |
| `studio-debug` | `Session::load(built_module, source_map)`, breakpoints, run/pause/step, stack, values, `fire(event, fields)`, `events() -> Vec<DebugEvent>` drained by the caller |
| `studio-blender` | `find(user_path) -> Vec<Blender>`, `open(&Blender, glb: &Path) -> Handle`; `Handle::poll() -> Option<Event>`. Give it a **copy** of the model in a temporary folder: the core puts what comes back into the project, with undo |

The Studio joins these in the area's own file; see the next section.

## How an area is made
Everything of an area lies in files of its own; three lines register it.

**1. Commands: `crates/studio-app/src/areas/<area>.rs`**, registered in `areas/mod.rs` with one line in `all()` (and
`mod <area>;`):

```rust
#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// Add a page to the mod.                 <- help text of the command line and of the assistant's tool
    AddPage { /// 1 to 32 small letters.      <- help text of the field
              id: String, title: String },
}

pub fn run(studio: &Studio, command: Do) -> Answer {        // Answer = Result<serde_json::Value, Vec<Problem>>
    match command {
        Do::AddPage { id, title } => {
            let text = ...;
            studio.commit("add_page", &id, vec![Change::put(format!("menus/{id}.toml"), text)])   // undo comes with it
        }
    }
}
```

`Area::new("menus", menus::run)` is the line. Two optional parts: `.checks(menus::check)` with
`fn check(file: &str, text: &str) -> Vec<Problem>` for the files the area knows (empty for all others; `set` refuses a
value that makes the file wrong, `build` stops at errors), and `.builds(menus::build)` with
`fn build(&Studio, &Path, &mut Stage) -> Result<(), Vec<Problem>>`, which adds to the finished mod:
`stage.put("scripts/studio/menus.ts", text)`, `stage.permission("...")`, `stage.tile(id, file)` for each menu tile (the game takes 8 of a mod), `stage.data(imports, statements)` for the one
data script. The name of each command is unique in the whole Studio. The window, `gtstudio <command> --field value` and
the assistant's tools have it at once; nothing else is to be written. One value of a `.toml` needs no command: `set`
does it.

**One change at a time.** Window, command line and assistants work on a project at once, so a command has the project to
itself from its first read to its commit. A command that changes no file is named in `.reads(&[...])` of its area's line
and never waits. A command must not call another one. Whoever uses `build/` takes `build::hold(project)` first and keeps
the answer as long as it reads from there.

What has to live longer than a command (a language service, a debugger) is kept by its type:
`studio.keep(|mine: &mut Sessions| ...)`, where `Sessions` is a struct of the area with `Default` and `Send`.

**2. Screen: `apps/studio-window/ui/src/areas/<area>/<area>.ts`**, registered in `areas/index.ts` with one line. It
exports an `Area` (`src/app.ts` has the whole contract): `id`, `icon` (a file of `ui/icons/`, from Lucide), `tree(app)`
for its rows in the project tree, and `open(app, view, properties)`, which fills two elements and answers `update()` and
`tools()`. `app.run("command", {...})` changes the project, reads it again and shows problems; `app.set(file, key,
value)`; `app.ask(...)` only reads; `app.selected("menus")` and `app.select("menus", id)`. Rows of the properties panel
come from `src/fields.ts` (`group`, `textField`, `numberField`, `chooseField` ...): use them, so that all areas look
alike. Styles of an area go to `src/areas/<area>/<area>.css`, imported by one line at the top of `src/style.css`.

Text that is typed and not saved at once is told by `unsaved()` of the open area, and `save()` saves it: the window asks
before it closes, closes the project or updates itself.

**3. Texts: `src/areas/<area>/texts/{en,es,fr,zh}.json`**, keys begin with the area's id; `<area>.title` is its tab.
`npm test` in `ui/` finds missing texts, other `{values}`, and icons that are not there.

**Look at it.** `ui/tools/preview.py <gtstudio> run steps.py <out>` opens the page in WebKitGTK over `gtstudio mcp`,
clicks and saves pictures (head of the file); `gt-studio <folder>` opens the window with a project.

## Commands
`gtstudio help` lists all of them with their fields; the list here would only grow old. Those every area uses: `set`,
`read_file`, `write_file`, `put_file`, `remove`, `rename`, `undo`, `redo`, `project_info`, `check`, `build`.

`gtstudio [--project FOLDER] <command> --field value ...` prints one JSON object `{ok, command, value?, problems}` and
ends with 0 (ok), 1 (a problem) or 2 (wrong use). `gtstudio mcp` gives an assistant each command as a tool.
