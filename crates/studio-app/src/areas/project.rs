//! The project itself: open, look, change any file, undo, check, build.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use studio_core::set::{dotted, set, Key};
use studio_core::{files, history, kit, project, Change, Problem};

use crate::{build, game, settings, value, Answer, Studio};

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// Make a new mod in an empty or new folder and open it.
    NewProject {
        /// Absent: a folder named as the id in `GT Beyond mods` among the user's documents.
        folder: Option<PathBuf>,
        /// 1 to 64 small letters, digits, `.`, `_` or `-`; it names the mod for good.
        id: String,
        name: String,
        author: String,
    },
    /// Open the mod in this folder.
    OpenProject { folder: PathBuf },
    CloseProject,
    /// The open mod: its name, files and cars, what can be undone.
    ProjectInfo,
    /// A number that changes when any file of the project changes, whoever changed it.
    ProjectRevision,
    /// The mods opened last.
    RecentProjects,
    /// Take a folder out of the list of recent mods. The mod itself stays.
    ForgetProject { folder: PathBuf },
    /// Set one value of a .toml file of the project; comments stay. The file is checked first.
    Set {
        file: String,
        /// Names, and places in lists from 0: ["wheels", "fl", "radius"].
        #[schemars(with = "Vec<Value>")]
        key: Vec<Key>,
        /// null takes the value out.
        #[serde(default)]
        value: Value,
    },
    /// The text of a file of the project.
    ReadFile { file: String },
    /// Write a text file of the project. The answer says what is wrong with it; it is saved all the same.
    WriteFile { file: String, text: String },
    /// Copy a file from this PC into the project.
    PutFile {
        /// Its name in the project.
        file: String,
        source: PathBuf,
    },
    /// Take a file or a folder out of the project.
    Remove { file: String },
    /// Give a file or a folder another name.
    Rename { file: String, to: String },
    /// Take the last change back.
    Undo,
    /// Make the change again that was taken back last.
    Redo,
    /// The changes made with the Studio; `at` is the number of the last one in effect.
    History,
    /// Look for everything that is wrong with the mod.
    Check,
    /// Build the mod into build/mod.
    Build,
    /// The Studio's own settings.
    ReadSettings,
    /// Change one of the Studio's settings: language, author, game, blender or git.
    SetSetting { name: String, value: Option<String> },
    /// Whether everything the Studio needs is there: the game, node, the script compiler, git.
    Doctor,
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::NewProject { folder, id, name, author } => {
            let folder = folder.unwrap_or_else(|| settings::mods_folder().join(&id));
            project::create(&folder, &id, &name, &author)?;
            studio.change_settings(|s| s.author = Some(author))?;
            open(studio, &folder)
        }
        Do::OpenProject { folder } => open(studio, &folder),
        Do::CloseProject => {
            studio.set_project(None);
            Ok(Value::Null)
        }
        Do::ProjectInfo => info(studio),
        Do::ProjectRevision => value(revision(&studio.project()?)?),
        Do::RecentProjects => {
            let recent = studio.settings().recent.into_iter().map(|folder| {
                let manifest = gtcore::Manifest::load(&folder).ok();
                json!({
                    "folder": folder, "there": folder.join("mod.toml").is_file(),
                    "id": manifest.as_ref().map(|m| &m.id), "name": manifest.as_ref().map(|m| &m.name),
                })
            });
            Ok(recent.collect())
        }
        Do::ForgetProject { folder } => value(studio.change_settings(|s| s.recent.retain(|p| *p != folder))?.recent),
        Do::Set { file, key, value } => {
            let old = files::read_text(&studio.project()?, &file)?;
            let text = set(&file, &old, &key, &value)?;
            if file.starts_with("cars/") && file.ends_with("/car.toml") {
                if let (Some(Key::Name(section)), Some(Key::Name(field))) = (key.first(), key.get(1)) {
                    if section == "car" && field == "like" {
                        if let Value::String(like) = &value {
                            super::cars::check_like(studio, like)?;
                        }
                    }
                }
            }
            let wrong: Vec<Problem> = studio.check_file(&file, &text).into_iter().filter(Problem::is_error).collect();
            // A file that was wrong before can be mended value by value.
            if !wrong.is_empty() && wrong.len() >= studio.check_file(&file, &old).len().max(1) {
                return Err(wrong);
            }
            studio.commit("set", &format!("{file} {}", dotted(&key)), vec![Change::put(file, text)])
        }
        Do::ReadFile { file } => value(files::read_text(&studio.project()?, &file)?),
        Do::WriteFile { file, text } => {
            let problems = studio.check_file(&file, &text);
            let mut done = studio.commit("write_file", &file, vec![Change::put(file.as_str(), text)])?;
            done["problems"] = value(problems)?;
            Ok(done)
        }
        Do::PutFile { file, source } => {
            let bytes = files::read_outside(&source)?;
            studio.commit("put_file", &file, vec![Change::put(file.as_str(), bytes)])
        }
        Do::Remove { file } => {
            let all = files::under(&studio.project()?, &file)?;
            studio.commit("remove", &file, all.into_iter().map(Change::remove).collect())
        }
        Do::Rename { file, to } => rename(studio, &file, &to),
        Do::Undo => {
            let undone = history::undo(&studio.project()?)?;
            let at = undone.number - 1;
            step(undone, at)
        }
        Do::Redo => {
            let done = history::redo(&studio.project()?)?;
            let at = done.number;
            step(done, at)
        }
        Do::History => value(history::steps(&studio.project()?)),
        Do::Check => {
            let project = studio.project()?;
            build::check_work(studio, &project, &build::hold(&project)?)
        }
        Do::Build => {
            let project = studio.project()?;
            build::build(studio, &project, &build::hold(&project)?)
        }
        Do::ReadSettings => {
            let mut settings = value(studio.settings())?;
            settings["mods"] = value(settings::mods_folder())?;
            Ok(settings)
        }
        Do::SetSetting { name, value: new } => {
            let path = new.clone().map(PathBuf::from);
            let settings = match name.as_str() {
                "language" => studio.change_settings(|s| s.language = new)?,
                "author" => studio.change_settings(|s| s.author = new)?,
                "game" => studio.change_settings(|s| s.game = path)?,
                "blender" => studio.change_settings(|s| s.blender = path)?,
                "git" => studio.change_settings(|s| s.git = path)?,
                _ => return Err(vec![Problem::new(studio_core::E_USAGE, format!("There is no setting \"{name}\"."))]),
            };
            value(settings)
        }
        Do::Doctor => Ok(doctor(studio)),
    }
}

/// `at` is the number of the last step in effect now.
fn step(step: history::Step, at: u64) -> Answer {
    let files: Vec<String> = step.files.iter().map(|k| k.file.clone()).collect();
    Ok(json!({ "files": files, "what": step.what, "about": step.about, "at": at }))
}

fn open(studio: &Studio, folder: &Path) -> Answer {
    let folder = std::path::absolute(folder).map_err(|e| Problem::io(folder.display(), e))?;
    project::check_is_project(&folder)?;
    studio.set_project(Some(folder.clone()));
    super::cars::mark_copies(studio);
    studio.change_settings(|s| s.opened(&folder))?;
    info(studio)
}

fn revision(project: &Path) -> Result<String, Problem> {
    let mut hash = DefaultHasher::new();
    for entry in files::list(project)? {
        (entry.file, entry.size, entry.modified).hash(&mut hash);
    }
    history::steps(project).at.hash(&mut hash);
    Ok(format!("{:016x}", hash.finish()))
}

fn info(studio: &Studio) -> Answer {
    let folder = studio.project()?;
    let all = files::list(&folder)?;
    let text = files::read_text(&folder, "mod.toml")?;
    let manifest = gtcore::Manifest::parse_str(&text);
    let history = history::steps(&folder);
    Ok(json!({
        "folder": folder,
        "revision": revision(&folder)?,
        "id": manifest.as_ref().map(|m| m.id.clone()).unwrap_or_default(),
        "manifest": manifest.as_ref().ok(),
        "problems": studio.check_file("mod.toml", &text),
        "cars": project::cars(&folder, &all),
        "brands": project::brands(&folder, &all),
        "liveries": project::liveries(&folder, &all),
        "tracks": project::tracks(&folder, &all),
        "files": all,
        "can_undo": history.at > 0,
        "can_redo": history.steps.last().is_some_and(|last| last.number > history.at),
    }))
}

fn rename(studio: &Studio, file: &str, to: &str) -> Answer {
    let project = studio.project()?;
    files::resolve(&project, to)?;
    if files::under(&project, to).is_ok() {
        return Err(vec![Problem::new(studio_core::E_EXISTS, format!("{to} is there already.")).at(to)]);
    }
    let mut changes = Vec::new();
    for old in files::under(&project, file)? {
        let new = format!("{to}{}", &old[file.len()..]);
        changes.push(Change::put(new, files::read(&project, &old)?));
        changes.push(Change::remove(old));
    }
    studio.commit("rename", &format!("{file} -> {to}"), changes)
}

fn doctor(studio: &Studio) -> Value {
    let settings = studio.settings();
    let version = |program: &Path| {
        let said = Command::new(program).arg("--version").output().ok()?;
        said.status.success().then(|| String::from_utf8_lossy(&said.stdout).trim().to_string())
    };
    let compiler = kit::root().join("tools/gtts/gtts.mjs");
    let git = settings.git.clone().unwrap_or_else(|| "git".into());
    json!([
        { "name": "game", "ok": game::find(&settings).is_ok(), "detail": match game::find(&settings) {
            Ok(game) => game.program.display().to_string(),
            Err(problem) => problem.message,
        } },
        { "name": "node", "ok": version(&kit::node()).is_some(), "detail": version(&kit::node()) },
        { "name": "compiler", "ok": compiler.is_file(), "detail": project::api_version().ok() },
        { "name": "git", "ok": version(&git).is_some(), "detail": version(&git) },
    ])
}
