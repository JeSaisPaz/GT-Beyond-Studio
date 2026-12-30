//! Race tracks: `tracks/<id>/track.toml` says what the author says, `tracks/<id>/model.glb` is his model. The road, its
//! checks and the racing line are worked out by `studio-track`; the finished mod gets `tracks/<id>.gttrack`.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use base64::Engine;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use studio_core::{Change, E_EXISTS, E_MISSING, E_VALUE, Problem, Result, files};
use studio_import::{Geometry, MAX_TRACK_FILE};
use studio_track::{Camera, Fault, Fixed, Ground, Lamp, Means, Plan, Settings, Sources, Time};

use crate::build::{self, Stage};
use crate::{Answer, Studio, value};

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// Add a race track to the mod; with `source`, its model too (as `import_track`).
    AddTrack {
        /// 2 to 40 small letters, digits and -, beginning with a letter.
        id: String,
        /// As the game shows it, in English.
        name: String,
        source: Option<PathBuf>,
    },
    /// Give a track its model from a .glb or .gltf file. Names in Blender say what a thing is: road, road_dirt,
    /// road_snow, kerb, grass, gravel, wall, start, finish, pit, lamp_*; everything else is scenery.
    ImportTrack { track: String, source: PathBuf },
    /// Remove a track and its model from the mod. The model cannot be brought back with undo.
    RemoveTrack { track: String },
    /// The road as the game will get it: what each thing is, what is wrong and where, the course, racing line, braking
    /// places, grid, cameras, lamps and cost.
    TrackChecks { track: String },
    /// The model's shapes for a 3D view, as base64 of the Studio's own form.
    TrackView { track: String },
    /// Say what a thing of the model is; without `means` its name decides again.
    MarkTrackObject {
        track: String,
        object: String,
        /// road, road_dirt, road_snow, kerb, grass, gravel, wall, start, finish, pit, lamp or scenery.
        #[schemars(with = "Option<String>")]
        means: Option<Means>,
    },
    /// Change what the track is: only the given fields. `turned` drives it the other way; `open` makes it go from A
    /// to B; `reverse` offers it backwards too; `walls` is how far from the road a wall is drawn where the model has none.
    SetTrack {
        track: String,
        name: Option<String>,
        /// Two capital letters, or empty.
        country: Option<String>,
        /// tarmac, dirt or snow.
        #[schemars(with = "Option<String>")]
        ground: Option<Ground>,
        open: Option<bool>,
        reverse: Option<bool>,
        turned: Option<bool>,
        walls: Option<f32>,
    },
    /// The points that hold the racing line: `at` in metres from the start, `side` 0 left edge to 1 right edge. An
    /// empty list frees the line.
    SetTrackLine {
        track: String,
        #[schemars(with = "Vec<Value>")]
        points: Vec<Fixed>,
    },
    /// The cameras of replays; an empty list sets them along the track again. Each: `at` [x, y, z], `fov` in degrees
    /// across, `from` and `to` in metres, `target` optional.
    SetTrackCameras {
        track: String,
        #[schemars(with = "Vec<Value>")]
        cameras: Vec<Camera>,
    },
    /// The lamps beside those of the model. Each: `at` [x, y, z], `colour` [r, g, b] 0 to 1, `strength`, `reach` in m.
    SetTrackLamps {
        track: String,
        #[schemars(with = "Vec<Value>")]
        lamps: Vec<Lamp>,
    },
    /// The times of day, 1 to 8. Each: `name` in English, `sky` (a picture in the track's folder, or empty), `night`,
    /// `turn` in degrees, `exposure`, `lamps` on or off. An empty list means one day.
    SetTrackTimes {
        track: String,
        #[schemars(with = "Vec<Value>")]
        times: Vec<Time>,
    },
    /// Take a picture of the sky all round (.png or .jpg, twice as wide as high) into the track's folder for a time of
    /// day, counted from 1.
    AddTrackSky {
        track: String,
        time: usize,
        source: PathBuf,
    },
    /// Keep a picture of the track for the game's menus, taken from the Studio's view (PNG in base64, at most 1024
    /// pixels a side): the build takes it when the track's folder has no `photo` picture.
    KeepTrackPicture { track: String, data: String },
    /// Build the track file of this track into `build/mod/tracks/` and say what it takes. `build` does this for all.
    BuildTrack { track: String },
}

/// The picture of a track taken from the view, in its work folder.
const VIEW: &str = "view.png";

/// The mod that starts the test race, in the Studio's own folder.
const TEST_MOD: &str = "studio-track-test";

/// Writes a mod that starts a race with three opponents on `track` of the mod `of` when the game's main menu opens, and
/// says where. It is beside the author's mod, never in it.
pub(crate) fn test_race(
    studio: &Studio,
    project: &Path,
    track: &str,
    of: &str,
) -> std::result::Result<PathBuf, Vec<Problem>> {
    let settings = read_settings(project, track)?;
    // A road from A to B is driven once.
    let laps = if settings.open { 1 } else { 2 };
    let folder = studio.folder.join(TEST_MOD);
    let manifest = format!(
        "id = \"{TEST_MOD}\"\nname = \"Track test\"\nversion = \"1.0.0\"\nauthor = \"GT Beyond Studio\"\n\
         game = \"UCES01245@2.00\"\napi = \"^1.8\"\ndepends = [\"{of}\"]\n"
    );
    let script = TEST_SCRIPT
        .replace("{course}", &format!("{of}:{track}"))
        .replace("{laps}", &laps.to_string());
    for (file, text) in [("mod.toml", manifest), ("scripts/main.ts", script)] {
        let path = folder.join(file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| Problem::io(parent.display(), e))?;
        }
        files::write_atomic(&path, text.as_bytes())?;
    }
    Ok(folder)
}

const TEST_SCRIPT: &str = r#"// Made by GT Beyond Studio to try a track.
import { log } from "gtts:devtools";
import { on } from "gtts:events";
import type { EventPayload, EventsResult } from "gtts:events";
import { launchRace } from "gtts:gameplay";

let done: boolean = false;

export function main(): void {
  on("menu_open", (payload: EventPayload): EventsResult<nil> => {
    if (payload.kind == "menu_open" && payload.menuId == "GTTopRoot" && !done) {
      done = true;
      const race = launchRace({
        courseId: "{course}",
        laps: {laps},
        playerCarId: "s2000_99",
        opponents: [
          { carId: "s2000_99", aiSkill: 90 },
          { carId: "viper_gts_99", aiSkill: 90 },
          { carId: "r34_gtr_v_99", aiSkill: 60 },
        ],
      });
      log(race.ok ? "the test race starts" : "the test race was refused: " + race.code + " " + race.message);
    }
    return { ok: true, value: null };
  });
}
"#;

/// A model's shapes, read and as bytes for the page.
type Shown = (Arc<Geometry>, Arc<Vec<u8>>);

/// The model last read: reading one takes a helper and, for a large track, a while.
#[derive(Default)]
struct Read {
    file: PathBuf,
    stamp: Option<(u64, SystemTime)>,
    shown: Option<Shown>,
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::AddTrack { id, name, source } => {
            let project = studio.project()?;
            check_id(&id)?;
            let file = track_file(&id);
            if files::read_if(&project, &file)?.is_some() {
                return Err(
                    Problem::new(E_EXISTS, format!("There is a track {id} already."))
                        .at(&file)
                        .into(),
                );
            }
            let settings = Settings {
                name: checked_name(&name)?,
                ..Settings::default()
            };
            let done = save(studio, "add_track", &id, &settings)?;
            match source {
                Some(source) => import(studio, &id, &source),
                None => Ok(done),
            }
        }
        Do::ImportTrack { track, source } => import(studio, &track, &source),
        Do::RemoveTrack { track } => {
            let project = studio.project()?;
            read_settings(&project, &track)?;
            // Not through the history: it would copy gigabytes.
            let model = files::resolve(&project, &model_file(&track))?;
            if model.exists() {
                fs::remove_file(&model).map_err(|e| Problem::io(model.display(), e))?;
            }
            let mut changes = vec![Change::remove(track_file(&track))];
            for entry in files::list(&project)? {
                let own = entry.file.starts_with(&format!("tracks/{track}/"));
                if own && entry.file != track_file(&track) {
                    changes.push(Change::remove(entry.file));
                }
            }
            studio.commit("remove_track", &track, changes)
        }
        Do::TrackChecks { track } => checks(studio, &track),
        Do::TrackView { track } => {
            let project = studio.project()?;
            let (_, bytes) = read_model(studio, &project, &track)?;
            Ok(
                json!({ "shapes": base64::engine::general_purpose::STANDARD.encode(bytes.as_slice()) }),
            )
        }
        Do::MarkTrackObject {
            track,
            object,
            means,
        } => change(studio, "mark_track_object", &track, |s| {
            match means {
                Some(means) => s.objects.insert(object, means),
                None => s.objects.remove(&object),
            };
            Ok(())
        }),
        Do::SetTrack {
            track,
            name,
            country,
            ground,
            open,
            reverse,
            turned,
            walls,
        } => change(studio, "set_track", &track, |s| {
            if let Some(name) = name {
                s.name = checked_name(&name)?;
            }
            if let Some(country) = country {
                if !(country.is_empty()
                    || country.len() == 2 && country.bytes().all(|b| b.is_ascii_uppercase()))
                {
                    return Err(Problem::new(
                        E_VALUE,
                        "A country is two capital letters, like JP, or nothing.",
                    )
                    .key("country"));
                }
                s.country = country;
            }
            if let Some(walls) = walls {
                if !(0.0..=30.0).contains(&walls) {
                    return Err(Problem::new(
                        E_VALUE,
                        "A wall is drawn 0 to 30 metres beside the road.",
                    )
                    .key("walls"));
                }
                s.walls = walls;
            }
            s.ground = ground.unwrap_or(s.ground);
            s.open = open.unwrap_or(s.open);
            s.reverse = reverse.unwrap_or(s.reverse) && !s.open;
            // Metres count from the start line: driven the other way, held points and cameras mean other places.
            if turned.is_some_and(|turned| turned != s.turned) {
                s.fixed.clear();
                s.cameras.clear();
            }
            s.turned = turned.unwrap_or(s.turned);
            Ok(())
        }),
        Do::SetTrackLine { track, points } => change(studio, "set_track_line", &track, |s| {
            let sound = |p: &Fixed| p.at.is_finite() && (0.0..=1.0).contains(&p.side);
            if points.len() > 2048 || !points.iter().all(sound) {
                return Err(Problem::new(
                    E_VALUE,
                    "A held point has a metre and a side from 0 to 1; at most 2048 are held.",
                )
                .key("points"));
            }
            s.fixed = points;
            s.fixed.sort_by(|a, b| a.at.total_cmp(&b.at));
            Ok(())
        }),
        Do::SetTrackCameras { track, cameras } => {
            change(studio, "set_track_cameras", &track, |s| {
                let sound = |c: &Camera| {
                    c.at.iter()
                        .chain(c.target.iter().flatten())
                        .chain([&c.from, &c.to])
                        .all(|v| v.is_finite())
                        && (1.0..=150.0).contains(&c.fov)
                        && c.from != c.to
                };
                if cameras.len() > 512 || !cameras.iter().all(sound) {
                    return Err(Problem::new(E_VALUE, "A camera has a place, 1 to 150 degrees and a stretch of road; at most 512.").key("cameras"));
                }
                s.cameras = cameras;
                Ok(())
            })
        }
        Do::SetTrackLamps { track, lamps } => change(studio, "set_track_lamps", &track, |s| {
            if lamps.len() > 512
                || !lamps.iter().all(|l| {
                    l.at.iter()
                        .chain(&l.colour)
                        .chain([&l.strength, &l.reach])
                        .all(|v| v.is_finite())
                })
            {
                return Err(Problem::new(
                    E_VALUE,
                    "A lamp has a place, a colour, a strength and a reach; at most 512.",
                )
                .key("lamps"));
            }
            s.lamps = lamps;
            Ok(())
        }),
        Do::SetTrackTimes { track, times } => change(studio, "set_track_times", &track, |s| {
            let sound = |t: &Time| {
                !t.name.trim().is_empty()
                    && t.name.len() <= 63
                    && t.turn.is_finite()
                    && t.exposure > 0.0
                    && t.exposure <= 1000.0
            };
            if times.len() > 8
                || !times.iter().all(sound)
                || !times.iter().all(|t| t.sky.is_empty() || sky_name(&t.sky))
            {
                return Err(Problem::new(E_VALUE, "1 to 8 times of day, each with a name, an exposure above 0 and a sky picture of the track's folder or none.").key("times"));
            }
            s.times = times;
            Ok(())
        }),
        Do::AddTrackSky {
            track,
            time,
            source,
        } => add_sky(studio, &track, time, &source),
        Do::KeepTrackPicture { track, data } => {
            let project = studio.project()?;
            read_settings(&project, &track)?;
            let png = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|_| Problem::new(E_VALUE, "The picture is not base64.").key("data"))?;
            if !png.starts_with(b"\x89PNG") {
                return Err(Problem::new(E_VALUE, "The picture is not a PNG.")
                    .key("data")
                    .into());
            }
            menu_picture("view.png", &png)?;
            files::write_atomic(&work_folder(&project, &track)?.join(VIEW), &png)?;
            Ok(Value::Null)
        }
        Do::BuildTrack { track } => {
            let project = studio.project()?;
            let _held = build::hold(&project)?;
            let built = build_one(&project, &track)?;
            Ok(built)
        }
    }
}

/// `tracks/<id>/track.toml` as the check of the whole project sees it.
pub fn check(file: &str, text: &str) -> Vec<Problem> {
    if file
        .strip_prefix("tracks/")
        .and_then(|rest| rest.strip_suffix("/track.toml"))
        .is_none()
    {
        return Vec::new();
    }
    match toml_edit::de::from_str::<Settings>(text) {
        Ok(_) => Vec::new(),
        Err(e) => vec![Problem::new(studio_core::E_TOML, e.message().to_string()).at(file)],
    }
}

fn check_id(id: &str) -> Result<()> {
    let sound = (2..=40).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if sound {
        Ok(())
    } else {
        Err(Problem::new(
            E_VALUE,
            "The id of a track is 2 to 40 small letters, digits and -, beginning with a letter.",
        )
        .key("id"))
    }
}

fn checked_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 63 || name.chars().any(char::is_control) {
        return Err(Problem::new(E_VALUE, "A track's name is 1 to 63 letters.").key("name"));
    }
    Ok(name.into())
}

fn sky_name(name: &str) -> bool {
    !name.contains(['/', '\\'])
        && !name.starts_with('.')
        && (name.ends_with(".png") || name.ends_with(".jpg"))
}

fn track_file(track: &str) -> String {
    format!("tracks/{track}/track.toml")
}

fn model_file(track: &str) -> String {
    format!("tracks/{track}/model.glb")
}

fn read_settings(project: &Path, track: &str) -> std::result::Result<Settings, Vec<Problem>> {
    check_id(track)?;
    let file = track_file(track);
    if files::read_if(project, &file)?.is_none() {
        return Err(Problem::new(
            E_MISSING,
            format!("There is no track {track} in this project."),
        )
        .into());
    }
    let text = files::read_text(project, &file)?;
    toml_edit::de::from_str(&text)
        .map_err(|e| vec![Problem::new(studio_core::E_TOML, e.message().to_string()).at(&file)])
}

fn save(studio: &Studio, what: &str, track: &str, settings: &Settings) -> Answer {
    let text = toml_edit::ser::to_string_pretty(settings)
        .map_err(|e| Problem::new(E_VALUE, e.to_string()))?;
    studio.commit(what, track, vec![Change::put(track_file(track), text)])
}

fn change(
    studio: &Studio,
    what: &str,
    track: &str,
    edit: impl FnOnce(&mut Settings) -> Result<()>,
) -> Answer {
    let mut settings = read_settings(&studio.project()?, track)?;
    edit(&mut settings)?;
    save(studio, what, track, &settings)
}

fn import(studio: &Studio, track: &str, source: &Path) -> Answer {
    let project = studio.project()?;
    let mut settings = read_settings(&project, track)?;
    let mut head = Vec::new();
    // What cannot be read is said by the import itself.
    if let Ok(file) = fs::File::open(source) {
        let _ = file
            .take(gtcore::disc_content::HEAD as u64)
            .read_to_end(&mut head);
    }
    files::not_of_a_disc(source, &head)?;
    let model = files::resolve(&project, &model_file(track))?;
    let work = work_folder(&project, track)?;
    let part = work.join("model.glb");
    let report =
        studio_import::import_track(source, &part).map_err(|e| Problem::new(&e.code, e.message))?;
    let bytes = fs::read(&part).map_err(|e| Problem::io(part.display(), e))?;
    settings.model = gtcore::sha256_hex(&bytes);
    drop(bytes);
    fs::rename(&part, &model).map_err(|e| Problem::io(model.display(), e))?;
    let mut done = save(studio, "import_track", track, &settings)?;
    done["report"] = value(report)?;
    Ok(done)
}

/// `.studio/tracks/<id>`, for what is written on the way.
fn work_folder(project: &Path, track: &str) -> Result<PathBuf> {
    let mut folder = project.to_path_buf();
    for part in [".studio", "tracks", track] {
        folder.push(part);
        files::no_link(&folder)?;
    }
    fs::create_dir_all(&folder).map_err(|e| Problem::io(folder.display(), e))?;
    Ok(folder)
}

fn model_bytes(project: &Path, track: &str) -> Result<Vec<u8>> {
    let file = model_file(track);
    let path = files::resolve(project, &file)?;
    let meta = fs::metadata(&path).map_err(|_| {
        Problem::new(E_MISSING, "This track has no model yet. Import one.").at(&file)
    })?;
    if !meta.is_file() || meta.len() > MAX_TRACK_FILE {
        return Err(
            Problem::new(E_VALUE, format!("{file} is not a model a track can have.")).at(&file),
        );
    }
    fs::read(&path).map_err(|e| Problem::io(path.display(), e))
}

/// The model's shapes, as the page and the road take them.
fn read_model(
    studio: &Studio,
    project: &Path,
    track: &str,
) -> std::result::Result<Shown, Vec<Problem>> {
    read_settings(project, track)?;
    let file = files::resolve(project, &model_file(track))?;
    let stamp = fs::metadata(&file)
        .ok()
        .and_then(|m| Some((m.len(), m.modified().ok()?)));
    let kept = studio.keep(|read: &mut Read| {
        (read.file == file && read.stamp == stamp)
            .then(|| read.shown.clone())
            .flatten()
    });
    if let Some(shown) = kept {
        return Ok(shown);
    }
    let (geometry, bytes) = studio_import::track_geometry(&model_bytes(project, track)?, false)
        .map_err(|e| Problem::new(&e.code, e.message).at(model_file(track)))?;
    let shown = (Arc::new(geometry), Arc::new(bytes));
    studio.keep(|read: &mut Read| {
        *read = Read {
            file,
            stamp,
            shown: Some(shown.clone()),
        }
    });
    Ok(shown)
}

fn checks(studio: &Studio, track: &str) -> Answer {
    let project = studio.project()?;
    let settings = read_settings(&project, track)?;
    let (geometry, _) = read_model(studio, &project, track)?;
    let model = studio_track::road(&geometry, &settings);
    let mut faults = model.faults.clone();
    let cost = studio_track::cost(&geometry, &settings, model.lamps.len());
    faults.extend(cost.judge());
    let mut course = Value::Null;
    if let Some(found) = &model.course {
        let (plan, solved) = Plan::new(found, &settings.fixed);
        let cameras = if settings.cameras.is_empty() {
            studio_track::cameras(found, &solved)
        } else {
            settings.cameras.clone()
        };
        course = json!({
            "length": found.length,
            "open": found.open,
            // metre, left, middle, right
            "across": found.across.iter().map(|c| json!([c.at, c.left, c.middle, c.right])).collect::<Vec<_>>(),
            "line": plan.line,
            "brake": plan.brake,
            "grid": studio_track::grid(found).map(|(at, ahead)| json!([at, ahead])),
            "cameras": cameras,
        });
    }
    let gate = |g: Option<trackmake::road::Gate>| g.map(|g| json!([g.left, g.right]));
    Ok(json!({
        "settings": settings,
        "objects": model.objects,
        "faults": faults,
        "course": course,
        "start": gate(model.start),
        "finish": gate(model.finish),
        "pit": model.pit,
        "walls": model.walls.iter().map(|w| json!({ "points": w.points, "closed": w.closed })).collect::<Vec<_>>(),
        "lamps": model.lamps,
        "cost": cost.table().map(|(name, value, advised, allowed)| json!({ "name": name, "value": value, "advised": advised, "allowed": allowed })),
    }))
}

fn add_sky(studio: &Studio, track: &str, time: usize, source: &Path) -> Answer {
    let project = studio.project()?;
    let mut settings = read_settings(&project, track)?;
    if settings.times.is_empty() {
        settings.times.push(Time::default());
    }
    let Some(own) = time
        .checked_sub(1)
        .and_then(|at| settings.times.get_mut(at))
    else {
        return Err(
            Problem::new(E_VALUE, "There is no time of day with this number.")
                .key("time")
                .into(),
        );
    };
    let ending = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let ending = match ending.as_str() {
        "png" => "png",
        "jpg" | "jpeg" => "jpg",
        _ => {
            return Err(Problem::new(E_VALUE, "A sky is a .png or .jpg picture.")
                .key("source")
                .into());
        }
    };
    let bytes = files::read_outside(source)?;
    // Refused here rather than at the build.
    decode_sky(&bytes)?;
    own.sky = format!("sky{time}.{ending}");
    let file = format!("tracks/{track}/{}", own.sky);
    let text = toml_edit::ser::to_string_pretty(&settings)
        .map_err(|e| Problem::new(E_VALUE, e.to_string()))?;
    studio.commit(
        "add_track_sky",
        track,
        vec![
            Change::put(file, bytes),
            Change::put(track_file(track), text),
        ],
    )
}

/// Skies as they come: the sites that give them away offer 8192 x 4096, more than other pictures may have.
fn decode_sky(bytes: &[u8]) -> Result<studio_track::Sky> {
    let limits = studio_media::Limits {
        max_input_bytes: 64 * 1024 * 1024,
        max_pixels: 8192 * 4096,
        ..studio_media::Limits::default()
    };
    let picture = studio_import::Helper::default()
        .decode_picture(bytes, limits)
        .map_err(|e| Problem::new(&e.code, e.message))?;
    Ok(studio_track::Sky {
        width: picture.width,
        height: picture.height,
        rgba: picture.rgba,
    })
}

/// A picture for the game's menus, at most 1024 pixels a side.
fn menu_picture(name: &str, bytes: &[u8]) -> Result<studio_track::Sky> {
    let picture = decode_sky(bytes)?;
    if picture.width > 1024 || picture.height > 1024 {
        return Err(Problem::new(
            E_VALUE,
            format!("{name} is larger than 1024 pixels a side."),
        ));
    }
    Ok(picture)
}

/// The photo and logo of the menus: the author's, and else for the photo what was taken of the view.
fn menu_pictures(
    project: &Path,
    track: &str,
    view: Option<&[u8]>,
) -> Result<Vec<studio_track::Sky>> {
    let own = |name: &str| -> Result<Option<studio_track::Sky>> {
        for ending in ["png", "jpg"] {
            let name = format!("{name}.{ending}");
            if let Some(bytes) = files::read_if(project, &format!("tracks/{track}/{name}"))? {
                return menu_picture(&name, &bytes).map(Some);
            }
        }
        Ok(None)
    };
    let photo = match (own("photo")?, view) {
        (Some(photo), _) => photo,
        (None, Some(view)) => menu_picture(VIEW, view)?,
        // Without a photo there is no logo either.
        (None, None) => return Ok(Vec::new()),
    };
    Ok([Some(photo), own("logo")?].into_iter().flatten().collect())
}

fn problem(track: &str, fault: Fault) -> Problem {
    let code = if fault.stops { "E_TRACK" } else { "W_TRACK" };
    let at = fault
        .place
        .map(|[x, y, z]| format!(" (at x {x:.0}, y {y:.0}, z {z:.0})"))
        .unwrap_or_default();
    let problem = Problem::new(code, format!("{}{at}", fault.text)).at(track_file(track));
    if fault.stops {
        problem
    } else {
        problem.warning()
    }
}

/// Builds `tracks/<id>.gttrack` of the finished mod; one built from these very files stays.
fn build_one(project: &Path, track: &str) -> std::result::Result<Value, Vec<Problem>> {
    let settings = read_settings(project, track)?;
    let out = build::folder(project)
        .join("tracks")
        .join(format!("{track}.gttrack"));
    let work = work_folder(project, track)?;
    let view = fs::read(work.join(VIEW)).ok();
    let stamp = {
        let mut said = serde_json::to_string(&value(&settings)?).unwrap_or_default();
        for entry in files::list(project)? {
            if entry.file.starts_with(&format!("tracks/{track}/")) {
                said += &format!("{}:{}:{};", entry.file, entry.size, entry.modified);
            }
        }
        said += &view.as_deref().map(gtcore::sha256_hex).unwrap_or_default();
        gtcore::sha256_hex(said.as_bytes())
    };
    let kept = work.join("built.json");
    if out.is_file()
        && let Some(before) = fs::read(&kept)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        && before["stamp"] == stamp.as_str()
    {
        return Ok(before["built"].clone());
    }
    let (_, bytes) = studio_import::track_geometry(&model_bytes(project, track)?, true)
        .map_err(|e| Problem::new(&e.code, e.message).at(model_file(track)))?;
    let geometry = Geometry::from_bytes(&bytes)
        .ok_or_else(|| Problem::new(E_VALUE, "The model cannot be read."))?;
    drop(bytes);
    let model = studio_track::road(&geometry, &settings);
    let mut skies = Vec::new();
    for time in &settings.times {
        skies.push(match time.sky.as_str() {
            "" => None,
            name if sky_name(name) => Some(decode_sky(&files::read(
                project,
                &format!("tracks/{track}/{name}"),
            )?)?),
            _ => {
                return Err(
                    Problem::new(E_VALUE, "A sky is a picture of the track's folder.")
                        .at(track_file(track))
                        .into(),
                );
            }
        });
    }
    let menu = menu_pictures(project, track, view.as_deref())?;
    let sources = Sources {
        geometry: &geometry,
        model: &model,
        settings: &settings,
        skies: &skies,
        menu: &menu,
    };
    let built = studio_track::build(&sources, &work, &out).map_err(|faults| {
        faults
            .into_iter()
            .map(|f| problem(track, f))
            .collect::<Vec<_>>()
    })?;
    let warnings: Vec<Fault> = model
        .faults
        .iter()
        .cloned()
        .chain(built.cost.judge())
        .collect();
    let built = json!({ "file": format!("tracks/{track}.gttrack"), "cost": value(&built.cost)?, "faults": warnings });
    files::write_atomic(
        &kept,
        json!({ "stamp": stamp, "built": built })
            .to_string()
            .as_bytes(),
    )?;
    Ok(built)
}

/// Each track of the project as its file in the finished mod.
pub fn build(
    _studio: &Studio,
    project: &Path,
    stage: &mut Stage,
) -> std::result::Result<(), Vec<Problem>> {
    let all = files::list(project)?;
    let mut wrong = Vec::new();
    for track in studio_core::project::tracks(project, &all) {
        match build_one(project, &track.id) {
            Ok(built) => {
                stage.written(format!("tracks/{}.gttrack", track.id));
                stage.needs((1, 8));
                let faults = built["faults"].as_array().into_iter().flatten();
                for fault in faults {
                    let text = format!(
                        "{}: {}",
                        track.id,
                        fault["text"].as_str().unwrap_or_default()
                    );
                    stage.warnings.push(
                        Problem::new("W_TRACK", text)
                            .at(track_file(&track.id))
                            .warning(),
                    );
                }
            }
            Err(problems) => wrong.extend(problems),
        }
    }
    if wrong.is_empty() { Ok(()) } else { Err(wrong) }
}
