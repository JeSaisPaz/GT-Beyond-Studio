//! Everything the Studio can do, as named commands. The window, `gtstudio` and the AI connection call
//! [`Studio::call`] and know the commands from [`Studio::commands`]; none of them has a list of its own.
//!
//! An area is one file in `areas/` and one line in `areas/mod.rs`. `docs/obsidian/30 - Operations.md` says how.

pub mod areas;
pub mod build;
pub mod game;
mod letters;
mod settings;

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Map, Value};
use studio_core::{history, Change, Problem, E_USAGE};

pub use settings::Settings;

/// What a command answers: a value, or every problem that stopped it.
pub type Answer = Result<Value, Vec<Problem>>;

/// One command as the command line and an assistant see it.
#[derive(Debug, Clone, Serialize)]
pub struct Command {
    pub area: &'static str,
    pub name: String,
    pub about: String,
    /// JSON schema of its fields.
    pub fields: Map<String, Value>,
}

type Checks = fn(&str, &str) -> Vec<Problem>;
type Builds = fn(&Studio, &Path, &mut build::Stage) -> Result<(), Vec<Problem>>;

pub struct Area {
    commands: Vec<Command>,
    run: Box<dyn Fn(&Studio, Value) -> Answer + Send + Sync>,
    checks: Option<Checks>,
    builds: Option<Builds>,
    reads: &'static [&'static str],
}

impl Area {
    /// An area from its `fn run(&Studio, Do) -> Answer`; the variants of `Do` are its commands.
    pub fn new<Do: DeserializeOwned + JsonSchema + 'static>(name: &'static str, run: fn(&Studio, Do) -> Answer) -> Area {
        let schema = schemars::schema_for!(Do).to_value();
        let shared = schema.get("$defs").cloned();
        let commands = schema["oneOf"].as_array().into_iter().flatten().map(|one| {
            let mut fields = one.as_object().cloned().unwrap_or_default();
            let about = fields.remove("description").and_then(|d| d.as_str().map(str::to_string)).unwrap_or_default();
            let mut command = String::new();
            if let Some(properties) = fields.get_mut("properties").and_then(Value::as_object_mut) {
                command = properties.remove("do").and_then(|d| d["const"].as_str().map(str::to_string)).unwrap_or_default();
            }
            if let Some(required) = fields.get_mut("required").and_then(Value::as_array_mut) {
                required.retain(|name| name != "do");
            }
            if let Some(shared) = &shared {
                fields.insert("$defs".into(), shared.clone());
            }
            Command { area: name, name: command, about: about.replace('\n', " "), fields }
        });
        let commands = commands.collect();
        let run = Box::new(move |studio: &Studio, value| {
            let command = serde_json::from_value(value).map_err(|e| vec![Problem::new(E_USAGE, e.to_string())])?;
            run(studio, command)
        });
        Area { commands, run, checks: None, builds: None, reads: &[] }
    }

    /// `(file, text) -> problems` for the files the area knows; nothing for others.
    pub fn checks(mut self, checks: Checks) -> Area {
        self.checks = Some(checks);
        self
    }

    /// The commands that change no file of the open project. Every other one has the project to itself while it runs, so
    /// that nothing changes between what it reads and what it writes; one that is forgotten here only waits needlessly.
    pub fn reads(mut self, commands: &'static [&'static str]) -> Area {
        debug_assert!(commands.iter().all(|name| self.commands.iter().any(|c| c.name == *name)));
        self.reads = commands;
        self
    }

    /// What the area adds to the finished mod.
    pub fn builds(mut self, builds: Builds) -> Area {
        self.builds = Some(builds);
        self
    }
}

pub struct Studio {
    areas: Vec<Area>,
    folder: PathBuf,
    project: Mutex<Option<PathBuf>>,
    game: Mutex<Option<game::Running>>,
    looked_for_game: Once,
    kept: Mutex<HashMap<TypeId, Arc<Mutex<dyn Any + Send>>>>,
    work: Mutex<Work>,
}

#[derive(Default)]
struct Work {
    commands: usize,
    paused: bool,
}

/// While this lives no command starts.
pub struct Paused<'a>(&'a Studio);

impl Drop for Paused<'_> {
    fn drop(&mut self) {
        self.0.work().paused = false;
    }
}

struct AtWork<'a>(&'a Studio);

impl Drop for AtWork<'_> {
    fn drop(&mut self) {
        self.0.work().commands -= 1;
    }
}

impl Studio {
    /// `folder` holds the Studio's own settings; `None` = the place the system has for them.
    pub fn new(folder: Option<PathBuf>) -> Studio {
        Studio {
            areas: areas::all(),
            folder: folder.unwrap_or_else(settings::folder),
            project: Mutex::default(),
            game: Mutex::default(),
            looked_for_game: Once::new(),
            kept: Mutex::default(),
            work: Mutex::default(),
        }
    }

    pub fn commands(&self) -> impl Iterator<Item = &Command> {
        self.areas.iter().flat_map(|area| &area.commands)
    }

    /// Runs the command `name` with the JSON object `fields`. A command does not call another one: it may wait for itself.
    pub fn call(&self, name: &str, fields: Value) -> Answer {
        let usage = |text: String| Err(vec![Problem::new(E_USAGE, text)]);
        let known = |area: &&Area| area.commands.iter().any(|c| c.name == name);
        let Some(area) = self.areas.iter().find(known) else {
            return usage(format!("There is no command \"{name}\"."));
        };
        let mut fields = match fields {
            Value::Object(fields) => fields,
            Value::Null => Map::new(),
            _ => return usage(format!("The fields of {name} are a JSON object.")),
        };
        let properties = area.commands.iter().find(|c| c.name == name).and_then(|c| c.fields.get("properties"));
        let names: Vec<&str> = properties.and_then(Value::as_object).into_iter().flat_map(|p| p.keys()).map(String::as_str).collect();
        if let Some(other) = fields.keys().find(|field| !names.contains(&field.as_str())) {
            return usage(format!("{name} has no field \"{other}\"; its fields are: {}.", names.join(", ")));
        }
        fields.insert("do".into(), name.into());
        let mut work = self.work();
        if work.paused {
            return Err(vec![Problem::new("E_UPDATING", "The Studio is being updated. Wait until it has started again.")]);
        }
        work.commands += 1;
        drop(work);
        let _at_work = AtWork(self);
        // Without a project the command says so itself.
        let changes = self.project().ok().filter(|_| !area.reads.contains(&name));
        let _edit = changes.map(|project| history::edit(&project)).transpose()?;
        (area.run)(self, Value::Object(fields))
    }

    /// The answer as window, command line and assistant get it: `{ok, command, value?, problems}`.
    pub fn reply(&self, name: &str, fields: Value) -> Value {
        match self.call(name, fields) {
            Ok(value) => json!({ "ok": true, "command": name, "value": value, "problems": [] }),
            Err(problems) => json!({ "ok": false, "command": name, "problems": problems }),
        }
    }

    /// The folder of the open project.
    pub fn project(&self) -> Result<PathBuf, Problem> {
        let none = || Problem::new("E_NO_PROJECT", "No project is open.");
        self.project.lock().unwrap_or_else(PoisonError::into_inner).clone().ok_or_else(none)
    }

    /// Opens a project for a single command or an assistant; the list of recent ones stays as it is.
    pub fn use_project(&self, folder: &Path) -> Result<(), Problem> {
        let folder = std::path::absolute(folder).map_err(|e| Problem::io(folder.display(), e))?;
        studio_core::project::check_is_project(&folder)?;
        self.set_project(Some(folder));
        areas::cars::mark_copies(self);
        Ok(())
    }

    fn set_project(&self, folder: Option<PathBuf>) {
        *self.project.lock().unwrap_or_else(PoisonError::into_inner) = folder;
    }

    /// Something of an area that lives longer than a command: a language service, a debugger. Each area has a type of its
    /// own for it, which begins as its default. Another command that wants the same waits meanwhile.
    pub fn keep<T: Default + Send + 'static, R>(&self, work: impl FnOnce(&mut T) -> R) -> R {
        let mut all = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let one = all.entry(TypeId::of::<T>()).or_insert_with(|| Arc::new(Mutex::new(T::default()))).clone();
        drop(all);
        let mut one = one.lock().unwrap_or_else(PoisonError::into_inner);
        work((&mut *one as &mut dyn Any).downcast_mut::<T>().expect("kept by its type"))
    }

    fn game(&self) -> MutexGuard<'_, Option<game::Running>> {
        self.game.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes over a game that an earlier Studio left running; looked for once.
    fn find_running_game(&self) {
        self.looked_for_game.call_once(|| *self.game() = game::find_running(&self.folder));
    }

    /// The last thing a window or a connection does: the game it started ends with it.
    pub fn close(&self) {
        if let Some(game) = self.game().as_mut().filter(|game| game.is_own()) {
            game.stop();
        }
    }

    pub fn game_running(&self) -> bool {
        self.game().as_mut().is_some_and(game::Running::is_running)
    }

    fn work(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps every command back until the answer is dropped, to replace the program. The window asks something all the
    /// time, so it waits for commands at work; `None` when they take longer than `within`, or while the game runs.
    pub fn pause(&self, within: Duration) -> Option<Paused<'_>> {
        let until = Instant::now() + within;
        loop {
            let mut work = self.work();
            if work.paused || self.game_running() {
                return None;
            }
            if work.commands == 0 {
                work.paused = true;
                return Some(Paused(self));
            }
            drop(work);
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Everything wrong with a file of the project, by the core and by each area that knows it.
    pub fn check_file(&self, file: &str, text: &str) -> Vec<Problem> {
        let mut problems = studio_core::project::check_file(file, text);
        // An area reads its file after the core could read it as TOML.
        if problems.is_empty() {
            problems.extend(self.areas.iter().filter_map(|a| a.checks).flat_map(|checks| checks(file, text)));
        }
        problems
    }

    /// Changes the open project as one step that can be undone. The answer of every command that changes files.
    pub fn commit(&self, what: &str, about: &str, changes: Vec<Change>) -> Answer {
        let files = history::commit(&self.project()?, what, about, changes)?;
        Ok(json!({ "files": files }))
    }

    fn game_pictures(&self) -> PathBuf {
        self.folder.join(game::PICTURES)
    }

    pub fn settings(&self) -> Settings {
        Settings::load(&self.folder)
    }

    fn change_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings, Problem> {
        let mut settings = self.settings();
        change(&mut settings);
        settings.save(&self.folder)?;
        Ok(settings)
    }
}

/// First thing in `main`, before any thread: does the work of the hidden modes in which this same program reads foreign
/// files, locked in, or lays out the paint of a stranger's car (`Some` is its exit code), and else finds the kit.
pub fn start(args: &[String]) -> Option<i32> {
    match args {
        [mode, rest @ ..] if mode == "import-helper" => Some(studio_import::helper_main(rest)),
        [mode, rest @ ..] if mode == trackprep::HELPER_MODE => Some(trackprep::helper_main(rest)),
        [mode] if mode == carpaint::LAY_OUT => Some(carpaint::lay_out_for_another()),
        _ => {
            studio_core::kit::init();
            None
        }
    }
}

/// `$BROWSER`, else the system's. Nothing happens without one.
pub fn open_in_browser(address: &str) {
    let mut command = match std::env::var_os("BROWSER").filter(|b| !b.is_empty()) {
        Some(browser) => process::Command::new(browser),
        None if cfg!(windows) => {
            let mut command = process::Command::new("rundll32");
            command.arg("url.dll,FileProtocolHandler");
            command
        }
        None => process::Command::new("xdg-open"),
    };
    // Stdout belongs to the answer of the command line and to the assistant's connection.
    let child = command.arg(address).stdin(process::Stdio::null()).stdout(process::Stdio::null()).stderr(process::Stdio::null()).spawn();
    if let Ok(mut child) = child {
        std::thread::spawn(move || drop(child.wait()));
    }
}

/// A value as JSON; the types here all can.
pub fn value(of: impl Serialize) -> Answer {
    serde_json::to_value(of).map_err(|e| vec![Problem::new(studio_core::E_IO, e.to_string())])
}
