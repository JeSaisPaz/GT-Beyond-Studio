//! Cars: a new one, its model, and the tools that work on the model. Everything else about a car is a value of
//! `car.toml` and goes through `set`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use studio_blender::Event;
use studio_car::Shown;
use studio_core::car::{check_id, new_text, BrandFile, CarFile, Kind};
use studio_core::set::{set, Key};
use studio_core::{files, Change, Problem, Result, E_EXISTS, E_MISSING, E_VALUE};
use studio_mesh::{Fit, FitWish, SplitHow};
use studio_render::{Camera, RenderOptions};

use crate::build::Stage;
use crate::{game, value, Answer, Studio};

/// A car's length in metres that needs no question.
const USUAL_LENGTH: std::ops::RangeInclusive<f32> = 2.0..=7.0;
/// The cars' files of a mod warn from here; the Workshop takes 250 MB in all.
const WARN_CARS_BYTES: usize = 200_000_000;

fn cars_size_warning(bytes: usize) -> Option<Problem> {
    if bytes <= WARN_CARS_BYTES {
        return None;
    }
    Some(Problem::new(
        "W_CARS_SIZE",
        format!(
            "The cars of this mod take {:.0} MB; a mod holds 250 MB. Use the usual 2048 picture size or fewer colours.",
            bytes as f64 / 1_000_000.0
        ),
    )
    .warning())
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// The cars of the game, to choose one for `like`: id, name, maker, year, price, power, weight, drive.
    GameCars,
    /// Add a car to the mod. Price and year can be given here or later with `change_car`. When the car is set up
    /// (`set_up_car`), the model's paint becomes the colour "Standard"; the first colour added with `add_colour`
    /// takes its place.
    AddCar {
        /// 1 to 32 small letters, digits and _; saves know the car by it.
        id: String,
        /// As the game shows it.
        name: String,
        /// Id of the game's car whose driving data and cockpit it takes.
        like: String,
        /// Id of a brand; the brand of `like` if absent.
        maker: Option<String>,
        /// Price in credits; the game's car's if absent.
        price: Option<u32>,
        /// Model year; the game's car's if absent.
        year: Option<u16>,
    },
    /// Add a car that begins as one of the game's: its model with wheels, interior and colours, out of the player's own
    /// game. The model is the game's work and not for sharing.
    AddGameCar {
        /// 1 to 32 small letters, digits and _; saves know the car by it.
        id: String,
        /// As the game shows it.
        name: String,
        /// Id of the game's car, as in `game_cars`.
        from: String,
    },
    /// Put a brand of its own into the mod. A car is sold as it when `car.maker` in its file is the brand's id.
    AddBrand {
        /// 1 to 32 small letters, digits and _.
        id: String,
        name: String,
        /// JP, US, GB, DE, FR, IT, AU, KR, BE, NL, SE or ES.
        country: String,
        /// A .png picture with a clear ground.
        logo: PathBuf,
    },
    /// Recordings of an engine for a car: .wav or .ogg, at most 10 seconds each. A number at the end of a name is the
    /// engine speed it was recorded at (`on_3000.wav`). What the car had of the game's engines goes.
    AddRecordings {
        car: String,
        sources: Vec<PathBuf>,
        what: Recording,
        /// Only for this gear, 1 to 8.
        gear: Option<u8>,
    },
    /// Give a car its model from a .glb, .gltf, .fbx or .obj file. The answer says what was changed or missing.
    ImportModel { car: String, source: PathBuf },
    /// Set up a new model in one step: its size and place, its wheels, what its parts are and what they are made of. What
    /// the author said already stays. If the car has no colours yet, the model's paint becomes the colour "Standard";
    /// the first colour added with `add_colour` takes its place.
    SetUpCar {
        car: String,
        /// Its real length in metres; the model's own if absent and usual for a car.
        length: Option<f32>,
    },
    /// Driving data from zero: the car of the game nearest in weight, power and driven wheels becomes `like`, and the car gets
    /// these three values. The answer names that car and the parts that still come from it.
    StartFromZero {
        car: String,
        /// kg.
        weight: u16,
        /// PS.
        power: u16,
        /// FF, FR, MR, RR or 4WD.
        drive: String,
    },
    /// Say what parts of the model are; `body` for nothing special. A steering wheel or needle also gets the way it
    /// usually turns, which `turns.<part>` in the car's file then changes.
    MarkParts {
        car: String,
        parts: Vec<String>,
        /// body, wheel, glass, head_light, tail_light, brake_light, reverse_light, indicator, plate, interior,
        /// steering_wheel, needle_speed, needle_rpm, hidden
        #[schemars(with = "String")]
        kind: Kind,
    },
    /// Find the four wheels of a car and mark them.
    FindWheels { car: String },
    /// Mend the model: double points, holes, faces turned the wrong way, broken normals. The answer counts what changed.
    RepairModel { car: String },
    /// Make the three simpler versions of the model that the game shows from further away.
    MakeSimplerVersions { car: String },
    /// Make the model itself simpler, down to about this many triangles.
    SimplifyModel { car: String, triangles: usize },
    /// Take a part of the model apart: one part for each material, or for each piece that hangs together.
    SplitPart { car: String, part: String, by: SplitBy },
    /// A picture of the car as the game gets it, to look at it without the window. While it cannot be built yet, and for a
    /// single part, the model as it came in; `finished` in the answer says which.
    RenderCar {
        car: String,
        /// Where from; three quarters from the front if absent.
        from: Option<Side>,
        /// Only this part.
        part: Option<String>,
        /// Which of its colours, counted from 1.
        colour: Option<usize>,
        /// A .png file to write it to.
        out: Option<PathBuf>,
    },
    /// Open the model in Blender. What is sent back from there comes into the project.
    OpenInBlender { car: String },
    /// Whether a model is open in Blender; brings in what was sent back.
    BlenderState,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SplitBy {
    Material,
    Pieces,
}

#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Recording {
    /// A loop with the foot on the gas.
    On,
    /// A loop with the foot off the gas.
    Off,
    /// Once when a gear is changed.
    Shift,
    /// A loop in place of the turbo's whistle.
    Turbo,
    /// Once in place of the turbo's hiss.
    BlowOff,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Front,
    Rear,
    Left,
    Right,
    Top,
    ThreeQuarterFront,
    ThreeQuarterRear,
    Wheel,
    Interior,
    /// As the game's lists of cars show it.
    List,
}

/// A copy of a car's model in Blender's window.
struct InBlender {
    project: PathBuf,
    car: String,
    folder: PathBuf,
    handle: studio_blender::Handle,
}

impl Drop for InBlender {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::GameCars => value(game::find(&studio.settings())?.cars()?),
        Do::AddCar { id, name, like, maker, price, year } => {
            check_id(&id)?;
            check_like(studio, &like)?;
            let file = car_file(&id);
            if files::read_if(&studio.project()?, &file)?.is_some() {
                return Err(Problem::new(E_EXISTS, format!("There is a car {id} already.")).at(file).into());
            }
            let mut text = new_text(&name, &like, maker.as_deref());
            CarFile::parse(&file, &text)?;
            if let Some(price) = price {
                text = put(&id, &text, &["car", "price"], json!(price))?;
            }
            if let Some(year) = year {
                text = put(&id, &text, &["car", "year"], json!(year))?;
            }
            studio.commit("add_car", &name, vec![Change::put(file, text)])
        }
        Do::AddGameCar { id, name, from } => add_game_car(studio, &id, &name, &from),
        Do::AddBrand { id, name, country, logo } => {
            check_id(&id)?;
            let (file, picture) = (format!("brands/{id}.toml"), format!("brands/{id}.png"));
            if files::read_if(&studio.project()?, &file)?.is_some() {
                return Err(Problem::new(E_EXISTS, format!("There is a brand {id} already.")).at(file).into());
            }
            let bytes = files::read_outside(&logo)?;
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err(Problem::new(E_VALUE, "The logo has to be a .png picture.").key("logo").into());
            }
            let mut text = String::new();
            for (key, to) in [("name", &name), ("country", &country), ("logo", &picture)] {
                text = set(&file, &text, &[Key::Name(key.into())], &json!(to))?;
            }
            BrandFile::parse(&file, &text)?;
            studio.commit("add_brand", &name, vec![Change::put(file, text), Change::put(picture, bytes)])
        }
        Do::AddRecordings { car, sources, what, gear } => add_recordings(studio, &car, &sources, what, gear),
        Do::ImportModel { car, source } => {
            let project = studio.project()?;
            let (_, before) = read_car(&project, &car)?;
            let out = temporary()?;
            let done = studio_import::import(&source, &out.join("model.glb")).map_err(|e| Problem::new(&e.code, e.message));
            let glb = done.and_then(|report| Ok((report, files::read_outside(&out.join("model.glb"))?)));
            let _ = fs::remove_dir_all(&out);
            let (report, glb) = glb?;
            let glb = super::paint::relayout(glb, &before)?;
            // Simpler versions of the model before would show another car.
            let mut changes = vec![Change::put(model_file(&car), glb)];
            changes.extend(simpler(&project, &car)?.into_iter().map(Change::remove));
            let mut done = studio.commit("import_model", &car, changes)?;
            done["report"] = value(report)?;
            Ok(done)
        }
        Do::SetUpCar { car, length } => set_up(studio, &car, length),
        Do::StartFromZero { car, weight, power, drive } => {
            let (mut text, data) = read_car(&studio.project()?, &car)?;
            if data.car.replaces {
                let text = "This car replaces one of the game's, so it drives like that one. Make it a new car first.";
                return Err(Problem::new(E_VALUE, text).key("car.replaces").into());
            }
            for (key, to) in [("weight", json!(weight)), ("power", json!(power)), ("drive", json!(drive))] {
                text = put(&car, &text, &["data", key], to)?;
            }
            let cars = game::find(&studio.settings())?.cars()?;
            let near = studio_data::nearest(&cars, weight, power, &drive).ok_or_else(|| Problem::new(E_MISSING, "The game has no cars."))?;
            text = put(&car, &text, &["car", "like"], json!(near.id))?;
            let mut done = studio.commit("start_from_zero", &car, vec![Change::put(car_file(&car), text)])?;
            done["like"] = json!({ "id": near.id, "name": near.name });
            let take = data.data.unwrap_or_default().take;
            done["kept"] = studio_data::kept_parts(&take).into_iter().map(|part| part.key).collect();
            Ok(done)
        }
        Do::MarkParts { car, parts, kind } => mark_parts(studio, &car, &parts, kind),
        Do::FindWheels { car } => {
            let project = studio.project()?;
            let (text, data) = read_car(&project, &car)?;
            let glb = read_model(&project, &car)?;
            let wheels = studio_mesh::guess_wheels(&glb, &fit_of(&data)).map_err(mesh)?;
            let confidence = wheels.confidence;
            let text = put(&car, &text, &["wheels"], wheels_json(&wheels))?;
            let mut done = studio.commit("find_wheels", &car, vec![Change::put(car_file(&car), text)])?;
            done["confidence"] = json!(confidence);
            Ok(done)
        }
        Do::RepairModel { car } => change_model(studio, "repair_model", &car, |glb| {
            let (glb, report) = studio_mesh::repair(glb).map_err(mesh)?;
            Ok((glb, serde_json::to_value(report).unwrap_or_default()))
        }),
        Do::SimplifyModel { car, triangles } => change_model(studio, "simplify_model", &car, |glb| {
            Ok((studio_mesh::simplify(glb, triangles).map_err(mesh)?, Value::Null))
        }),
        Do::SplitPart { car, part, by } => {
            let how = match by {
                SplitBy::Material => SplitHow::Material,
                SplitBy::Pieces => SplitHow::Pieces,
            };
            change_model(studio, "split_part", &car, |glb| Ok((studio_mesh::split(glb, &part, how).map_err(mesh)?, Value::Null)))
        }
        Do::MakeSimplerVersions { car } => {
            let project = studio.project()?;
            read_car(&project, &car)?;
            let lods = studio_mesh::make_lods(&read_model(&project, &car)?).map_err(mesh)?;
            let files = lods.into_iter().enumerate().map(|(n, glb)| Change::put(simpler_file(&car, n + 1), glb));
            studio.commit("make_simpler_versions", &car, files.collect())
        }
        Do::RenderCar { car, from, part, colour, out } => {
            let project = studio.project()?;
            let (_, data) = read_car(&project, &car)?;
            // A part has its name only in the author's model.
            let built = if part.is_none() {
                let _held = crate::build::hold(&project)?;
                build_model(&project, &car, &data).ok()
            } else {
                None
            };
            let glb = match &built {
                Some(built) => Shown::read(built)?.glb(colour.unwrap_or(1).saturating_sub(1))?,
                None => read_model(&project, &car)?,
            };
            let camera = match from.unwrap_or(Side::ThreeQuarterFront) {
                Side::Front => Camera::Front,
                Side::Rear => Camera::Rear,
                Side::Left => Camera::Left,
                Side::Right => Camera::Right,
                Side::Top => Camera::Top,
                Side::ThreeQuarterFront => Camera::ThreeQuarterFront,
                Side::ThreeQuarterRear => Camera::ThreeQuarterRear,
                Side::Wheel => Camera::Wheel,
                Side::Interior => Camera::Interior,
                Side::List => Camera::List,
            };
            let png = picture_of(&glb, camera, part)?;
            if let Some(out) = &out {
                files::write_atomic(out, &png)?;
            }
            Ok(json!({ "picture": out, "finished": built.is_some(), "data": base64::engine::general_purpose::STANDARD.encode(&png) }))
        }
        Do::OpenInBlender { car } => open_in_blender(studio, car),
        Do::BlenderState => studio.keep(blender_state),
    }
}

pub(super) fn car_file(car: &str) -> String {
    format!("cars/{car}/car.toml")
}

/// Refuses a `like` that names no car of the game when the game is installed. Without the game the id is left for
/// the check, so a mod can still be made on a PC without it.
pub(super) fn check_like(studio: &Studio, like: &str) -> std::result::Result<(), Vec<Problem>> {
    let Ok(found) = game::find(&studio.settings()) else { return Ok(()) };
    let Ok(cars) = found.cars() else { return Ok(()) };
    let like = like.trim();
    if cars.iter().any(|car| car.id == like) {
        return Ok(());
    }
    let example = cars.first().map(|car| format!(" For example '{}' is {}.", car.id, car.name)).unwrap_or_default();
    Err(Problem::new(E_VALUE, format!("The game has no car called '{like}'. Choose one of the game's cars.{example}"))
        .key("car.like")
        .into())
}

pub(super) fn model_file(car: &str) -> String {
    format!("cars/{car}/model.glb")
}

fn simpler_file(car: &str, level: usize) -> String {
    format!("cars/{car}/model.lod{level}.glb")
}

/// The simpler versions that are there.
pub(super) fn simpler(project: &Path, car: &str) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for file in (1..=3).map(|level| simpler_file(car, level)) {
        if files::resolve(project, &file)?.is_file() {
            found.push(file);
        }
    }
    Ok(found)
}

/// The model of a car for the tools here. Projects come from strangers, so the locked-in helper looks at it first.
pub(super) fn read_model(project: &Path, car: &str) -> Result<Vec<u8>> {
    let glb = files::read(project, &model_file(car))?;
    check_model(&glb)?;
    Ok(glb)
}

fn check_model(glb: &[u8]) -> Result<()> {
    studio_import::Helper::default().check_model(glb).map(|_| ()).map_err(|e| Problem::new(&e.code, e.message))
}

pub(super) fn read_car(project: &Path, car: &str) -> std::result::Result<(String, CarFile), Vec<Problem>> {
    check_id(car)?;
    let file = car_file(car);
    if files::read_if(project, &file)?.is_none() {
        return Err(Problem::new(E_MISSING, format!("There is no car {car} in this project.")).into());
    }
    let text = files::read_text(project, &file)?;
    let data = CarFile::parse(&file, &text)?;
    Ok((text, data))
}

fn mesh(e: studio_mesh::Error) -> Problem {
    Problem::new(&e.code, e.message)
}

pub(super) fn fit_of(car: &CarFile) -> Fit {
    Fit { scale: car.fit.scale, turn: car.fit.turn, r#move: car.fit.shift }
}

fn wheels_json(wheels: &studio_mesh::Wheels) -> Value {
    json!({ "fl": wheels.fl, "fr": wheels.fr, "rl": wheels.rl, "rr": wheels.rr })
}

/// `text` of a car with one value set, checked as a whole.
fn put(car: &str, text: &str, key: &[&str], to: Value) -> std::result::Result<String, Vec<Problem>> {
    let file = car_file(car);
    let key: Vec<Key> = key.iter().map(|k| Key::Name((*k).into())).collect();
    let text = set(&file, text, &key, &tidy(to))?;
    CarFile::parse(&file, &text)?;
    Ok(text)
}

/// Numbers as a person would write them: six digits behind the point.
fn tidy(value: Value) -> Value {
    match value {
        Value::Number(n) if n.is_f64() => json!((n.as_f64().unwrap_or_default() * 1e6).round() / 1e6),
        Value::Array(all) => all.into_iter().map(tidy).collect(),
        Value::Object(all) => all.into_iter().map(|(key, value)| (key, tidy(value))).collect(),
        other => other,
    }
}

/// A tool that makes a new model of the old one.
fn change_model(studio: &Studio, what: &str, car: &str, tool: impl FnOnce(&[u8]) -> Result<(Vec<u8>, Value)>) -> Answer {
    let project = studio.project()?;
    let (_, data) = read_car(&project, car)?;
    let (glb, report) = tool(&read_model(&project, car)?)?;
    let glb = super::paint::relayout(glb, &data)?;
    let mut changes = vec![Change::put(model_file(car), glb)];
    // They showed the model as it was.
    changes.extend(simpler(&project, car)?.into_iter().map(Change::remove));
    let mut done = studio.commit(what, car, changes)?;
    done["report"] = report;
    Ok(done)
}

fn set_up(studio: &Studio, car: &str, length: Option<f32>) -> Answer {
    if length.is_some_and(|l| !(0.5..=30.0).contains(&l)) {
        return Err(Problem::new(E_VALUE, "The length of a car lies between 0.5 and 30 metres.").key("length").into());
    }
    let project = studio.project()?;
    let (mut text, data) = read_car(&project, car)?;
    let glb = read_model(&project, car)?;
    let own = longest(&studio_mesh::read_glb(&glb).map_err(mesh)?);
    let wish = FitWish { length: length.unwrap_or(if USUAL_LENGTH.contains(&own) { own } else { FitWish::default().length }) };
    let mut warnings = Vec::new();

    let fit = if data.fit == Default::default() || length.is_some() {
        let fit = studio_mesh::fit(&glb, &wish).map_err(mesh)?;
        text = put(car, &text, &["fit"], json!({ "scale": fit.scale, "turn": fit.turn, "move": fit.r#move }))?;
        fit
    } else {
        fit_of(&data)
    };
    let found = studio_car::propose_in(&glb, fit)?.car;
    let mut parts = found.parts;
    parts.retain(|_, kind| *kind != Kind::Body);
    if found.wheels.each().iter().all(|(_, wheel)| wheel.is_some()) {
        parts.extend(found.wheels.each().into_iter().filter_map(|(_, w)| w).flat_map(|w| w.parts.clone()).map(|name| (name, Kind::Wheel)));
        text = put(car, &text, &["wheels"], json!(found.wheels))?;
    } else {
        warnings.push(Problem::new("E_MESH_NO_WHEELS", "The four wheels were not found. Click a part of each and say which wheel it is (`set` with the key wheels.fl, fr, rl and rr).").warning());
    }
    // What the author said counts more than a guess.
    parts.extend(data.parts);
    let mut turns = found.turns;
    turns.retain(|name, _| parts.get(name).is_some_and(|kind| turning(*kind)));
    turns.extend(data.turns);
    text = put(car, &text, &["parts"], json!(parts))?;
    text = put(car, &text, &["turns"], json!(turns))?;
    let mut standard = false;
    let mut colour_names: Vec<String> = data.colours.iter().map(|colour| colour.name.clone()).collect();
    if let (true, Some(own)) = (data.colours.is_empty(), found.colours.first()) {
        // The game sells a car in at least one colour: that of the paint it came with.
        text = put(car, &text, &["colours"], json!([{ "name": "Standard", "colour": own.colour, "metallic": own.metallic }]))?;
        standard = true;
        colour_names.push("Standard".to_string());
    }
    for (name, wish) in found.materials {
        if !data.materials.contains_key(&name) {
            text = put(car, &text, &["materials", &name], json!(wish))?;
        }
    }
    let mut done = studio.commit("set_up_car", car, vec![Change::put(car_file(car), text)])?;
    if standard {
        done["colour"] = json!("Standard");
        done["note"] = json!("The model's paint became the colour \"Standard\". The first colour you add takes its place.");
    }
    if !colour_names.is_empty() {
        done["colours"] = json!(colour_names);
    }
    done["problems"] = value(warnings)?;
    Ok(done)
}

fn add_recordings(studio: &Studio, car: &str, sources: &[PathBuf], what: Recording, gear: Option<u8>) -> Answer {
    if gear.is_some_and(|gear| !(1..=8).contains(&gear)) {
        return Err(Problem::new(E_VALUE, "A gear is a number from 1 to 8.").key("gear").into());
    }
    let (text, data) = read_car(&studio.project()?, car)?;
    let mut engine = data.engine.unwrap_or_default();
    if engine.contains_key("like") {
        engine.clear();
    }
    let mut changes = Vec::new();
    let mut names = Vec::new();
    let kind = match what {
        Recording::On => "on",
        Recording::Off => "off",
        Recording::Shift => "shift",
        Recording::Turbo => "turbo",
        Recording::BlowOff => "blow_off",
    };
    for source in sources {
        let ending = source.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        if !["wav", "ogg"].contains(&ending.as_str()) {
            return Err(Problem::new(E_VALUE, format!("{} is not a .wav or .ogg file.", source.display())).into());
        }
        let stem = source.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        let foreign = stem.chars().any(|c| c.is_alphabetic() && !c.is_ascii());
        let hash = stem.bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
        let mut stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(48).collect();
        if foreign {
            // Two names of as many Chinese letters are not one recording.
            stem = format!("{}_{:06x}", stem.trim_matches('_'), hash & 0xff_ffff).trim_start_matches('_').into();
        }
        let first = gear.map_or(String::new(), |gear| format!("gear{gear}_"));
        let file = format!("sounds/engine/{car}/{first}{kind}_{stem}.{ending}");
        changes.push(Change::put(file.as_str(), files::read_outside(source)?));
        names.push((file, stem));
    }
    let mut once = |key: &str| {
        if let Some((file, _)) = names.last() {
            engine.insert(key.into(), json!(file));
        }
    };
    let mut engine = match what {
        Recording::On | Recording::Off => {
            let key = if matches!(what, Recording::On) { "on" } else { "off" };
            let mut engine = json!(engine);
            let place = match gear {
                Some(gear) => &mut engine["gears"][gear.to_string()][key],
                None => &mut engine[key],
            };
            add_loops(place, names);
            engine
        }
        Recording::Shift => { once("shift"); json!(engine) }
        Recording::Turbo => { once("turbo"); json!(engine) }
        Recording::BlowOff => { once("blowOff"); json!(engine) }
    };
    changes.push(Change::put(car_file(car), put(car, &text, &["engine"], engine.take())?));
    studio.commit("add_recordings", car, changes)
}

/// Puts recordings among the loops of an engine, in the order of their engine speeds.
fn add_loops(loops: &mut Value, names: Vec<(String, String)>) {
    let mut all = loops.as_array().cloned().unwrap_or_default();
    for (file, stem) in names {
        all.retain(|held| held["file"] != json!(file));
        let taken = |rpm: &u32| all.iter().any(|held| held["rpm"] == json!(rpm));
        // Without a speed in the name the author has to say it; until then it takes a free place.
        let free = || (1..=20).map(|n| n * 1000).find(|rpm| !taken(rpm)).unwrap_or(1000);
        let rpm = speed_in(&stem).filter(|rpm| !taken(rpm)).unwrap_or_else(free);
        all.push(json!({ "rpm": rpm, "file": file }));
    }
    all.sort_by_key(|held| held["rpm"].as_u64());
    *loops = json!(all);
}

/// The engine speed a recording's name ends with: `on_3000`, `v8 3000rpm`.
fn speed_in(name: &str) -> Option<u32> {
    let digits = name.rsplit(|c: char| !c.is_ascii_digit()).find(|part| !part.is_empty())?;
    digits.parse().ok().filter(|rpm| (200..=20_000).contains(rpm))
}

fn extras_kind(material: &studio_mesh::Material) -> Option<&str> {
    material.extra.as_ref()?["extras"]["kind"].as_str()
}

/// What a material of a game's car looks like in one of its colours.
struct Look {
    material: String,
    /// Counted from 0.
    colour: usize,
    place: usize,
    picture: Vec<u8>,
}

impl Look {
    fn file(&self) -> String {
        format!("colours/{}-{}.png", self.colour + 1, self.place)
    }
}

/// The importer gives a material of its own to each colour: `Paint 4 colour 1`, `Paint 4 colour 2` ... The first stays in
/// the model as `Paint 4`, the pictures of the others come out.
fn take_looks(model: &mut studio_mesh::Model, colours: usize) -> Vec<Look> {
    let picture = |material: &studio_mesh::Material| {
        let texture = material.extra.as_ref()?["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64()?;
        let image = model.glb.root.get("textures")?[texture as usize]["source"].as_u64()?;
        let png = model.glb.image_bytes.get(image as usize)?.as_ref()?;
        // Its alpha is not meant to be seen, but a paint design lies over the paint by it.
        let mut solid = std::io::Cursor::new(Vec::new());
        let opaque = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgb8();
        opaque.write_to(&mut solid, image::ImageFormat::Png).ok()?;
        Some(solid.into_inner())
    };
    // shortcut: something see-through (the edge of a lamp's cover) keeps the look of the first colour, because paint in a
    // .gtcar cannot be cut out; worth more only when the format can.
    let see_through = |material: &studio_mesh::Material| material.extra.as_ref().is_some_and(|extra| !extra["alphaMode"].is_null());
    let mut looks = Vec::new();
    let mut kept = Vec::new();
    let mut places = vec![None; model.materials.len()];
    for (n, material) in model.materials.iter().enumerate() {
        let look = material.name.rsplit_once(" colour ").and_then(|(name, n)| Some((name, n.parse::<usize>().ok()?.checked_sub(1)?)));
        match look {
            Some((name, colour)) if colour > 0 && colour < colours && !see_through(material) => looks.extend(picture(material).map(|picture| Look {
                material: name.to_string(),
                colour,
                place: n,
                picture,
            })),
            Some((_, colour)) if colour > 0 => {}
            other => {
                places[n] = Some(kept.len() as u32);
                let name = other.map_or(material.name.as_str(), |(name, _)| name).to_string();
                kept.push(studio_mesh::Material { name, ..material.clone() });
            }
        }
    }
    model.materials = kept;
    for triangle in model.parts.iter_mut().flat_map(|part| &mut part.triangles) {
        triangle.material = triangle.material.and_then(|n| places.get(n as usize).copied().flatten());
    }
    model.glb.root.remove("extensions");
    if let Some(used) = model.glb.root.get_mut("extensionsUsed").and_then(Value::as_array_mut) {
        used.retain(|name| name != "KHR_materials_variants");
    }
    looks
}

fn add_game_car(studio: &Studio, id: &str, name: &str, from: &str) -> Answer {
    check_id(id)?;
    let file = car_file(id);
    if files::read_if(&studio.project()?, &file)?.is_some() {
        return Err(Problem::new(E_EXISTS, format!("There is a car {id} already.")).at(file).into());
    }
    let game = game::find(&studio.settings())?;
    let read = studio_psp::car_files(&game.data, from).map_err(|e| Problem::new(&e.code, e.message))?;
    let car = studio_import::Helper::default().convert_car(read).map_err(|e| Problem::new(&e.code, e.message))?;

    let wheels: Map<String, Value> = car
        .wheels
        .iter()
        .map(|w| (w.name.clone(), json!({ "centre": w.centre, "radius": w.radius, "width": w.width, "parts": w.parts })))
        .collect();
    let mut parts = json!(car.parts);
    if let Some(parts) = parts.as_object_mut() {
        parts.retain(|_, kind| kind != "body");
    }
    let glb = car.models.first().ok_or_else(|| Problem::new(E_MISSING, "The game has no model of this car."))?;
    let mut model = studio_mesh::read_glb(glb).map_err(mesh)?;
    let looks = take_looks(&mut model, car.car.colours.len());
    let colours = car.car.colours.iter().enumerate().map(|(n, c)| {
        let design: BTreeMap<&str, String> = looks.iter().filter(|look| look.colour == n).map(|look| (look.material.as_str(), look.file())).collect();
        json!({ "name": c.name, "colour": c.colour, "metallic": 0.3, "design": design })
    });
    let colours: Vec<Value> = colours.collect();
    let mut text = new_text(name, from, None);
    for (key, to) in [("eye", json!(car.eye)), ("wheels", json!(wheels)), ("parts", parts), ("colours", json!(colours))] {
        text = put(id, &text, &[key], to)?;
    }
    for material in &model.materials {
        // The importer knows them from the game's own files; what looks different in each colour can only be paint.
        let kind = if looks.iter().any(|look| look.material == material.name) { Some("paint") } else { extras_kind(material) };
        if let Some(kind) = kind {
            text = put(id, &text, &["materials", &material.name], json!({ "kind": kind }))?;
        }
    }
    // The near model is as light as another car's simplest one: it needs no simpler ones.
    let mut changes = vec![Change::put(file, text), Change::put(model_file(id), studio_mesh::write_glb(&model))];
    changes.extend(looks.into_iter().map(|look| Change::put(format!("cars/{id}/{}", look.file()), look.picture)));
    studio.commit("add_game_car", name, changes)
}

const fn turning(kind: Kind) -> bool {
    matches!(kind, Kind::SteeringWheel | Kind::NeedleSpeed | Kind::NeedleRpm)
}

/// Says what parts are. A steering wheel or needle also gets the way it usually turns, to go on from.
fn mark_parts(studio: &Studio, car: &str, names: &[String], kind: Kind) -> Answer {
    let project = studio.project()?;
    let (mut text, data) = read_car(&project, car)?;
    let (mut parts, mut turns) = (data.parts.clone(), data.turns.clone());
    for name in names {
        turns.remove(name);
        match kind {
            Kind::Body => parts.remove(name),
            kind => parts.insert(name.clone(), kind),
        };
    }
    if turning(kind) {
        // All parts of one kind turn together.
        let nodes: Vec<&String> = parts.iter().filter(|(_, held)| **held == kind).map(|(name, _)| name).collect();
        let held = nodes.iter().find_map(|name| turns.get(*name).cloned());
        let turn = match held {
            Some(turn) => turn,
            None => studio_car::usual_turn(&studio_mesh::read_glb(&read_model(&project, car)?).map_err(mesh)?, &fit_of(&data), &nodes, kind),
        };
        for name in nodes {
            turns.insert(name.clone(), turn.clone());
        }
    }
    text = put(car, &text, &["turns"], if turns.is_empty() { Value::Null } else { json!(turns) })?;
    text = put(car, &text, &["parts"], if parts.is_empty() { Value::Null } else { json!(parts) })?;
    studio.commit("mark_parts", car, vec![Change::put(car_file(car), text)])
}

/// The longest side of the box around a model: its length, however it lies.
fn longest(model: &studio_mesh::Model) -> f32 {
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    for point in model.parts.iter().flat_map(|part| &part.positions) {
        for axis in 0..3 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    (0..3).map(|axis| high[axis] - low[axis]).fold(0.0, f32::max)
}

fn temporary() -> Result<PathBuf> {
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|e| Problem::io("random numbers", e))?;
    let folder = std::env::temp_dir().join(format!("gt-beyond-studio-{:016x}", u64::from_le_bytes(random)));
    fs::create_dir(&folder).map_err(|e| Problem::io(folder.display(), e))?;
    Ok(folder)
}

fn open_in_blender(studio: &Studio, car: String) -> Answer {
    let project = studio.project()?;
    read_car(&project, &car)?;
    let glb = read_model(&project, &car)?;
    let blender = |p: studio_blender::Problem| Problem::new(&p.code, p.message);
    let found = studio_blender::find(studio.settings().blender.as_deref());
    let program = found.first().ok_or_else(|| blender(studio_blender::not_found_problem()))?;
    if studio.keep(|open: &mut Option<InBlender>| open.is_some()) {
        return Err(Problem::new("E_BLENDER_BUSY", "A model is open in Blender already. Send it back or close Blender first.").into());
    }
    let folder = temporary()?;
    let copy = folder.join(format!("{car}.glb"));
    files::write_atomic(&copy, &glb)?;
    match studio_blender::open(program, &copy) {
        Ok(handle) => studio.keep(|open| *open = Some(InBlender { project, car, folder, handle })),
        Err(problem) => {
            let _ = fs::remove_dir_all(&folder);
            return Err(blender(problem).into());
        }
    }
    value(program)
}

fn blender_state(open: &mut Option<InBlender>) -> Answer {
    let Some(work) = open.as_mut() else { return Ok(json!({ "car": null })) };
    let car = work.car.clone();
    match work.handle.poll() {
        None => Ok(json!({ "car": car })),
        Some(Event::Closed) => {
            *open = None;
            Ok(json!({ "car": null }))
        }
        Some(Event::Error { problem }) => {
            // The window may be open still; only a failed Blender ends the work.
            if problem.code != "E_GLB_INCOMPLETE" {
                *open = None;
            }
            Err(Problem::new(&problem.code, problem.message).into())
        }
        Some(Event::SentBack { model, .. }) => {
            let glb = files::read_outside(&model)?;
            check_model(&glb)?;
            let _edit = studio_core::history::edit(&work.project)?;
            let (_, data) = read_car(&work.project, &car)?;
            let glb = super::paint::relayout(glb, &data)?;
            let mut changes = vec![Change::put(model_file(&car), glb)];
            changes.extend(simpler(&work.project, &car)?.into_iter().map(Change::remove));
            // Into the project it came from, whichever is open now.
            let files = studio_core::history::commit(&work.project, "from_blender", &car, changes)?;
            let mut done = Map::from_iter([("car".to_string(), json!(car))]);
            done.insert("files".into(), json!(files));
            Ok(Value::Object(done))
        }
    }
}

/// The cars of the finished mod: a `.gtcar` of each model, and the data script that puts them into the game.
pub fn build(studio: &Studio, project: &Path, stage: &mut Stage) -> std::result::Result<(), Vec<Problem>> {
    let all = files::list(project)?;
    let mut cars = Vec::new();
    let mut with_model = BTreeSet::new();
    let mut problems = Vec::new();
    let mut car_bytes = 0usize;
    for entry in studio_core::project::cars(project, &all) {
        // Its problems stopped the build before this.
        let Some(car) = entry.car else { continue };
        if entry.model.is_some() {
            match build_model(project, &entry.id, &car) {
                Ok(built) => {
                    stage.warnings.extend(built.warnings);
                    for (name, content) in built.files {
                        car_bytes = car_bytes.saturating_add(content.len());
                        stage.put(format!("cars/{name}"), content);
                    }
                    with_model.insert(entry.id.clone());
                }
                Err(found) => problems.extend(found),
            }
        }
        cars.push((entry.id, car));
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    stage.warnings.extend(cars_size_warning(car_bytes));
    if cars.is_empty() {
        return Ok(());
    }
    let mut brands = BTreeMap::new();
    for file in all.iter().filter_map(|e| e.file.strip_prefix("brands/")?.strip_suffix(".toml")) {
        let path = format!("brands/{file}.toml");
        let brand = BrandFile::parse(&path, &files::read_text(project, &path)?)?;
        if cars.iter().any(|(_, car)| car.car.maker.as_deref() == Some(file)) {
            stage.put(brand.logo.clone(), files::read(project, &brand.logo)?);
        }
        brands.insert(file.to_string(), brand);
    }
    // Own models came with 1.3 of `gtts:data`; with an older GT Beyond the car looks like `like`.
    let api_1_3 = studio_core::project::api_version()?.split('.').nth(1).and_then(|n| n.parse::<u32>().ok()) >= Some(3);
    if !api_1_3 && !with_model.is_empty() {
        let text = "This version of GT Beyond cannot show own models yet; the cars look like the cars they drive like. Update GT Beyond to see them.";
        stage.warnings.push(Problem::new("W_NO_MODELS", text).warning());
    }
    let catalogue = game::find(&studio.settings()).ok().and_then(|game| game.catalogue().ok());
    for (id, car) in cars.iter().filter(|(id, _)| with_model.contains(id)) {
        let like = catalogue.as_ref().and_then(|catalogue| catalogue.car(&car.car.like)).filter(|like| like.wheelbase > 0);
        let warning = like.and_then(|like| studio_car::wheelbase_warning(car, f32::from(like.wheelbase) / 1000.0));
        stage.warnings.extend(warning.map(|warning| warning.at(&car_file(id))));
    }
    let options = studio_car::ScriptOptions { catalogue: catalogue.as_ref(), api_1_3 };
    let script = studio_car::script(&cars, &brands, &with_model, &options)?;
    stage.data(script.imports, &script.statements);
    Ok(())
}

/// A picture at the size the game takes for its lists of cars.
fn picture_of(glb: &[u8], camera: Camera, part: Option<String>) -> Result<Vec<u8>> {
    let options = RenderOptions { width: 896, height: 672, camera, part, ..Default::default() };
    studio_render::render_bytes(glb, &options).and_then(|picture| picture.encode_png()).map_err(|e| Problem::new(&e.code, e.message))
}

/// What was built last of a car, kept in `build/cars/<id>/` beside the files themselves: pictures take seconds to pack, and
/// a game is started again and again with the same cars. Whoever calls [`build_model`] has `build::hold`.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// Of everything the car is made of, and of this Studio.
    key: String,
    files: Vec<String>,
    warnings: Vec<Problem>,
}

fn build_model(project: &Path, id: &str, car: &CarFile) -> std::result::Result<studio_car::Built, Vec<Problem>> {
    let mut key = format!("{} {}", env!("CARGO_PKG_VERSION"), files::read_text(project, &car_file(id))?);
    for entry in files::under(project, &format!("cars/{id}"))?.iter().filter(|file| !file.ends_with("/car.toml")) {
        key += &format!("{entry} {}\n", gtcore::sha256_hex(&files::read(project, entry)?));
    }
    let paint_size = super::paint::texture_size(project).map_err(|problem| vec![problem])?;
    key += &format!("paint size {paint_size}\n");
    let key = gtcore::sha256_hex(key.as_bytes());
    let folder = project.join("build/cars").join(id);
    let list = folder.join("built.json");
    if let Some(kept) = files::read_outside(&list).ok().and_then(|text| serde_json::from_slice::<Kept>(&text).ok()).filter(|kept| kept.key == key) {
        // The list may have come with the project, so a name is only believed as one of a file beside it.
        let plain = |name: &str| !name.contains('/') && files::resolve(project, &format!("cars/{id}/{name}")).is_ok();
        let read = |name: String| if plain(&name) { Ok((name.clone(), files::read_outside(&folder.join(&name))?)) } else { Err(Problem::default()) };
        if let Ok(files) = kept.files.into_iter().map(read).collect::<Result<_>>() {
            return Ok(studio_car::Built { files, warnings: kept.warnings });
        }
    }
    let mut built = pack_model(project, id, car)?;
    if !car.car.replaces {
        let shown = Shown::read(&built)?;
        let picture = |n| Ok((studio_car::list_picture(id, n), picture_of(&shown.glb(n)?, Camera::List, None)?));
        let pictures = (0..car.colours.len()).map(picture).collect::<Result<Vec<_>>>()?;
        built.files.extend(pictures);
    }
    let _ = fs::remove_dir_all(&folder);
    for (name, content) in &built.files {
        files::write_atomic(&folder.join(name), content)?;
    }
    let kept = Kept { key, files: built.files.iter().map(|(name, _)| name.clone()).collect(), warnings: built.warnings.clone() };
    files::write_atomic(&list, &serde_json::to_vec(&kept).map_err(|e| Problem::io("built.json", e))?)?;
    Ok(built)
}

fn pack_model(project: &Path, id: &str, car: &CarFile) -> std::result::Result<studio_car::Built, Vec<Problem>> {
    let mut glb = read_model(project, id)?;
    let (designed, pictures, laid_out) = super::paint::finished(&glb, car, project)?;
    if let Some(flat) = laid_out {
        glb = flat;
    }
    let mut levels = Vec::new();
    if !super::paint::has_layers(car) {
        for file in simpler(project, id)? {
            let glb = files::read(project, &file)?;
            check_model(&glb)?;
            levels.push(glb);
        }
    }
    // A name in car.toml is a file beside it, not one somewhere else.
    let picture = |name: &str| {
        if let Some((_, bytes)) = pictures.iter().find(|(held, _)| held == name) {
            return Some(bytes.clone());
        }
        files::read_if(project, &format!("cars/{id}/{name}")).ok().flatten()
    };
    let place = |mut problem: Problem| {
        if let Some(file) = problem.file.as_deref().filter(|file| !file.contains('/')) {
            problem.file = Some(format!("cars/{id}/{file}"));
        }
        problem
    };
    let built = studio_car::build_car(id, &designed, &glb, &levels, &picture);
    built
        .map(|built| studio_car::Built { warnings: built.warnings.into_iter().map(place).collect(), ..built })
        .map_err(|problems| problems.into_iter().map(place).collect())
}

#[cfg(test)]
mod tests {
    use super::cars_size_warning;

    #[test]
    fn car_files_warn_past_200_mb() {
        assert!(cars_size_warning(200_000_000).is_none());
        let warning = cars_size_warning(200_000_001).expect("a warning past 200 MB");
        assert_eq!(warning.code, "W_CARS_SIZE");
        assert!(warning.is_warning());
    }
}
