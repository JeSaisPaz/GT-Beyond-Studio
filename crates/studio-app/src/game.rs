//! The installed GT Beyond, and a game started with the project's mod: its log, and the test connection
//! (`runtime/app/headless_control.hpp` of GT Beyond) over which it reloads the mod or gives a picture.

use std::env::var_os;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use gtcore::job::Job;
use gtcore::launch::{build_launch_plan, load_library, Library, GameFiles, LaunchPaths, LaunchPlan, ProfileConfig};
use gtcore::settings::{ScreenMode, Settings as GameSettings};
use gtcore::{Manifest, ResolvedProfile, API_VERSION};
use serde::{Deserialize, Serialize};
use studio_core::{files, Problem};

use crate::Settings;

pub const E_NO_GAME: &str = "E_NO_GAME";
/// The folder in the settings is another one.
pub const E_NOT_THE_GAME: &str = "E_NOT_THE_GAME";
pub const E_GAME_NOT_BUILT: &str = "E_GAME_NOT_BUILT";
/// The game has another version of the gtts library than the Studio's mods are started with.
pub const E_GAME_OLDER: &str = "E_GAME_OLDER";
pub const E_GAME_NEWER: &str = "E_GAME_NEWER";
pub const E_GAME_BUSY: &str = "E_GAME_BUSY";
pub const E_GAME_START: &str = "E_GAME_START";
pub const E_NO_GAME_RUNS: &str = "E_NO_GAME_RUNS";
/// The game refused a command and said why.
pub const E_GAME_SAID: &str = "E_GAME_SAID";
/// The game lacks a command of a newer one.
pub const E_GAME_OLD: &str = "E_GAME_OLD";
/// A mod that the project needs is one only the player can allow.
pub const E_NEEDS_PERMISSION: &str = "E_NEEDS_PERMISSION";
pub const E_CONNECTION: &str = "E_CONNECTION";

/// Its own preset: the player's presets and saves are never touched by a test.
const PRESET: &str = "studio";
/// In the Studio's own folder: the pictures its games showed, for all projects together.
pub const PICTURES: &str = "game-pictures";
const MAX_LINES: usize = 20_000;
const MAX_LINE: usize = 4000;
/// Each release of GT Beyond and the version of the gtts library its game has (`api/gtts-version.inc` of its tag), the
/// newest last: the Studio is built with that one's crates. A game starts only mods of exactly its own library.
const RELEASES: [(&str, &str); 12] = [
    ("0.1.0", "1.0.0"),
    ("0.1.1", "1.0.0"),
    ("0.1.2", "1.0.0"),
    ("0.2.0", "1.1.0"),
    ("0.3.0", "1.2.0"),
    ("0.3.1", "1.2.0"),
    ("0.3.2", "1.2.1"),
    ("0.4.0", "1.3.0"),
    ("0.4.1", "1.4.0"),
    ("0.5.0", "1.5.0"),
    ("0.6.0", "1.6.0"),
    ("0.7.0", "1.8.0"),
];

#[derive(Debug, Clone, Serialize)]
pub struct Game {
    pub data: PathBuf,
    pub program: PathBuf,
    #[serde(skip)]
    files: GameFiles,
}

/// Where the launcher keeps the player's data (`rust/launcher/src/paths.rs`): `GT_BEYOND_HOME`, else the folder the
/// player moved it to, else the system's place.
fn installed() -> Option<PathBuf> {
    let set = |name: &str| var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if let Some(home) = var_os("GT_BEYOND_HOME").filter(|v| !v.is_empty()) {
        return Some(home.into());
    }
    let home = |under: &str| std::env::home_dir().map(|home| home.join(under));
    let config = if cfg!(windows) { set("APPDATA") } else { set("XDG_CONFIG_HOME").or_else(|| home(".config")) };
    let moved = config
        .and_then(|dir| fs::read_to_string(dir.join("GT Beyond").join("data-folder")).ok())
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

fn is_data_folder(place: &Path) -> bool {
    ["build", "game", "memstick", "profiles"].iter().any(|name| place.join(name).exists())
}

/// The game to test with: what the settings name, else the installed one.
pub fn find(settings: &Settings) -> Result<Game, Problem> {
    if let Some(chosen) = &settings.game {
        if !chosen.is_file() && !is_data_folder(chosen) && !is_data_folder(&chosen.join("data")) {
            let text = format!(
                "{} is not the data folder of GT Beyond, the one with the folders build and game. Leave the setting empty, and the Studio finds it by itself.",
                chosen.display()
            );
            return Err(Problem::new(E_NOT_THE_GAME, text));
        }
    }
    let chosen = settings.game.clone().map(|place| if place.is_file() || is_data_folder(&place) { place } else { place.join("data") });
    let place = chosen.or_else(installed);
    let place = place.filter(|p| p.exists()).ok_or_else(|| {
        Problem::new(E_NO_GAME, "GT Beyond was not found on this PC. Install it and start it once, or choose its data folder in the settings.")
    })?;
    if place.is_file() {
        // A developer's game program; its data folder is the one of GT_BEYOND_HOME or the installed one.
        let files = GameFiles::development(&place)?;
        let data = installed().unwrap_or_else(|| files.folder.join("work").join("studio"));
        return Ok(Game { data, program: files.executable.clone(), files });
    }
    let files = GameFiles::built(&place)?;
    if !files.executable.is_file() || !files.elf.is_file() {
        return Err(Problem::new(E_GAME_NOT_BUILT, "GT Beyond is installed, but its game is not built yet. Start GT Beyond and choose your disc first."));
    }
    Ok(Game { data: place, program: files.executable.clone(), files })
}

impl Game {
    /// The mods that the player installed.
    pub fn mods(&self) -> Library {
        load_library(&self.data.join("mods"))
    }

    /// The folder with the game's own tables, as `studio-data` takes it.
    pub fn tables(&self) -> Option<PathBuf> {
        [&self.files.folder, &self.data.join("game")]
            .into_iter()
            .map(|folder| folder.join("extracted"))
            .find(|folder| folder.join("vol").is_dir())
    }

    pub fn catalogue(&self) -> Result<studio_data::Catalogue, Problem> {
        let tables = self.tables().ok_or_else(|| Problem::new(E_NO_GAME, "The tables of the installed game were not found."))?;
        studio_data::Catalogue::load(&tables).map_err(|e| Problem::new(&e.code, e.message))
    }

    /// Its cars, for the lists that name one.
    pub fn cars(&self) -> Result<Vec<studio_data::GameCar>, Problem> {
        let mut cars = self.catalogue()?.cars;
        cars.sort_by(|a, b| (&a.maker, &a.name).cmp(&(&b.maker, &b.name)));
        Ok(cars)
    }
}

/// Says before a start what the game would say by ending at once (`runtime/mod/profile.cpp`): it has another library.
/// A developer's program, and a build without `build.json`, are left to say so themselves.
fn check_library(game: &Game) -> Result<(), Problem> {
    let manifest = game.data.join("build").join("build.json");
    if !game.program.starts_with(game.data.join("build")) {
        return Ok(());
    }
    let built = fs::read(&manifest).ok().and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    let Some(release) = built.as_ref().and_then(|built| built["version"].as_str()?.split(['+', '-']).next()) else {
        return Ok(());
    };
    let (ours, _) = RELEASES[RELEASES.len() - 1];
    let library = match RELEASES.iter().find(|(known, _)| *known == release) {
        Some((_, library)) => Some(library.to_string()),
        None => launched_library(&game.data, &manifest),
    };
    let newer = match library {
        Some(library) if library == API_VERSION => return Ok(()),
        Some(library) => numbers(&library, 3) > numbers(API_VERSION, 3),
        // A later patch release may well have the same library; if not, the game says it.
        None if numbers(release, 2) > numbers(ours, 2) => true,
        None => return Ok(()),
    };
    let (code, what) = if newer {
        (E_GAME_NEWER, "Update GT Beyond Studio, then test again.")
    } else {
        (E_GAME_OLDER, "Update GT Beyond, start it once, then test again.")
    };
    // The window takes the two versions out of this sentence for its other languages.
    Err(Problem::new(code, format!("{what} Installed: GT Beyond {release}. This Studio tests with GT Beyond {ours}.")))
}

fn numbers(version: &str, most: usize) -> Vec<u32> {
    version.split(['.', '+', '-']).take(most).map(|part| part.parse().unwrap_or(0)).collect()
}

/// The library of a release the Studio does not know: what the launcher named when it last started a game with this
/// build. The Studio's own preset says only what the Studio has.
fn launched_library(data: &Path, built: &Path) -> Option<String> {
    let built = fs::metadata(built).ok()?.modified().ok()?;
    let (_, newest) = fs::read_dir(data.join("profiles"))
        .ok()?
        .flatten()
        .filter(|preset| preset.file_name() != PRESET)
        .filter_map(|preset| {
            let file = preset.path().join("profile.resolved.json");
            Some((fs::metadata(&file).ok()?.modified().ok()?, file))
        })
        .filter(|(at, _)| *at >= built)
        .max()?;
    let profile: serde_json::Value = serde_json::from_slice(&fs::read(newest).ok()?).ok()?;
    Some(profile["api_version"].as_str()?.to_string())
}

/// Where the Studio notes its running game, to find it again when it was itself ended in between.
const NOTE: &str = "running-game.json";

#[derive(Serialize, Deserialize)]
struct Note {
    link_name: String,
    secret: String,
    lock: PathBuf,
    log: PathBuf,
    printed: PathBuf,
}

impl Note {
    /// The secret lets anybody play the game: only this user may read it.
    fn write(&self, file: &Path) -> Result<(), Problem> {
        let _ = fs::remove_file(file);
        let mut options = File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let text = serde_json::to_vec(self).expect("a note is JSON");
        options.open(file).and_then(|mut file| file.write_all(&text)).map_err(|e| Problem::io(file.display(), e))
    }
}

/// A game this Studio started, or one that an earlier Studio left running.
pub struct Running {
    /// `None` for the second kind: its lock tells whether it still runs.
    child: Option<Child>,
    note: PathBuf,
    /// Exit status once it has ended.
    ended: Option<i32>,
    /// The Studio ended it; its exit status says nothing then.
    stopped: bool,
    log: Tail,
    printed: Tail,
    lines: Vec<String>,
    /// Lines dropped from the front of `lines`.
    dropped: usize,
    link: Option<Link>,
    link_name: String,
    secret: String,
    // Held as long as the game runs, as the launcher does: one game for each data folder.
    lock: File,
}

#[derive(Debug, Clone, Serialize)]
pub struct State {
    pub running: bool,
    /// How it ended; `None` while it runs or when a signal ended it.
    pub status: Option<i32>,
    pub lines: Vec<String>,
    /// Ask with this next time to get only what is new.
    pub next: usize,
}

/// The newest installed version of each mod that `wanted` needs, and that these need.
fn needed(game: &Game, wanted: &Manifest) -> Result<Vec<Manifest>, Problem> {
    let mods = game.mods();
    let (mut found, mut open): (Vec<Manifest>, _) = (Vec::new(), wanted.depends.clone());
    while let Some(id) = open.pop() {
        if id == wanted.id || found.iter().any(|one| one.id == id) {
            continue;
        }
        let one = mods.get(&id, None).ok_or_else(|| missing(&id))?;
        // Only the launcher asks the player.
        if one.needs_permission() {
            let text = format!("Your mod needs the mod {}, which asks the player for a permission. The Studio does not start such a mod: test yours from GT Beyond.", one.name);
            return Err(Problem::new(E_NEEDS_PERMISSION, text).at("mod.toml").key("depends"));
        }
        open.extend(one.depends.iter().cloned());
        found.push(one.clone());
    }
    Ok(found)
}

/// Said of a mod that another needs and that is not there.
pub fn missing(id: &str) -> Problem {
    Problem::new(gtcore::E_DEP_MISSING, format!("The mod {id} is not installed in your GT Beyond, and this one needs it. Install it there first."))
}

/// Starts the game with the mod in `folder`, the mods it needs, `test` (the Studio's own, to try something) and nothing else. It leaves the pictures it shows in
/// `game-pictures` of `home`, the Studio's own folder. First the cars of its liveries are painted, which `job` watches and
/// can stop.
pub fn start(game: &Game, folder: &Path, test: Option<&Path>, home: &Path, job: &Job) -> Result<Running, Vec<Problem>> {
    check_library(game)?;
    let manifest = Manifest::load(std::path::absolute(folder).map_err(|e| Problem::io(folder.display(), e))?).map_err(Problem::from)?;
    let preset = game.data.join("profiles").join(PRESET);
    fs::create_dir_all(&preset).map_err(|e| Problem::io(preset.display(), e))?;

    let logs = game.data.join("logs");
    fs::create_dir_all(&logs).map_err(|e| Problem::io(logs.display(), e))?;
    let lock_file = logs.join("lock");
    let lock = File::options().write(true).create(true).truncate(false).open(&lock_file);
    let lock = lock.map_err(|e| Problem::io(lock_file.display(), e))?;
    lock.try_lock().map_err(|_| Problem::new(E_GAME_BUSY, "GT Beyond is running already. Close it first."))?;

    // The player's settings, but in a window: the Studio stands beside it.
    let (settings, text) = game_settings(&game.data);
    let settings_file = preset.join("settings.json");
    files::write_atomic(&settings_file, text.as_bytes())?;

    let mut profile = ProfileConfig::new(PRESET, "GT Beyond Studio");
    let mod_id = manifest.id.clone();
    let mut mods = needed(game, &manifest)?;
    mods.push(manifest);
    if let Some(test) = test {
        mods.push(Manifest::load(std::path::absolute(test).map_err(|e| Problem::io(test.display(), e))?).map_err(Problem::from)?);
    }
    mods.iter().for_each(|one| profile.enable(&one.id));
    let paths = LaunchPaths {
        data_root: game.data.clone(),
        standard_memstick: game.data.join("memstick"),
        settings: settings_file,
        game: game.files.clone(),
    };
    let plan = build_launch_plan(&profile, &mods, &settings, &paths).map_err(Problem::from)?;

    if let Some(cache) = &plan.made_dir {
        paint_liveries(&plan, &mod_id, game, Path::new(cache), job)?;
    }
    make_tracks(&plan, &mod_id, game, job)?;
    job.check().map_err(Problem::from)?;

    let log = PathBuf::from(&plan.log);
    let printed = log.with_extension("out.log");
    let _ = fs::remove_file(&log);
    let output = File::create(&printed).map_err(|e| Problem::io(printed.display(), e))?;
    let errors = output.try_clone().map_err(|e| Problem::io(printed.display(), e))?;
    let stdin = lock.try_clone().map_err(|e| Problem::io(lock_file.display(), e))?;
    fs::create_dir_all(&plan.cwd).map_err(|e| Problem::io(&plan.cwd, e))?;
    let secret = random()?;
    let link_name = link_name(&secret);

    let mut command = Command::new(&plan.executable);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    let child = command
        .args(plan.argv.iter().skip(1))
        .current_dir(&plan.cwd)
        .envs(&plan.env)
        .env("GT_HD_DUMP", std::path::absolute(home.join(PICTURES)).map_err(|e| Problem::io(home.display(), e))?)
        .env("GT_BEYOND_CONTROL", &link_name)
        .env("GT_BEYOND_CONTROL_SECRET", &secret)
        .stdin(Stdio::from(stdin))
        .stdout(output)
        .stderr(errors)
        .spawn()
        .map_err(|e| Problem::new(E_GAME_START, format!("The game could not be started: {}: {e}", plan.executable)))?;
    let note = home.join(NOTE);
    // Without it the game plays all the same.
    let _ = Note { link_name: link_name.clone(), secret: secret.clone(), lock: lock_file, log: log.clone(), printed: printed.clone() }.write(&note);
    Ok(Running {
        child: Some(child),
        note,
        ended: None,
        stopped: false,
        log: Tail::new(log),
        printed: Tail::new(printed),
        lines: Vec::new(),
        dropped: 0,
        link: None,
        link_name,
        secret,
        lock,
    })
}

/// Paints the cars of the mod's liveries, as the launcher does before the game starts. One that cannot be painted stops
/// the test: its author has to know.
fn paint_liveries(plan: &LaunchPlan, mod_id: &str, game: &Game, cache: &Path, job: &Job) -> Result<(), Vec<Problem>> {
    let read = || -> std::io::Result<ResolvedProfile> { Ok(serde_json::from_slice(&fs::read(&plan.profile_resolved_path)?)?) };
    let profile = read().map_err(|e| Problem::io(&plan.profile_resolved_path, e))?;
    let mut problems = carpaint::made::prepare(&profile, &game.data, cache, &carpaint::Layouts::by_this_program(), job);
    problems.retain(|problem| problem.mod_id == mod_id);
    job.check().map_err(Problem::from)?;
    let named = |found: carpaint::made::LiveryProblem| {
        let problem = Problem::new(&found.code, format!("{}: {}", found.livery.unwrap_or(found.name), found.message));
        found.id.map_or(problem.clone(), |id| problem.at(format!("{}{id}.toml", gtcore::livery::FOLDER)))
    };
    if problems.is_empty() { Ok(()) } else { Err(problems.into_iter().map(named).collect()) }
}

/// Makes the game's files of the mods' tracks, as the launcher does before the game starts. One of the author's that
/// cannot be made stops the test.
fn make_tracks(plan: &LaunchPlan, mod_id: &str, game: &Game, job: &Job) -> Result<(), Vec<Problem>> {
    let here = std::env::current_exe().map_err(|e| Problem::io("this program", e))?;
    // `job` counts cars for the window; tracks only stop with it.
    let quiet = Job::with_cancel(job.cancel.clone(), |_, _| {});
    let mut problems = trackprep::prepare_launch(plan, &game.data, &here, &quiet).map_err(Problem::from)?;
    problems.retain(|problem| problem.mod_id == mod_id);
    let named = |found: trackprep::TrackProblem| {
        Problem::new(&found.code, format!("{}: {}", found.id, found.message)).at(format!("tracks/{}/track.toml", found.id))
    };
    if problems.is_empty() { Ok(()) } else { Err(problems.into_iter().map(named).collect()) }
}

/// The game an earlier Studio started and left running. Only that game knows the secret, so a note that is out of date
/// finds nothing.
pub fn find_running(home: &Path) -> Option<Running> {
    let file = home.join(NOTE);
    let note: Note = serde_json::from_slice(&fs::read(&file).ok()?).ok()?;
    let link = Link::open(&note.link_name, &note.secret, Duration::from_millis(300), Duration::from_secs(2)).ok()?;
    let lock = File::options().write(true).open(&note.lock).ok()?;
    Some(Running {
        child: None,
        note: file,
        ended: None,
        stopped: false,
        log: Tail::new(note.log),
        printed: Tail::new(note.printed),
        lines: Vec::new(),
        dropped: 0,
        link: Some(link),
        link_name: note.link_name,
        secret: note.secret,
        lock,
    })
}

/// The player's settings with the window mode put in; as the game's own version wrote them, whatever this one knows.
fn game_settings(data: &Path) -> (GameSettings, String) {
    let held = fs::read_to_string(data.join("settings.json")).ok();
    let json = held.and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok()).filter(|v| v.is_object());
    if let Some(mut json) = json {
        json["screen_mode"] = "windowed".into();
        let text = json.to_string();
        if let Ok(known) = GameSettings::from_json(&text) {
            return (known, text);
        }
    }
    let mut fresh = GameSettings::default();
    fresh.screen_mode = ScreenMode::Windowed;
    let text = fresh.to_json();
    (fresh, text)
}

fn random() -> Result<String, Problem> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| Problem::io("random numbers", e))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn link_name(secret: &str) -> String {
    let name = format!("gt-beyond-studio-{}", &secret[..12]);
    if cfg!(windows) {
        return name;
    }
    let folder = var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(std::env::temp_dir);
    folder.join(name).to_string_lossy().into_owned()
}

impl Running {
    pub fn is_running(&mut self) -> bool {
        if self.ended.is_none() {
            self.ended = match &mut self.child {
                Some(child) => child.try_wait().ok().flatten().map(|status| status.code().unwrap_or(-1)),
                None => self.lock.try_lock().is_ok().then_some(-1),
            };
            if self.ended.is_some() {
                let _ = self.lock.unlock();
                let _ = fs::remove_file(&self.note);
            }
        }
        self.ended.is_none()
    }

    /// The log from line `from` on: what the mods and the library say and what went wrong, or `everything`.
    pub fn state(&mut self, from: usize, everything: bool) -> State {
        let running = self.is_running();
        self.log.read(!running, &mut self.lines);
        self.printed.read(!running, &mut self.lines);
        if self.lines.len() > MAX_LINES {
            let over = self.lines.len() - MAX_LINES;
            self.lines.drain(..over);
            self.dropped += over;
        }
        let next = self.dropped + self.lines.len();
        let skip = from.saturating_sub(self.dropped).min(self.lines.len());
        let lines = self.lines[skip..].iter().filter(|line| everything || is_for_authors(line)).cloned().collect();
        State { running, status: self.ended.map(|s| if self.stopped { 0 } else { s }).filter(|s| *s >= 0), lines, next }
    }

    /// One line over the test connection, and the game's answer.
    pub fn ask(&mut self, line: &str, within: Duration) -> Result<String, Problem> {
        if !self.is_running() {
            return Err(Problem::new(E_NO_GAME_RUNS, "The game is not running."));
        }
        if line.contains(['\n', '\r']) {
            return Err(Problem::new(studio_core::E_USAGE, "A command to the game is one line."));
        }
        if self.link.is_none() {
            self.link = Some(Link::open(&self.link_name, &self.secret, Duration::from_secs(20), Duration::from_secs(20))?);
        }
        let answer = self.link.as_ref().expect("opened above").ask(line, within);
        if answer.is_err() {
            self.link = None;
        }
        let answer = answer?;
        match answer.strip_prefix("error") {
            Some(why) => Err(Problem::new(E_GAME_SAID, why.trim_start_matches([':', ' ']))),
            None => Ok(answer.strip_prefix("ok").unwrap_or(&answer).trim_start().to_string()),
        }
    }

    /// Ends the game: it gets a moment to close by itself.
    pub fn stop(&mut self) {
        self.stopped |= self.is_running();
        if self.is_running() && self.ask("quit", Duration::from_secs(2)).is_ok() {
            let until = Instant::now() + Duration::from_secs(5);
            while self.is_running() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if self.is_running() {
            if let Some(child) = &mut self.child {
                let _ = child.kill();
                let _ = child.wait();
            }
            self.is_running();
        }
    }

    pub fn is_own(&self) -> bool {
        self.child.is_some()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if !cfg!(windows) && !self.is_running() {
            let _ = fs::remove_file(&self.link_name);
        }
    }
}

/// The game's own system lines (`[io]`, `[display]` ... thousands a minute) say nothing to somebody who makes a mod.
fn is_for_authors(line: &str) -> bool {
    match line.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
        Some(("mods" | "gtts" | "script", _)) => true,
        Some(_) => false,
        None => !line.starts_with("platform:") && !line.trim().is_empty(),
    }
}

/// The new whole lines of a file that another program writes.
struct Tail {
    path: PathBuf,
    at: u64,
    rest: Vec<u8>,
}

impl Tail {
    fn new(path: PathBuf) -> Tail {
        Tail { path, at: 0, rest: Vec::new() }
    }

    fn read(&mut self, last: bool, lines: &mut Vec<String>) {
        let Ok(mut file) = File::open(&self.path) else { return };
        if file.seek(SeekFrom::Start(self.at)).is_err() {
            return;
        }
        // What does not fit comes with the next call.
        self.at += file.take(4 << 20).read_to_end(&mut self.rest).unwrap_or(0) as u64;
        while let Some(end) = self.rest.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.rest.drain(..=end).collect();
            lines.push(text(&line));
        }
        if self.rest.len() > MAX_LINE || (last && !self.rest.is_empty()) {
            lines.push(text(&std::mem::take(&mut self.rest)));
        }
    }
}

fn text(line: &[u8]) -> String {
    String::from_utf8_lossy(&line[..line.len().min(MAX_LINE)]).trim_end().to_string()
}

/// The test connection. A thread owns it, because reading from a Windows pipe cannot be given a time limit.
struct Link {
    ask: Sender<String>,
    answers: Receiver<std::io::Result<String>>,
}

impl Link {
    /// The game opens it while it starts: `patience` for that, `within` for its first answer.
    fn open(name: &str, secret: &str, patience: Duration, within: Duration) -> Result<Link, Problem> {
        let until = Instant::now() + patience;
        let (reader, writer) = loop {
            match connect(name) {
                Ok(pair) => break pair,
                Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => return Err(Problem::new(E_CONNECTION, format!("The game does not answer: {e}"))),
            }
        };
        let (ask, asked) = channel::<String>();
        let (answer, answers) = channel();
        std::thread::spawn(move || {
            let (mut reader, mut writer) = (BufReader::new(reader), writer);
            for line in asked {
                let mut said = String::new();
                let done = writer.write_all(format!("{line}\n").as_bytes()).and_then(|()| match reader.read_line(&mut said) {
                    Ok(0) => Err(std::io::Error::other("the connection was closed")),
                    other => other,
                });
                let failed = done.is_err();
                if answer.send(done.map(|_| said.trim_end().to_string())).is_err() || failed {
                    return;
                }
            }
        });
        let link = Link { ask, answers };
        link.ask(&format!("auth {secret}"), within)?;
        Ok(link)
    }

    fn ask(&self, line: &str, within: Duration) -> Result<String, Problem> {
        let fail = |e: String| Problem::new(E_CONNECTION, format!("The game does not answer: {e}"));
        self.ask.send(line.to_string()).map_err(|e| fail(e.to_string()))?;
        self.answers.recv_timeout(within).map_err(|e| fail(e.to_string()))?.map_err(|e| fail(e.to_string()))
    }
}

#[cfg(unix)]
fn connect(name: &str) -> std::io::Result<(impl Read + Send + 'static, impl Write + Send + 'static)> {
    let stream = std::os::unix::net::UnixStream::connect(name)?;
    Ok((stream.try_clone()?, stream))
}

#[cfg(windows)]
fn connect(name: &str) -> std::io::Result<(impl Read + Send + 'static, impl Write + Send + 'static)> {
    let pipe = File::options().read(true).write(true).open(format!(r"\\.\pipe\{name}"))?;
    Ok((pipe.try_clone()?, pipe))
}

#[cfg(test)]
mod library_tests {
    use super::*;

    #[test]
    fn the_newest_release_listed_has_the_library_of_the_crates() {
        assert_eq!(RELEASES[RELEASES.len() - 1].1, API_VERSION, "new crates: add their release of GT Beyond to RELEASES");
    }
}
