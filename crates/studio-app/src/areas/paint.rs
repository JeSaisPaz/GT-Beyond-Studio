//! Paint: colours and designs (pictures, text, stripes, shapes) on a car's paint. Their places are in the car's finished
//! space. `carpaint` draws them into one picture that the view shows and the build writes beside the car. The layers of a
//! livery (`liveries`) are changed by the same commands.

use std::path::{Path, PathBuf};

use base64::Engine;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use studio_core::car::{CarFile, Colour, Finish};
use studio_core::set::{dotted, set, Key};
use studio_core::{files, Change, Problem, E_USAGE, E_VALUE};
use carpaint::{cover, dressed, flat, has_pictures, laid_out, lost_holes, marked, paint_of, pick, shows_colour, BakeResult, Flat, Layer, LayerKind, PaintDesign, Ray, Shape, MAX_COLOURS, MAX_LAYERS};

use crate::{Answer, Studio};

use super::{cars, liveries};

type Problems = Vec<Problem>;

/// Pixels along a side: what the game gets, and what the view shows while the author works.
pub const USUAL: u32 = 2048;
pub const MAXIMUM: u32 = 4096;
pub const PREVIEW: u32 = 2048;
/// The smallest picture that shows which layers nobody sees.
const CHECK: u32 = 512;
/// Metres, of a new text of one line.
const TEXT_HEIGHT: f64 = 0.25;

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
    /// Prepare the model for paint designs: lay out its paint surface once so pictures and text have a clean place. A model
    /// whose paint has pictures stays as it is.
    PreparePaint {
        /// Id of the car.
        car: String,
    },
    /// For the window's view: the model of a car that wears the pictures of `paint_preview`, in base64, megabytes of it. Null
    /// when that is the project's own.
    ShowPaint {
        /// Id of the car.
        car: String,
    },
    /// Whether the picture that an author's own model has on its paint covers the colours, as in the game, or every colour is
    /// seen in its place. The picture stays in the model; `prepare_paint` says as `picture` whether there is one that covers.
    KeepPaintPicture {
        /// Id of the car.
        car: String,
        keep: bool,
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
    /// Add a picture, stripes, a text or a shape to the design of a car's colour or of a livery.
    AddLayer {
        /// Id of the car; `colour` goes with it.
        #[serde(default)]
        car: Option<String>,
        /// Place of the car's colour from 0.
        #[serde(default)]
        colour: Option<usize>,
        /// Id of a livery, in place of `car` and `colour`.
        #[serde(default)]
        livery: Option<String>,
        /// picture, stripes, text or shape.
        #[schemars(with = "String")]
        kind: LayerKind,
        /// PNG file inside the project, for a picture; of a livery one in `liveries/` (`add_livery_picture`).
        #[serde(default)]
        file: Option<String>,
        /// Words of a text.
        #[serde(default)]
        text: Option<String>,
        /// Of a shape: circle, ring, square, triangle or star; it fills its size.
        #[serde(default)]
        #[schemars(with = "Option<String>")]
        shape: Option<Shape>,
        /// Colour of stripes, a text or a shape, as #rrggbb.
        #[serde(default)]
        paint: Option<String>,
        /// Centre of the layer in the car's space, in metres: x to the car's left, y up, z to its front. If absent, the
        /// middle of the side that `direction` looks to: the roof, a door, the bonnet. A layer reaches at most 0.4 m deep.
        #[serde(default)]
        position: Option<[f64; 3]>,
        /// Outward direction of the layer; up if absent. [1, 0, 0] is the car's left side.
        #[serde(default)]
        direction: Option<[f64; 3]>,
        /// Width and height in metres; made for the kind if absent.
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
        /// Id of the car; `colour` goes with it.
        #[serde(default)]
        car: Option<String>,
        /// Place of the car's colour from 0.
        #[serde(default)]
        colour: Option<usize>,
        /// Id of a livery, in place of `car` and `colour`.
        #[serde(default)]
        livery: Option<String>,
        /// Place of the layer from 0.
        layer: usize,
        /// New centre on the car, in metres.
        #[serde(default)]
        position: Option<[f64; 3]>,
        /// New outward direction.
        #[serde(default)]
        direction: Option<[f64; 3]>,
    },
    /// Change the words of a text. Its width follows, so that the letters keep their shape.
    WriteLayer {
        /// Id of the car; `colour` goes with it.
        #[serde(default)]
        car: Option<String>,
        /// Place of the car's colour from 0.
        #[serde(default)]
        colour: Option<usize>,
        /// Id of a livery, in place of `car` and `colour`.
        #[serde(default)]
        livery: Option<String>,
        /// Place of the layer from 0.
        layer: usize,
        text: String,
    },
    /// Turn a sticker, stripe or text about its outward direction.
    TurnLayer {
        /// Id of the car; `colour` goes with it.
        #[serde(default)]
        car: Option<String>,
        /// Place of the car's colour from 0.
        #[serde(default)]
        colour: Option<usize>,
        /// Id of a livery, in place of `car` and `colour`.
        #[serde(default)]
        livery: Option<String>,
        /// Place of the layer from 0.
        layer: usize,
        /// Degrees, as the car shows it.
        turn: f64,
    },
    /// Change the width and height of a sticker, stripe or text.
    ScaleLayer {
        /// Id of the car; `colour` goes with it.
        #[serde(default)]
        car: Option<String>,
        /// Place of the car's colour from 0.
        #[serde(default)]
        colour: Option<usize>,
        /// Id of a livery, in place of `car` and `colour`.
        #[serde(default)]
        livery: Option<String>,
        /// Place of the layer from 0.
        layer: usize,
        /// Width and height in metres.
        size: [f64; 2],
    },
    /// Show a sticker, stripe or text also on the other side of the car, or stop.
    MirrorLayer {
        /// Id of the car; `colour` goes with it.
        #[serde(default)]
        car: Option<String>,
        /// Place of the car's colour from 0.
        #[serde(default)]
        colour: Option<usize>,
        /// Id of a livery, in place of `car` and `colour`.
        #[serde(default)]
        livery: Option<String>,
        /// Place of the layer from 0.
        layer: usize,
        /// Also on the other side.
        also: bool,
    },
    /// Remove a sticker, stripe or text from a colour's paint design.
    RemoveLayer {
        /// Id of the car; `colour` goes with it.
        #[serde(default)]
        car: Option<String>,
        /// Place of the car's colour from 0.
        #[serde(default)]
        colour: Option<usize>,
        /// Id of a livery, in place of `car` and `colour`.
        #[serde(default)]
        livery: Option<String>,
        /// Place of the layer from 0.
        layer: usize,
    },
    /// Move a layer earlier or later in the list, so that it lies over or under the others.
    ReorderLayer {
        /// Id of the car; `colour` goes with it.
        #[serde(default)]
        car: Option<String>,
        /// Place of the car's colour from 0.
        #[serde(default)]
        colour: Option<usize>,
        /// Id of a livery, in place of `car` and `colour`.
        #[serde(default)]
        livery: Option<String>,
        /// Place of the layer from 0.
        layer: usize,
        /// Its new place, from 0.
        to: usize,
    },
    /// Bake a colour of a car or a livery, or a design that is not saved yet, to a PNG for the view.
    PaintPreview {
        /// Id of the car; `colour` goes with it.
        #[serde(default)]
        car: Option<String>,
        /// Place of the car's colour from 0.
        #[serde(default)]
        colour: Option<usize>,
        /// Id of a livery, in place of `car` and `colour`.
        #[serde(default)]
        livery: Option<String>,
        /// Layers that take the place of the saved ones while the author drags or types; the colour lies under them.
        #[serde(default)]
        layers: Option<Vec<Value>>,
        /// Colour of the paint, as it shows while the author picks it; a livery has it alone under its layers.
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
        Do::ShowPaint { car } => show(studio, &car),
        Do::KeepPaintPicture { car, keep } => {
            let project = studio.project()?;
            let (_, data) = cars::read_car(&project, &car)?;
            let glb = cars::read_model(&project, &car)?;
            if !matches!(paint_of(&glb, &data)?, carpaint::Paint::Picture { .. }) {
                return Err(Problem::new(E_VALUE, "The paint of this car has no picture of its own that covers the colours.").key("car").into());
            }
            studio.commit("keep_paint_picture", &data.car.name, vec![Change::put(cars::model_file(&car), cover(&glb, &data, keep)?)])
        }
        Do::AddColour { car, name, paint, metallic, pearl } => add_colour(studio, &car, name.as_deref(), paint.as_deref(), metallic, pearl),
        Do::RemoveColour { car, colour } => remove_colour(studio, &car, colour),
        Do::CopyColour { car, colour, name } => copy_colour(studio, &car, colour, name.as_deref()),
        Do::MoveColour { car, colour, to } => move_colour(studio, &car, colour, to),
        Do::AddLayer { car, colour, livery, kind, file, text, shape, paint, position, direction, size, turn, mirror, opacity, count } => {
            let mut layer = Layer { kind, file, text, shape, colour: paint, position, direction, size, ..Layer::base("") };
            layer.turn = turn.unwrap_or(layer.turn);
            layer.mirror = mirror.unwrap_or(layer.mirror);
            layer.opacity = opacity.unwrap_or(layer.opacity);
            layer.count = count.unwrap_or(layer.count);
            Design::of(studio, car, colour, livery)?.add(studio, layer)
        }
        Do::MoveLayer { car, colour, livery, layer, position, direction } => {
            let mut design = Design::of(studio, car, colour, livery)?;
            for (field, value) in [("position", position), ("direction", direction)] {
                if let Some(value) = value {
                    design.set(layer, field, json!(value))?;
                }
            }
            design.placed(studio, "move_layer", layer)
        }
        Do::WriteLayer { car, colour, livery, layer, text } => {
            let mut design = Design::of(studio, car, colour, livery)?;
            let held = design.layer(layer)?;
            let (Some(old), Some([width, height])) = (held.text.filter(|_| held.kind == LayerKind::Text), held.size) else {
                return Err(Problem::new(E_VALUE, "This layer is not a text.").key("layer").into());
            };
            drawable(&text)?;
            let width = round(width * carpaint::text_shape(&text) / carpaint::text_shape(&old));
            design.set(layer, "text", json!(text))?;
            design.set(layer, "size", json!([width, height]))?;
            design.save(studio, "write_layer")
        }
        Do::TurnLayer { car, colour, livery, layer, turn } => Design::of(studio, car, colour, livery)?.change(studio, "turn_layer", layer, "turn", json!(turn)),
        Do::ScaleLayer { car, colour, livery, layer, size } => Design::of(studio, car, colour, livery)?.change(studio, "scale_layer", layer, "size", json!(size)),
        Do::MirrorLayer { car, colour, livery, layer, also } => {
            let mut design = Design::of(studio, car, colour, livery)?;
            design.layer(layer)?;
            design.layers[layer].mirror = also;
            // All of it anew: in a car's file it may have the old name `mirrored`.
            design.set_list()?;
            design.save(studio, "mirror_layer")
        }
        Do::RemoveLayer { car, colour, livery, layer } => {
            let mut design = Design::of(studio, car, colour, livery)?;
            design.layer(layer)?;
            design.layers.remove(layer);
            design.set_list()?;
            design.save(studio, "remove_layer")
        }
        Do::ReorderLayer { car, colour, livery, layer, to } => {
            let mut design = Design::of(studio, car, colour, livery)?;
            design.layer(layer)?;
            design.layer(to)?;
            let one = design.layers.remove(layer);
            design.layers.insert(to, one);
            design.set_list()?;
            design.save(studio, "reorder_layer")
        }
        Do::PaintPreview { car, colour, livery, layers, paint, metallic, pearl, size } => {
            preview(studio, &Place::of(car, colour, livery)?, &Trial { layers, paint, metallic, pearl }, size)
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

fn locate(file: &str, colour: usize, mut problem: Problem) -> Problem {
    problem.key = Some(match problem.key.take() {
        Some(key) if key.starts_with("layers") => format!("colours.{colour}.{key}"),
        Some(key) => format!("colours.{colour}.{key}"),
        None => format!("colours.{colour}"),
    });
    problem.at(file)
}

/// The colour with its layers as `carpaint` has them: the colour itself lies under them.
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
    let design = PaintDesign { layers: all, metallic: colour.metallic.into(), pearl: colour.pearl.into(), over_original: false };
    let found = carpaint::check_design(&design);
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
            Some(found)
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

/// After a new model comes in: the paint surface gets its clean layout again when the car has layers.
pub fn relayout(glb: Vec<u8>, car: &CarFile) -> std::result::Result<Vec<u8>, Problems> {
    if !has_layers(car) {
        return Ok(glb);
    }
    Ok(laid_out(&glb, car)?.unwrap_or(glb))
}

/// For the build: what [`finished`] makes of a car with layers.
pub struct Painted {
    /// With a finished picture in place of layers.
    pub car: CarFile,
    /// Those pictures, by the names the car has for them.
    pub pictures: Vec<(String, Vec<u8>)>,
    /// With its paint laid out for them.
    pub model: Vec<u8>,
    pub warnings: Problems,
}

/// `None` for a car that has every colour in its pictures already.
pub fn finished(id: &str, glb: &[u8], car: &CarFile, folder: &Path) -> std::result::Result<Option<Painted>, Problems> {
    let mut finished = !has_layers(car);
    for colour in &car.colours {
        finished = finished && shows_colour(glb, car, colour)? != Some(false);
    }
    if finished {
        return Ok(None);
    }
    let size = texture_size(folder)?;
    let own = has_pictures(glb, car)?;
    let paint = Paint { own, flat: flat(glb, car, own)? };
    let mut done = car.clone();
    let (mut pictures, mut warnings) = (Vec::new(), Vec::new());
    for (n, colour) in done.colours.iter_mut().enumerate().filter(|(_, colour)| own || !colour.layers.is_empty()) {
        let baked = paint.bake(folder, id, car, n, colour, None, size).map_err(|found| prefix(n, found))?;
        warnings.extend(baked.unseen.iter().map(|layer| not_seen(&cars::car_file(id), &layers_of(n), layer - 1)));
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
    Ok(Some(Painted { car: done, pictures, model: paint.flat.model, warnings }))
}

/// Said of a car that an older Studio copied from the game, when it cannot be mended here (`cars::mark_copies`).
pub fn copy_problem(id: &str, glb: &[u8], car: &CarFile) -> std::result::Result<Option<Problem>, Problems> {
    let text = "The windows and lamps of this car are closed with paint: an older Studio did that when Paint was opened. Copy the car from the game again to have them back.";
    let of = |code, text| Some(Problem::new(code, text).at(cars::model_file(id)).warning());
    if lost_holes(glb, car)? {
        return Ok(of("W_PAINT_HOLES", text));
    }
    let text = "An older Studio copied this car from the game, and the model does not say which colour its pictures show: a new colour may not be seen on it. Open the mod where GT Beyond is installed, or copy the car from the game again.";
    Ok(if matches!(paint_of(glb, car)?, carpaint::Paint::OldCopy { .. }) { of("W_PAINT_OLD_COPY", text) } else { None })
}

/// The paint of one of the mod's cars, ready to be painted.
struct Paint {
    /// It has pictures of its own. They keep the layout of the model in the project, so the painted picture gets another
    /// one, and `flat.model` is what wears it.
    own: bool,
    flat: Flat,
}

impl Paint {
    /// The picture of the colour at `at`, which `colour` is or may become: its layers over the pictures it has, or over the
    /// colour alone, if a copy of a game's car has it in another one than the game.
    fn bake(&self, project: &Path, id: &str, car: &CarFile, at: usize, colour: &Colour, layers: Option<&[Value]>, size: u32) -> std::result::Result<BakeResult, Problems> {
        let mut design = design(colour, layers)?;
        if !self.own || shows_colour(&self.flat.model, car, colour)? == Some(false) {
            return Ok(carpaint::bake_image(&self.flat.marked.0, &design, project, size)?);
        }
        design.over_original = true;
        let read = |name: &str| files::read_if(project, &format!("cars/{id}/{name}")).ok().flatten();
        Ok(carpaint::bake_image(&dressed(&self.flat, car, at, &read)?.0, &design, project, size)?)
    }
}

/// The last car that was painted: the view asks for it with every move of a layer.
#[derive(Default)]
struct Kept(Option<(String, Paint)>);

/// Lends the paint of a car of the mod to `work`.
fn with_paint<R>(studio: &Studio, project: &Path, id: &str, car: &CarFile, work: impl FnOnce(&Paint) -> std::result::Result<R, Problems>) -> std::result::Result<R, Problems> {
    let glb = files::read(project, &cars::model_file(id))?;
    let mut key = gtcore::sha256_hex(&glb);
    let named: Vec<bool> = car.colours.iter().map(|colour| colour.design.is_empty()).collect();
    key += &json!([car.fit, car.materials, named]).to_string();
    studio.keep(|kept: &mut Kept| {
        if kept.0.as_ref().is_none_or(|(held, _)| *held != key) {
            kept.0 = None;
            cars::check_model(&glb)?;
            let own = has_pictures(&glb, car)?;
            let flat = if own { flat(&glb, car, true)? } else { Flat { marked: marked(&glb, car)?, model: Vec::new() } };
            kept.0 = Some((key, Paint { own, flat }));
        }
        work(&kept.0.as_ref().expect("just made").1)
    })
}

fn layers_of(colour: usize) -> Vec<Key> {
    vec![name_key("colours"), Key::Place(colour), name_key("layers")]
}

fn not_seen(file: &str, list: &[Key], layer: usize) -> Problem {
    let key = dotted(&[list, &[Key::Place(layer)]].concat());
    let text = format!("Nobody sees the layer {} of the design: it lies beside the car, or on glass. Move it onto the paint.", layer + 1);
    Problem::new("W_PAINT_UNSEEN", text).at(file).key(key).warning()
}

/// What a command wants to see before it is saved.
#[derive(Default)]
struct Trial {
    layers: Option<Vec<Value>>,
    paint: Option<String>,
    metallic: Option<f64>,
    pearl: Option<f64>,
}

/// The design of `place` as a picture for the view.
fn bake(studio: &Studio, project: &Path, place: &Place, trial: &Trial, size: u32) -> std::result::Result<BakeResult, Problems> {
    match place {
        Place::Colour(car, index) => {
            let (_, data) = cars::read_car(project, car)?;
            let mut colour = colour_of(&data, *index)?.clone();
            colour.colour = trial.paint.clone().unwrap_or(colour.colour);
            colour.metallic = trial.metallic.map_or(colour.metallic, |value| value as f32);
            colour.pearl = trial.pearl.map_or(colour.pearl, |value| value as f32);
            with_paint(studio, project, car, &data, |paint| {
                let baked = paint.bake(project, car, &data, *index, &colour, trial.layers.as_deref(), size);
                baked.map_err(|found| prefix(*index, found).into_iter().map(|problem| problem.at(cars::car_file(car))).collect())
            })
        }
        Place::Livery(livery) => {
            let (_, held) = liveries::read(project, livery)?;
            let layers = match &trial.layers {
                Some(layers) => layers.clone(),
                None => held.layers.iter().map(|layer| json!(layer)).collect(),
            };
            let over_original = held.over_original && trial.paint.is_none();
            let colour = trial.paint.clone().unwrap_or_else(|| held.base.clone());
            let base = Colour { name: String::new(), colour, metallic: 0.0, pearl_colour: None, pearl: 0.0, design: Default::default(), layers: Vec::new() };
            let place = |found: Problems| found.into_iter().map(|mut problem| {
                problem.key = problem.key.map(|key| key.replacen("layers.", "layer.", 1));
                problem.at(liveries::file_of(livery))
            }).collect::<Problems>();
            let mut design = PaintDesign { over_original, ..design(&base, Some(&layers)).map_err(place)? };
            liveries::with_car(studio, &held, |car| {
                // What the author of a mod's car painted lets his colour through.
                if let Some(own) = car.own_colour.as_ref().filter(|_| over_original) {
                    design.layers[0] = Layer::base(own.as_str());
                }
                carpaint::bake_image(&car.marked.0, &design, project, size).map_err(place)
            })
        }
    }
}

/// The layers of a livery that nobody sees.
pub(super) fn unseen(studio: &Studio, livery: &str) -> std::result::Result<Problems, Problems> {
    let place = Place::Livery(livery.into());
    Ok(told(&place, &bake(studio, &studio.project()?, &place, &Trial::default(), CHECK)?))
}

fn told(place: &Place, baked: &BakeResult) -> Problems {
    let (file, list) = match place {
        Place::Colour(car, colour) => (cars::car_file(car), layers_of(*colour)),
        Place::Livery(livery) => (liveries::file_of(livery), vec![name_key("layer")]),
    };
    baked.unseen.iter().map(|layer| not_seen(&file, &list, layer - 1)).collect()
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

/// Whose layers a command is about.
#[derive(Clone)]
enum Place {
    /// The colour at a place of the row of a car of the mod.
    Colour(String, usize),
    Livery(String),
}

impl Place {
    fn of(car: Option<String>, colour: Option<usize>, livery: Option<String>) -> std::result::Result<Place, Problem> {
        match (car, colour, livery) {
            (Some(car), Some(colour), None) => Ok(Place::Colour(car, colour)),
            (None, None, Some(livery)) => Ok(Place::Livery(livery)),
            _ => Err(Problem::new(E_USAGE, "Name a `car` and its `colour`, or a `livery`.")),
        }
    }
}

/// The layers of a colour or of a livery, and the file they are in.
struct Design {
    project: PathBuf,
    place: Place,
    /// What the history calls it.
    about: String,
    file: String,
    text: String,
    /// Where the list of layers is in `text`.
    list: Vec<Key>,
    layers: Vec<Layer>,
}

impl Design {
    fn of(studio: &Studio, car: Option<String>, colour: Option<usize>, livery: Option<String>) -> std::result::Result<Design, Problems> {
        let project = studio.project()?;
        let place = Place::of(car, colour, livery)?;
        Ok(match &place {
            Place::Colour(car, colour) => {
                let (text, data) = cars::read_car(&project, car)?;
                let held = colour_of(&data, *colour)?;
                let layers = held.layers.iter().map(|layer| serde_json::from_value(Value::Object(layer.clone())));
                let layers = layers.collect::<std::result::Result<_, _>>().map_err(|e| Problem::new(E_VALUE, format!("A layer is not valid: {e}")).at(cars::car_file(car)))?;
                Design { about: car.clone(), file: cars::car_file(car), text, list: layers_of(*colour), layers, project, place }
            }
            Place::Livery(livery) => {
                let (text, held) = liveries::read(&project, livery)?;
                Design { about: held.name, file: liveries::file_of(livery), text, list: vec![name_key("layer")], layers: held.layers, project, place }
            }
        })
    }

    fn layer(&self, at: usize) -> std::result::Result<Layer, Problem> {
        self.layers.get(at).cloned().ok_or_else(|| {
            let key = [&self.list[..], &[Key::Place(at)]].concat();
            Problem::new(E_VALUE, format!("This design has no layer {at}.")).at(&self.file).key(dotted(&key))
        })
    }

    fn set(&mut self, layer: usize, field: &str, value: Value) -> std::result::Result<(), Problem> {
        self.layer(layer)?;
        let key = [&self.list[..], &[Key::Place(layer), name_key(field)]].concat();
        self.text = set(&self.file, &self.text, &key, &value)?;
        Ok(())
    }

    fn set_list(&mut self) -> std::result::Result<(), Problem> {
        let layers = serde_json::to_value(&self.layers).map_err(|e| Problem::io(&self.file, e))?;
        self.text = set(&self.file, &self.text, &self.list, &layers)?;
        Ok(())
    }

    fn change(mut self, studio: &Studio, what: &str, layer: usize, field: &str, value: Value) -> Answer {
        self.set(layer, field, value)?;
        self.save(studio, what)
    }

    /// One step, if the file is right with it.
    fn save(self, studio: &Studio, what: &str) -> Answer {
        let wrong: Problems = studio.check_file(&self.file, &self.text).into_iter().filter(Problem::is_error).collect();
        if !wrong.is_empty() {
            return Err(wrong);
        }
        studio.commit(what, &self.about, vec![Change::put(self.file, self.text)])
    }

    /// Saves, and says when the layer at `layer` lies where nobody sees it.
    fn placed(self, studio: &Studio, what: &str, layer: usize) -> Answer {
        let (project, place, file, list) = (self.project.clone(), self.place.clone(), self.file.clone(), self.list.clone());
        let mut done = self.save(studio, what)?;
        // Without a model or a game nobody can tell.
        let baked = bake(studio, &project, &place, &Trial::default(), CHECK);
        if baked.is_ok_and(|baked| baked.unseen.contains(&(layer + 1))) {
            done["problems"] = json!([not_seen(&file, &list, layer)]);
        }
        Ok(done)
    }

    /// Adds `layer`; what it does not say is made for its kind and the car.
    fn add(mut self, studio: &Studio, mut layer: Layer) -> Answer {
        // The paint itself is the first layer of a car's design and not in its file.
        let most = if matches!(self.place, Place::Livery(_)) { MAX_LAYERS } else { MAX_LAYERS - 1 };
        if self.layers.len() >= most {
            return Err(Problem::new(E_VALUE, format!("A design has at most {most} layers.")).at(&self.file).key(dotted(&self.list)).into());
        }
        let file = layer.file.clone().unwrap_or_default();
        let size = match layer.kind {
            LayerKind::Base => return Err(Problem::new(E_VALUE, "Use picture, stripes, text or shape for a layer.").key("kind").into()),
            LayerKind::Picture => {
                if matches!(self.place, Place::Livery(_)) {
                    self.check_picture(&file)?;
                }
                picture_size(&self.project, &file)
            }
            LayerKind::Text => {
                let text = layer.text.as_deref().unwrap_or_default();
                drawable(text)?;
                [round((TEXT_HEIGHT * carpaint::text_shape(text)).min(4.0)), TEXT_HEIGHT]
            }
            LayerKind::Stripes | LayerKind::Shape => [0.5, 0.5],
        };
        if layer.kind != LayerKind::Picture {
            let usual = if layer.kind == LayerKind::Text { "#000000" } else { "#ffffff" };
            layer.colour.get_or_insert_with(|| usual.into());
        }
        layer.size.get_or_insert(size);
        let direction = *layer.direction.get_or_insert([0.0, 1.0, 0.0]);
        if layer.position.is_none() {
            let places = self.middle(studio, direction).unwrap_or_default();
            // An open car has little but glass in its middle.
            let seen: Vec<usize> = places.iter().map(|place| {
                let trial = Trial { layers: Some(vec![json!(Layer { position: Some(*place), ..layer.clone() })]), ..Trial::default() };
                bake(studio, &self.project, &self.place, &trial, CHECK).map_or(0, |baked| baked.seen[1])
            }).collect();
            let most = seen.iter().max().copied().unwrap_or(0);
            layer.position = Some(seen.iter().position(|seen| seen * 4 >= most * 3).map_or([0.0; 3], |best| places[best]));
        }
        let place = self.layers.len();
        self.layers.push(layer);
        self.set_list()?;
        if let Place::Colour(_, colour) = self.place {
            // The layers make the picture. Only a copy of a game's car knows for sure that the one it had fits its layout.
            if !self.is_copy_with_pictures() {
                self.text = set(&self.file, &self.text, &[name_key("colours"), Key::Place(colour), name_key("design")], &Value::Null)?;
            }
        }
        let mut done = self.placed(studio, "add_layer", place)?;
        done["layer"] = json!(place);
        Ok(done)
    }

    fn is_copy_with_pictures(&self) -> bool {
        let Place::Colour(car, _) = &self.place else { return false };
        let (Ok(glb), Ok((_, data))) = (files::read(&self.project, &cars::model_file(car)), cars::read_car(&self.project, car)) else { return false };
        paint_of(&glb, &data).is_ok_and(|paint| matches!(paint, carpaint::Paint::Game | carpaint::Paint::OldCopy { pictures: true }))
    }

    /// The launcher looks for the pictures of a livery beside it.
    fn check_picture(&self, file: &str) -> std::result::Result<(), Problem> {
        let bytes = if file.starts_with(gtcore::livery::FOLDER) { files::read_if(&self.project, file).ok().flatten() } else { None };
        let why = match bytes.as_deref().map(gtcore::picture::check_sticker) {
            Some(Ok(())) => return Ok(()),
            Some(Err(why)) => why,
            None => "it is no picture in the folder liveries".into(),
        };
        Err(Problem::new("E_PAINT_PATH", format!("\"{file}\" cannot be on a livery: {why}. Bring the picture in with `add_livery_picture`.")).key("file"))
    }

    /// Where the paint is in the middle of the side that `direction` looks to, and further to the front and the back; `None`
    /// without a model.
    fn middle(&self, studio: &Studio, direction: [f64; 3]) -> Option<Vec<[f64; 3]>> {
        let length = direction.iter().map(|v| v * v).sum::<f64>().sqrt();
        let out = direction.map(|v| (v / length) as f32);
        let point = |glb: &[u8]| -> Option<Vec<[f64; 3]>> {
            let ray = |z: f32| Ray { origin: [out[0] * 20.0, 0.6 + out[1] * 20.0, z + out[2] * 20.0], direction: out.map(|v| -v) };
            [0.0, 1.2, -1.2].into_iter().map(|z| Some(pick(glb, ray(z)).ok()??.point.map(|v| round(v.into())))).filter(Option::is_some).collect()
        };
        match &self.place {
            Place::Colour(car, _) => point(&marked(&cars::read_model(&self.project, car).ok()?, &CarFile::parse(&self.file, &self.text).ok()?).ok()?.0),
            Place::Livery(livery) => {
                let (_, held) = liveries::read(&self.project, livery).ok()?;
                let found = liveries::with_car(studio, &held, |car| Ok(json!(point(&car.marked.0)))).ok()?;
                serde_json::from_value(found).ok()
            }
        }
    }
}

/// Tenths of a millimetre.
fn round(metres: f64) -> f64 {
    (metres * 1e4).round() / 1e4
}

/// Refuses a text with letters that would be empty boxes on the car.
fn drawable(text: &str) -> std::result::Result<(), Problem> {
    match carpaint::cannot_draw(text) {
        Some(letter) => Err(Problem::new("E_PAINT_LETTER", format!("Texts on cars have no picture of \"{letter}\". Use another letter, or put the text on as a picture.")).key("text")),
        None => Ok(()),
    }
}

fn colour_of(car: &CarFile, colour: usize) -> std::result::Result<&Colour, Problem> {
    car.colours.get(colour).ok_or_else(|| Problem::new(E_VALUE, format!("The car has no colour {colour}.")).key("colour"))
}

fn prepare(studio: &Studio, car: &str) -> Answer {
    let project = studio.project()?;
    let (_, data) = cars::read_car(&project, car)?;
    let glb = cars::read_model(&project, car)?;
    let Some(flat) = laid_out(&glb, &data)? else {
        return Ok(json!({ "prepared": false, "picture": covering(&glb, &data)? }));
    };
    let mut changes = vec![Change::put(cars::model_file(car), flat)];
    changes.extend(cars::simpler(&project, car)?.into_iter().map(Change::remove));
    let mut done = studio.commit("prepare_paint", car, changes)?;
    done["prepared"] = json!(true);
    Ok(done)
}

/// Whether the picture of an author's own model covers the colours; null when it has none that could.
fn covering(glb: &[u8], car: &CarFile) -> std::result::Result<Option<bool>, Problems> {
    Ok(match paint_of(glb, car)? {
        carpaint::Paint::Picture { covers } => Some(covers),
        _ => None,
    })
}

fn preview(studio: &Studio, place: &Place, trial: &Trial, size: Option<u32>) -> Answer {
    let size = size.unwrap_or(PREVIEW).clamp(64, PREVIEW);
    let done = bake(studio, &studio.project()?, place, trial, size)?;
    // In a small picture a small layer can lie between the dots.
    let problems = if size < CHECK { Vec::new() } else { told(place, &done) };
    Ok(json!({
        "data": base64::engine::general_purpose::STANDARD.encode(&done.png),
        "unwrapped": done.unwrapped,
        "uv_set": done.uv_set,
        "note": done.note,
        "problems": problems,
    }))
}

/// The model for the view, if it is another one than that of the project.
fn show(studio: &Studio, car: &str) -> Answer {
    let project = studio.project()?;
    let (_, data) = cars::read_car(&project, car)?;
    let glb = cars::read_model(&project, car)?;
    let (problems, picture) = (copy_problem(car, &glb, &data)?.into_iter().collect::<Problems>(), covering(&glb, &data)?);
    with_paint(studio, &project, car, &data, |paint| {
        let model = paint.own.then(|| base64::engine::general_purpose::STANDARD.encode(&paint.flat.model));
        Ok(json!({ "model": model, "picture": picture, "problems": problems }))
    })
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
