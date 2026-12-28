//! Championships: a cup of rounds, opponents, prizes and entry rules, kept in `championships/<id>.toml`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use studio_champ::{
    CarInfo, ChampionshipData, Course, Entry, Lists, Opponent, Prize, Repeat, Round, Severity, check_all, courses as all_courses,
    permissions, render, to_script,
};
use studio_core::{files, Change, Problem, E_EXISTS, E_MISSING, E_VALUE};

use crate::build::Stage;
use crate::{game, value, Answer, Studio};

const DIR: &str = "championships";
const NO_GAME_CARS: &str = "The car list of GT Beyond could not be read. Check that your game is installed and built.";

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// The championships of the mod, with their values and everything wrong with them.
    ChampionshipList,
    /// The game's cars, to choose one by its name, and its brands. Without a game the reason says why there is none.
    ChampionshipCars,
    /// Every course by id and name, and whether the game gives outline pictures of them.
    ChampionshipCourses,
    /// The outline picture of a course as a PNG in base64, if the game has one.
    ChampionshipCoursePicture { course: String },
    /// Add a championship.
    AddChampionship {
        /// 1 to 32 small letters, digits, _, . or -; saves and the game know the championship by it.
        id: String,
        /// As the player sees it.
        name: String,
    },
    /// Remove a championship and its rounds.
    RemoveChampionship { championship: String },
    /// Copy a championship with all its rounds, opponents, prizes and rules.
    CopyChampionship {
        championship: String,
        /// 1 to 32 small letters, digits, _, . or -; the copy's own id.
        id: String,
        /// As the player sees it.
        name: String,
    },
    /// Change the name, description, points, drivers, entry fee or repeat of a championship. A field left out stays;
    /// an empty text takes an optional one out and -1 takes the entry fee out.
    ChangeChampionship {
        championship: String,
        name: Option<String>,
        description: Option<String>,
        picture: Option<String>,
        points: Option<Vec<i64>>,
        drivers: Option<Vec<String>>,
        entry_fee: Option<i64>,
        /// "once" or "always".
        repeat: Option<String>,
    },
    /// Add a round, at the end or after another round.
    AddRound {
        championship: String,
        /// Id of the course; the first course if absent.
        course: Option<String>,
        /// Drive the course the other way round.
        reverse: Option<bool>,
        laps: Option<i64>,
        after: Option<u32>,
    },
    /// Move a round to another place in the championship.
    MoveRound { championship: String, from: u32, to: u32 },
    /// Change a round's course, direction, laps or the car the player is lent. An empty text lends no car.
    ChangeRound {
        championship: String,
        round: u32,
        course: Option<String>,
        reverse: Option<bool>,
        laps: Option<i64>,
        player_car: Option<String>,
    },
    /// Remove a round.
    RemoveRound { championship: String, round: u32 },
    /// Add an opponent to a round.
    AddOpponent {
        championship: String,
        round: u32,
        /// Id of the opponent's car.
        car: String,
        skill: Option<i64>,
        colour: Option<i64>,
        after: Option<u32>,
    },
    /// Change an opponent's car, skill or colour. -1 takes the colour choice out.
    ChangeOpponent {
        championship: String,
        round: u32,
        opponent: u32,
        car: Option<String>,
        skill: Option<i64>,
        colour: Option<i64>,
    },
    /// Remove an opponent from a round.
    RemoveOpponent { championship: String, round: u32, opponent: u32 },
    /// Add a prize for a place of the final table.
    AddPrize {
        championship: String,
        credits: Option<i64>,
        car: Option<String>,
        after: Option<u32>,
    },
    /// Change the credits and car of a prize. -1 takes the credits out and an empty text the car.
    ChangePrize {
        championship: String,
        /// Place in the final table, from 0 for the winner.
        place: u32,
        credits: Option<i64>,
        car: Option<String>,
    },
    /// Remove a prize.
    RemovePrize { championship: String, place: u32 },
    /// Change what the entry asks for: allowed cars, allowed brands and the power limit. 0 takes the power limit out
    /// and an empty list takes an allowed list out.
    ChangeEntry {
        championship: String,
        max_power_ps: Option<i64>,
        cars: Option<Vec<String>>,
        makers: Option<Vec<String>>,
    },
}

#[derive(Serialize)]
struct EntryInfo {
    id: String,
    name: String,
    data: Option<ChampionshipData>,
    problems: Vec<Problem>,
    file: String,
}

#[derive(Serialize)]
struct MakerInfo {
    id: String,
    name: String,
}

/// The game's cars, read once for each game folder. The list is read on every change of a championship.
#[derive(Default)]
struct CarCache {
    key: Option<(PathBuf, PathBuf)>,
    cars: Option<Vec<studio_data::GameCar>>,
}

/// The game's cars and the reason there are none.
fn game_cars(studio: &Studio) -> (Option<Vec<studio_data::GameCar>>, Option<Problem>) {
    match game::find(&studio.settings()) {
        Ok(found) => {
            let key = (found.data.clone(), found.program.clone());
            let held = studio.keep(|cache: &mut CarCache| {
                if cache.key.as_ref() == Some(&key) {
                    cache.cars.clone()
                } else {
                    None
                }
            });
            if let Some(cars) = held {
                return (Some(cars), None);
            }
            match found.cars() {
                Ok(cars) => {
                    studio.keep(|cache: &mut CarCache| {
                        cache.key = Some(key);
                        cache.cars = Some(cars.clone());
                    });
                    (Some(cars), None)
                }
                Err(_) => (None, Some(Problem::new("E_DATA_GAME", NO_GAME_CARS))),
            }
        }
        Err(problem) => (None, Some(problem)),
    }
}

fn car_infos(cars: &[studio_data::GameCar]) -> Vec<CarInfo> {
    // The game has at most 31 colour rows for a car (obsidian/22 - Limits.md). studio-data keeps the cars, not the colours.
    cars.iter().map(|car| CarInfo { id: car.id.clone(), maker: car.maker_id.clone(), colours: 31 }).collect()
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

struct ListsOwned {
    cars: Option<Vec<CarInfo>>,
    courses: Vec<String>,
    pictures: Vec<String>,
}

/// The cars of this project as game-shaped rows, for the picker; driving values fall back to the car they drive like.
fn own_cars(project: &Path, game: Option<&[studio_data::GameCar]>) -> Result<Vec<studio_data::GameCar>, Vec<Problem>> {
    let all = files::list(project)?;
    let brands: BTreeMap<String, String> = studio_core::project::brands(project, &all)
        .into_iter()
        .filter_map(|entry| Some((entry.id, entry.brand?.name)))
        .collect();
    let mut cars = Vec::new();
    for entry in studio_core::project::cars(project, &all) {
        let Some(car) = entry.car else { continue };
        let like = game.and_then(|list| list.iter().find(|candidate| candidate.id == car.car.like));
        let (maker_id, maker) = match &car.car.maker {
            Some(id) => {
                let name = brands
                    .get(id)
                    .cloned()
                    .or_else(|| game.and_then(|list| list.iter().find(|candidate| &candidate.maker_id == id).map(|candidate| candidate.maker.clone())))
                    .unwrap_or_else(|| id.clone());
                (id.clone(), name)
            }
            None => like.map(|candidate| (candidate.maker_id.clone(), candidate.maker.clone())).unwrap_or_default(),
        };
        let data = car.data.as_ref();
        cars.push(studio_data::GameCar {
            id: entry.id.clone(),
            name: car.car.name.clone(),
            maker,
            maker_id,
            year: car.car.year.map(|year| year.min(i16::MAX as u16) as i16).or_else(|| like.map(|candidate| candidate.year)).unwrap_or(0),
            price: car.car.price.or_else(|| like.map(|candidate| candidate.price)).unwrap_or(0),
            power: data.and_then(|data| data.power).or_else(|| like.map(|candidate| candidate.power)).unwrap_or(0),
            weight: data.and_then(|data| data.weight).or_else(|| like.map(|candidate| candidate.weight)).unwrap_or(0),
            drive: data.and_then(|data| data.drive.clone()).or_else(|| like.map(|candidate| candidate.drive.clone())).unwrap_or_default(),
            colours: car.colours.len(),
            wheelbase: like.map(|candidate| candidate.wheelbase).unwrap_or(0),
            track: like.map(|candidate| candidate.track).unwrap_or([0, 0]),
        });
    }
    Ok(cars)
}

fn own_car_infos(project: &Path, game: Option<&[studio_data::GameCar]>) -> Result<Vec<CarInfo>, Vec<Problem>> {
    Ok(own_cars(project, game)?
        .into_iter()
        .map(|car| CarInfo { id: car.id, maker: car.maker_id, colours: car.colours.min(u32::MAX as usize) as u32 })
        .collect())
}

impl ListsOwned {
    fn borrow(&self) -> Lists<'_> {
        Lists {
            cars: self.cars.as_deref(),
            courses: &self.courses,
            pictures: Some(&self.pictures),
        }
    }
}

fn environment(studio: &Studio, project: &Path) -> Result<ListsOwned, Vec<Problem>> {
    let (game, _) = game_cars(studio);
    let own = own_car_infos(project, game.as_deref())?;
    let cars = match game.as_deref() {
        Some(game) => {
            let mut all = car_infos(game);
            all.extend(own);
            Some(all)
        }
        None if !own.is_empty() => Some(own),
        None => None,
    };
    Ok(ListsOwned {
        cars,
        courses: all_courses().into_iter().map(|course| course.id).collect(),
        pictures: pictures(project)?,
    })
}

fn from_champ(problem: studio_champ::Problem) -> Problem {
    Problem {
        code: problem.code,
        message: problem.message,
        file: problem.file,
        line: problem.line.map(|n| n as u32),
        column: problem.column.map(|n| n as u32),
        key: problem.key,
        severity: problem.severity.map(|severity| match severity {
            Severity::Warning => "warning".to_string(),
            Severity::Error => "error".to_string(),
        }),
    }
}

/// The file as the project shows it, not as an absolute path.
fn relative(project: &Path, problem: &mut Problem) {
    if let Some(file) = &problem.file {
        let cleaned = Path::new(file)
            .strip_prefix(project)
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| file.replace('\\', "/"));
        problem.file = Some(cleaned.strip_prefix('/').map(str::to_string).unwrap_or(cleaned));
    }
}

fn champ_file(id: &str) -> String {
    format!("{DIR}/{id}.toml")
}

fn check_id(id: &str) -> Result<(), Vec<Problem>> {
    let bytes = id.as_bytes();
    let ok = (1..=32).contains(&bytes.len())
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes[1..].iter().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(*byte, b'_' | b'.' | b'-'));
    if ok {
        Ok(())
    } else {
        Err(Problem::new(E_VALUE, "A championship id is 1 to 32 small letters, digits, _, . or -, and begins with a letter or digit.")
            .key("id")
            .into())
    }
}

fn parse_problems(project: &Path, id: &str, problems: Vec<studio_champ::Problem>) -> Vec<Problem> {
    let file = champ_file(id);
    problems
        .into_iter()
        .map(from_champ)
        .map(|mut problem| {
            relative(project, &mut problem);
            if problem.file.is_none() {
                problem.file = Some(file.clone());
            }
            problem
        })
        .collect()
}

/// Reads one championship from the project for a change.
fn read(studio: &Studio, id: &str) -> Result<(String, String, ChampionshipData), Vec<Problem>> {
    check_id(id)?;
    let project = studio.project()?;
    let file = champ_file(id);
    if files::read_if(&project, &file)?.is_none() {
        return Err(Problem::new(E_MISSING, format!("There is no championship {id} in this project.")).at(file).into());
    }
    let text = files::read_text(&project, &file)?;
    let mut data = studio_champ::parse(&text).map_err(|problems| parse_problems(&project, id, problems))?;
    data.id = id.to_string();
    Ok((file, text, data))
}

fn wrong(message: impl Into<String>) -> Vec<Problem> {
    vec![Problem::new(E_VALUE, message)]
}

/// Refuses a car id that is neither a car of the mod nor one of the game's cars, when the game's list is there.
fn check_car(studio: &Studio, project: &Path, id: &str) -> Result<(), Vec<Problem>> {
    let id = id.trim();
    if project.join(format!("cars/{id}/car.toml")).is_file() {
        return Ok(());
    }
    if let Some(cars) = game_cars(studio).0 {
        if cars.iter().any(|car| car.id == id) {
            return Ok(());
        }
        let names: Vec<String> = cars.iter().take(3).map(|car| format!("{} ({})", car.id, car.name)).collect();
        let examples = if names.is_empty() { String::new() } else { format!(" For example: {}.", names.join(", ")) };
        return Err(wrong(format!("There is no car called '{id}' in the game or the mod. Choose a car from the list.{examples}")));
    }
    Ok(())
}

fn index(name: &str, at: u32, len: usize) -> Result<usize, Vec<Problem>> {
    let at = at as usize;
    if at < len { Ok(at) } else { Err(wrong(format!("There is no {name} {}.", at + 1))) }
}

fn insert_at(name: &str, after: Option<u32>, len: usize) -> Result<usize, Vec<Problem>> {
    match after {
        None => Ok(len),
        Some(after) => {
            let after = after as usize;
            if after < len { Ok(after + 1) } else { Err(wrong(format!("There is no {name} {}.", after + 1))) }
        }
    }
}

fn save(studio: &Studio, what: &str, about: &str, file: String, old: &str, data: &ChampionshipData) -> Answer {
    let text = render(old, data);
    studio.commit(what, about, vec![Change::put(file, text)])
}

fn list(studio: &Studio) -> Answer {
    let project = studio.project()?;
    let all = files::list(&project)?;
    let files_found: Vec<(String, String)> = all
        .iter()
        .filter_map(|entry| {
            let rest = entry.file.strip_prefix(DIR)?.strip_prefix('/')?;
            let id = rest.strip_suffix(".toml")?;
            (!id.contains('/')).then(|| (id.to_string(), entry.file.clone()))
        })
        .collect();
    let mut loaded: Vec<(String, String, Result<ChampionshipData, Vec<Problem>>)> = Vec::with_capacity(files_found.len());
    for (id, file) in files_found {
        let path = project.join(&file);
        let data = studio_champ::load(&path).map_err(|problems| {
            problems
                .into_iter()
                .map(from_champ)
                .map(|mut problem| {
                    relative(&project, &mut problem);
                    if problem.file.is_none() {
                        problem.file = Some(file.clone());
                    }
                    problem
                })
                .collect::<Vec<_>>()
        });
        loaded.push((id, file, data));
    }
    let data_all: Vec<ChampionshipData> = loaded.iter().filter_map(|(_, _, data)| data.as_ref().ok().cloned()).collect();
    let env = environment(studio, &project)?;
    let lists = env.borrow();
    let mut by_file: BTreeMap<String, Vec<Problem>> = BTreeMap::new();
    for problem in check_all(&data_all, &lists) {
        let mut problem = from_champ(problem);
        relative(&project, &mut problem);
        if let Some(file) = problem.file.clone() {
            by_file.entry(file).or_default().push(problem);
        }
    }
    let entries: Vec<EntryInfo> = loaded
        .into_iter()
        .map(|(id, file, data)| match data {
            Ok(championship) => {
                let problems = by_file.remove(&file).unwrap_or_default();
                let name = if championship.name.is_empty() { id.clone() } else { championship.name.clone() };
                EntryInfo { id, name, data: Some(championship), problems, file }
            }
            Err(problems) => EntryInfo { id: id.clone(), name: id, data: None, problems, file },
        })
        .collect();
    value(entries)
}

fn courses(studio: &Studio) -> Value {
    let list: Vec<Course> = all_courses();
    let has_pictures = game::find(&studio.settings()).ok().and_then(|found| vol_folder(&found)).is_some();
    json!({ "courses": list, "pictures": has_pictures })
}

fn catalogue(studio: &Studio) -> Answer {
    let (game, reason) = game_cars(studio);
    let own = match studio.project() {
        Ok(project) => own_cars(&project, game.as_deref())?,
        Err(_) => Vec::new(),
    };
    let mut cars = game.unwrap_or_default();
    for car in own {
        if !cars.iter().any(|existing| existing.id == car.id) {
            cars.push(car);
        }
    }
    let mut makers: BTreeMap<String, String> = BTreeMap::new();
    for car in &cars {
        if !car.maker_id.is_empty() {
            makers.entry(car.maker_id.clone()).or_insert_with(|| car.maker.clone());
        }
    }
    let makers: Vec<MakerInfo> = makers.into_iter().map(|(id, name)| MakerInfo { id, name }).collect();
    Ok(json!({
        "cars": cars,
        "makers": makers,
        "reason": reason,
    }))
}

fn vol_folder(found: &game::Game) -> Option<PathBuf> {
    let marker = |dir: &Path| dir.join("piece_gt5m").join("course_map_menu").is_dir();
    let mut places = Vec::new();
    for prefix in ["", "vol", "extracted/vol", "game/extracted/vol", "game/vol"] {
        places.push(if prefix.is_empty() { found.data.clone() } else { found.data.join(prefix) });
    }
    for ancestor in found.program.ancestors().skip(1).take(6) {
        for tail in ["extracted/vol", "game/extracted/vol", "vol", ""] {
            places.push(if tail.is_empty() { ancestor.to_path_buf() } else { ancestor.join(tail) });
        }
    }
    places.into_iter().find(|place| marker(place))
}

fn course_picture(studio: &Studio, course: &str) -> Value {
    let Some(found) = game::find(&studio.settings()).ok() else { return Value::Null };
    let Some(vol) = vol_folder(&found) else { return Value::Null };
    let base = course.strip_prefix("r_").unwrap_or(course);
    let base = base.strip_suffix("_ps2").unwrap_or(base);
    if base.is_empty() || !base.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Value::Null;
    }
    let path = vol.join("piece_gt5m").join("course_map_menu").join(format!("{base}.img"));
    let Ok(meta) = fs::metadata(&path) else { return Value::Null };
    if meta.len() > 2 * 1024 * 1024 {
        return Value::Null;
    }
    let Ok(bytes) = files::read_outside(&path) else { return Value::Null };
    let Ok(png) = gtcore::art::picture_png(&bytes) else { return Value::Null };
    json!({ "data": base64::engine::general_purpose::STANDARD.encode(png) })
}

fn repeat_of(text: &str) -> Result<Repeat, Vec<Problem>> {
    match text {
        "once" => Ok(Repeat::Once),
        "always" => Ok(Repeat::Always),
        other => Err(wrong(format!("\"{other}\" is not how a championship repeats; use once or always."))),
    }
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::ChampionshipList => list(studio),
        Do::ChampionshipCars => catalogue(studio),
        Do::ChampionshipCourses => Ok(courses(studio)),
        Do::ChampionshipCoursePicture { course } => Ok(course_picture(studio, &course)),
        Do::AddChampionship { id, name } => {
            check_id(&id)?;
            let file = champ_file(&id);
            let project = studio.project()?;
            if files::read_if(&project, &file)?.is_some() {
                return Err(Problem::new(E_EXISTS, format!("There is a championship {id} already.")).at(file).into());
            }
            let mut data = ChampionshipData::default();
            data.id = id.clone();
            data.name = name.clone();
            data.points = vec![10];
            let text = render("", &data);
            let mut parsed = studio_champ::parse(&text).map_err(|problems| parse_problems(&project, &id, problems))?;
            parsed.id = id;
            studio.commit("add_championship", &name, vec![Change::put(file, text)])
        }
        Do::RemoveChampionship { championship } => {
            check_id(&championship)?;
            let file = champ_file(&championship);
            let project = studio.project()?;
            if files::read_if(&project, &file)?.is_none() {
                return Err(Problem::new(E_MISSING, format!("There is no championship {championship} in this project.")).at(file).into());
            }
            studio.commit("remove_championship", &championship, vec![Change::remove(file)])
        }
        Do::CopyChampionship { championship, id, name } => {
            let (_, text, source) = read(studio, &championship)?;
            check_id(&id)?;
            let file = champ_file(&id);
            let project = studio.project()?;
            if files::read_if(&project, &file)?.is_some() {
                return Err(Problem::new(E_EXISTS, format!("There is a championship {id} already.")).at(file).into());
            }
            let mut copy = source;
            copy.id = id;
            copy.name = name.clone();
            let rendered = render(&text, &copy);
            studio.commit("copy_championship", &name, vec![Change::put(file, rendered)])
        }
        Do::ChangeChampionship { championship, name, description, picture, points, drivers, entry_fee, repeat } => {
            let (file, old, mut data) = read(studio, &championship)?;
            if let Some(name) = name {
                data.name = name;
            }
            if let Some(description) = description {
                let text = description.trim();
                data.description = (!text.is_empty()).then(|| text.to_string());
            }
            if let Some(picture) = picture {
                let text = picture.trim();
                data.picture = (!text.is_empty()).then(|| text.to_string());
            }
            if let Some(points) = points {
                data.points = points;
            }
            if let Some(drivers) = drivers {
                data.drivers = drivers.into_iter().map(|name| name.trim().to_string()).collect();
            }
            if let Some(fee) = entry_fee {
                data.entry_fee = (fee >= 0).then_some(fee);
            }
            if let Some(repeat) = repeat {
                data.repeat = repeat_of(&repeat)?;
            }
            let about = data.name.clone();
            save(studio, "change_championship", &about, file, &old, &data)
        }
        Do::AddRound { championship, course, reverse, laps, after } => {
            let (file, old, mut data) = read(studio, &championship)?;
            let at = insert_at("round", after, data.rounds.len())?;
            let course = course.unwrap_or_else(|| all_courses().into_iter().next().map(|c| c.id).unwrap_or_default());
            data.rounds.insert(at, Round { course, reverse: reverse.unwrap_or(false), laps: laps.unwrap_or(1), player_car: None, opponents: Vec::new() });
            let about = format!("{} {}", data.name, data.rounds.len());
            save(studio, "add_round", &about, file, &old, &data)
        }
        Do::MoveRound { championship, from, to } => {
            let (file, old, mut data) = read(studio, &championship)?;
            let len = data.rounds.len();
            let from = index("round", from, len)?;
            let to = index("round", to, len)?;
            if from == to {
                return Ok(json!({ "files": [] }));
            }
            let round = data.rounds.remove(from);
            data.rounds.insert(to, round);
            save(studio, "move_round", &data.name, file, &old, &data)
        }
        Do::ChangeRound { championship, round, course, reverse, laps, player_car } => {
            let project = studio.project()?;
            let (file, old, mut data) = read(studio, &championship)?;
            let at = index("round", round, data.rounds.len())?;
            if let Some(car) = &player_car {
                let text = car.trim();
                if !text.is_empty() {
                    check_car(studio, &project, text)?;
                }
            }
            let one = &mut data.rounds[at];
            if let Some(course) = course {
                one.course = course;
            }
            if let Some(reverse) = reverse {
                one.reverse = reverse;
            }
            if let Some(laps) = laps {
                one.laps = laps;
            }
            if let Some(car) = player_car {
                let text = car.trim();
                one.player_car = (!text.is_empty()).then(|| text.to_string());
            }
            save(studio, "change_round", &format!("{} {}", data.name, at + 1), file, &old, &data)
        }
        Do::RemoveRound { championship, round } => {
            let (file, old, mut data) = read(studio, &championship)?;
            let at = index("round", round, data.rounds.len())?;
            data.rounds.remove(at);
            save(studio, "remove_round", &format!("{} {}", data.name, at + 1), file, &old, &data)
        }
        Do::AddOpponent { championship, round, car, skill, colour, after } => {
            let (file, old, mut data) = read(studio, &championship)?;
            let at = index("round", round, data.rounds.len())?;
            let project = studio.project()?;
            let car = car.trim().to_string();
            if car.is_empty() {
                return Err(wrong("Choose a car for the opponent."));
            }
            check_car(studio, &project, &car)?;
            let position = insert_at("opponent", after, data.rounds[at].opponents.len())?;
            data.rounds[at].opponents.insert(position, Opponent { car, skill: skill.unwrap_or(50), colour: colour.filter(|c| *c >= 0) });
            save(studio, "add_opponent", &format!("{} {}", data.name, at + 1), file, &old, &data)
        }
        Do::ChangeOpponent { championship, round, opponent, car, skill, colour } => {
            let (file, old, mut data) = read(studio, &championship)?;
            let round = index("round", round, data.rounds.len())?;
            let at = index("opponent", opponent, data.rounds[round].opponents.len())?;
            let one = &mut data.rounds[round].opponents[at];
            if let Some(car) = car {
                let project = studio.project()?;
                let car = car.trim().to_string();
                if car.is_empty() {
                    return Err(wrong("Choose a car for the opponent."));
                }
                check_car(studio, &project, &car)?;
                one.car = car;
            }
            if let Some(skill) = skill {
                one.skill = skill;
            }
            if let Some(colour) = colour {
                one.colour = (colour >= 0).then_some(colour);
            }
            save(studio, "change_opponent", &format!("{} {} {}", data.name, round + 1, at + 1), file, &old, &data)
        }
        Do::RemoveOpponent { championship, round, opponent } => {
            let (file, old, mut data) = read(studio, &championship)?;
            let round = index("round", round, data.rounds.len())?;
            let at = index("opponent", opponent, data.rounds[round].opponents.len())?;
            data.rounds[round].opponents.remove(at);
            save(studio, "remove_opponent", &format!("{} {} {}", data.name, round + 1, at + 1), file, &old, &data)
        }
        Do::AddPrize { championship, credits, car, after } => {
            let (file, old, mut data) = read(studio, &championship)?;
            let at = insert_at("prize", after, data.prizes.len())?;
            let car = car.map(|car| car.trim().to_string()).filter(|car| !car.is_empty());
            if let Some(car) = &car {
                let project = studio.project()?;
                check_car(studio, &project, car)?;
            }
            data.prizes.insert(at, Prize { credits: credits.filter(|c| *c >= 0), car });
            save(studio, "add_prize", &format!("{} {}", data.name, at + 1), file, &old, &data)
        }
        Do::ChangePrize { championship, place, credits, car } => {
            let (file, old, mut data) = read(studio, &championship)?;
            let at = index("prize", place, data.prizes.len())?;
            let one = &mut data.prizes[at];
            if let Some(credits) = credits {
                one.credits = (credits >= 0).then_some(credits);
            }
            if let Some(car) = car {
                let text = car.trim();
                if !text.is_empty() {
                    let project = studio.project()?;
                    check_car(studio, &project, text)?;
                }
                one.car = (!text.is_empty()).then(|| text.to_string());
            }
            save(studio, "change_prize", &format!("{} {}", data.name, at + 1), file, &old, &data)
        }
        Do::RemovePrize { championship, place } => {
            let (file, old, mut data) = read(studio, &championship)?;
            let at = index("prize", place, data.prizes.len())?;
            data.prizes.remove(at);
            save(studio, "remove_prize", &format!("{} {}", data.name, at + 1), file, &old, &data)
        }
        Do::ChangeEntry { championship, max_power_ps, cars, makers } => {
            let (file, old, mut data) = read(studio, &championship)?;
            if let Some(power) = max_power_ps {
                data.entry.max_power_ps = (power > 0).then_some(power);
            }
            if let Some(cars) = cars {
                let project = studio.project()?;
                let cars: Vec<String> = cars.into_iter().map(|id| id.trim().to_string()).filter(|id| !id.is_empty()).collect();
                for car in &cars {
                    check_car(studio, &project, car)?;
                }
                data.entry.cars = (!cars.is_empty()).then_some(cars);
            }
            if let Some(makers) = makers {
                let makers: Vec<String> = makers.into_iter().map(|id| id.trim().to_string()).filter(|id| !id.is_empty()).collect();
                data.entry.makers = (!makers.is_empty()).then_some(makers);
            }
            if data.entry.cars.is_none() && data.entry.makers.is_none() && data.entry.max_power_ps.is_none() {
                data.entry = Entry::default();
            }
            save(studio, "change_entry", &data.name, file, &old, &data)
        }
    }
}

/// Builds `scripts/studio/championships.ts` from the mod's championships.
pub fn build(studio: &Studio, project: &Path, stage: &mut Stage) -> Result<(), Vec<Problem>> {
    let all = files::list(project)?;
    let mut datas = Vec::new();
    let mut problems: Vec<Problem> = Vec::new();
    for entry in all.iter() {
        let Some(rest) = entry.file.strip_prefix(DIR).and_then(|rest| rest.strip_prefix('/')) else { continue };
        let Some(id) = rest.strip_suffix(".toml") else { continue };
        if id.contains('/') {
            continue;
        }
        let path = project.join(&entry.file);
        match studio_champ::load(&path) {
            Ok(mut data) => {
                data.id = id.to_string();
                datas.push(data);
            }
            Err(found) => problems.extend(found.into_iter().map(from_champ).map(|mut problem| {
                relative(project, &mut problem);
                if problem.file.is_none() {
                    problem.file = Some(entry.file.clone());
                }
                problem
            })),
        }
    }
    let lists = environment(studio, project)?;
    let borrowed = lists.borrow();
    let errors = check_all(&datas, &borrowed);
    problems.extend(errors.into_iter().map(from_champ).map(|mut problem| {
        relative(project, &mut problem);
        problem
    }));
    // `environment` built its course list already; the lists stay alive until here.
    if !problems.is_empty() {
        return Err(problems);
    }
    if datas.is_empty() {
        return Ok(());
    }
    let script = to_script(&datas, &borrowed);
    for permission in permissions(&datas) {
        stage.permission(permission);
    }
    for id in studio_champ::tiles(&datas) {
        let file = champ_file(&id);
        stage.tile(id, file);
    }
    stage.put("scripts/studio/championships.ts", script);
    Ok(())
}
