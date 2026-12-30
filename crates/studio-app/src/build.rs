//! The finished mod. The author's folder is never written to: `build/mod/` gets a copy of what belongs in a mod and
//! what the areas make (cars, menus, championships, data), and `gtmod` checks and builds that folder.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use studio_core::set::{set, Key};
use studio_core::{files, Problem};

use files::Lock;

use crate::{letters, Answer, Studio};

/// The author's files that are sources of something else, or only for the Studio.
const NOT_IN_A_MOD: [&str; 8] = ["cars", "brands", "data", "menus", "championships", "media", "types", "models"];
const NOT_IN_A_MOD_FILES: [&str; 4] = ["studio.toml", "paint.toml", ".gitignore", "tsconfig.json"];

/// The data script of a mod with things that the areas make.
const DATA_SCRIPT: &str = "scripts/studio/data.ts";

const MOST_TILES: usize = 8;

/// What goes into the finished mod beside the author's own files.
#[derive(Default)]
pub struct Stage {
    files: BTreeMap<String, Vec<u8>>,
    permissions: BTreeSet<String>,
    imports: BTreeSet<String>,
    statements: String,
    /// Id and file of each menu tile, in the order the game gets them.
    tiles: Vec<(String, String)>,
    /// The library of the first GT Beyond that can use all of what the areas made. The finished mod asks for that one,
    /// unless its author asks for more: an older one says so to the player, and does not load half of a mod.
    since: Option<(u64, u64)>,
    /// Files an area put into the finished mod itself, as they are too large to be held here.
    written: BTreeSet<String>,
    pub warnings: Vec<Problem>,
}

impl Stage {
    /// A file of the finished mod: `scripts/studio/menus.ts`, `cars/fox.gtcar`.
    pub fn put(&mut self, file: impl Into<String>, content: impl Into<Vec<u8>>) {
        self.files.insert(file.into(), content.into());
    }

    /// A file of the finished mod that is there already, written by the area into [`folder`].
    pub fn written(&mut self, file: impl Into<String>) {
        self.written.insert(file.into());
    }

    /// The finished mod holds something that only a GT Beyond with this library or a later one can use.
    pub fn needs(&mut self, since: (u64, u64)) {
        self.since = self.since.max(Some(since));
    }

    /// A permission the generated scripts need in `mod.toml`.
    pub fn permission(&mut self, name: impl Into<String>) {
        self.permissions.insert(name.into());
    }

    /// A tile that a generated script puts into the menu, and the file of the project it comes from. The game takes
    /// eight of a mod.
    pub fn tile(&mut self, id: impl Into<String>, file: impl Into<String>) {
        self.tiles.push((id.into(), file.into()));
    }

    /// Statements of the data script and the names they need from `gtts:data`. Each checks its own result:
    /// `const r = addCar(...); if (!r.ok) { return r; }`. Names of variables may not clash: begin them with the area's.
    pub fn data(&mut self, imports: impl IntoIterator<Item = String>, statements: &str) {
        self.imports.extend(imports);
        self.statements.push_str(statements.trim_end());
        self.statements.push('\n');
    }
}

pub fn folder(project: &Path) -> PathBuf {
    project.join("build").join("mod")
}

/// `build/` for oneself, as long as the answer lives: to build in it, and to use what was built before another build
/// changes it.
pub fn hold(project: &Path) -> Result<Lock, Problem> {
    let lock = files::lock(project, "build")?;
    files::no_links_in(&project.join("build"))?;
    Ok(lock)
}

fn stage(studio: &Studio, project: &Path) -> Result<Vec<Problem>, Vec<Problem>> {
    let all = files::list(project)?;
    let mut manifest = files::read_text(project, "mod.toml")?;
    let mut problems = Vec::new();
    for entry in &all {
        let toml = entry.file.ends_with(".toml");
        if !toml && gtcore::texts::stem(&entry.file).is_none() {
            continue;
        }
        let text = files::read_text(project, &entry.file)?;
        if toml {
            problems.extend(studio.check_file(&entry.file, &text));
        }
        problems.extend(letters::check(&entry.file, &text));
    }
    let (errors, warnings): (Vec<_>, Vec<_>) = problems.into_iter().partition(Problem::is_error);
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut stage = Stage { warnings, ..Stage::default() };
    for builds in studio.areas.iter().filter_map(|a| a.builds) {
        builds(studio, project, &mut stage)?;
    }

    for entry in all.iter().filter(|e| e.file.starts_with("scripts/") && e.file.ends_with(".ts")) {
        if stage.files.contains_key(&entry.file) {
            continue;
        }
        for id in tiles_in(&files::read_text(project, &entry.file)?) {
            stage.tile(id, entry.file.as_str());
        }
    }
    let wrong = check_tiles(&stage.tiles);
    if !wrong.is_empty() {
        return Err(wrong);
    }

    draw_pictures(project, &all, &mut stage)?;

    let known = gtcore::Manifest::parse_str(&manifest).map_err(|e| vec![e.into()])?;
    if !stage.permissions.is_empty() {
        let every: BTreeSet<String> = known.permissions.iter().cloned().chain(stage.permissions).collect();
        manifest = set("mod.toml", &manifest, &[Key::Name("permissions".into())], &json!(every))?;
    }
    if let Some(since) = stage.since.filter(|since| !known.asks_for(*since)) {
        manifest = set("mod.toml", &manifest, &[Key::Name("api".into())], &json!(format!("^{}.{}", since.0, since.1)))?;
    }
    if !stage.statements.trim().is_empty() {
        stage.files.insert(DATA_SCRIPT.into(), data_script(&stage.imports, &stage.statements, known.data_entry.as_deref())?.into());
        manifest = set("mod.toml", &manifest, &[Key::Name("data_entry".into())], &json!(DATA_SCRIPT))?;
    }
    stage.files.insert("mod.toml".into(), manifest.into());

    let target = folder(project);
    let mut wanted: BTreeSet<String> = stage.files.keys().chain(&stage.written).cloned().collect();
    // The mod's page on the Workshop goes there by itself (see `areas::publish`). Without `page.toml` a folder `page/`
    // is the mod's own, as for `gtmod pack`.
    let page = all.iter().any(|entry| entry.file.eq_ignore_ascii_case("page.toml"));
    for entry in &all {
        let first = entry.file.split('/').next().unwrap_or_default();
        // A folder in `tracks/` is what a track is made of; the track file itself lies beside it.
        if NOT_IN_A_MOD.contains(&first) || NOT_IN_A_MOD_FILES.contains(&entry.file.as_str()) || wanted.contains(&entry.file)
            || entry.file.strip_prefix("tracks/").is_some_and(|rest| rest.contains('/'))
            || picture_name(&entry.file, ".svg").is_some()
            || page && (first.eq_ignore_ascii_case("page") || first.eq_ignore_ascii_case("page.toml"))
        {
            continue;
        }
        let content = files::read(project, &entry.file)?;
        // Put into the folder by hand, it is refused here as `put_file` refuses it.
        files::not_of_a_disc(Path::new(&entry.file), &content)?;
        write_if_new(&target.join(&entry.file), &content)?;
        wanted.insert(entry.file.clone());
    }
    for (file, content) in &stage.files {
        write_if_new(&target.join(file), content)?;
    }
    for old in files::list(&target)?.into_iter().filter(|e| !wanted.contains(&e.file)) {
        let path = target.join(&old.file);
        fs::remove_file(&path).map_err(|e| Problem::io(path.display(), e))?;
    }
    Ok(stage.warnings)
}

/// `<name>` of `pictures/<name><ending>`, the files `gtmod` looks at.
fn picture_name<'a>(file: &'a str, ending: &str) -> Option<&'a str> {
    file.strip_prefix(gtcore::picture::FOLDER)?.strip_suffix(ending).filter(|name| !name.contains('/'))
}

/// The game shows PNGs: each `pictures/<name>.svg` goes into the mod as one, drawn by the locked-in helper.
/// `gtmod build` would draw it in the Studio's own process, so the finished mod gets no SVG.
fn draw_pictures(project: &Path, all: &[files::FileEntry], stage: &mut Stage) -> Result<(), Vec<Problem>> {
    let mut names = Vec::new();
    let mut svgs = Vec::new();
    let mut problems = Vec::new();
    for entry in all {
        let Some(name) = picture_name(&entry.file, ".svg") else { continue };
        let target = format!("{}{name}.png", gtcore::picture::FOLDER);
        let own = all.iter().any(|e| e.file == target);
        if own && !gtcore::picture::made_from_svg(&files::read(project, &target)?) {
            let text = "There is also a PNG of this name that was not made from it. Rename one of the two.";
            problems.push(Problem::new("E_PICTURE_TWICE", text).at(&entry.file));
            continue;
        }
        svgs.push(files::read(project, &entry.file)?);
        names.push((entry.file.clone(), target));
    }
    let drawn = studio_import::Helper::default().draw_svgs(&svgs, studio_media::Limits::default());
    for ((source, target), png) in names.into_iter().zip(drawn) {
        match png {
            Ok(png) => stage.put(target, png),
            Err(e) => problems.push(Problem::new(&e.code, e.message).at(&source)),
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems) }
}

/// The ids of the menu tiles an author's script registers, each once, as far as they stand there as text. A script that
/// also takes tiles away does not show how many are there at a time, so it has none here.
fn tiles_in(script: &str) -> BTreeSet<String> {
    let script = without_comments(script);
    if script.contains("removeMenuTile(") {
        return BTreeSet::new();
    }
    let after = script.split("registerMenuTile(").skip(1);
    after
        .filter_map(|call| {
            let fields = call.split(')').next()?;
            let id = fields.split(['{', ',', '\n']).find_map(|field| field.trim().strip_prefix("id:"))?.trim();
            let quote = id.chars().next().filter(|c| ['"', '\'', '`'].contains(c))?;
            id[1..].split(quote).next().map(str::to_string)
        })
        .collect()
}

fn without_comments(script: &str) -> String {
    let mut out = String::with_capacity(script.len());
    let mut rest = script;
    let mut quote = None;
    while let Some(c) = rest.chars().next() {
        let mut taken = c.len_utf8();
        match quote {
            Some(_) if c == '\\' => taken += rest[taken..].chars().next().map_or(0, char::len_utf8),
            Some(open) if c == open || (c == '\n' && open != '`') => quote = None,
            Some(_) => {}
            None if rest.starts_with("//") => {
                rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
                continue;
            }
            None if rest.starts_with("/*") => {
                rest = rest[2..].find("*/").map_or("", |end| &rest[2 + end + 2..]);
                continue;
            }
            None if ['"', '\'', '`'].contains(&c) => quote = Some(c),
            None => {}
        }
        out.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    out
}

/// The game takes eight tiles of a mod, each id once.
fn check_tiles(tiles: &[(String, String)]) -> Vec<Problem> {
    let mut held: BTreeMap<&str, &str> = BTreeMap::new();
    let mut problems = Vec::new();
    for (id, file) in tiles {
        if let Some(other) = held.get(id.as_str()) {
            let text = format!("The menu tile \"{id}\" is in {other} too. Give one of them another id.");
            problems.push(Problem::new("E_TILE_TWICE", text).at(file));
        } else if held.len() == MOST_TILES {
            let text = format!("{file} brings one menu tile too many: the game takes {MOST_TILES} of a mod, pages and championships together.");
            problems.push(Problem::new("E_TOO_MANY_TILES", text).at(file));
        } else {
            held.insert(id, file);
        }
    }
    problems
}

/// `main()` of the generated data script; the author's own data script runs first.
fn data_script(imports: &BTreeSet<String>, statements: &str, own: Option<&str>) -> Result<String, Problem> {
    let mut text = String::from("// Made by GT Beyond Studio; changes here are lost.\n");
    text += &format!("import {{ {} }} from \"gtts:data\";\n", imports.iter().cloned().collect::<Vec<_>>().join(", "));
    text += "import type { DataResult } from \"gtts:data\";\n";
    let mut call = String::new();
    if let Some(own) = own {
        let module = own.strip_prefix("scripts/").and_then(|m| m.strip_suffix(".ts")).ok_or_else(|| {
            Problem::new(studio_core::E_VALUE, "The data script has to be a .ts file in scripts/.").at("mod.toml").key("data_entry")
        })?;
        text += &format!("import {{ main as own }} from \"../{module}\";\n");
        call = "  const mine = own();\n  if (!mine.ok) { return mine; }\n".into();
    }
    let body: String = statements.lines().map(|line| format!("  {line}\n")).collect();
    Ok(format!("{text}\nexport function main(): DataResult<nil> {{\n{call}{body}  return {{ ok: true, value: null }};\n}}\n"))
}

fn write_if_new(path: &Path, content: &[u8]) -> Result<(), Problem> {
    if fs::read(path).is_ok_and(|held| held == content) {
        return Ok(());
    }
    files::write_atomic(path, content)
}

pub fn check(studio: &Studio, project: &Path, _held: &Lock) -> Answer {
    run(studio, project, "check")
}

/// The check while somebody works on a mod: what only the Workshop asks for does not make the mod wrong yet.
pub fn check_work(studio: &Studio, project: &Path, held: &Lock) -> Answer {
    check(studio, project, held).or_else(|problems| {
        let problems = until_published(problems);
        if !problems.iter().any(Problem::is_error) {
            return Ok(json!({ "folder": folder(project), "problems": problems }));
        }
        Err(problems)
    })
}

fn until_published(problems: Vec<Problem>) -> Vec<Problem> {
    let plain = |problem: Problem| {
        if !problem.message.starts_with("say in mod.toml where ") {
            return problem;
        }
        let text = "Before you publish the mod, say on the page Publish where its models and pictures come from (`set_origin`).";
        Problem::new("W_NO_ORIGIN", text).at("mod.toml").key("source").warning()
    };
    problems.into_iter().map(plain).collect()
}

pub fn build(studio: &Studio, project: &Path, _held: &Lock) -> Answer {
    run(studio, project, "build")
}

fn run(studio: &Studio, project: &Path, command: &str) -> Answer {
    let mut problems = stage(studio, project)?;
    let target = folder(project);
    let (said, code) = gtmod::execute(&[command.to_string(), target.to_string_lossy().into_owned()]);
    let said: Value = serde_json::from_str(&said).map_err(|e| Problem::io("gtmod", e))?;
    let found: Vec<gtmod::json::Diagnostic> = serde_json::from_value(said["diagnostics"].clone()).unwrap_or_default();
    // Files are named as in the project; the copy has the same names.
    let base = target.to_string_lossy().replace('\\', "/") + "/";
    problems.extend(found.into_iter().map(studio_core::of_gtmod).map(|mut p| {
        p.file = p.file.map(|f| f.replace('\\', "/").replace(&base, ""));
        if p.code.starts_with("W_") { p.warning() } else { p }
    }));
    if code != 0 || said["ok"] != true {
        if !problems.iter().any(Problem::is_error) {
            problems.push(Problem::new("E_BUILD", "The mod could not be built."));
        }
        return Err(problems);
    }
    Ok(json!({ "folder": target, "problems": problems }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_origin_only_warns_before_publishing_and_hides_no_mistake() {
        let origin = Problem::new("E_SCAN_MANIFEST", "say in mod.toml where cars/fox.gtcar comes from: source = \"...\"");
        let mistake = Problem::new("E_SCAN_MANIFEST", "the name is empty");
        let found = until_published(vec![origin, mistake]);
        assert_eq!(found.iter().map(Problem::is_warning).collect::<Vec<_>>(), [true, false], "{found:?}");
    }

    #[test]
    fn the_game_takes_eight_tiles_each_once() {
        let own = "ui.registerMenuTile({ label: \"A\", id: 'garage' });\nregisterMenuTile({\n  id: \"shop\",\n});\nregisterMenuTile(spec);";
        assert!(tiles_in(own).iter().eq(["garage", "shop"]));
        let quoted = "// registerMenuTile({ id: 'a' });\n/* registerMenuTile({ id: 'b' }) */ let s = \"/* \\\" // \"; registerMenuTile({ id: 'é//c' })";
        assert!(tiles_in(quoted).iter().eq(["é//c"]));
        let tile = |id: &str, file: &str| (id.to_string(), file.to_string());
        let mut tiles: Vec<_> = (0..8).map(|n| tile(&format!("t{n}"), "menus/a.toml")).collect();
        assert!(check_tiles(&tiles).is_empty());
        tiles.push(tile("t3", "scripts/main.ts"));
        tiles.push(tile("cup", "championships/cup.toml"));
        let found = check_tiles(&tiles);
        assert_eq!(found.iter().map(|p| (p.code.as_str(), p.file.as_deref())).collect::<Vec<_>>(), [
            ("E_TILE_TWICE", Some("scripts/main.ts")),
            ("E_TOO_MANY_TILES", Some("championships/cup.toml")),
        ]);
    }
}
