//! Liveries: cars of the game, or of mods that are installed in it, painted. The mod holds the layers alone (`gtcore::livery`); the view gets the car from the
//! game installed here, and the launcher of each player paints it on his own. The layers' commands are in `paint`.

use std::path::{Component, Path, PathBuf};

use base64::Engine;
use carpaint::car::{CarFile, Finish};
use carpaint::{Built, Layouts, Marked, ModCar, Shown, Source};
use carread::{CarFiles, Game};
use gtcore::livery::{self, Gathered, Livery, E_LIVERY_MODEL, FOLDER, SCHEMA};
use gtcore::mod_cars::{self, Body};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use studio_core::set::{set, Key};
use studio_core::{files, project, Change, Problem, E_MISSING, E_VALUE};
use studio_media::{Fit, Limits, PictureOptions, Readers};

use super::cars::{camera, picture_of, Side};
use super::media;
use crate::build::Stage;
use crate::{game, value, Answer, Studio};

type Problems = Vec<Problem>;

const E_CAR_CHANGED: &str = "E_CAR_CHANGED";

/// The largest side of a picture that the launcher takes.
const PICTURE_SIDE: u32 = 2048;

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// The cars that a livery can be made for: id, name, maker, year. Those of the mods installed in the player's GT Beyond
    /// come first, with `<mod id>:<car id>` as their id and the mod's name as `maker`.
    ListPaintableCars,
    /// Add a livery for a car of the game or of an installed mod, which the project needs from then on (`depends` in
    /// `mod.toml`). The mod gets a file with its layers and never the car itself; the game sells it
    /// as a car of its own beside the original. Layers come with `add_layer` and its field `livery`, other values of
    /// `liveries/<livery>.toml` with `set`.
    AddLivery {
        /// Id of the car, as in `list_paintable_cars`.
        car: String,
        /// What players read behind the name of the car.
        name: String,
        /// One colour for all of its paint, as #rrggbb; the game's own paint and stickers if absent.
        #[serde(default)]
        paint: Option<String>,
    },
    /// Give a livery one colour under its layers, or the game's own paint and stickers again.
    PaintLivery {
        /// Id of the livery: the name of its file.
        livery: String,
        /// As #rrggbb; the game's own paint if absent.
        #[serde(default)]
        paint: Option<String>,
    },
    /// Say that a livery fits its car as another mod has it now, after that mod changed the car (`changed` of
    /// `show_livery`).
    AcceptLiveryCar {
        livery: String,
        /// The car that was looked at: `car_sha256` of `show_livery`.
        car_sha256: String,
    },
    /// Take a livery out of the mod. Pictures it used stay for others. The mod goes on needing the mod whose car it was for:
    /// `still_needs` says so when no other livery is for a car of it. Your scripts may use it; else take it out of `depends`
    /// in `mod.toml` with `set`, `others` is what is left.
    RemoveLivery { livery: String },
    /// Bring a picture of this PC into the mod for `add_layer` with `livery`: a PNG in `liveries/`, made small enough for
    /// the launcher.
    AddLiveryPicture {
        /// A .png, .jpg or .svg file.
        source: PathBuf,
    },
    /// A picture of the car as the launcher will paint it for a player, to look at a livery without the window. Takes some
    /// seconds.
    RenderLivery {
        livery: String,
        /// Where from; three quarters from the front if absent.
        from: Option<Side>,
        /// The simpler model that the game has in races; an open car has a closed roof there.
        #[serde(default)]
        race: bool,
        /// A .png file to write it to, outside of the project: it shows a car of the game.
        out: Option<PathBuf>,
    },
    /// For the window's view: the car's model in base64, megabytes of it, and what its materials are. `render_livery` gives a
    /// picture.
    ShowLivery { livery: String },
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::ListPaintableCars => {
            let game = game::find(&studio.settings())?;
            let mut cars = game.cars()?;
            let there = carread::list_cars(&game.data).map_err(said)?;
            cars.retain(|car| there.iter().any(|one| one.id == car.id));
            let own = studio.project().ok().and_then(|project| Some(gtcore::Manifest::load(project).ok()?.id));
            let mut all = of_mods(&game, own.as_deref());
            all.append(&mut cars);
            value(all)
        }
        Do::AddLivery { car, name, paint } => add(studio, &car, &name, paint),
        Do::PaintLivery { livery, paint } => {
            let (text, held) = read(&studio.project()?, &livery)?;
            let file = file_of(&livery);
            let (base, own) = match paint {
                Some(paint) => (paint, json!(false)),
                // Lists of the game show it beside the car's name.
                None => (own_colour(&source_of(studio, &held.car)?)?, Value::Null),
            };
            let one_colour = own == json!(false);
            let text = set(&file, &text, &[Key::Name("base".into())], &json!(base))?;
            let text = set(&file, &text, &[Key::Name("over_original".into())], &own)?;
            let mut done = save(studio, "paint_livery", &held.name, &file, text)?;
            if one_colour {
                // Without a game nobody can tell.
                done["over_one_colour"] = with_car(studio, &held, |car| Ok(json!(car.over_one_colour))).unwrap_or_default();
            }
            Ok(done)
        }
        Do::AcceptLiveryCar { livery, car_sha256 } => {
            let (text, held) = read(&studio.project()?, &livery)?;
            let sha256 = source_of(studio, &held.car)?.sha256();
            if sha256 != car_sha256 {
                let text = "The mod of this car changed it once more since it was shown. Look at it again.";
                return Err(Problem::new(E_CAR_CHANGED, text).at(file_of(&livery)).into());
            }
            let text = set(&file_of(&livery), &text, &[Key::Name("car_sha256".into())], &json!(sha256))?;
            save(studio, "accept_livery_car", &held.name, &file_of(&livery), text)
        }
        Do::RemoveLivery { livery } => {
            let project = studio.project()?;
            // Also one that cannot be read any more.
            files::read(&project, &file_of(&livery))?;
            let of = read(&project, &livery).ok().and_then(|(_, held)| Some(held.of_mod()?.0.to_string()));
            let mut done = studio.commit("remove_livery", &livery, vec![Change::remove(file_of(&livery))])?;
            if let Some(needs) = of.and_then(|of| still_needs(studio, &project, &of)) {
                done["still_needs"] = needs;
            }
            Ok(done)
        }
        Do::AddLiveryPicture { source } => {
            let (name, bytes) = media::source(&source)?;
            let options = PictureOptions { width: PICTURE_SIDE, height: PICTURE_SIDE, replacement: false, fit: Fit::Within };
            let made = media::readers().picture(&bytes, &options, Limits::default()).map_err(|e| Problem::new(&e.code, e.message))?;
            gtcore::picture::check_sticker(&made.png).map_err(|why| Problem::new("E_PICTURE_SIZE", format!("The picture cannot be used: {why}. Make it smaller first.")))?;
            let taken = files::list(&studio.project()?)?.iter().filter_map(|entry| Some(entry.file.strip_prefix(FOLDER)?.strip_suffix(".png")?.to_ascii_lowercase())).collect();
            let file = format!("{FOLDER}{}.png", media::free_name(&name, true, &taken));
            let mut done = studio.commit("add_livery_picture", &file, vec![Change::put(file.as_str(), made.png)])?;
            done["file"] = json!(file);
            Ok(done)
        }
        Do::RenderLivery { livery, from, race, out } => {
            let project = studio.project()?;
            if out.as_ref().is_some_and(|out| lies_in(&project, out)) {
                let text = "This picture shows a car of the game, and a mod must not hold one. Write it to a folder outside of the project.";
                return Err(Problem::new(E_VALUE, text).key("out").into());
            }
            let (_, held) = read(&project, &livery)?;
            let painted = carpaint::paint_livery(made_on(studio, &held)?, &held, &project, &Layouts::by_this_program(), &gtcore::job::Job::default())?;
            // A car of a mod may have one model for both.
            let (model, paints) = match painted.race_model.filter(|_| race) {
                Some(model) => (model, painted.race_paints),
                None => (painted.model, painted.paints),
            };
            let paints = paints.into_iter().map(|(end, bytes)| (format!("car{end}"), bytes));
            let built = Built { files: std::iter::once(("car.gtcar".into(), model)).chain(paints).collect(), warnings: Vec::new() };
            let png = picture_of(&Shown::read(&built)?.glb(0)?, camera(from.unwrap_or(Side::ThreeQuarterFront)), None)?;
            if let Some(out) = &out {
                files::write_atomic(out, &png)?;
            }
            let unseen = super::paint::unseen(studio, &livery)?;
            Ok(json!({ "picture": out, "data": base64::engine::general_purpose::STANDARD.encode(&png), "problems": unseen }))
        }
        Do::ShowLivery { livery } => {
            let (_, held) = read(&studio.project()?, &livery)?;
            if held.of_mod().is_some() {
                // The mod may have been updated since.
                studio.keep(|held: &mut Option<Painted>| *held = None);
            }
            with_car(studio, &held, |car| Ok(json!({ "model": base64::engine::general_purpose::STANDARD.encode(&car.model), "car": car.car, "over_one_colour": car.over_one_colour, "car_sha256": car.sha256, "changed": car.sha256 != held.car_sha256 })))
        }
    }
}

/// The mod `of` that the project needs without a livery for a car of it, if so.
fn still_needs(studio: &Studio, project: &Path, of: &str) -> Option<Value> {
    let depends = gtcore::Manifest::parse_str(&files::read_text(project, "mod.toml").ok()?).ok()?.depends;
    let all = files::list(project).ok()?;
    // One that cannot be read may be for it.
    let used = all.iter().filter_map(|entry| entry.file.strip_prefix(FOLDER)?.strip_suffix(".toml")).any(|id| {
        read(project, id).map_or(true, |(_, held)| held.of_mod().is_some_and(|(other, _)| other == of))
    });
    if used || !depends.iter().any(|id| id == of) {
        return None;
    }
    let name = game::find(&studio.settings()).ok().and_then(|game| Some(game.mods().get(of, None)?.name.clone()));
    let others: Vec<&String> = depends.iter().filter(|id| *id != of).collect();
    Some(json!({ "mod": of, "name": name.unwrap_or_else(|| of.to_string()), "others": others }))
}

/// Whether the file `out` would be one of the project, however its name leads there.
fn lies_in(project: &Path, out: &Path) -> bool {
    match (whole(project), whole(out)) {
        (Ok(project), Ok(out)) => out.starts_with(project),
        _ => true,
    }
}

/// Where `path` leads, also when some of it is still to be made: folders that miss are made on writing, and `..` after one
/// leads back out of it.
fn whole(path: &Path) -> std::io::Result<PathBuf> {
    let mut at = PathBuf::new();
    for part in std::path::absolute(path)?.components() {
        if part == Component::ParentDir {
            at.pop();
        } else {
            at.push(part);
        }
        at = at.canonicalize().unwrap_or(at);
    }
    Ok(at)
}

pub(super) fn file_of(livery: &str) -> String {
    format!("{FOLDER}{livery}.toml")
}

/// The text of a livery and what it says.
pub(super) fn read(project: &Path, livery: &str) -> Result<(String, Livery), Problems> {
    let file = file_of(livery);
    if files::read_if(project, &file)?.is_none() {
        return Err(Problem::new(E_MISSING, format!("There is no livery {livery} in this project.")).into());
    }
    let text = files::read_text(project, &file)?;
    let held = project::livery(&file, &text)?;
    Ok((text, held))
}

fn save(studio: &Studio, what: &str, about: &str, file: &str, text: String) -> Answer {
    project::livery(file, &text)?;
    studio.commit(what, about, vec![Change::put(file, text)])
}

fn said(e: carread::Error) -> Problem {
    Problem::new(&e.code, e.message)
}

/// The cars of the installed mods but `own`: a mod may not need itself.
fn of_mods(game: &game::Game, own: Option<&str>) -> Vec<studio_data::GameCar> {
    let mods = game.mods();
    let newest = mods.mods.values().filter_map(|versions| versions.last()).filter(|one| own != Some(&one.id));
    let mut cars: Vec<_> = newest.flat_map(|one| {
        // Another livery's car is painted already.
        let cars = mod_cars::cars_of(one).into_iter().filter(|car| car.body != Body::Painted);
        cars.map(|car| studio_data::GameCar {
            id: format!("{}:{}", one.id, car.id),
            name: car.name,
            maker: one.name.clone(),
            maker_id: one.id.clone(),
            year: 0,
            price: 0,
            power: 0,
            weight: 0,
            drive: String::new(),
            colours: 0,
            wheelbase: 0,
            track: [0, 0],
        })
    }).collect();
    cars.sort_by(|a, b| (&a.maker, &a.name).cmp(&(&b.maker, &b.name)));
    cars
}

/// The files of a car of the game.
pub(super) fn files_of(studio: &Studio, car: &str) -> Result<CarFiles, Problem> {
    let game = game::find(&studio.settings())?;
    Game::open(&game.data).and_then(|mut game| game.car_files(car)).map_err(said)
}

/// The files of `car`, one of the game or of an installed mod.
fn source_of(studio: &Studio, car: &str) -> Result<Source, Problem> {
    let game = game::find(&studio.settings())?;
    let mods = game.mods();
    let folder = |id: &str| mods.get(id, None).map(|one| PathBuf::from(&one.root));
    if let Some((of, _)) = mod_cars::of_mod(car).filter(|(of, _)| folder(of).is_none()) {
        return Err(game::missing(of));
    }
    let mut of_game = |car: &str| files_of(studio, car).map_err(|e| gtcore::CoreError::new(&e.code, e.message));
    carpaint::find(car, &folder, &mut of_game).map_err(Problem::from)
}

/// The car's files. Those of the game are the ones the livery was made on; that of a mod is as the mod has it now.
fn made_on(studio: &Studio, livery: &Livery) -> Result<Source, Problem> {
    let source = source_of(studio, &livery.car).map_err(|problem| problem.at(file_of(&livery.id)))?;
    match &source {
        Source::Game(files) if livery.of_mod().is_none() && files.sha256() != livery.car_sha256 => {
            let text = format!("This livery was made on another version of {} than the one in your game.", files.car.name);
            Err(Problem::new(carpaint::made::E_LIVERY_OTHER_CAR, text).at(file_of(&livery.id)))
        }
        _ => Ok(source),
    }
}

fn own_colour(source: &Source) -> Result<String, Problem> {
    match source {
        Source::Game(files) => Ok(files.car.colours.first().map_or_else(|| "#ffffff".into(), |colour| colour.colour.clone())),
        Source::Mod(car) => Ok(car.colour()?),
    }
}

fn add(studio: &Studio, car: &str, name: &str, paint: Option<String>) -> Answer {
    let project = studio.project()?;
    let all = files::list(&project)?;
    if project::cars(&project, &all).iter().any(|car| car.model.is_some()) {
        let text = "This mod has a car model of its own. A mod with liveries holds none: make the livery in a mod of its own.";
        return Err(Problem::new(E_LIVERY_MODEL, text).into());
    }
    let read = source_of(studio, car)?;
    let livery = Livery {
        id: free_id(name, car, &all),
        schema: SCHEMA.into(),
        name: name.trim().into(),
        car: car.into(),
        car_sha256: read.sha256(),
        over_original: paint.is_none(),
        base: paint.map_or_else(|| own_colour(&read), Ok)?,
        layers: Vec::new(),
    };
    let file = file_of(&livery.id);
    let text = livery.render();
    project::livery(&file, &text)?;
    // Says at once when the car has no paint that can be told from the rest.
    let over_one_colour = with_car(studio, &livery, |car| Ok(json!(car.over_one_colour)))?;
    let mut changes = vec![Change::put(file, text)];
    if let Some((of, _)) = livery.of_mod() {
        let manifest = files::read_text(&project, "mod.toml")?;
        let mut depends = gtcore::Manifest::parse_str(&manifest).map_err(Problem::from)?.depends;
        if !depends.iter().any(|id| id == of) {
            depends.push(of.into());
            changes.push(Change::put("mod.toml", set("mod.toml", &manifest, &[Key::Name("depends".into())], &json!(depends))?));
        }
    }
    let mut done = studio.commit("add_livery", &livery.name, changes)?;
    done["livery"] = json!(livery.id);
    if !livery.over_original {
        done["over_one_colour"] = over_one_colour;
    }
    Ok(done)
}

/// A name for the file, made of the livery's: saves know the car by it, so it stays when the name changes. It says which
/// car it is for too: the name of a livery that was removed does not come back for another car.
fn free_id(name: &str, car: &str, all: &[files::FileEntry]) -> String {
    let plain: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let mut id = plain.split('_').filter(|word| !word.is_empty()).collect::<Vec<_>>().join("_");
    id.truncate(20);
    let id = if id.is_empty() { "livery" } else { id.trim_end_matches('_') };
    let id = format!("{id}_{:.6}", gtcore::sha256_hex(car.as_bytes()));
    let free = |id: &String| !all.iter().any(|entry| entry.file.eq_ignore_ascii_case(&file_of(id)));
    std::iter::once(id.clone()).chain((2..).map(|n| format!("{id}_{n}"))).find(free).expect("a number is free")
}

/// A car as the painter takes it. The last one is kept: the view asks for it with every move of a layer.
pub(super) struct Painted {
    key: String,
    car: CarFile,
    /// With its paint laid out as the painted picture has it.
    model: Vec<u8>,
    pub marked: Marked,
    over_one_colour: Option<OverOneColour>,
    /// Of a mod's car: the colour under what its author painted.
    pub own_colour: Option<String>,
    /// Of its model. A mod may have changed it since the livery was made.
    sha256: String,
}

/// The cars whose numbers or sponsors stay under one colour. Seen by eye on every car the game sells in several colours: its
/// mark for race cars is also on cars without any.
#[rustfmt::skip]
const STICKERS: [&str; 15] = [
    "amuse_s2000_circuit_04", "beetle_cup_00", "camaro_race_00", "clio_sport_race_00", "f2007_07", "formula_gran_turismo_04",
    "fto_lm_race_00", "impreza_lm_race_00", "integra_r_lm_01", "lupo_cup_00", "lupo_gti_cup_03", "lutecia_sport_race_00",
    "mm_r_tmv_01", "rx7_lm_race_00", "s2000_lm_race_00",
];

/// What an author does not expect when he gives the car one colour of his own.
#[derive(Serialize)]
struct OverOneColour {
    what: &'static str,
    message: &'static str,
}

impl OverOneColour {
    fn of(car: &str, colours: usize, primed: bool) -> Option<OverOneColour> {
        if colours == 1 {
            return Some(OverOneColour { what: "trim", message: "The game sells this car in one colour, so trim may be painted too." });
        }
        let stay = primed && STICKERS.contains(&car);
        stay.then_some(OverOneColour { what: "stickers", message: "Numbers and sponsors of the game stay. Cover them with your own layers." })
    }
}

/// Lends the car of `livery` to `work`.
pub(super) fn with_car<R>(studio: &Studio, livery: &Livery, work: impl FnOnce(&Painted) -> Result<R, Problems>) -> Result<R, Problems> {
    let key = format!("{} {}", livery.car, livery.car_sha256);
    studio.keep(|held: &mut Option<Painted>| {
        if held.as_ref().is_none_or(|car| car.key != key) {
            *held = None;
            let read = match made_on(studio, livery)? {
                Source::Game(files) => files,
                Source::Mod(car) => {
                    *held = Some(painted_mod(key, car)?);
                    return work(held.as_ref().expect("just made"));
                }
            };
            let sha256 = read.sha256();
            let car = studio_import::Helper::default().convert_car(read).map_err(|e| Problem::new(&e.code, e.message))?;
            let copy = carpaint::copied(&car, &car.menu, 1)?;
            if !copy.car.materials.values().any(|is| is.kind == Some(Finish::Paint)) {
                let text = format!("The paint of {} cannot be told from its glass and stickers. Choose another car.", car.car.name);
                return Err(Problem::new("E_LIVERY_NO_PAINT", text).into());
            }
            // Laid out as over the game's paint, so that one model serves both ways of painting.
            let flat = carpaint::flat(&copy.glb, &copy.car, true)?;
            let over_one_colour = OverOneColour::of(&livery.car, car.car.colours.len(), carpaint::has_primers(&copy.glb)?);
            *held = Some(Painted { key, over_one_colour, car: copy.car, model: flat.model, marked: flat.marked, own_colour: None, sha256 });
        }
        work(held.as_ref().expect("just made"))
    })
}

fn painted_mod(key: String, car: ModCar) -> Result<Painted, Problems> {
    let view = car.view(&Layouts::by_this_program(), &gtcore::job::Job::default())?;
    let over_one_colour = view.pictures.then_some(OverOneColour { what: "pictures", message: "The author's own pictures on the paint go under this colour." });
    Ok(Painted { key, car: view.car, model: view.model, marked: view.marked, over_one_colour, own_colour: Some(view.colour), sha256: Source::Mod(car).sha256() })
}

/// The finished mod asks for a GT Beyond that paints, and what a livery names has to be there.
pub fn build(_: &Studio, project: &Path, stage: &mut Stage) -> Result<(), Problems> {
    let mut found = Gathered::default();
    for entry in files::list(project)?.iter().filter(|entry| entry.file.starts_with(FOLDER)) {
        found.add_file(&entry.file, &files::read(project, &entry.file)?);
    }
    let manifest = gtcore::Manifest::parse_str(&files::read_text(project, "mod.toml")?).map_err(Problem::from)?;
    let mut wrong = Vec::new();
    let (liveries, problems) = found.finish(&manifest);
    for (file, error) in problems {
        if file == "mod.toml" {
            stage.needs(if liveries.iter().any(|one| one.of_mod().is_some()) { mod_cars::SINCE } else { livery::SINCE });
        } else {
            wrong.push(project::livery_problem(&file, error));
        }
    }
    if wrong.is_empty() { Ok(()) } else { Err(wrong) }
}
