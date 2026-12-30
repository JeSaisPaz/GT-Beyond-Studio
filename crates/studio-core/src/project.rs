//! The project as a whole: made, looked at, checked file by file.

use std::fs;
use std::path::Path;

use gtcore::livery::{check_layer, Livery, FOLDER};
use gtcore::{CoreError, Manifest};
use serde::Serialize;

use crate::car::{BrandFile, CarFile};
use crate::{files, kit, set, Problem, Result, E_EXISTS, E_MISSING};

const STUDIO_TOML: &str = "# GT Beyond Studio project. Nothing a mod needs is in here.\nformat = 1\n";

/// Makes a new project in `folder`, which has to be empty or not there yet.
pub fn create(folder: &Path, id: &str, name: &str, author: &str) -> Result<()> {
    let word = |text: &str| toml_edit::Value::from(text).to_string();
    let manifest = format!(
        "id = {}\nname = {}\nversion = \"0.1.0\"\nauthor = {}\ngame = \"UCES01245@2.00\"\napi = \"^1\"\n",
        word(id), word(name), word(author)
    );
    if name.trim().is_empty() || author.trim().is_empty() {
        return Err(Problem::new(crate::E_VALUE, "A mod needs a name and an author."));
    }
    Manifest::parse_str(&manifest)?;
    match fs::read_dir(folder).map(|mut entries| entries.next().is_none()) {
        Ok(false) => return Err(Problem::new(E_EXISTS, format!("The folder {} is not empty.", folder.display()))),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(Problem::io(folder.display(), e)),
        _ => {}
    }
    let write = |file: &str, text: &str| files::write_atomic(&folder.join(file), text.as_bytes());
    write("mod.toml", &manifest)?;
    write("studio.toml", STUDIO_TOML)?;
    write("scripts/main.ts", "export function main(): void {\n}\n")?;
    write(".gitignore", "build/\n.studio/\n")
}

/// An error unless `folder` is a mod's folder.
pub fn check_is_project(folder: &Path) -> Result<()> {
    if folder.join("mod.toml").is_file() {
        return Ok(());
    }
    let text = format!("{} is not a mod: it has no file mod.toml.", folder.display());
    Err(Problem::new(E_MISSING, text))
}

#[derive(Debug, Clone, Serialize)]
pub struct CarEntry {
    pub id: String,
    /// `None` when `car.toml` has a problem.
    pub car: Option<CarFile>,
    pub problems: Vec<Problem>,
    /// `model.glb` is there: its size in bytes and when it changed.
    pub model: Option<files::FileEntry>,
}

/// Every car of the project, by id.
pub fn cars(project: &Path, all: &[files::FileEntry]) -> Vec<CarEntry> {
    all.iter()
        .filter_map(|entry| Some((entry, entry.file.strip_prefix("cars/")?.strip_suffix("/car.toml")?)))
        .filter(|(_, id)| !id.contains('/'))
        .map(|(entry, id)| {
            let parsed = files::read_text(project, &entry.file)
                .map_err(|e| vec![e])
                .and_then(|text| CarFile::parse(&entry.file, &text))
                .and_then(|car| crate::car::check_id(id).map(|()| car).map_err(|e| vec![e.at(&entry.file)]));
            let model = format!("cars/{id}/model.glb");
            let (car, problems) = match parsed {
                Ok(car) => (Some(car), Vec::new()),
                Err(problems) => (None, problems),
            };
            CarEntry { id: id.into(), car, problems, model: all.iter().find(|e| e.file == model).cloned() }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct BrandEntry {
    pub id: String,
    /// `None` when its file has a problem.
    pub brand: Option<BrandFile>,
    pub problems: Vec<Problem>,
}

/// Every brand of the project, by id.
pub fn brands(project: &Path, all: &[files::FileEntry]) -> Vec<BrandEntry> {
    all.iter()
        .filter_map(|entry| Some((&entry.file, entry.file.strip_prefix("brands/")?.strip_suffix(".toml")?)))
        .map(|(file, id)| {
            let parsed = files::read_text(project, file).map_err(|e| vec![e]).and_then(|text| BrandFile::parse(file, &text));
            let (brand, problems) = match parsed {
                Ok(brand) => (Some(brand), Vec::new()),
                Err(problems) => (None, problems),
            };
            BrandEntry { id: id.into(), brand, problems }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveryEntry {
    pub id: String,
    /// `None` when its file has a problem.
    pub livery: Option<Livery>,
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrackEntry {
    pub id: String,
    /// Empty when `track.toml` cannot be read.
    pub name: String,
    pub has_model: bool,
}

/// Every track of the project, `tracks/<id>/track.toml`, by id.
pub fn tracks(project: &Path, all: &[files::FileEntry]) -> Vec<TrackEntry> {
    all.iter()
        .filter_map(|entry| Some((&entry.file, entry.file.strip_prefix("tracks/")?.strip_suffix("/track.toml")?)))
        .filter(|(_, id)| !id.contains('/'))
        .map(|(file, id)| {
            let text = files::read_text(project, file).unwrap_or_default();
            let name = text.parse::<toml_edit::DocumentMut>().ok();
            let name = name.and_then(|doc| doc.get("name")?.as_str().map(str::to_string)).unwrap_or_default();
            let model = format!("tracks/{id}/model.glb");
            TrackEntry { id: id.into(), name, has_model: all.iter().any(|e| e.file == model) }
        })
        .collect()
}

/// Every livery of the project, by id.
pub fn liveries(project: &Path, all: &[files::FileEntry]) -> Vec<LiveryEntry> {
    all.iter()
        .filter_map(|entry| Some((&entry.file, entry.file.strip_prefix(FOLDER)?.strip_suffix(".toml")?)))
        .map(|(file, id)| {
            let parsed = files::read_text(project, file).map_err(|e| vec![e]).and_then(|text| livery(file, &text));
            let (livery, problems) = match parsed {
                Ok(livery) => (Some(livery), Vec::new()),
                Err(problems) => (None, problems),
            };
            LiveryEntry { id: id.into(), livery, problems }
        })
        .collect()
}

/// Reads `liveries/<id>.toml`. What is wrong with its layers is said as for the layers of a car.
pub fn livery(file: &str, text: &str) -> std::result::Result<Livery, Vec<Problem>> {
    Livery::parse(file, text.as_bytes()).map_err(|error| {
        let layers = toml_edit::de::from_str::<Livery>(text).map(|livery| livery.layers).unwrap_or_default();
        let flaws = layers.iter().enumerate().flat_map(|(n, layer)| check_layer(layer, &format!("layer.{n}")));
        let found: Vec<Problem> = flaws.map(|flaw| Problem::new(flaw.code, flaw.message).at(file).key(flaw.key)).collect();
        if found.is_empty() { vec![livery_problem(file, error)] } else { found }
    })
}

/// What `gtcore` says about a livery as `<file>: <key>: <what>`.
pub fn livery_problem(file: &str, error: CoreError) -> Problem {
    let text = error.message.strip_prefix(&format!("{file}: ")).unwrap_or(&error.message);
    match text.split_once(": ") {
        Some((key, what)) if key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_') => Problem::new(&error.code, what).at(file).key(key),
        _ => Problem::new(&error.code, text).at(file),
    }
}

/// What is wrong with the text of one of the project's own files. Files the core does not know have no problems here.
pub fn check_file(file: &str, text: &str) -> Vec<Problem> {
    let parts: Vec<&str> = file.split('/').collect();
    match parts[..] {
        ["mod.toml"] => Manifest::parse_str(text).err().map(|e| Problem::from(e).at(file)).into_iter().collect(),
        ["cars", _, "car.toml"] => CarFile::parse(file, text).err().unwrap_or_default(),
        ["liveries", ..] if file.ends_with(".toml") => livery(file, text).err().unwrap_or_default(),
        ["brands", name] if name.ends_with(".toml") => BrandFile::parse(file, text).err().unwrap_or_default(),
        _ if file.ends_with(".toml") => set::parse(file, text).err().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The declarations and settings that another editor needs to help with the scripts; not part of the project's history.
pub fn api_version() -> Result<String> {
    let path = kit::root().join("api/gtts-manifest.json");
    let text = fs::read_to_string(&path).map_err(|e| Problem::io(path.display(), e))?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| Problem::io(path.display(), e))?;
    Ok(json["apiVersion"].as_str().unwrap_or_default().to_string())
}
