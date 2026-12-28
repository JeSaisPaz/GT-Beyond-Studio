//! Menus: menu pages of the mod, placed and changed as blocks.

use std::collections::BTreeSet;
use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use studio_core::{files, Change, Problem};

use crate::{build, Answer, Studio};

mod layout_use {
    pub use studio_menus::{Action, Align, IconButton, Item, ItemKind, ItemValue, Page, Shape, Tile};
}

use layout_use::*;

const E_PAGE_EXISTS: &str = "E_MENU_PAGE_EXISTS";
const E_PAGE_MISSING: &str = "E_MENU_PAGE_MISSING";
const E_PAGE_NAME: &str = "E_MENU_PAGE_NAME";
const E_PAGE_LIMIT: &str = "E_MENU_PAGE_LIMIT";
const E_TILE_EXISTS: &str = "E_MENU_TILE_EXISTS";
const E_ITEM_MISSING: &str = "E_MENU_ITEM";
const E_KIND: &str = "E_MENU_KIND";

const MOST_PAGES: usize = 8;

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// Every menu page of the mod, as the game lays it out, with what is wrong.
    ReadPages,
    /// Add a page to the mod.
    AddPage {
        /// 1 to 32 small letters, digits, dots, dashes or underscores; names the file for good.
        name: String,
        /// As the game shows it.
        title: String,
    },
    /// Take a page out of the mod.
    RemovePage { page: String },
    /// Give a page another title, and another name if given.
    RenamePage {
        page: String,
        /// The new title as the game shows it; the old one stays if absent.
        title: Option<String>,
        /// The new name of the page; links to it follow. The old one stays if absent.
        name: Option<String>,
    },
    /// Copy a page into a new one.
    CopyPage {
        page: String,
        /// 1 to 32 small letters, digits, dots, dashes or underscores; the copy's name.
        to: String,
        /// As the game shows it; the old title with "copy" beside it if absent.
        title: Option<String>,
    },
    /// Set what the main menu shows for this page: its tile.
    SetTile {
        page: String,
        /// 1 to 32 small letters, digits, dots, dashes or underscores; the page name if absent.
        id: Option<String>,
        /// Shown on the tile, at most 32 bytes.
        title: String,
        /// Shown under the title.
        subtitle: Option<String>,
        /// Name of a picture of the mod.
        picture: Option<String>,
    },
    /// Add a block to a page: button, toggle, choice, slider, input, label, heading, gap, picture, progress,
    /// table, cars, canvas, seek or icons.
    AddItem {
        page: String,
        /// button, toggle, choice, slider, input, label, heading, gap, picture, progress, table, cars, canvas,
        /// seek or icons.
        kind: String,
        /// Where in the page; at the end if absent.
        index: Option<usize>,
        /// The text it shows; a plain name of the kind if absent.
        text: Option<String>,
        /// Name of a picture of the mod for picture blocks and picture buttons. A picture block takes the
        /// picture's shape up to 200 dots high; the answer gives its width and height on the page.
        picture: Option<String>,
    },
    /// Change a block of a page to what is given; everything the block holds.
    ChangeItem {
        page: String,
        /// From 0.
        index: usize,
        /// The block, as `read_pages` gives it.
        #[schemars(with = "Value")]
        item: Value,
    },
    /// Move a block up or down the page.
    MoveItem {
        page: String,
        /// From 0.
        from: usize,
        /// Its new place, from 0.
        to: usize,
    },
    /// Take a block out of a page.
    RemoveItem {
        page: String,
        /// From 0.
        index: usize,
    },
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::ReadPages => read_pages(studio),
        Do::AddPage { name, title } => add_page(studio, &name, &title),
        Do::RemovePage { page } => remove_page(studio, &page),
        Do::RenamePage { page, title, name } => rename_page(studio, &page, title.as_deref(), name.as_deref()),
        Do::CopyPage { page, to, title } => copy_page(studio, &page, &to, title.as_deref()),
        Do::SetTile { page, id, title, subtitle, picture } => set_tile(studio, &page, id, title, subtitle, picture),
        Do::AddItem { page, kind, index, text, picture } => add_item(studio, &page, &kind, index, text, picture),
        Do::ChangeItem { page, index, item } => change_item(studio, &page, index, item),
        Do::MoveItem { page, from, to } => move_item(studio, &page, from, to),
        Do::RemoveItem { page, index } => remove_item(studio, &page, index),
    }
}

/// What the area adds to the finished mod: one script with every page.
pub fn check(file: &str, text: &str) -> Vec<Problem> {
    let Some(name) = page_of(file) else { return Vec::new() };
    let fix = |problem: studio_menus::Problem| {
        let mut out = core_problem(problem);
        if out.file.is_none() {
            out.file = Some(file.to_string());
        }
        out
    };
    match studio_menus::parse(name, text) {
        Err(problems) => problems.into_iter().map(fix).collect(),
        Ok(page) => studio_menus::check(&page).into_iter().map(fix).collect(),
    }
}

fn pictures(project: &Path) -> Result<Vec<String>, Vec<Problem>> {
    let all = files::list(project)?;
    Ok(all
        .iter()
        .filter_map(|entry| {
            let name = entry.file.strip_prefix("pictures/")?.strip_suffix(".png")?;
            (!name.contains('/')).then(|| name.to_string())
        })
        .collect())
}

fn used_pictures(page: &Page) -> Vec<(String, String)> {
    let mut used = Vec::new();
    if let Some(background) = &page.background {
        if background != "dark" && background != "menu" {
            used.push(("background".into(), background.clone()));
        }
    }
    if let Some(picture) = &page.tile.picture {
        used.push(("tile.picture".into(), picture.clone()));
    }
    for (index, item) in page.items.iter().enumerate() {
        if matches!(item.kind, ItemKind::Button | ItemKind::Picture) {
            // A picture block without one is the empty name, which no picture has.
            if let Some(picture) = item.picture.clone().or((item.kind == ItemKind::Picture).then(String::new)) {
                used.push((format!("items.{index}.picture"), picture));
            }
        }
        for (button, icon) in item.buttons.iter().flatten().enumerate() {
            used.push((format!("items.{index}.buttons.{button}.picture"), icon.picture.clone()));
        }
        for (shape, one) in item.draw.iter().flatten().enumerate() {
            if let Shape::Picture { picture, .. } = one {
                used.push((format!("items.{index}.draw.{shape}.picture"), picture.clone()));
            }
        }
    }
    used
}

fn missing_pictures(page: &Page, have: &[String]) -> Vec<(String, String)> {
    used_pictures(page)
        .into_iter()
        .filter(|(_, picture)| !have.iter().any(|known| known == picture))
        .collect()
}

fn picture_problem(page: &str, key: &str, picture: &str) -> studio_menus::Problem {
    let said = if picture.is_empty() { "Choose a picture for this block.".into() } else { format!("the mod has no picture '{picture}'") };
    studio_menus::Problem::new(format!("page {page:?}.{key}"), said)
}

pub fn build(_studio: &Studio, project: &Path, stage: &mut build::Stage) -> Result<(), Vec<Problem>> {
    let mut pages = Vec::new();
    let mut problems = Vec::new();
    let have = pictures(project)?;
    for (name, text) in page_texts(project)? {
        match studio_menus::parse(&name, &text) {
            Ok(page) => {
                for (key, picture) in missing_pictures(&page, &have) {
                    let mut problem = core_problem(picture_problem(&page.name, &key, &picture));
                    if problem.file.is_none() {
                        problem.file = Some(page_file(&page.name));
                    }
                    problems.push(problem);
                }
                pages.push(page);
            }
            Err(errors) => problems.extend(errors.into_iter().map(core_problem)),
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    if pages.is_empty() {
        return Ok(());
    }
    for page in &pages {
        stage.tile(&page.tile.id, format!("menus/{}.toml", page.name));
    }
    match studio_menus::try_to_script(&pages) {
        Err(errors) => Err(errors.into_iter().map(core_problem).collect()),
        Ok(script) => {
            stage.put("scripts/studio/menus.ts", script);
            for permission in studio_menus::permissions(&pages) {
                stage.permission(permission);
            }
            Ok(())
        }
    }
}

fn core_problem(p: studio_menus::Problem) -> Problem {
    let severity = p.severity.map(|s| match s {
        studio_menus::Severity::Error => "error".to_string(),
        studio_menus::Severity::Warning => "warning".to_string(),
    });
    Problem {
        code: p.code,
        message: p.message,
        file: p.file,
        line: p.line.map(|n| n as u32),
        column: p.column.map(|n| n as u32),
        key: p.key,
        severity,
    }
}

fn page_of(file: &str) -> Option<&str> {
    let rest = file.strip_prefix("menus/")?.strip_suffix(".toml")?;
    (!rest.contains('/') && !rest.is_empty()).then_some(rest)
}

fn page_file(page: &str) -> String {
    format!("menus/{page}.toml")
}

fn page_texts(project: &Path) -> Result<Vec<(String, String)>, Vec<Problem>> {
    let mut out = Vec::new();
    for entry in files::list(project)? {
        let Some(name) = page_of(&entry.file) else { continue };
        let text = files::read_text(project, &entry.file)?;
        out.push((name.to_string(), text));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 32
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'.' | b'-'))
}

fn invalid_name(_name: &str) -> Vec<Problem> {
    vec![Problem::new(E_PAGE_NAME, "A page name is 1 to 32 small letters, digits, dots, dashes or underscores.")]
}

fn clip_bytes(text: &str, most: usize) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if out.len() + c.len_utf8() > most {
            break;
        }
        out.push(c);
    }
    out
}

fn load_page(project: &Path, name: &str) -> Result<(String, Page), Vec<Problem>> {
    use std::io::Read;
    let file = page_file(name);
    let path = files::resolve(project, &file)?;
    let open = std::fs::File::open(&path);
    let mut handle = match open {
        Ok(handle) => handle,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(vec![Problem::new(E_PAGE_MISSING, format!("There is no page {name} in this mod."))]);
        }
        Err(e) => return Err(vec![Problem::io(file, e)]),
    };
    let mut bytes = Vec::new();
    handle
        .by_ref()
        .take(studio_menus::MAX_PAGE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| vec![Problem::io(file.clone(), e)])?;
    if bytes.len() as u64 > studio_menus::MAX_PAGE_FILE_BYTES {
        return Err(vec![Problem::new(studio_core::E_VALUE, "The page file is larger than 4 MiB.").at(file)]);
    }
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(_) => return Err(vec![Problem::new(studio_core::E_VALUE, "The page is not text.").at(file)]),
    };
    match studio_menus::parse(name, &text) {
        Ok(page) => Ok((text, page)),
        Err(problems) => Err(problems.into_iter().map(|p| core_problem(p).at(file.clone())).collect()),
    }
}

/// Problems the change brings that the page did not have before; a broken page can still be mended.
fn error_signature(page: &Page, p: &studio_menus::Problem) -> String {
    let own = format!("page \"{}\"", page.name);
    let key = p.key.as_deref().unwrap_or("").replace(&own, "page");
    format!("{key}|{}|{}", p.message, p.code)
}

fn ensure_no_new(old: Option<&Page>, new: &Page) -> Result<(), Vec<Problem>> {
    let before: BTreeSet<String> = old.into_iter().flat_map(studio_menus::check).map(|p| error_signature(old.unwrap(), &p)).collect();
    let fresh: Vec<Problem> = studio_menus::check(new)
        .into_iter()
        .filter(|p| !before.contains(&error_signature(new, p)))
        .map(core_problem)
        .collect();
    if fresh.is_empty() { Ok(()) } else { Err(fresh) }
}

fn all_tile_ids(pages: &[(String, Page)], skip: &str) -> BTreeSet<String> {
    pages.iter().filter(|(name, _)| name != skip).map(|(_, page)| page.tile.id.clone()).collect()
}

fn parses(project: &Path) -> Vec<(String, String, Option<Page>)> {
    page_texts(project)
        .unwrap_or_default()
        .into_iter()
        .map(|(name, text)| {
            let page = studio_menus::parse(&name, &text).ok();
            (name, text, page)
        })
        .collect()
}

fn unique_tile(base: &str, taken: &BTreeSet<String>) -> String {
    let base = clip_bytes(base, 32);
    if !taken.contains(&base) {
        return base;
    }
    for n in 2..100 {
        let suffix = format!("_{n}");
        let id = format!("{}{suffix}", clip_bytes(&base, 32 - suffix.len()));
        if !taken.contains(&id) {
            return id;
        }
    }
    base
}

fn read_pages(studio: &Studio) -> Answer {
    let project = studio.project()?;
    let mut entries: Vec<Value> = Vec::new();
    let mut parsed: Vec<(String, Page)> = Vec::new();
    let mut problems_per_page: Vec<Vec<studio_menus::Problem>> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut top: Vec<Problem> = Vec::new();
    let mut all_parsed = true;
    let have = pictures(&project)?;
    for entry in files::list(&project)? {
        let Some(name) = page_of(&entry.file) else { continue };
        names.push(name.to_string());
        let text = match files::read_text(&project, &entry.file) {
            Ok(text) => text,
            Err(problem) => {
                all_parsed = false;
                top.push(problem);
                entries.push(json!({
                    "name": name, "file": entry.file, "page": Value::Null, "layout": [], "problems": [],
                }));
                problems_per_page.push(Vec::new());
                parsed.push((name.to_string(), empty_page(name)));
                continue;
            }
        };
        match studio_menus::parse(name, &text) {
            Ok(page) => {
                let mut list = studio_menus::check(&page);
                for (key, picture) in missing_pictures(&page, &have) {
                    list.push(picture_problem(&page.name, &key, &picture));
                }
                for p in &mut list {
                    if p.file.is_none() {
                        p.file = Some(entry.file.clone());
                    }
                }
                let layout = studio_menus::layout(&page);
                let problems: Vec<Problem> = list.iter().cloned().map(core_problem).collect();
                entries.push(json!({
                    "name": name,
                    "file": entry.file,
                    "page": page,
                    "layout": layout,
                    "problems": problems,
                }));
                parsed.push((name.to_string(), page));
                problems_per_page.push(list);
            }
            Err(errors) => {
                all_parsed = false;
                let mut list = errors;
                for p in &mut list {
                    if p.file.is_none() {
                        p.file = Some(entry.file.clone());
                    }
                }
                let problems: Vec<Problem> = list.iter().cloned().map(core_problem).collect();
                entries.push(json!({
                    "name": name,
                    "file": entry.file,
                    "page": Value::Null,
                    "layout": [],
                    "problems": problems,
                }));
                problems_per_page.push(list);
                parsed.push((name.to_string(), empty_page(name)));
            }
        }
    }
    // What only several pages together can be wrong with: a shared tile, a link without a page, a loop.
    if all_parsed && !parsed.is_empty() {
        let pages: Vec<Page> = parsed.iter().map(|(_, page)| page.clone()).collect();
        if let Err(errors) = studio_menus::parts(&pages) {
            for error in errors {
                let place = error.place();
                let at = if let Some(rest) = place.strip_prefix("page \"") {
                    rest.split('"').next().and_then(|name| names.iter().position(|n| n == name))
                } else {
                    None
                };
                if let Some(index) = at {
                    let signature = |p: &studio_menus::Problem| format!("{}|{}", p.key.as_deref().unwrap_or(""), p.message);
                    if !problems_per_page[index].iter().any(|p| signature(p) == signature(&error)) {
                        problems_per_page[index].push(error.clone());
                        if let Some(slot) = entries[index].get_mut("problems").and_then(Value::as_array_mut) {
                            slot.push(json!(core_problem(error)));
                        }
                    }
                } else if !top.iter().any(|p| p.message == error.message && p.key == error.key) {
                    top.push(core_problem(error));
                }
            }
        }
    }
    Ok(json!({ "pages": entries, "problems": top }))
}

fn empty_page(name: &str) -> Page {
    Page {
        name: name.to_string(),
        title: name.to_string(),
        subtitle: None,
        background: None,
        columns: None,
        focus: None,
        help: None,
        tile: Tile { id: name.to_string(), title: clip_bytes(name, 32), subtitle: None, picture: None },
        items: Vec::new(),
    }
}

fn add_page(studio: &Studio, name: &str, title: &str) -> Answer {
    if !valid_name(name) {
        return Err(invalid_name(name));
    }
    let project = studio.project()?;
    let texts = page_texts(&project)?;
    let existing: Vec<(String, Page)> = texts
        .iter()
        .filter_map(|(n, t)| studio_menus::parse(n, t).ok().map(|p| (n.clone(), p)))
        .collect();
    if texts.iter().any(|(n, _)| n == name) {
        return Err(vec![Problem::new(E_PAGE_EXISTS, format!("There is already a page named {name}.")).at(page_file(name))]);
    }
    if texts.len() >= MOST_PAGES {
        return Err(vec![Problem::new(E_PAGE_LIMIT, "A mod can have at most 8 menu pages.")]);
    }
    let taken = all_tile_ids(&existing, "");
    let tile = unique_tile(name, &taken);
    let page = Page {
        name: name.to_string(),
        title: title.to_string(),
        subtitle: None,
        background: None,
        columns: None,
        focus: None,
        help: None,
        tile: Tile { id: tile, title: clip_bytes(title, 32), subtitle: None, picture: None },
        items: Vec::new(),
    };
    ensure_no_new(None, &page)?;
    let text = studio_menus::render("", &page);
    studio.commit("add_page", title, vec![Change::put(page_file(name), text)])
}

fn remove_page(studio: &Studio, page: &str) -> Answer {
    let project = studio.project()?;
    let file = page_file(page);
    if files::read_if(&project, &file)?.is_none() {
        return Err(vec![Problem::new(E_PAGE_MISSING, "This page is no longer in the mod.").at(file)]);
    }
    studio.commit("remove_page", page, vec![Change::remove(file)])
}

fn rename_page(studio: &Studio, page: &str, title: Option<&str>, name: Option<&str>) -> Answer {
    if title.is_none() && name.is_none() {
        return Err(vec![Problem::new(studio_core::E_USAGE, "Give a new title, a new name, or both.")]);
    }
    let project = studio.project()?;
    let (old_text, mut changed) = load_page(&project, page)?;
    let new_name = name.unwrap_or(page);
    let identity_changed = new_name != page;
    if identity_changed {
        if !valid_name(new_name) {
            return Err(invalid_name(new_name));
        }
        if files::read_if(&project, &page_file(new_name))?.is_some() {
            return Err(vec![Problem::new(E_PAGE_EXISTS, format!("There is already a page named {new_name}.")).at(page_file(new_name))]);
        }
    }
    let old = changed.clone();
    if let Some(title) = title {
        changed.title = title.to_string();
        let old_default = clip_bytes(&old.title, 32);
        if old.tile.title == old.title || old.tile.title == old_default {
            changed.tile.title = clip_bytes(title, 32);
        }
    }
    changed.name = new_name.to_string();
    let mut changes = Vec::new();
    let mut files_changed = BTreeSet::new();
    if identity_changed {
        let taken = {
            let all: Vec<(String, Page)> = parses(&project)
                .into_iter()
                .filter_map(|(n, _, p)| p.map(|p| (n, p)))
                .collect();
            all_tile_ids(&all, page)
        };
        if old.tile.id == page && !taken.contains(new_name) {
            changed.tile.id = new_name.to_string();
        }
    }
    ensure_no_new(Some(&old), &changed)?;
    let rendered = studio_menus::render(&old_text, &changed);
    if identity_changed {
        changes.push(Change::put(page_file(new_name), rendered));
        changes.push(Change::remove(page_file(page)));
        files_changed.insert(page_file(page));
        files_changed.insert(page_file(new_name));
    } else {
        changes.push(Change::put(page_file(page), rendered));
        files_changed.insert(page_file(page));
    }
    if identity_changed {
        // Links to the page follow it.
        for (other_name, other_text, other) in parses(&project) {
            if other_name == page || other_name == new_name {
                continue;
            }
            let Some(mut other_page) = other else { continue };
            let mut touched = false;
            for item in &mut other_page.items {
                if let Some(Action::OpenPage { page: target }) = &mut item.action {
                    if target == page {
                        *target = new_name.to_string();
                        touched = true;
                    }
                }
            }
            if touched {
                let file = page_file(&other_name);
                changes.push(Change::put(&file, studio_menus::render(&other_text, &other_page)));
                files_changed.insert(file);
            }
        }
    }
    let about = title.unwrap_or(new_name);
    studio.commit("rename_page", about, changes)
}

fn copy_page(studio: &Studio, page: &str, to: &str, title: Option<&str>) -> Answer {
    if !valid_name(to) {
        return Err(invalid_name(to));
    }
    let project = studio.project()?;
    let texts = page_texts(&project)?;
    if texts.iter().any(|(n, _)| n == to) {
        return Err(vec![Problem::new(E_PAGE_EXISTS, format!("There is already a page named {to}.")).at(page_file(to))]);
    }
    if texts.len() >= MOST_PAGES {
        return Err(vec![Problem::new(E_PAGE_LIMIT, "A mod can have at most 8 menu pages.")]);
    }
    let (original_text, original) = load_page(&project, page)?;
    let existing: Vec<(String, Page)> = texts
        .iter()
        .filter_map(|(n, t)| studio_menus::parse(n, t).ok().map(|p| (n.clone(), p)))
        .collect();
    let taken = all_tile_ids(&existing, "");
    let mut copy = original.clone();
    copy.name = to.to_string();
    copy.title = title.map(str::to_string).unwrap_or_else(|| clip_bytes(&format!("{} copy", original.title), 64));
    copy.tile.id = unique_tile(to, &taken);
    copy.tile.title = clip_bytes(&copy.title, 32);
    copy.tile.picture = original.tile.picture.clone();
    ensure_no_new(None, &copy)?;
    let text = studio_menus::render(&original_text, &copy);
    studio.commit("copy_page", &copy.title, vec![Change::put(page_file(to), text)])
}

fn set_tile(studio: &Studio, page: &str, id: Option<String>, title: String, subtitle: Option<String>, picture: Option<String>) -> Answer {
    let project = studio.project()?;
    let (old_text, mut changed) = load_page(&project, page)?;
    let old = changed.clone();
    let tile_id = id.unwrap_or_else(|| page.to_string());
    if !valid_name(&tile_id) {
        return Err(invalid_name(&tile_id));
    }
    let existing: Vec<(String, Page)> = parses(&project)
        .into_iter()
        .filter_map(|(n, _, p)| p.map(|p| (n, p)))
        .collect();
    if all_tile_ids(&existing, page).contains(&tile_id) {
        return Err(vec![Problem::new(E_TILE_EXISTS, "Another page uses this tile name already.")]);
    }
    changed.tile = Tile { id: tile_id, title, subtitle, picture };
    ensure_no_new(Some(&old), &changed)?;
    let text = studio_menus::render(&old_text, &changed);
    studio.commit("set_tile", &changed.tile.title, vec![Change::put(page_file(page), text)])
}

fn kind_from(text: &str) -> Option<ItemKind> {
    Some(match text {
        "button" => ItemKind::Button,
        "toggle" => ItemKind::Toggle,
        "choice" => ItemKind::Choice,
        "slider" => ItemKind::Slider,
        "input" => ItemKind::Input,
        "label" => ItemKind::Label,
        "heading" => ItemKind::Heading,
        "gap" => ItemKind::Gap,
        "picture" => ItemKind::Picture,
        "progress" => ItemKind::Progress,
        "table" => ItemKind::Table,
        "cars" => ItemKind::Cars,
        "canvas" => ItemKind::Canvas,
        "seek" => ItemKind::Seek,
        "icons" => ItemKind::Icons,
        _ => return None,
    })
}

fn kind_stem(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Button => "button",
        ItemKind::Toggle => "toggle",
        ItemKind::Choice => "choice",
        ItemKind::Slider => "slider",
        ItemKind::Input => "input",
        ItemKind::Label => "label",
        ItemKind::Heading => "heading",
        ItemKind::Gap => "gap",
        ItemKind::Picture => "picture",
        ItemKind::Progress => "progress",
        ItemKind::Table => "table",
        ItemKind::Cars => "cars",
        ItemKind::Canvas => "canvas",
        ItemKind::Seek => "seek",
        ItemKind::Icons => "icons",
    }
}

fn item_ids(page: &Page) -> BTreeSet<String> {
    page.items
        .iter()
        .enumerate()
        .map(|(index, item)| item.id.clone().unwrap_or_else(|| format!("item{}", index + 1)))
        .collect()
}

fn new_item_id(stem: &str, taken: &BTreeSet<String>) -> String {
    for n in 1..1000 {
        let id = format!("{stem}_{n}");
        if !taken.contains(&id) {
            return id;
        }
    }
    clip_bytes(stem, 60)
}

/// Width and height of a PNG in `pictures/`, from its header.
fn picture_size(project: &Path, name: &str) -> Option<(u32, u32)> {
    let bytes = files::read_if(project, &format!("pictures/{name}.png")).ok()??;
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

/// The size a picture block gets at first: the picture's own shape, as large as the page allows.
fn picture_block(project: &Path, name: &str) -> (i32, i32) {
    let Some((width, height)) = picture_size(project, name) else { return (200, 100) };
    let (width, height) = (f64::from(width), f64::from(height));
    let scale = (studio_menus::PAGE_WIDTH / width).min(studio_menus::PAGE_HEIGHT / height);
    ((width * scale).round().max(1.0) as i32, (height * scale).round().max(1.0) as i32)
}

fn first_picture(project: &Path) -> Option<String> {
    let mut names: Vec<String> = files::list(project)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| {
            let rest = entry.file.strip_prefix("pictures/")?;
            let name = rest.strip_suffix(".png")?;
            (!name.contains('/') && valid_name(name)).then(|| name.to_string())
        })
        .collect();
    names.sort();
    names.into_iter().next()
}

fn make_item(kind: ItemKind, id: String, text: Option<String>, given: Option<String>, project: &Path) -> Item {
    let title = |fallback: &str| text.clone().unwrap_or_else(|| fallback.to_string());
    let mut item = Item { kind, id: Some(id), ..Item::new(kind) };
    match kind {
        ItemKind::Button => {
            item.text = Some(title("Button"));
            item.picture = given;
        }
        ItemKind::Toggle => {
            item.text = Some(title("Switch"));
            item.on = Some(false);
        }
        ItemKind::Choice => {
            item.text = Some(title("Choice"));
            item.options = Some(vec!["Option 1".into(), "Option 2".into()]);
            item.index = Some(0);
        }
        ItemKind::Slider => {
            item.text = Some(title("Slider"));
            item.min = Some(0.0);
            item.max = Some(10.0);
            item.step = Some(1.0);
            item.value = Some(ItemValue::Number(5.0));
        }
        ItemKind::Input => {
            item.text = Some(title("Text entry"));
            item.value = Some(ItemValue::Text(String::new()));
            item.max_length = Some(32);
        }
        ItemKind::Label => item.text = Some(title("Some text")),
        ItemKind::Heading => item.text = Some(title("Heading")),
        ItemKind::Gap => {}
        ItemKind::Picture => {
            let (width, height) = given.as_deref().map_or((200, 100), |picture| picture_block(project, picture));
            (item.width, item.height) = (Some(width), Some(height));
            item.picture = given;
        }
        ItemKind::Progress => {
            item.text = Some(title("Progress"));
            item.value = Some(ItemValue::Number(0.0));
            item.max = Some(100.0);
        }
        ItemKind::Table => {
            item.text = Some(title("Table"));
            item.head = Some(vec!["Column 1".into(), "Column 2".into()]);
            item.rows = Some(vec![vec!["A".into(), "B".into()], vec!["C".into(), "D".into()]]);
        }
        ItemKind::Cars => {
            item.text = Some(title("Cars"));
            item.cars = Some(Vec::new());
        }
        ItemKind::Canvas => {
            item.width = Some(440);
            item.height = Some(100);
            item.draw = Some(vec![Shape::Text {
                x: 8.0,
                y: 24.0,
                text: "Text".into(),
                size: Some(14),
                colour: Some("#ffffff".into()),
                align: Some(Align::Left),
            }]);
        }
        ItemKind::Seek => {
            item.value = Some(ItemValue::Number(0.0));
            item.max = Some(10.0);
            item.step = Some(1.0);
            item.left = Some("0:00".into());
            item.right = Some("0:10".into());
        }
        ItemKind::Icons => {
            let picture = given.or_else(|| first_picture(project)).unwrap_or_else(|| "logo".into());
            item.buttons = Some(vec![IconButton { id: "ok".into(), picture, help: None }]);
        }
    }
    item
}

fn add_item(studio: &Studio, page: &str, kind: &str, index: Option<usize>, text: Option<String>, picture: Option<String>) -> Answer {
    let Some(kind) = kind_from(kind) else {
        return Err(vec![Problem::new(E_KIND, format!("There is no building block called {kind}."))]);
    };
    let project = studio.project()?;
    let (old_text, mut changed) = load_page(&project, page)?;
    let old = changed.clone();
    let at = index.unwrap_or(changed.items.len());
    if at > changed.items.len() {
        return Err(vec![Problem::new(E_ITEM_MISSING, "There is no such place in the page.")]);
    }
    let id = new_item_id(kind_stem(kind), &item_ids(&changed));
    let item = make_item(kind, id, text, picture, &project);
    let size = (item.kind == ItemKind::Picture).then_some(item.width.zip(item.height)).flatten();
    changed.items.insert(at, item);
    ensure_no_new(Some(&old), &changed)?;
    let text = studio_menus::render(&old_text, &changed);
    let mut done = studio.commit("add_item", &changed.title, vec![Change::put(page_file(page), text)])?;
    if let Some((width, height)) = size {
        done["width"] = json!(width);
        done["height"] = json!(height);
        done["size"] = json!({ "width": width, "height": height });
        done["index"] = json!(at);
    }
    Ok(done)
}

fn change_item(studio: &Studio, page: &str, index: usize, raw: Value) -> Answer {
    let item: Item = serde_json::from_value(raw)
        .map_err(|e| vec![Problem::new(studio_core::E_VALUE, format!("The block is not valid: {e}"))])?;
    let project = studio.project()?;
    let (old_text, mut changed) = load_page(&project, page)?;
    let old = changed.clone();
    let Some(slot) = changed.items.get_mut(index) else {
        return Err(vec![Problem::new(E_ITEM_MISSING, "There is no such block on this page.")]);
    };
    *slot = item;
    ensure_no_new(Some(&old), &changed)?;
    let text = studio_menus::render(&old_text, &changed);
    studio.commit("change_item", &changed.title, vec![Change::put(page_file(page), text)])
}

fn move_item(studio: &Studio, page: &str, from: usize, to: usize) -> Answer {
    let project = studio.project()?;
    let (old_text, mut changed) = load_page(&project, page)?;
    let old = changed.clone();
    let count = changed.items.len();
    if from >= count || to >= count {
        return Err(vec![Problem::new(E_ITEM_MISSING, "There is no such block on this page.")]);
    }
    if from == to {
        return Ok(json!({ "files": [] }));
    }
    let item = changed.items.remove(from);
    changed.items.insert(to, item);
    ensure_no_new(Some(&old), &changed)?;
    let text = studio_menus::render(&old_text, &changed);
    studio.commit("move_item", &changed.title, vec![Change::put(page_file(page), text)])
}

fn remove_item(studio: &Studio, page: &str, index: usize) -> Answer {
    let project = studio.project()?;
    let (old_text, mut changed) = load_page(&project, page)?;
    let old = changed.clone();
    if index >= changed.items.len() {
        return Err(vec![Problem::new(E_ITEM_MISSING, "There is no such block on this page.")]);
    }
    changed.items.remove(index);
    ensure_no_new(Some(&old), &changed)?;
    let text = studio_menus::render(&old_text, &changed);
    studio.commit("remove_item", &changed.title, vec![Change::put(page_file(page), text)])
}
