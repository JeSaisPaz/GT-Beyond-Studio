//! Paint: colours and designs (pictures, text, stripes) on a car's paint. Their places are in the car's finished space.
//! `studio-paint` draws them into one picture that the view shows and the build writes beside the car.

use std::path::Path;

use base64::Engine;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use studio_core::car::{CarFile, Colour, Finish};
use studio_core::set::{set, Key};
use studio_core::{files, Change, Problem, E_VALUE};
use studio_paint::{Layer, PaintDesign, MAX_COLOURS, MAX_LAYERS};

use crate::{Answer, Studio};

use super::cars;

type Problems = Vec<Problem>;

/// Pixels along a side: what the game gets, and what the view shows while the author works.
pub const USUAL: u32 = 2048;
pub const MAXIMUM: u32 = 4096;
pub const PREVIEW: u32 = 2048;

#[derive(Deserialize, Default)]
#[serde(default)]
struct PaintSettings {
    size: Option<u32>,
    texture_size: Option<u32>,
    paint: Option<PaintTable>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct PaintTable {
    size: Option<u32>,
    texture_size: Option<u32>,
}

/// The side of a built design picture: 2048 unless the project's `paint.toml` asks for another size, up to 4096.
pub fn texture_size(project: &Path) -> Result<u32, Problem> {
    let path = project.join("paint.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(USUAL),
        Err(error) => return Err(Problem::new("E_PAINT_SETTING", format!("Cannot read paint.toml: {error}")).at("paint.toml")),
    };
    let settings: PaintSettings = toml_edit::de::from_str(&text)
        .map_err(|error| Problem::new("E_PAINT_SETTING", format!("paint.toml: {}", error.message())).at("paint.toml"))?;
    let size = settings
        .size
        .or(settings.texture_size)
        .or_else(|| settings.paint.and_then(|paint| paint.size.or(paint.texture_size)))
        .unwrap_or(USUAL);
    if !(128..=MAXIMUM).contains(&size) {
        return Err(Problem::new("E_PAINT_SETTING", "paint.toml: size must be between 128 and 4096 pixels.").at("paint.toml").key("size"));
    }
    Ok(size)
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// Prepare the model for paint designs: lay out its paint surface once so pictures and text have a clean place.
    PreparePaint {
        /// Id of the car.
        car: String,
    },
    /// Add a colour to a car's row of colours, at the end; the first colour takes the place of the untouched
    /// "Standard" colour that `set_up_car` puts there from the model's paint.
    AddColour {
        /// Id of the car.
        car: String,
        /// As the player sees it; "Colour N" if absent.
        #[serde(default)]
        name: Option<String>,
        /// Paint colour, as #rrggbb; white if absent.
        #[serde(default)]
        paint: Option<String>,
        /// 0 to 1.
        #[serde(default)]
        metallic: Option<f64>,
        /// 0 to 1.
        #[serde(default)]
        pearl: Option<f64>,
    },
    /// Take a colour out of the car's row; a car keeps at least one.
    RemoveColour {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
    },
    /// Add a copy of a colour, with its design layers, at the end of the row.
    CopyColour {
        /// Id of the car.
        car: String,
        /// Place of the colour to copy, from 0.
        colour: usize,
        /// Name of the copy; "<name> copy" if absent.
        #[serde(default)]
        name: Option<String>,
    },
    /// Put a colour at another place in the car's row.
    MoveColour {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
        /// Its new place, from 0.
        to: usize,
    },
    /// Add a sticker, a stripe or a text to a colour's paint design.
    AddLayer {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
        /// "picture", "stripes" or "text".
        kind: String,
        /// PNG file inside the project, for a sticker.
        #[serde(default)]
        file: Option<String>,
        /// Words of a text.
        #[serde(default)]
        text: Option<String>,
        /// Colour of the stripes or the text, as #rrggbb.
        #[serde(default)]
        paint: Option<String>,
        /// Centre of the layer in the car's space, in metres; the middle of the car if absent.
        #[serde(default)]
        position: Option<[f64; 3]>,
        /// Outward direction of the layer; up if absent.
        #[serde(default)]
        direction: Option<[f64; 3]>,
        /// Width and height in metres; 0.5 by 0.5 if absent.
        #[serde(default)]
        size: Option<[f64; 2]>,
        /// Degrees about the direction.
        #[serde(default)]
        turn: Option<f64>,
        /// Also on the other side of the car.
        #[serde(default)]
        mirror: Option<bool>,
        /// 0 to 1.
        #[serde(default)]
        opacity: Option<f64>,
        /// Number of stripes, 1 to 16; 2 if absent.
        #[serde(default)]
        count: Option<usize>,
    },
    /// Move a sticker, stripe or text over the body of the car.
    MoveLayer {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
        /// Place of the layer from 0.
        layer: usize,
        /// New centre on the car, in metres.
        #[serde(default)]
        position: Option<[f64; 3]>,
        /// New outward direction.
        #[serde(default)]
        direction: Option<[f64; 3]>,
    },
    /// Turn a sticker, stripe or text about its outward direction.
    TurnLayer {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
        /// Place of the layer from 0.
        layer: usize,
        /// Degrees, as the car shows it.
        turn: f64,
    },
    /// Change the width and height of a sticker, stripe or text.
    ScaleLayer {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
        /// Place of the layer from 0.
        layer: usize,
        /// Width and height in metres.
        size: [f64; 2],
    },
    /// Show a sticker, stripe or text also on the other side of the car, or stop.
    MirrorLayer {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
        /// Place of the layer from 0.
        layer: usize,
        /// Also on the other side.
        also: bool,
    },
    /// Remove a sticker, stripe or text from a colour's paint design.
    RemoveLayer {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
        /// Place of the layer from 0.
        layer: usize,
    },
    /// Move a layer earlier or later in the list, so that it lies over or under the others.
    ReorderLayer {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
        /// Place of the layer from 0.
        layer: usize,
        /// Its new place, from 0.
        to: usize,
    },
    /// Bake a colour of a car, or a design that is not saved yet, to a PNG for the view.
    PaintPreview {
        /// Id of the car.
        car: String,
        /// Place of the colour from 0.
        colour: usize,
        /// Layers that take the place of the saved ones while the author drags or types; the colour lies under them.
        #[serde(default)]
        layers: Option<Vec<Value>>,
        /// Colour of the paint, as it shows while the author picks it.
        #[serde(default)]
        paint: Option<String>,
        #[serde(default)]
        metallic: Option<f64>,
        #[serde(default)]
        pearl: Option<f64>,
        /// Pixels along a side, from 64 to 2048; 2048 if absent.
        #[serde(default)]
        size: Option<u32>,
    },
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::PreparePaint { car } => prepare(studio, &car),
        Do::AddColour { car, name, paint, metallic, pearl } => add_colour(studio, &car, name.as_deref(), paint.as_deref(), metallic, pearl),
        Do::RemoveColour { car, colour } => remove_colour(studio, &car, colour),
        Do::CopyColour { car, colour, name } => copy_colour(studio, &car, colour, name.as_deref()),
        Do::MoveColour { car, colour, to } => move_colour(studio, &car, colour, to),
        Do::AddLayer { car, colour, kind, file, text, paint, position, direction, size, turn, mirror, opacity, count } => {
            add_layer(studio, &car, colour, &kind, file.as_deref(), text.as_deref(), paint.as_deref(), position, direction, size, turn, mirror, opacity, count)
        }
        Do::MoveLayer { car, colour, layer, position, direction } => move_layer(studio, &car, colour, layer, position, direction),
        Do::TurnLayer { car, colour, layer, turn } => turn_layer(studio, &car, colour, layer, turn),
        Do::ScaleLayer { car, colour, layer, size } => scale_layer(studio, &car, colour, layer, size),
        Do::MirrorLayer { car, colour, layer, also } => mirror_layer(studio, &car, colour, layer, also),
        Do::RemoveLayer { car, colour, layer } => remove_layer(studio, &car, colour, layer),
        Do::ReorderLayer { car, colour, layer, to } => reorder_layer(studio, &car, colour, layer, to),
        Do::PaintPreview { car, colour, layers, paint, metallic, pearl, size } => {
            preview(studio, &car, colour, layers.as_deref(), paint.as_deref(), metallic, pearl, size)
        }
    }
}

pub fn has_layers(car: &CarFile) -> bool {
    car.colours.iter().any(|colour| !colour.layers.is_empty())
}

/// Checks the layers of every colour in a car's file. The rest of the file is checked by `studio-core`.
pub fn check(file: &str, text: &str) -> Problems {
    if !(file.starts_with("cars/") && file.ends_with("/car.toml")) {
        return Vec::new();
    }
    let Ok(car) = CarFile::parse(file, text) else { return Vec::new() };
    let mut problems = Vec::new();
    for (n, colour) in car.colours.iter().enumerate().filter(|(_, colour)| !colour.layers.is_empty()) {
        if let Err(found) = design(colour, None) {
            problems.extend(found.into_iter().map(|problem| locate(&file, n, problem)));
        }
    }
    problems
}

fn problem(found: studio_paint::Problem) -> Problem {
    let mut problem = Problem::new(&found.code, found.message);
    problem.key = found.key;
    problem
}

fn problems(found: Vec<studio_paint::Problem>) -> Problems {
    found.into_iter().map(problem).collect()
}

fn locate(file: &str, colour: usize, mut problem: Problem) -> Problem {
    problem.key = Some(match problem.key.take() {
        Some(key) if key.starts_with("layers") => format!("colours.{colour}.{key}"),
        Some(key) => format!("colours.{colour}.{key}"),
        None => format!("colours.{colour}"),
    });
    problem.at(file)
}

/// The colour with its layers as `studio-paint` has them: the colour itself lies under them.
fn design(colour: &Colour, layers: Option<&[Value]>) -> std::result::Result<PaintDesign, Problems> {
    let mut all = vec![Layer::base(colour.colour.get(..7).unwrap_or("#ffffff"))];
    let raw: Vec<Value> = match layers {
        Some(layers) => layers.to_vec(),
        None => colour.layers.iter().cloned().map(Value::Object).collect(),
    };
    for (n, value) in raw.into_iter().enumerate() {
        let layer: Layer = serde_json::from_value(value).map_err(|e| {
            vec![Problem::new(E_VALUE, format!("This layer is not valid: {e}")).key(format!("layers.{n}"))]
        })?;
        all.push(layer);
    }
    let design = PaintDesign { layers: all, metallic: colour.metallic.into(), pearl: colour.pearl.into() };
    let found = studio_paint::check_design(&design);
    if found.is_empty() {
        return Ok(design);
    }
    Err(found
        .into_iter()
        .filter_map(|mut found| {
            let key = found.key.take().unwrap_or_default();
            let rest = key.strip_prefix("layers.")?;
            let (n, field) = rest.split_once('.').unwrap_or((rest, ""));
            let index: usize = n.parse().ok()?;
            // The first layer is the colour that is not in `car.toml`.
            if index == 0 {
                return None;
            }
            found.key = Some(match field {
                "" => format!("layers.{}", index - 1),
                field => format!("layers.{}.{field}", index - 1),
            });
            Some(problem(found))
        })
        .collect())
}

fn prefix(colour: usize, found: Problems) -> Problems {
    found.into_iter().map(|mut problem| {
        problem.key = Some(match problem.key.take() {
            Some(key) => format!("colours.{colour}.{key}"),
            None => format!("colours.{colour}"),
        });
        problem
    }).collect()
}

/// The GLB as `studio-paint` wants it: in the car's space, with what the author calls paint marked as paint.
fn marked(glb: &[u8], car: &CarFile) -> std::result::Result<Vec<u8>, Problems> {
    Ok(Glb::read(glb)?.marked(car)?.write()?)
}

/// The model with its paint laid out flat, so that every spot of the paint has a place of its own in the picture. `None`
/// when it is laid out already.
pub fn laid_out(glb: &[u8], car: &CarFile) -> std::result::Result<Option<Vec<u8>>, Problems> {
    let source = Glb::read(glb)?;
    let marked = source.marked(car)?.write()?;
    // A small picture of nothing but the colour: the baker looks at the layout first and makes one if it has to.
    let plain = PaintDesign { layers: vec![Layer::base("#ffffff")], ..Default::default() };
    let done = studio_paint::bake_preview(&marked, &plain, Path::new(".")).map_err(problems)?;
    if !done.unwrapped && done.uv_set == 0 {
        return Ok(None);
    }
    let mut flat = if done.unwrapped { Glb::read(&done.model)? } else { source.marked(car)? };
    flat.unmark(&source.json, car, done.uv_set);
    Ok(Some(flat.write()?))
}

/// After a new model comes in: the paint surface gets its clean layout again when the car has layers.
pub fn relayout(glb: Vec<u8>, car: &CarFile) -> std::result::Result<Vec<u8>, Problems> {
    if !has_layers(car) {
        return Ok(glb);
    }
    Ok(laid_out(&glb, car)?.unwrap_or(glb))
}

/// For the build: the car with a finished picture in place of layers, and those pictures by the name they have there.
/// Also says whether the model had to be laid out and returned anew for the build.
pub fn finished(glb: &[u8], car: &CarFile, folder: &Path) -> std::result::Result<(CarFile, Vec<(String, Vec<u8>)>, Option<Vec<u8>>), Problems> {
    if !has_layers(car) {
        return Ok((car.clone(), Vec::new(), None));
    }
    let size = texture_size(folder).map_err(|problem| vec![problem])?;
    let (source, updated) = match laid_out(glb, car)? {
        Some(new) => (new.clone(), Some(new)),
        None => (glb.to_vec(), None),
    };
    let marked = marked(&source, car)?;
    let mut done = car.clone();
    let mut pictures = Vec::new();
    for (n, colour) in done.colours.iter_mut().enumerate().filter(|(_, colour)| !colour.layers.is_empty()) {
        let design = design(colour, None).map_err(|found| prefix(n, found))?;
        let baked = studio_paint::bake_image(&marked, &design, folder, size).map_err(problems).map_err(|found| prefix(n, found))?;
        if baked.unwrapped {
            return Err(prefix(n, vec![Problem::new("E_PAINT_UV", "The paint surface of this model was not laid out yet. Open Paint once to prepare it.")]));
        }
        let name = format!("design {n}.png");
        pictures.push((name.clone(), baked.png));
        colour.design = car
            .materials
            .iter()
            .filter(|(_, wish)| wish.kind == Some(Finish::Paint))
            .map(|(material, _)| (material.clone(), name.clone()))
            .collect();
        colour.layers.clear();
    }
    Ok((done, pictures, updated))
}

fn name_key(name: &str) -> Key {
    Key::Name(name.to_string())
}

/// Changes the car's file as one step, checking it as a car and as a paint design before it is saved.
fn commit_text(studio: &Studio, car: &str, text: String, what: &str) -> Answer {
    let file = cars::car_file(car);
    CarFile::parse(&file, &text)?;
    let found = check(&file, &text);
    if !found.is_empty() {
        return Err(found);
    }
    studio.commit(what, car, vec![Change::put(file, text)])
}

/// The text with one value changed, checked as a car and as a paint design.
fn put_checked(car: &str, text: &str, key: &[Key], value: &Value) -> std::result::Result<String, Problems> {
    let file = cars::car_file(car);
    let next = set(&file, text, key, value)?;
    CarFile::parse(&file, &next)?;
    let found = check(&file, &next);
    if !found.is_empty() {
        return Err(found);
    }
    Ok(next)
}

fn checked_layer(colour: &Colour, index: usize, layer: usize) -> std::result::Result<(), Problems> {
    if colour.layers.is_empty() {
        return Err(vec![Problem::new(E_VALUE, "This colour has no paint design yet.").key(format!("colours.{index}"))]);
    }
    if layer >= colour.layers.len() {
        return Err(vec![Problem::new(E_VALUE, "That sticker, stripe or text is not in this design.")
            .key(format!("colours.{index}.layers.{layer}"))]);
    }
    Ok(())
}

/// Whether a car's colour is still the one `set_up_car` took from the model's paint, so nothing of the author is lost.
fn untouched_standard(project: &Path, car: &str, data: &CarFile) -> bool {
    let [colour] = &data.colours[..] else { return false };
    if colour.name != "Standard" || colour.pearl_colour.is_some() || colour.pearl != 0.0 || !colour.design.is_empty() || !colour.layers.is_empty() {
        return false;
    }
    let Ok(glb) = cars::read_model(project, car) else { return false };
    let Ok(found) = studio_car::propose_in(&glb, cars::fit_of(data)) else { return false };
    found.car.colours.first().is_some_and(|own| own.colour == colour.colour && (own.metallic - colour.metallic).abs() < 0.001)
}

fn add_colour(studio: &Studio, car: &str, name: Option<&str>, paint: Option<&str>, metallic: Option<f64>, pearl: Option<f64>) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    if data.colours.len() >= MAX_COLOURS {
        return Err(Problem::new(E_VALUE, format!("A car has at most {MAX_COLOURS} colours.")).key("colours").into());
    }
    let replacing = untouched_standard(&project, car, &data);
    let place = if replacing { 0 } else { data.colours.len() };
    let fallback = if replacing { "Colour 1".to_string() } else { format!("Colour {}", data.colours.len() + 1) };
    let name = name.map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).unwrap_or(fallback);
    let entry = json!({
        "name": name,
        "colour": paint.unwrap_or("#ffffff"),
        "metallic": metallic.unwrap_or(0.3),
        "pearl": pearl.unwrap_or(0.0),
    });
    let next = if data.colours.is_empty() {
        put_checked(car, &text, &[name_key("colours")], &json!([entry]))?
    } else if replacing {
        put_checked(car, &text, &[name_key("colours"), Key::Place(0)], &entry)?
    } else {
        put_checked(car, &text, &[name_key("colours"), Key::Place(data.colours.len())], &entry)?
    };
    let mut done = commit_text(studio, car, next, "add_colour")?;
    done["colour"] = json!(place);
    if replacing {
        done["replaced_standard"] = json!(true);
        done["note"] = json!("The new colour took the place of the untouched 'Standard' colour.");
    }
    Ok(done)
}

fn remove_colour(studio: &Studio, car: &str, colour: usize) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    if data.colours.get(colour).is_none() {
        return Err(Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour").into());
    }
    if data.colours.len() <= 1 {
        return Err(Problem::new(E_VALUE, "A car keeps at least one colour.").key("colours").into());
    }
    let next = put_checked(car, &text, &[name_key("colours"), Key::Place(colour)], &Value::Null)?;
    commit_text(studio, car, next, "remove_colour")
}

fn copy_colour(studio: &Studio, car: &str, colour: usize, name: Option<&str>) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    let Some(source) = data.colours.get(colour) else {
        return Err(Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour").into());
    };
    if data.colours.len() >= MAX_COLOURS {
        return Err(Problem::new(E_VALUE, format!("A car has at most {MAX_COLOURS} colours.")).key("colours").into());
    }
    let mut entry = serde_json::to_value(source).map_err(|e| Problem::io(cars::car_file(car), e))?;
    let fallback = format!("{} copy", source.name);
    let name = name.map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).unwrap_or(fallback);
    let name: String = name.chars().take(60).collect();
    entry["name"] = json!(name);
    let next = put_checked(car, &text, &[name_key("colours"), Key::Place(data.colours.len())], &entry)?;
    commit_text(studio, car, next, "copy_colour")
}

fn move_colour(studio: &Studio, car: &str, colour: usize, to: usize) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    if colour >= data.colours.len() || to >= data.colours.len() {
        return Err(Problem::new(E_VALUE, "That colour is not in the car's row.").key("colour").into());
    }
    if colour == to {
        return commit_text(studio, car, text, "move_colour");
    }
    let mut colours: Vec<Value> = data.colours.iter().map(|c| serde_json::to_value(c).unwrap_or(Value::Null)).collect();
    let one = colours.remove(colour);
    colours.insert(to, one);
    let next = put_checked(car, &text, &[name_key("colours")], &Value::Array(colours))?;
    commit_text(studio, car, next, "move_colour")
}

/// The shape of a PNG picture of the mod, as width and height, for a layer that keeps it.
fn picture_shape(project: &Path, file: &str) -> Option<(f64, f64)> {
    let bytes = files::read_if(project, file).ok()??;
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    (width > 0 && height > 0).then(|| (f64::from(width), f64::from(height)))
}

/// A new sticker is 0.6 metres on its longer side and keeps the picture's shape.
fn picture_size(project: &Path, file: &str) -> [f64; 2] {
    match picture_shape(project, file) {
        Some((width, height)) if width >= height => [0.6, 0.6 * height / width],
        Some((width, height)) => [0.6 * width / height, 0.6],
        None => [0.6, 0.6],
    }
}

fn add_layer(
    studio: &Studio,
    car: &str,
    colour: usize,
    kind: &str,
    file: Option<&str>,
    text: Option<&str>,
    paint: Option<&str>,
    position: Option<[f64; 3]>,
    direction: Option<[f64; 3]>,
    size: Option<[f64; 2]>,
    turn: Option<f64>,
    mirror: Option<bool>,
    opacity: Option<f64>,
    count: Option<usize>,
) -> Answer {
    let project = studio.project()?;
    let (car_text, data) = cars::read_car(&project, car)?;
    let Some(held) = data.colours.get(colour) else {
        return Err(Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour").into());
    };
    let position = position.unwrap_or([0.0, 0.0, 0.0]);
    let direction = direction.unwrap_or([0.0, 1.0, 0.0]);
    let size = match size {
        Some(size) => size,
        None if kind == "picture" => picture_size(&project, file.unwrap_or_default()),
        None => [0.5, 0.5],
    };
    let mut layer = match kind {
        "picture" => Layer::picture(file.unwrap_or_default(), position, direction, size),
        "stripes" => Layer::stripes(paint.unwrap_or("#ffffff"), position, direction, size, count.unwrap_or(2)),
        "text" => Layer::text(text.unwrap_or_default(), position, direction, size),
        other => return Err(Problem::new(E_VALUE, format!("Use picture, stripes or text for a layer, not \"{other}\".")).key("kind").into()),
    };
    if kind == "text" {
        if let Some(paint) = paint {
            layer.colour = Some(paint.to_string());
        }
    }
    if let Some(turn) = turn {
        layer.turn = turn;
    }
    if let Some(mirror) = mirror {
        layer.mirror = mirror;
    }
    if let Some(opacity) = opacity {
        layer.opacity = opacity;
    }
    let mut layers: Vec<Map<String, Value>> = held.layers.clone();
    // The paint itself is the first layer of the finished design; the file holds only the layers over it.
    if layers.len() + 1 >= MAX_LAYERS {
        return Err(Problem::new(E_VALUE, format!("A colour has at most {} stickers, stripes or texts.", MAX_LAYERS - 1)).key("layers").into());
    }
    let value = serde_json::to_value(&layer).map_err(|e| Problem::io(cars::car_file(car), e))?;
    layers.push(value.as_object().cloned().unwrap_or_default());
    let file_name = cars::car_file(car);
    let layers_value = serde_json::to_value(&layers).map_err(|e| Problem::io(&file_name, e))?;
    let mut next = set(&file_name, &car_text, &[name_key("colours"), Key::Place(colour), name_key("layers")], &layers_value)?;
    // The saved picture of a colour now lies under the layers; the layers make the picture.
    if !held.design.is_empty() {
        next = set(&file_name, &next, &[name_key("colours"), Key::Place(colour), name_key("design")], &Value::Null)?;
    }
    commit_text(studio, car, next, "add_layer")
}

fn move_layer(studio: &Studio, car: &str, colour: usize, layer: usize, position: Option<[f64; 3]>, direction: Option<[f64; 3]>) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    let Some(held) = data.colours.get(colour) else {
        return Err(Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour").into());
    };
    checked_layer(held, colour, layer)?;
    let key = |field: &str| vec![name_key("colours"), Key::Place(colour), name_key("layers"), Key::Place(layer), name_key(field)];
    let mut next = text;
    if let Some(position) = position {
        next = put_checked(car, &next, &key("position"), &json!(position))?;
    }
    if let Some(direction) = direction {
        next = put_checked(car, &next, &key("direction"), &json!(direction))?;
    }
    commit_text(studio, car, next, "move_layer")
}

fn turn_layer(studio: &Studio, car: &str, colour: usize, layer: usize, turn: f64) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    let Some(held) = data.colours.get(colour) else {
        return Err(Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour").into());
    };
    checked_layer(held, colour, layer)?;
    let key = [name_key("colours"), Key::Place(colour), name_key("layers"), Key::Place(layer), name_key("turn")];
    let next = put_checked(car, &text, &key, &json!(turn))?;
    commit_text(studio, car, next, "turn_layer")
}

fn scale_layer(studio: &Studio, car: &str, colour: usize, layer: usize, size: [f64; 2]) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    let Some(held) = data.colours.get(colour) else {
        return Err(Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour").into());
    };
    checked_layer(held, colour, layer)?;
    let key = [name_key("colours"), Key::Place(colour), name_key("layers"), Key::Place(layer), name_key("size")];
    let next = put_checked(car, &text, &key, &json!(size))?;
    commit_text(studio, car, next, "scale_layer")
}

fn mirror_layer(studio: &Studio, car: &str, colour: usize, layer: usize, also: bool) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    let Some(held) = data.colours.get(colour) else {
        return Err(Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour").into());
    };
    checked_layer(held, colour, layer)?;
    let key = [name_key("colours"), Key::Place(colour), name_key("layers"), Key::Place(layer), name_key("mirror")];
    let value = if also { json!(true) } else { Value::Null };
    let next = put_checked(car, &text, &key, &value)?;
    commit_text(studio, car, next, "mirror_layer")
}

fn remove_layer(studio: &Studio, car: &str, colour: usize, layer: usize) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    let Some(held) = data.colours.get(colour) else {
        return Err(Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour").into());
    };
    checked_layer(held, colour, layer)?;
    let mut layers = held.layers.clone();
    layers.remove(layer);
    let key = [name_key("colours"), Key::Place(colour), name_key("layers")];
    let value = serde_json::to_value(&layers).map_err(|e| Problem::io(cars::car_file(car), e))?;
    let next = put_checked(car, &text, &key, &value)?;
    commit_text(studio, car, next, "remove_layer")
}

fn reorder_layer(studio: &Studio, car: &str, colour: usize, layer: usize, to: usize) -> Answer {
    let project = studio.project()?;
    let (text, data) = cars::read_car(&project, car)?;
    let Some(held) = data.colours.get(colour) else {
        return Err(Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour").into());
    };
    checked_layer(held, colour, layer)?;
    if to >= held.layers.len() {
        return Err(Problem::new(E_VALUE, "A layer lies in the list of the design, not after it.")
            .key(format!("colours.{colour}.layers.{to}")).into());
    }
    if layer == to {
        return commit_text(studio, car, text, "reorder_layer");
    }
    let mut layers = held.layers.clone();
    let one = layers.remove(layer);
    layers.insert(to, one);
    let key = [name_key("colours"), Key::Place(colour), name_key("layers")];
    let value = serde_json::to_value(&layers).map_err(|e| Problem::io(cars::car_file(car), e))?;
    let next = put_checked(car, &text, &key, &value)?;
    commit_text(studio, car, next, "reorder_layer")
}

fn prepare(studio: &Studio, car: &str) -> Answer {
    let project = studio.project()?;
    let (_, data) = cars::read_car(&project, car)?;
    let glb = cars::read_model(&project, car)?;
    let Some(flat) = laid_out(&glb, &data)? else {
        return Ok(json!({ "prepared": false }));
    };
    let mut changes = vec![Change::put(cars::model_file(car), flat)];
    changes.extend(cars::simpler(&project, car)?.into_iter().map(Change::remove));
    let mut done = studio.commit("prepare_paint", car, changes)?;
    done["prepared"] = json!(true);
    Ok(done)
}

fn preview(
    studio: &Studio,
    car: &str,
    index: usize,
    layers: Option<&[Value]>,
    paint: Option<&str>,
    metallic: Option<f64>,
    pearl: Option<f64>,
    size: Option<u32>,
) -> Answer {
    let project = studio.project()?;
    let (_, data) = cars::read_car(&project, car)?;
    let colour = data.colours.get(index).ok_or_else(|| Problem::new(E_VALUE, format!("The car has no colour {index}.")).key("colour"))?;
    let size = size.unwrap_or(PREVIEW).clamp(64, PREVIEW);
    let glb = cars::read_model(&project, car)?;
    let marked = marked(&glb, &data)?;
    let mut trial = colour.clone();
    if let Some(layers) = layers {
        trial.layers = layers.iter().filter_map(Value::as_object).cloned().collect();
    }
    if let Some(paint) = paint {
        trial.colour = paint.to_string();
    }
    if let Some(value) = metallic {
        trial.metallic = value as f32;
    }
    if let Some(value) = pearl {
        trial.pearl = value as f32;
    }
    let design = design(&trial, None).map_err(|found| prefix(index, found).into_iter().map(|problem| {
        problem.at(cars::car_file(car))
    }).collect::<Vec<_>>())?;
    let done = studio_paint::bake_image(&marked, &design, &project, size)
        .map_err(problems)
        .map_err(|found| prefix(index, found).into_iter().map(|problem| {
            problem.at(cars::car_file(car))
        }).collect::<Vec<_>>())?;
    Ok(json!({
        "data": base64::engine::general_purpose::STANDARD.encode(&done.png),
        "unwrapped": done.unwrapped,
        "uv_set": done.uv_set,
        "note": done.note,
    }))
}

/// A GLB as its JSON and its bytes. `studio-import`'s helper has looked at it before it comes here.
struct Glb {
    json: Value,
    bin: Vec<u8>,
}

fn list<'a>(json: &'a mut Value, name: &str) -> &'a mut Vec<Value> {
    if !json[name].is_array() {
        json[name] = json!([]);
    }
    json[name].as_array_mut().expect("just made")
}

impl Glb {
    fn read(glb: &[u8]) -> std::result::Result<Glb, Problem> {
        let wrong = || Problem::new("E_MODEL", "The model is not a GLB file.");
        let word = |at: usize| glb.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(wrong);
        let end = 20 + word(12)?;
        let json = serde_json::from_slice(glb.get(20..end).ok_or_else(wrong)?).map_err(|_| wrong())?;
        let bin = match word(end) {
            Ok(length) => glb.get(end + 8..end + 8 + length).ok_or_else(wrong)?.to_vec(),
            Err(_) => Vec::new(),
        };
        Ok(Glb { json, bin })
    }

    fn write(&self) -> std::result::Result<Vec<u8>, Problem> {
        let mut json = serde_json::to_vec(&self.json).map_err(|e| Problem::io("model.glb", e))?;
        json.resize(json.len().next_multiple_of(4), b' ');
        let bin = self.bin.len().next_multiple_of(4);
        let word = |n: usize| u32::try_from(n).map(u32::to_le_bytes).map_err(|e| Problem::io("model.glb", e));
        let mut out = Vec::with_capacity(28 + json.len() + bin);
        out.extend(b"glTF\x02\0\0\0");
        out.extend(word(28 + json.len() + bin)?);
        out.extend(word(json.len())?);
        out.extend(b"JSON");
        out.extend(&json);
        out.extend(word(bin)?);
        out.extend(b"BIN\0");
        out.extend(&self.bin);
        out.resize(28 + json.len() + bin, 0);
        Ok(out)
    }

    fn name(&self, material: usize) -> String {
        self.json["materials"][material]["name"].as_str().map_or_else(|| format!("material_{material}"), str::to_string)
    }

    /// As `studio-paint` wants it: in the car's space, and with what the author calls paint marked as paint.
    fn marked(&self, car: &CarFile) -> studio_core::Result<Glb> {
        let mut json = self.json.clone();
        for n in 0..list(&mut json, "materials").len() {
            let kind = if is_paint(car, &self.name(n)) { "paint" } else { "other" };
            json["materials"][n]["name"] = json!(format!("{n}"));
            json["materials"][n]["extras"] = json!({ "kind": kind });
        }
        let fit = studio_mesh::Fit { scale: car.fit.scale, turn: car.fit.turn, r#move: car.fit.shift };
        let origin = fit.apply_point([0.0; 3]);
        let mut matrix = Vec::with_capacity(16);
        for axis in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            let to = fit.apply_point(axis);
            matrix.extend([to[0] - origin[0], to[1] - origin[1], to[2] - origin[2], 0.0]);
        }
        matrix.extend([origin[0], origin[1], origin[2], 1.0]);
        let scene = json["scene"].as_u64().unwrap_or(0) as usize;
        let roots = json["scenes"][scene]["nodes"].take();
        if !roots.is_array() {
            return Err(Problem::new("E_MODEL", "The model has no scene."));
        }
        let nodes = list(&mut json, "nodes");
        nodes.push(json!({ "matrix": matrix, "children": roots }));
        let last = nodes.len() - 1;
        json["scenes"][scene]["nodes"] = json!([last]);
        Ok(Glb { json, bin: self.bin.clone() })
    }

    /// Takes the marks out again and makes `set` the one layout of the paint.
    fn unmark(&mut self, source: &Value, car: &CarFile, set: usize) {
        let names = Glb { json: source.clone(), bin: Vec::new() };
        let paint: Vec<bool> = (0..source["materials"].as_array().map_or(0, Vec::len)).map(|n| is_paint(car, &names.name(n))).collect();
        self.json["materials"] = source["materials"].clone();
        for (material, _) in list(&mut self.json, "materials").iter_mut().zip(&paint).filter(|(_, paint)| **paint) {
            for picture in ["normalTexture", "occlusionTexture", "emissiveTexture"] {
                material.as_object_mut().map(|fields| fields.remove(picture));
            }
            if let Some(surface) = material["pbrMetallicRoughness"].as_object_mut() {
                surface.remove("baseColorTexture");
                surface.remove("metallicRoughnessTexture");
            }
        }
        for key in ["images", "textures", "nodes", "scenes", "scene"] {
            match source.get(key) {
                Some(value) => self.json[key] = value.clone(),
                None => drop(self.json.as_object_mut().map(|json| json.remove(key))),
            }
        }
        for mesh in list(&mut self.json, "meshes") {
            for primitive in list(mesh, "primitives") {
                let painted = primitive["material"].as_u64().is_some_and(|n| paint.get(n as usize) == Some(&true));
                let Some(held) = primitive["attributes"].as_object_mut().filter(|_| painted) else { continue };
                let layout = held.get(&format!("TEXCOORD_{set}")).cloned();
                held.retain(|name, _| !name.starts_with("TEXCOORD_") && name != "TANGENT");
                if let Some(layout) = layout {
                    held.insert("TEXCOORD_0".into(), layout);
                }
            }
        }
    }
}

fn is_paint(car: &CarFile, name: &str) -> bool {
    car.materials.get(name).is_some_and(|wish| wish.kind == Some(Finish::Paint))
}

#[cfg(test)]
mod tests {
    use super::texture_size;

    #[test]
    fn design_size_is_2048_unless_paint_toml_asks_for_more() {
        let folder = std::env::temp_dir().join(format!("studio-paint-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(texture_size(&folder).unwrap(), 2048);
        std::fs::write(folder.join("paint.toml"), "size = 4096\n").unwrap();
        assert_eq!(texture_size(&folder).unwrap(), 4096);
        std::fs::write(folder.join("paint.toml"), "[paint]\nsize = 1024\n").unwrap();
        assert_eq!(texture_size(&folder).unwrap(), 1024);
        std::fs::write(folder.join("paint.toml"), "size = 8192\n").unwrap();
        let found = texture_size(&folder).unwrap_err();
        assert_eq!(found.code, "E_PAINT_SETTING");
        assert_eq!(found.file.as_deref(), Some("paint.toml"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
