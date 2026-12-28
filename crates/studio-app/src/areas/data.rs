//! Data: the game's own cars, changed. The table, parts taken over whole from another car, and the
//! `data/cars.toml` file and data script behind the Data area.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::Engine;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use studio_core::car::CarFile;
use studio_core::set::{set, Key};
use studio_core::{files, Change, Problem};
use studio_data::{CarChange, Catalogue, Changes, GameCar, Part, SortKey};

use crate::{build::Stage, Answer, Studio};

const DATA_FILE: &str = "data/cars.toml";
const NO_GAME: &str = "E_NO_GAME";

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// List and search the game's own cars: name, maker, year, price, power, weight and drive.
    ListCars {
        /// Names, makers or ids that contain this text.
        #[serde(default)]
        query: String,
        /// Only cars of this maker, as the game shows it.
        #[serde(default)]
        maker: Option<String>,
        /// Only cars that have this tuning part to give (gearbox, suspension ...).
        #[serde(default)]
        part: Option<String>,
        /// id, name, maker, year, price, power, weight or drive.
        #[serde(default)]
        sort: Option<String>,
        #[serde(default)]
        descending: bool,
    },
    /// Change one value of a car of the game. A null value puts the game's own value back.
    ChangeCar {
        car: String,
        /// price, year, power, weight or drive.
        field: String,
        #[serde(default)]
        value: Value,
    },
    /// Change the same value of several cars at once; mode is set, add or percent.
    ChangeCars {
        cars: Vec<String>,
        field: String,
        #[serde(default)]
        mode: Option<String>,
        value: Value,
    },
    /// Take a tuning part over whole from another car of the game; a null donor puts the car's own back.
    TakePart {
        car: String,
        /// gearbox, suspension, front_tyres ... ; the key in data/cars.toml.
        part: String,
        #[serde(default)]
        donor: Option<String>,
    },
    /// Take every change of a car back, as the game has it.
    ResetCar { car: String },
    /// The changes of data/cars.toml and what is wrong with the file.
    DataChanges,
    /// The picture of a car of the game, as a PNG file in base64.
    CarPicture { car: String },
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::ListCars { query, maker, part, sort, descending } => list(studio, &query, maker.as_deref(), part.as_deref(), sort.as_deref(), descending),
        Do::ChangeCar { car, field, value } => change_one(studio, &car, &field, value),
        Do::ChangeCars { cars, field, mode, value } => change_many(studio, &cars, &field, mode.as_deref(), value),
        Do::TakePart { car, part, donor } => take_part(studio, &car, &part, donor.as_deref()),
        Do::ResetCar { car } => reset(studio, &car),
        Do::DataChanges => data_changes(studio),
        Do::CarPicture { car } => picture(studio, &car),
    }
}

fn convert(problem: studio_data::Problem) -> Problem {
    Problem {
        code: problem.code,
        message: problem.message,
        file: problem.file,
        line: problem.line,
        column: problem.column,
        key: problem.key,
        severity: problem.severity,
    }
}

fn convert_all(problems: Vec<studio_data::Problem>) -> Vec<Problem> {
    problems.into_iter().map(convert).collect()
}

/// What the Studio remembers of a project folder and its game tables between commands.
static CATALOGUE: Mutex<Option<(PathBuf, Arc<Catalogue>)>> = Mutex::new(None);

/// Where the launcher keeps the player's data (`rust/launcher/src/paths.rs`): `GT_BEYOND_HOME`, else the folder the
/// player moved it to, else the system's place.
fn installed_data() -> Option<PathBuf> {
    use std::env::var_os;
    let set = |name: &str| var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if let Some(home) = var_os("GT_BEYOND_HOME").filter(|v| !v.is_empty()) {
        return Some(home.into());
    }
    let home = |under: &str| std::env::home_dir().map(|home| home.join(under));
    let config = if cfg!(windows) { set("APPDATA") } else { set("XDG_CONFIG_HOME").or_else(|| home(".config")) };
    let moved = config
        .and_then(|dir| std::fs::read_to_string(dir.join("GT Beyond").join("data-folder")).ok())
        .map(|text| PathBuf::from(text.trim_end_matches(['\n', '\r'])))
        .filter(|dir| dir.is_absolute());
    moved.or_else(|| {
        if cfg!(windows) {
            set("LOCALAPPDATA").map(|base| base.join("GT Beyond").join("data"))
        } else {
            set("XDG_DATA_HOME").or_else(|| home(".local/share")).map(|base| base.join("GT Beyond"))
        }
    })
}

fn game_candidates(studio: &Studio) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |path: PathBuf| {
        if path.is_dir() && !out.contains(&path) {
            out.push(path);
        }
    };
    if let Some(game) = studio.settings().game {
        if game.is_dir() {
            push(game);
        } else {
            if let Some(data) = installed_data() {
                push(data);
            }
            if let Some(parent) = game.parent() {
                push(parent.to_path_buf());
            }
        }
    }
    if let Ok(given) = std::env::var("GT_GAME_DATA") {
        if !given.is_empty() {
            push(PathBuf::from(given));
        }
    }
    if let Some(data) = installed_data() {
        push(data);
    }
    out
}

fn catalogue(studio: &Studio) -> Result<(PathBuf, Arc<Catalogue>), Problem> {
    let candidates = game_candidates(studio);
    let mut cache = CATALOGUE.lock().unwrap_or_else(|e| e.into_inner());
    let mut last: Option<Problem> = None;
    for base in &candidates {
        if let Some((kept, cat)) = cache.as_ref() {
            if kept == base {
                return Ok((base.clone(), Arc::clone(cat)));
            }
        }
        match Catalogue::load(base) {
            Ok(cat) => {
                let cat = Arc::new(cat);
                *cache = Some((base.clone(), Arc::clone(&cat)));
                return Ok((base.clone(), cat));
            }
            Err(p) => last = Some(convert(p)),
        }
    }
    match last {
        Some(p) => Err(p),
        None => Err(Problem::new(
            NO_GAME,
            "GT Beyond was not found on this PC. Install it and start it once, or choose its data folder in the settings.",
        )),
    }
}

fn sort_key(name: &str) -> Result<SortKey, Problem> {
    Ok(match name {
        "id" => SortKey::Id,
        "name" => SortKey::Name,
        "maker" => SortKey::Maker,
        "year" => SortKey::Year,
        "price" => SortKey::Price,
        "power" => SortKey::Power,
        "weight" => SortKey::Weight,
        "drive" => SortKey::Drive,
        other => {
            return Err(Problem::new(
                studio_core::E_USAGE,
                format!("There is no sort \"{other}\"; use id, name, maker, year, price, power, weight or drive."),
            ));
        }
    })
}

fn list(
    studio: &Studio,
    query: &str,
    maker: Option<&str>,
    part: Option<&str>,
    sort: Option<&str>,
    descending: bool,
) -> Answer {
    let (_, cat) = catalogue(studio)?;
    let sort = sort_key(sort.unwrap_or("name"))?;
    let table = match part {
        Some(key) => {
            let found = studio_data::part_tables().into_iter().find(|p| p.key == key);
            let Some(part) = found else {
                return Err(vec![Problem::new("E_DATA_PART", format!("There is no tuning part called '{key}'."))]);
            };
            Some(part.table)
        }
        None => None,
    };
    let mut cars: Vec<GameCar> = cat
        .search(query, sort)
        .into_iter()
        .filter(|car| maker.is_none_or(|m| car.maker.eq_ignore_ascii_case(m) || car.maker_id.eq_ignore_ascii_case(m)))
        .filter(|car| table.as_deref().is_none_or(|table| cat.part_row(&car.id, table).is_some()))
        .cloned()
        .collect();
    if descending {
        cars.reverse();
    }
    let mut makers: Vec<String> = cat.cars().iter().map(|c| c.maker.clone()).filter(|m| !m.is_empty()).collect();
    makers.sort_by_cached_key(|m| m.to_lowercase());
    makers.dedup();
    let parts: Vec<Part> = studio_data::part_tables();
    Ok(json!({
        "cars": cars,
        "total": cat.cars().len(),
        "makers": makers,
        "fields": studio_data::fields(),
        "parts": parts,
        "drives": studio_data::DRIVE_CHOICES,
    }))
}

fn read_changes(project: &Path) -> Result<(String, Changes), Vec<Problem>> {
    let bytes = files::read_if(project, DATA_FILE).map_err(|p| vec![p])?;
    let old = match bytes {
        None => String::new(),
        Some(bytes) => String::from_utf8(bytes)
            .map_err(|_| vec![Problem::new(studio_core::E_VALUE, format!("{DATA_FILE} is not a text file.")).at(DATA_FILE)])?,
    };
    if old.trim().is_empty() {
        return Ok((old, Changes::default()));
    }
    match studio_data::parse(&old) {
        Ok(changes) => Ok((old, changes)),
        Err(problems) => Err(convert_all(problems)),
    }
}

fn prune(changes: &mut Changes, car: &str) {
    let empty = changes.change.get(car).is_some_and(|c| {
        c.price.is_none()
            && c.year.is_none()
            && c.power.is_none()
            && c.weight.is_none()
            && c.drive.is_none()
            && c.take.is_empty()
    });
    if empty {
        changes.change.remove(car);
    }
}

fn save(studio: &Studio, old: &str, changes: &Changes, about: &str) -> Answer {
    let text = studio_data::render(old, changes);
    if let Err(problems) = studio_data::parse(&text) {
        return Err(convert_all(problems));
    }
    if text == old {
        return Ok(json!({ "files": [] }));
    }
    studio.commit("set", about, vec![Change::put(DATA_FILE, text)])
}

fn find_field(key: &str) -> Result<studio_data::Field, Problem> {
    studio_data::fields()
        .into_iter()
        .find(|f| f.key == key)
        .ok_or_else(|| Problem::new("E_DATA_FIELD", format!("There is no setting called '{key}'.")))
}

fn check_range(field: &studio_data::Field, value: i64, key: &str) -> Result<i64, Problem> {
    if let (Some(min), Some(max)) = (field.min, field.max) {
        if value < min || value > max {
            let unit = if field.unit.is_empty() { String::new() } else { format!(" {}", field.unit) };
            return Err(
                Problem::new("E_DATA_FIELD", format!("{} must be a whole number from {min} to {max}{unit}.", field.name))
                    .at(format!("change.{key}.{}", field.key)),
            );
        }
    }
    Ok(value)
}

fn original_number(car: &GameCar, field: &str) -> Option<i64> {
    match field {
        "price" => Some(i64::from(car.price)),
        "year" => Some(i64::from(car.year)),
        "power" => Some(i64::from(car.power)),
        "weight" => Some(i64::from(car.weight)),
        _ => None,
    }
}

fn changed_number(car: &GameCar, change: Option<&CarChange>, field: &str) -> Option<i64> {
    match field {
        "price" => change.and_then(|c| c.price).map(i64::from).or_else(|| Some(i64::from(car.price))),
        "year" => change.and_then(|c| c.year).map(i64::from).or_else(|| Some(i64::from(car.year))),
        "power" => change.and_then(|c| c.power).map(i64::from).or_else(|| Some(i64::from(car.power))),
        "weight" => change.and_then(|c| c.weight).map(i64::from).or_else(|| Some(i64::from(car.weight))),
        _ => None,
    }
}

fn clear_field(change: &mut CarChange, field: &str) {
    match field {
        "price" => change.price = None,
        "year" => change.year = None,
        "power" => change.power = None,
        "weight" => change.weight = None,
        "drive" => change.drive = None,
        _ => {}
    }
}

fn set_number(change: &mut CarChange, car: &GameCar, field: &str, value: Option<i64>, key: &str) -> Result<(), Problem> {
    let meta = find_field(field)?;
    let Some(value) = value else {
        clear_field(change, field);
        return Ok(());
    };
    let value = check_range(&meta, value, key)?;
    let original = original_number(car, field).unwrap_or(0);
    if value == original {
        clear_field(change, field);
        return Ok(());
    }
    match field {
        "price" => change.price = Some(u32::try_from(value).map_err(|_| Problem::new("E_DATA_FIELD", "Price is out of range."))?),
        "year" => change.year = Some(i16::try_from(value).map_err(|_| Problem::new("E_DATA_FIELD", "Year is out of range."))?),
        "power" => change.power = Some(u16::try_from(value).map_err(|_| Problem::new("E_DATA_FIELD", "Power is out of range."))?),
        "weight" => change.weight = Some(u16::try_from(value).map_err(|_| Problem::new("E_DATA_FIELD", "Weight is out of range."))?),
        _ => {}
    }
    Ok(())
}

fn set_drive(change: &mut CarChange, car: &GameCar, value: Option<&str>, key: &str) -> Result<(), Problem> {
    let Some(value) = value.filter(|v| !v.is_empty()) else {
        clear_field(change, "drive");
        return Ok(());
    };
    if !studio_data::DRIVE_CHOICES.iter().any(|d| *d == value) {
        return Err(
            Problem::new("E_DATA_FIELD", format!("Drive must be one of {}.", studio_data::DRIVE_CHOICES.join(", ")))
                .at(format!("change.{key}.drive")),
        );
    }
    if value == car.drive {
        change.drive = None;
    } else {
        change.drive = Some(value.to_string());
    }
    Ok(())
}

fn car_name<'a>(cat: &'a Catalogue, car: &'a str) -> &'a str {
    cat.car(car).map(|c| c.name.as_str()).unwrap_or(car)
}

fn integer_value(value: &Value, field: &studio_data::Field) -> Result<Option<i64>, Problem> {
    match value {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_i64()
            .ok_or_else(|| Problem::new("E_DATA_FIELD", format!("{} must be a whole number.", field.name)))
            .map(Some),
        _ => Err(Problem::new("E_DATA_FIELD", format!("{} must be a whole number.", field.name))),
    }
}

/// Changes a car of the mod itself: price and year in `[car]`, power, weight and drive in `[data]`.
/// Returns `None` when the mod has no such car, so the game's cars keep their own path.
fn change_own(studio: &Studio, project: &Path, car: &str, field: &str, value: &Value) -> Option<Answer> {
    let file = super::cars::car_file(car);
    match files::read_if(project, &file) {
        Ok(Some(_)) => {}
        Ok(None) => return None,
        Err(problem) => return Some(Err(problem.into())),
    }
    Some((|| -> Answer {
        let meta = find_field(field)?;
        let (text, data) = super::cars::read_car(project, car)?;
        let mut next = text.clone();
        if meta.is_choice() {
            let drive = match value {
                Value::Null => None,
                Value::String(text) => {
                    let text = text.trim();
                    if text.is_empty() {
                        None
                    } else {
                        if !studio_data::DRIVE_CHOICES.iter().any(|drive| *drive == text) {
                            return Err(Problem::new("E_DATA_FIELD", format!("Drive must be one of {}.", studio_data::DRIVE_CHOICES.join(", ")))
                                .at(format!("change.{car}.{field}"))
                                .into());
                        }
                        Some(text.to_string())
                    }
                }
                _ => {
                    return Err(Problem::new("E_DATA_FIELD", format!("{} must be one of {}.", meta.name, studio_data::DRIVE_CHOICES.join(", ")))
                        .at(format!("change.{car}.{field}"))
                        .into());
                }
            };
            let to = drive.map(Value::String).unwrap_or(Value::Null);
            next = set(&file, &next, &[Key::Name("data".into()), Key::Name("drive".into())], &to)?;
        } else {
            let number = integer_value(value, &meta).map_err(|mut problem| {
                problem = problem.at(format!("change.{car}.{field}"));
                problem
            })?;
            let to = match number {
                None => Value::Null,
                Some(number) => json!(check_range(&meta, number, car)?),
            };
            let section = if matches!(field, "price" | "year") { "car" } else { "data" };
            next = set(&file, &next, &[Key::Name(section.into()), Key::Name(field.into())], &to)?;
        }
        CarFile::parse(&file, &next)?;
        studio.commit("change_car", &data.car.name, vec![Change::put(file, next)])
    })())
}

fn change_one(studio: &Studio, car: &str, field: &str, value: Value) -> Answer {
    let project = studio.project()?;
    if let Some(done) = change_own(studio, &project, car, field, &value) {
        return done;
    }
    let (_, cat) = catalogue(studio)?;
    let Some(game_car) = cat.car(car) else {
        return Err(vec![Problem::new("E_DATA_CAR", format!("There is no car called '{car}' in the game or the mod. Add a car with add_car or copy one of the game's with add_game_car.")).at(format!("change.{car}"))]);
    };
    let meta = find_field(field)?;
    let (old, mut changes) = read_changes(&project).map_err(|p| p)?;
    let change = changes.change.entry(car.to_string()).or_default();
    if meta.is_choice() {
        let text = match &value {
            Value::Null => None,
            Value::String(s) => Some(s.as_str()),
            _ => {
                return Err(vec![
                    Problem::new("E_DATA_FIELD", format!("{} must be one of {}.", meta.name, meta.choices.join(", ")))
                        .at(format!("change.{car}.{field}")),
                ]);
            }
        };
        if let Err(p) = set_drive(change, game_car, text, car) {
            return Err(vec![p]);
        }
    } else {
        let number = match integer_value(&value, &meta) {
            Ok(n) => n,
            Err(mut p) => {
                p = p.at(format!("change.{car}.{field}"));
                return Err(vec![p]);
            }
        };
        if let Err(p) = set_number(change, game_car, field, number, car) {
            return Err(vec![p]);
        }
    }
    prune(&mut changes, car);
    save(studio, &old, &changes, car_name(&cat, car))
}

fn change_many(studio: &Studio, cars: &[String], field: &str, mode: Option<&str>, value: Value) -> Answer {
    let (_, cat) = catalogue(studio)?;
    let meta = find_field(field)?;
    let mode = mode.unwrap_or("set");
    if !matches!(mode, "set" | "add" | "percent") {
        return Err(vec![Problem::new(studio_core::E_USAGE, format!("There is no mode \"{mode}\"; use set, add or percent."))]);
    }
    if meta.is_choice() {
        if mode != "set" {
            return Err(vec![Problem::new("E_DATA_FIELD", format!("{} cannot be changed by a number; set it instead.", meta.name))]);
        }
        if !matches!(value, Value::Null | Value::String(_)) {
            return Err(vec![Problem::new("E_DATA_FIELD", format!("Drive must be one of {}.", studio_data::DRIVE_CHOICES.join(", ")))]);
        }
    }
    if cars.is_empty() {
        return Err(vec![Problem::new(studio_core::E_USAGE, "Choose at least one car.")]);
    }
    let project = studio.project()?;
    let (old, mut changes) = read_changes(&project).map_err(|p| p)?;
    let amount = if meta.is_choice() {
        None
    } else {
        let n = integer_value(&value, &meta)?;
        if mode != "set" && n.is_none() {
            return Err(vec![Problem::new("E_DATA_FIELD", format!("{} needs a whole number.", meta.name))]);
        }
        n
    };
    let text_value = value.as_str();
    let mut seen = BTreeSet::new();
    for car in cars {
        if !seen.insert(car.clone()) {
            continue;
        }
        let Some(game_car) = cat.car(car) else {
            return Err(vec![Problem::new("E_DATA_CAR", format!("The game has no car called '{car}'.")).at(format!("change.{car}"))]);
        };
        if meta.is_choice() {
            let change = changes.change.entry(car.clone()).or_default();
            if let Err(p) = set_drive(change, game_car, text_value, car) {
                return Err(vec![p]);
            }
        } else {
            let before = changes.change.get(car);
            let current = changed_number(game_car, before, field).unwrap_or(0);
            let next = match mode {
                "set" => amount,
                "add" => Some(current + amount.unwrap_or(0)),
                _ => Some((current as f64 * (100.0 + amount.unwrap_or(0) as f64) / 100.0).round() as i64),
            };
            let change = changes.change.entry(car.clone()).or_default();
            if let Err(p) = set_number(change, game_car, field, next, car) {
                return Err(vec![p]);
            }
        }
        prune(&mut changes, car);
    }
    let about = match cars.first() {
        Some(first) if cars.len() == 1 => car_name(&cat, first).to_string(),
        Some(first) => format!("{} +{}", car_name(&cat, first), cars.len() - 1),
        None => String::new(),
    };
    save(studio, &old, &changes, &about)
}

fn take_part(studio: &Studio, car: &str, part_key: &str, donor: Option<&str>) -> Answer {
    let (_, cat) = catalogue(studio)?;
    let Some(part) = studio_data::part_tables().into_iter().find(|p| p.key == part_key) else {
        return Err(vec![Problem::new("E_DATA_PART", format!("There is no tuning part called '{part_key}'."))]);
    };
    let Some(game_car) = cat.car(car) else {
        return Err(vec![Problem::new("E_DATA_CAR", format!("The game has no car called '{car}'.")).at(format!("change.{car}"))]);
    };
    let donor = donor.filter(|d| !d.is_empty() && *d != car);
    if let Some(donor) = donor {
        if cat.car(donor).is_none() {
            return Err(vec![
                Problem::new("E_DATA_CAR", format!("The game has no car called '{donor}'."))
                    .at(format!("change.{car}.take.{part_key}")),
            ]);
        }
        if cat.part_row(car, &part.table).is_none() {
            return Err(vec![
                Problem::new("E_DATA_PART", format!("The car '{car}' has no {} table to change.", part.name))
                    .at(format!("change.{car}.take.{part_key}")),
            ]);
        }
        if cat.part_row(donor, &part.table).is_none() {
            return Err(vec![
                Problem::new("E_DATA_PART", format!("The car '{donor}' has no {} to take over.", part.name))
                    .at(format!("change.{car}.take.{part_key}")),
            ]);
        }
    }
    let project = studio.project()?;
    let (old, mut changes) = read_changes(&project).map_err(|p| p)?;
    let change = changes.change.entry(car.to_string()).or_default();
    match donor {
        Some(donor) => {
            change.take.insert(part_key.to_string(), donor.to_string());
        }
        None => {
            change.take.remove(part_key);
        }
    }
    prune(&mut changes, car);
    let about = format!("{} · {}", game_car.name, part.name);
    save(studio, &old, &changes, &about)
}

fn reset(studio: &Studio, car: &str) -> Answer {
    let project = studio.project()?;
    let (old, mut changes) = read_changes(&project).map_err(|p| p)?;
    let Some(removed) = changes.change.remove(car) else {
        return Ok(json!({ "files": [] }));
    };
    let about = match catalogue(studio) {
        Ok((_, cat)) => car_name(&cat, car).to_string(),
        Err(_) => car.to_string(),
    };
    let _ = removed;
    save(studio, &old, &changes, &about)
}

fn data_changes(studio: &Studio) -> Answer {
    let project = studio.project()?;
    let bytes = files::read_if(&project, DATA_FILE)?;
    let text = match bytes {
        None => String::new(),
        Some(bytes) => String::from_utf8(bytes)
            .map_err(|_| vec![Problem::new(studio_core::E_VALUE, format!("{DATA_FILE} is not a text file.")).at(DATA_FILE)])?,
    };
    if text.trim().is_empty() {
        return Ok(json!({ "changes": Changes::default().change, "problems": [] }));
    }
    match studio_data::parse(&text) {
        Ok(changes) => Ok(json!({ "changes": changes.change, "problems": [] })),
        Err(problems) => Ok(json!({ "changes": Changes::default().change, "problems": convert_all(problems) })),
    }
}

fn vol_root(base: &Path) -> Option<PathBuf> {
    for prefix in ["", "vol", "extracted/vol", "game/extracted/vol"] {
        let dir = if prefix.is_empty() { base.to_path_buf() } else { base.join(prefix) };
        if dir.join("car/thumbnail_L").is_dir() || dir.join("specdb/GT_PSP_JP2817").is_dir() {
            return Some(dir);
        }
    }
    None
}

fn picture(studio: &Studio, car: &str) -> Answer {
    let (base, cat) = catalogue(studio)?;
    let Some(game_car) = cat.car(car) else {
        return Err(vec![Problem::new("E_DATA_CAR", format!("The game has no car called '{car}'."))]);
    };
    if car.is_empty() || !car.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.') {
        return Err(vec![Problem::new(studio_core::E_VALUE, "That is not a car of the game.")]);
    }
    let entry = format!("car/thumbnail_L/{car}.00");
    let mut raw: Option<Vec<u8>> = None;
    if let Some(root) = vol_root(&base) {
        let path = root.join(&entry);
        if path.is_file() {
            let meta = std::fs::metadata(&path).map_err(|e| Problem::io(path.display(), e))?;
            if meta.len() > 8 << 20 {
                return Err(vec![Problem::new("E_DATA_PICTURE", "The game's picture is too large.")]);
            }
            raw = Some(std::fs::read(&path).map_err(|e| Problem::io(path.display(), e))?);
        }
    }
    if raw.is_none() {
        let volumes = [
            base.join("disc/PSP_GAME/USRDIR/GT.VOL"),
            base.join("game/disc/PSP_GAME/USRDIR/GT.VOL"),
            base.join("GT.VOL"),
            base.join("PSP_GAME/USRDIR/GT.VOL"),
        ];
        for vol in volumes {
            if vol.is_file() {
                match gtcore::art::read_vol(&vol, &entry) {
                    Ok(bytes) => {
                        raw = Some(bytes);
                        break;
                    }
                    Err(_) => continue,
                }
            }
        }
    }
    let Some(bytes) = raw else {
        return Err(vec![Problem::new("E_DATA_PICTURE", format!("The game has no picture for {}.", game_car.name))]);
    };
    let png = if bytes.starts_with(b"\x89PNG") {
        bytes
    } else {
        gtcore::art::picture_png(&bytes)
            .map_err(|e| Problem::new("E_DATA_PICTURE", format!("The picture of {} cannot be read: {e}", game_car.name)))?
    };
    Ok(json!({
        "car": car,
        "data": base64::engine::general_purpose::STANDARD.encode(png),
    }))
}

/// `data/cars.toml` is checked as the data area reads it; other files are left to their own area.
pub fn check(file: &str, text: &str) -> Vec<Problem> {
    if file != DATA_FILE {
        return Vec::new();
    }
    match studio_data::parse(text) {
        Ok(_) => Vec::new(),
        Err(problems) => convert_all(problems),
    }
}

/// The data script of the mod's changes to the game's own cars.
pub fn build(studio: &Studio, project: &Path, stage: &mut Stage) -> Result<(), Vec<Problem>> {
    let bytes = files::read_if(project, DATA_FILE).map_err(|p| vec![p])?;
    let text = match bytes {
        None => return Ok(()),
        Some(bytes) => String::from_utf8(bytes)
            .map_err(|_| vec![Problem::new(studio_core::E_VALUE, format!("{DATA_FILE} is not a text file.")).at(DATA_FILE)])?,
    };
    if text.trim().is_empty() {
        return Ok(());
    }
    let changes = studio_data::parse(&text).map_err(convert_all)?;
    if changes.change.is_empty() {
        return Ok(());
    }
    let (base, _) = catalogue(studio).map_err(|p| vec![p])?;
    let script = studio_data::script(&changes, &[], &base).map_err(convert_all)?;
    if !script.statements.trim().is_empty() {
        stage.data(script.imports, &script.statements);
    }
    Ok(())
}
