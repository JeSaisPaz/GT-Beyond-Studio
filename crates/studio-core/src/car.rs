//! `cars/<id>/car.toml`: the car data of a project (design §4.1, §6.4).
//!
//! Trust boundary: project files are stranger-controlled input. A malformed file yields a
//! diagnostic and stays byte-identical; nothing is repaired silently. Writes are atomic and
//! formatting-preserving (toml_edit round-trip).

use std::path::{Path, PathBuf};

use gtmod::json::{Diagnostic, E_MANIFEST_FIELD, E_MOD_NOT_FOUND, E_TARGET_EXISTS};
use toml_edit::{Array, DocumentMut, Item, Value};

use crate::journal::{self, Reverse};
use crate::op::{CarField, OpSuccess};
use crate::{atomic_write, internal};

pub const E_CAR: &str = "E_CAR";

/// The owned-car record stores a 16-bit id (proved: GT-PC-dev `22 - Limits.md`, car.id_16bit).
fn valid_id(id: u32) -> bool {
    (1..=65535).contains(&id)
}

fn car_dir(project: &Path, id: u32) -> PathBuf {
    project.join("cars").join(id.to_string())
}

fn car_file(project: &Path, id: u32) -> PathBuf {
    car_dir(project, id).join("car.toml")
}

fn rel(project: &Path, path: &Path) -> String {
    path.strip_prefix(project)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| path.to_string_lossy().to_string())
}

fn number_value(v: f64) -> Value {
    if v.fract() == 0.0 && v >= i64::MIN as f64 && v <= i64::MAX as f64 {
        Value::from(v as i64)
    } else {
        Value::from(v)
    }
}

fn parse_car_file(project: &Path, id: u32) -> Result<(PathBuf, String, DocumentMut), Diagnostic> {
    let file = car_file(project, id);
    if !file.exists() {
        return Err(Diagnostic::simple(
            E_MOD_NOT_FOUND,
            format!("no car {id} in this project (expected {})", file.display()),
        ));
    }
    let rel_path = rel(project, &file);
    let text = std::fs::read_to_string(&file).map_err(internal)?;
    let doc = text.parse::<DocumentMut>().map_err(|e| {
        Diagnostic::simple(E_CAR, format!("cannot parse car.toml: {e}")).with_file(rel_path.clone(), None, None)
    })?;
    Ok((file, rel_path, doc))
}

fn data_table<'a>(doc: &'a mut DocumentMut, rel_path: &str) -> Result<&'a mut toml_edit::Table, Diagnostic> {
    doc["data"].as_table_mut().ok_or_else(|| {
        Diagnostic::simple(E_CAR, "car.toml has no [data] table").with_file(rel_path, None, None)
    })
}

/// `add_car`: create `cars/<id>/car.toml` with `[car]` identity and `[data]` price/power/weight
/// at 0, marked in `defaulted` (design §6.4: from zero, the Studio marks what is still a default).
pub fn add_car(project: &Path, id: u32, name: &str, brand: &str) -> Result<OpSuccess, Diagnostic> {
    if !valid_id(id) {
        return Err(Diagnostic::simple(
            E_MANIFEST_FIELD,
            format!("car id {id} outside 1..=65535 (16-bit owned-car record limit)"),
        ));
    }
    if name.trim().is_empty() || brand.trim().is_empty() {
        return Err(Diagnostic::simple(E_MANIFEST_FIELD, "name and brand must not be empty"));
    }
    let file = car_file(project, id);
    if file.exists() {
        return Err(Diagnostic::simple(
            E_TARGET_EXISTS,
            format!("car {id} already exists: {}", file.display()),
        ));
    }
    std::fs::create_dir_all(car_dir(project, id)).map_err(internal)?;

    let mut car = toml_edit::Table::new();
    car["id"] = toml_edit::value(id as i64);
    car["name"] = toml_edit::value(name);
    car["brand"] = toml_edit::value(brand);
    let mut data = toml_edit::Table::new();
    data["price"] = toml_edit::value(0);
    data["power"] = toml_edit::value(0);
    data["weight"] = toml_edit::value(0);
    let mut defaulted = Array::new();
    for f in ["price", "power", "weight"] {
        defaulted.push(Value::from(f));
    }
    data["defaulted"] = Item::Value(Value::Array(defaulted));

    let mut doc = DocumentMut::new();
    doc["car"] = Item::Table(car);
    doc["data"] = Item::Table(data);

    atomic_write(&file, doc.to_string().as_bytes())?;
    let rel_path = rel(project, &file);
    journal::append(project, "add_car", Reverse::DeleteFile { file: rel_path.clone() })?;
    Ok(OpSuccess { op: "add_car".to_string(), files: vec![rel_path] })
}

/// `set_car_data`: set one `[data]` field and clear its default mark. Journaled for undo.
pub fn set_car_data(project: &Path, id: u32, field: CarField, value: f64) -> Result<OpSuccess, Diagnostic> {
    if !value.is_finite() {
        return Err(Diagnostic::simple(E_MANIFEST_FIELD, "value must be a finite number"));
    }
    let (file, rel_path, mut doc) = parse_car_file(project, id)?;
    let key = field.as_str();
    let data = data_table(&mut doc, &rel_path)?;

    let old = data
        .get(key)
        .and_then(|i| i.as_value())
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)));
    let old_defaulted = data
        .get("defaulted")
        .and_then(|i| i.as_array())
        .map(|a| a.iter().any(|v| v.as_str() == Some(key)))
        .unwrap_or(false);

    data[key] = Item::Value(number_value(value));
    if let Some(arr) = data.get_mut("defaulted").and_then(|i| i.as_array_mut()) {
        let pos = arr.iter().position(|v| v.as_str() == Some(key));
        if let Some(pos) = pos {
            arr.remove(pos);
        }
    }

    atomic_write(&file, doc.to_string().as_bytes())?;
    journal::append(
        project,
        "set_car_data",
        Reverse::SetTomlValue {
            file: rel_path.clone(),
            section: "data".to_string(),
            key: key.to_string(),
            old,
            old_defaulted,
        },
    )?;
    Ok(OpSuccess { op: "set_car_data".to_string(), files: vec![rel_path] })
}

/// One car of a project, as assistants and the window read it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CarInfo {
    pub id: u32,
    pub name: String,
    pub brand: String,
    pub price: f64,
    pub power: f64,
    pub weight: f64,
    pub defaulted: Vec<String>,
}

/// List the cars of a project (`cars/*/car.toml`). A malformed file is a diagnostic, never a
/// silent skip (trust boundary).
pub fn list_cars(project: &Path) -> Result<Vec<CarInfo>, Diagnostic> {
    let dir = project.join("cars");
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(internal(e)),
    };
    let mut cars = Vec::new();
    for entry in entries {
        let dir = entry.map_err(internal)?.path();
        if !dir.is_dir() {
            continue;
        }
        let path = dir.join("car.toml");
        if !path.is_file() {
            continue;
        }
        let id = dir
            .file_name()
            .and_then(|f| f.to_str())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let rel_path = rel(project, &path);
        let text = std::fs::read_to_string(&path).map_err(internal)?;
        let doc = text.parse::<DocumentMut>().map_err(|e| {
            Diagnostic::simple(E_CAR, format!("cannot parse car.toml: {e}")).with_file(rel_path, None, None)
        })?;
        let str_at = |section: &str, key: &str| {
            doc[section][key].as_value().and_then(|v| v.as_str()).unwrap_or("").to_string()
        };
        let num_at = |key: &str| {
            doc["data"][key]
                .as_value()
                .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                .unwrap_or(0.0)
        };
        let defaulted = doc["data"]["defaulted"]
            .as_value()
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        cars.push(CarInfo {
            id,
            name: str_at("car", "name"),
            brand: str_at("car", "brand"),
            price: num_at("price"),
            power: num_at("power"),
            weight: num_at("weight"),
            defaulted,
        });
    }
    cars.sort_by_key(|c| c.id);
    Ok(cars)
}

/// Restore a `[data]` value from a journal reverse patch (used by `undo`).
pub fn restore_value(
    project: &Path,
    file: &str,
    section: &str,
    key: &str,
    old: Option<f64>,
    old_defaulted: bool,
) -> Result<(), Diagnostic> {
    let path = project.join(file);
    let text = std::fs::read_to_string(&path).map_err(internal)?;
    let mut doc = text.parse::<DocumentMut>().map_err(|e| {
        Diagnostic::simple(E_CAR, format!("cannot parse {file}: {e}")).with_file(file, None, None)
    })?;
    let table = doc[section].as_table_mut().ok_or_else(|| {
        Diagnostic::simple(E_CAR, format!("{file} has no [{section}] table")).with_file(file, None, None)
    })?;
    match old {
        Some(v) => table[key] = Item::Value(number_value(v)),
        None => {
            table.remove(key);
        }
    }
    if old_defaulted {
        let present = table
            .get("defaulted")
            .and_then(|i| i.as_array())
            .map(|a| a.iter().any(|v| v.as_str() == Some(key)))
            .unwrap_or(false);
        if !present {
            if table.get("defaulted").is_none() {
                table["defaulted"] = Item::Value(Value::Array(Array::new()));
            }
            if let Some(arr) = table.get_mut("defaulted").and_then(|i| i.as_array_mut()) {
                arr.push(Value::from(key));
            }
        }
    }
    atomic_write(&path, doc.to_string().as_bytes())
}
