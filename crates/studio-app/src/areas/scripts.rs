//! Scripts: the editor's language service, the headless debugger and the project's versions.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use studio_core::{files, kit, Change, Problem};
use studio_debug::{BreakpointInfo, Session, StateSnapshot, Status, ValueRef};
use studio_git::DiffTarget;
use studio_lang::{LanguageClient, LanguagePaths};

use crate::{Answer, Studio};

const WAIT: Duration = Duration::from_secs(5);
const LANG_WAIT: Duration = Duration::from_secs(15);
const RUN_STEPS: u64 = 1_000_000;
const MANIFEST: &str = include_str!("../../../../tools/lang/gtts-manifest.json");
const GTTS_DECLARATIONS: &str = include_str!("../../../../tools/lang/gtts.d.ts");
const GTTS_LIB: &str = include_str!("../../../../tools/lang/gtts-lib.d.ts");

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// What is wrong with the scripts, from the language service.
    LangErrors { file: String, text: String },
    /// What can be typed at this place of a script.
    LangComplete { file: String, text: String, line: usize, column: usize },
    /// Help for the name at this place.
    LangHover { file: String, text: String, line: usize, column: usize },
    /// The parameters of the call at this place.
    LangSignature { file: String, text: String, line: usize, column: usize },
    /// Where the name at this place is declared.
    LangDefinition { file: String, text: String, line: usize, column: usize },
    /// Rename the name at this place and every use of it, as one step that can be undone.
    LangRename { file: String, text: String, line: usize, column: usize, new_name: String },
    /// Read the scripts from disk again: after a save, or a change by another program.
    LangReload,
    /// The lines of a built-in declaration around a place; for a definition that is not a project file.
    LangPeekDeclaration {
        file: String,
        #[serde(default)]
        line: Option<usize>,
        #[serde(default)]
        offset: Option<usize>,
    },
    /// The game events a script can wait for, with their fields.
    EventList,
    /// Set or take away a point where the script stops, at a line of a file.
    DebugBreak { file: String, line: u32, on: bool },
    /// Build the script and open the debugger for it.
    DebugStart { file: String },
    /// Run the script, or go on after a stop. Runs it from the start again when it has ended.
    DebugRun { file: String },
    /// Ask a running script to stop at its next instruction.
    DebugPause,
    /// One step: `over` the line, `into` a function, or `out` of one.
    DebugStep { mode: String, #[serde(default)] file: Option<String> },
    /// Fire a game event at the script's handlers.
    DebugFire { event: String, #[serde(default)] fields: Option<Value>, #[serde(default)] file: Option<String> },
    /// End the debugger session.
    DebugStop,
    /// What the debugger shows now, or null when no session is open.
    DebugState,
    /// More of a value of a stopped script: one stack frame or one object.
    DebugValues {
        #[serde(default)]
        frame: Option<usize>,
        #[serde(default)]
        object: Option<usize>,
        #[serde(default)]
        depth: Option<usize>,
    },
    /// The versions of the project, newest first.
    VersionList,
    /// Save what changed as a new version, with a message.
    VersionSave { message: String },
    /// What changed in one version, or in one file now.
    VersionDiff { #[serde(default)] commit: Option<String>, #[serde(default)] file: Option<String> },
    /// Who changed each line of a file last.
    VersionBlame { file: String },
    /// The text of a file in one version.
    VersionFile { commit: String, file: String },
    /// Bring a file back to how it was in one version.
    VersionRestore { commit: String, file: String },
}

#[derive(Debug, Serialize)]
pub struct EventField {
    name: String,
    kind: String,
    type_text: String,
    doc: String,
    choices: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct EventInfo {
    name: String,
    about: String,
    fields: Vec<EventField>,
}

#[derive(Clone, Serialize)]
struct PointView {
    id: u32,
    file: String,
    line: u32,
    requested_line: u32,
    moved: bool,
}

struct DebugRun {
    project: PathBuf,
    file: String,
    session: Session,
    applied: Mutex<BTreeMap<(String, u32), BreakpointInfo>>,
}

/// What the scripts area keeps longer than one command; `Studio::keep` holds it.
#[derive(Default)]
pub(crate) struct Sessions {
    lang: Option<(PathBuf, LanguageClient)>,
    debug: Option<Arc<DebugRun>>,
    points: BTreeMap<String, BTreeSet<u32>>,
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::LangErrors { file, text } => with_lang(studio, |client, _| {
            let found = client.errors(&file, &text, LANG_WAIT).map_err(language_problem)?;
            let problems: Vec<Problem> = found.into_iter().map(language_problem_to_core).collect();
            Ok(json!(problems))
        }),
        Do::LangComplete { file, text, line, column } => with_lang(studio, |client, _| {
            let done = client.complete(&file, &text, (line, column), LANG_WAIT).map_err(language_problem)?;
            crate::value(done)
        }),
        Do::LangHover { file, text, line, column } => with_lang(studio, |client, _| {
            let found = client.hover(&file, &text, (line, column), LANG_WAIT).map_err(language_problem)?;
            crate::value(found)
        }),
        Do::LangSignature { file, text, line, column } => with_lang(studio, |client, _| {
            let found = client.signature(&file, &text, (line, column), LANG_WAIT).map_err(language_problem)?;
            crate::value(found)
        }),
        Do::LangDefinition { file, text, line, column } => with_lang(studio, |client, _| {
            let found = client.definition(&file, &text, (line, column), LANG_WAIT).map_err(language_problem)?;
            crate::value(found)
        }),
        Do::LangRename { file, text, line, column, new_name } => {
            let edits = with_lang(studio, |client, _| {
                let edits = client.rename(&file, &text, (line, column), &new_name, LANG_WAIT).map_err(language_problem)?;
                crate::value(edits)
            })?;
            apply_rename(studio, &file, &text, &new_name, edits)
        }
        Do::LangReload => with_lang(studio, |client, _| {
            client.request("reload", json!({}), LANG_WAIT).map_err(language_problem)
        }),
        Do::LangPeekDeclaration { file, line, offset } => peek_declaration(&file, line, offset),
        Do::EventList => Ok(json!({ "events": event_infos() })),
        Do::DebugBreak { file, line, on } => debug_break(studio, &file, line, on),
        Do::DebugStart { file } => {
            let project = studio.project()?;
            let run = open_debug(studio, &project, &file)?;
            let state = localized_state(run.session.state(WAIT).map_err(debug_problem)?);
            Ok(json!({ "state": state, "breakpoints": points_of(&run) }))
        }
        Do::DebugRun { file } => debug_run(studio, &file),
        Do::DebugPause => {
            let run = studio.keep(|s: &mut Sessions| s.debug.clone());
            if let Some(run) = run {
                run.session.pause();
                Ok(json!({ "paused": true }))
            } else {
                Ok(json!({ "paused": false }))
            }
        }
        Do::DebugStep { mode, file } => debug_step(studio, &mode, file.as_deref()),
        Do::DebugFire { event, fields, file } => debug_fire(studio, &event, fields, file.as_deref()),
        Do::DebugStop => {
            let run = studio.keep(|s: &mut Sessions| s.debug.take());
            if let Some(run) = run {
                run.session.pause();
            }
            Ok(json!({ "state": Value::Null }))
        }
        Do::DebugState => {
            let run = studio.keep(|s: &mut Sessions| s.debug.clone());
            match run {
                Some(run) => {
                    let state = localized_state(run.session.state(WAIT).map_err(debug_problem)?);
                    Ok(json!({ "state": state }))
                }
                None => Ok(json!({ "state": Value::Null })),
            }
        }
        Do::DebugValues { frame, object, depth } => {
            let run = studio.keep(|s: &mut Sessions| s.debug.clone());
            let Some(run) = run else {
                return Err(Problem::new("E_NO_DEBUG", "The debugger has no session open.").into());
            };
            let target = match (frame, object) {
                (Some(frame), _) => ValueRef::Frame(frame),
                (_, Some(object)) => ValueRef::Object(object),
                _ => return Err(Problem::new(studio_core::E_USAGE, "Give a frame or an object.").into()),
            };
            let values = run.session.values(target, depth.unwrap_or(4).clamp(1, 16), WAIT).map_err(debug_problem)?;
            crate::value(values)
        }
        Do::VersionList => version_list(studio),
        Do::VersionSave { message } => version_save(studio, &message),
        Do::VersionDiff { commit, file } => version_diff(studio, commit.as_deref(), file.as_deref()),
        Do::VersionBlame { file } => {
            let project = studio.project()?;
            let git = git_path(studio);
            let lines = with_repository(&project, git.as_deref(), || studio_git::blame(&project, git.as_deref(), Path::new(&file)))?;
            crate::value(lines)
        }
        Do::VersionFile { commit, file } => {
            let project = studio.project()?;
            let git = git_path(studio);
            let content = with_repository(&project, git.as_deref(), || studio_git::content_at(&project, git.as_deref(), Path::new(&file), &commit));
            match content {
                Ok(bytes) => Ok(json!({ "text": String::from_utf8_lossy(&bytes), "missing": false })),
                Err(problems) if problems.len() == 1 && problems[0].code == "E_GIT" && problems[0].message.to_ascii_lowercase().contains("does not exist") => {
                    Ok(json!({ "text": Value::Null, "missing": true }))
                }
                Err(problems) => Err(problems),
            }
        }
        Do::VersionRestore { commit, file } => {
            let project = studio.project()?;
            let git = git_path(studio);
            let old = with_repository(&project, git.as_deref(), || studio_git::content_at(&project, git.as_deref(), Path::new(&file), &commit))?;
            studio.commit("version_restore", &file, vec![Change::put(file.as_str(), old)])
        }
    }
}

// ---- Language service ----

fn language_problem(error: studio_lang::LanguageError) -> Vec<Problem> {
    vec![Problem::new("E_LANGUAGE", error.to_string())]
}

fn language_problem_to_core(problem: studio_lang::Problem) -> Problem {
    Problem {
        code: problem.code,
        message: problem.message,
        file: problem.file,
        line: problem.line.map(|n| n as u32),
        column: problem.column.map(|n| n as u32),
        key: None,
        severity: problem.severity.map(|s| match s {
            studio_lang::Severity::Error => "error".to_string(),
            studio_lang::Severity::Warning => "warning".to_string(),
        }),
    }
}

fn lang_folder() -> PathBuf {
    // Development only: a released program holds no folder of the PC it was built on.
    #[cfg(debug_assertions)]
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lang");
    #[cfg(not(debug_assertions))]
    let dev = PathBuf::from("tools/lang");
    let exe = std::env::current_exe().ok();
    let beside = exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let candidates = [
        kit::folder().map(|folder| folder.join("tools/lang")),
        beside.clone().map(|folder| folder.join("tools/lang")),
        beside.clone().and_then(|folder| folder.parent().map(|up| up.join("lib/gt-beyond-studio/kit/tools/lang"))),
        Some(dev.clone()),
    ];
    candidates.into_iter().flatten().find(|folder| folder.join("server.mjs").is_file()).unwrap_or(dev)
}

fn language_paths() -> LanguagePaths {
    let lang = lang_folder();
    // The compiler recognises the library's declarations by their folder (`api/gtts.d.ts`).
    let api = kit::root().join("api");
    let declarations = if api.join("gtts.d.ts").is_file() && api.join("gtts-lib.d.ts").is_file() { api } else { lang.clone() };
    LanguagePaths {
        node: Some(kit::node()),
        server: Some(lang.join("server.mjs")),
        compiler: Some(kit::root().join("tools/gtts")),
        declarations: Some(declarations),
    }
}

fn with_lang<T>(studio: &Studio, work: impl FnOnce(&mut LanguageClient, &Path) -> Result<T, Vec<Problem>>) -> Result<T, Vec<Problem>> {
    let project = studio.project()?;
    studio.keep(|s: &mut Sessions| {
        let stale = s.lang.as_ref().is_none_or(|(folder, _)| folder != &project);
        if stale {
            s.lang = None;
            let client = LanguageClient::start(language_paths(), &project).map_err(language_problem)?;
            s.lang = Some((project.clone(), client));
        }
        let (_, client) = s.lang.as_mut().expect("language client was just started");
        work(client, &project)
    })
}

fn script_path(project: &Path, file: &str) -> Result<PathBuf, Problem> {
    if !(file.starts_with("scripts/") && file.ends_with(".ts")) || file.contains('\\') {
        return Err(Problem::new(studio_core::E_VALUE, format!("{file} is not a script of this mod.")).at(file));
    }
    files::resolve(project, file)
}

fn apply_rename(studio: &Studio, active: &str, active_text: &str, new_name: &str, edits_value: Value) -> Answer {
    let edits: Vec<studio_lang::TextEdit> = serde_json::from_value(edits_value)
        .map_err(|e| vec![Problem::new(studio_core::E_IO, e.to_string())])?;
    if edits.is_empty() {
        return Err(vec![Problem::new("E_NOTHING_RENAME", "There is nothing to rename at this place.")]);
    }
    let project = studio.project()?;
    let mut by_file: BTreeMap<String, Vec<studio_lang::TextEdit>> = BTreeMap::new();
    for edit in edits {
        by_file.entry(edit.file.clone()).or_default().push(edit);
    }
    let mut changes = Vec::new();
    for (file, mut list) in by_file {
        if file.starts_with("types/") {
            return Err(vec![Problem::new("E_RENAME_LIBRARY", "This name belongs to the game's library, so it cannot be renamed.")]);
        }
        script_path(&project, &file)?;
        let mut text = if file == active {
            active_text.to_string()
        } else {
            files::read_text(&project, &file)?
        };
        list.sort_by(|a, b| b.start.cmp(&a.start).then(b.end.cmp(&a.end)));
        for edit in list {
            if edit.start > edit.end || edit.end > text.len() || !text.is_char_boundary(edit.start) || !text.is_char_boundary(edit.end) {
                return Err(vec![Problem::new("E_LANGUAGE", "The language service gave an edit outside the text.")]);
            }
            text.replace_range(edit.start..edit.end, &edit.text);
        }
        changes.push(Change::put(file, text));
    }
    studio.commit("rename_symbol", new_name, changes)
}

fn peek_declaration(file: &str, line: Option<usize>, offset: Option<usize>) -> Answer {
    let text = match file {
        "types/gtts.d.ts" => GTTS_DECLARATIONS,
        "types/gtts-lib.d.ts" => GTTS_LIB,
        other => return Err(vec![Problem::new(studio_core::E_MISSING, format!("There is no built-in declaration {other}."))]),
    };
    let lines: Vec<&str> = text.lines().collect();
    let wanted = match (line, offset) {
        (Some(line), _) => line,
        (None, Some(offset)) => {
            let mut at = offset.min(text.len());
            while at > 0 && !text.is_char_boundary(at) {
                at -= 1;
            }
            text[..at].matches('\n').count() + 1
        }
        _ => 1,
    };
    let line = wanted.clamp(1, lines.len().max(1));
    let start = line.saturating_sub(8).max(1);
    let end = (line + 14).min(lines.len());
    Ok(json!({ "file": file, "line": line, "start": start, "text": lines[start - 1..end].join("\n") }))
}

// ---- Game events ----

fn event_infos() -> &'static Vec<EventInfo> {
    static INFOS: OnceLock<Vec<EventInfo>> = OnceLock::new();
    INFOS.get_or_init(|| {
        let manifest: Value = serde_json::from_str(MANIFEST).unwrap_or(Value::Null);
        let modules = manifest["modules"].as_array().cloned().unwrap_or_default();
        let Some(events_module) = modules.into_iter().find(|module| module["id"] == "gtts:events") else {
            return Vec::new();
        };
        let types = events_module["types"].as_array().cloned().unwrap_or_default();
        let mut infos = Vec::new();
        for name in events_module["events"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let payload = name.split('_').map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                    None => String::new(),
                }
            }).collect::<String>() + "Payload";
            let kind_of = types.iter().find(|item| item["name"] == payload).cloned().unwrap_or(Value::Null);
            let about = kind_of["doc"].as_str().unwrap_or_default().to_string();
            let mut fields = Vec::new();
            for field in kind_of["fields"].as_array().into_iter().flatten() {
                let field_name = field["name"].as_str().unwrap_or_default().to_string();
                if field_name == "kind" {
                    continue;
                }
                let type_text = field["type"].as_str().unwrap_or("string").to_string();
                let (kind, choices) = field_kind(&type_text, &types);
                fields.push(EventField {
                    name: field_name,
                    kind,
                    type_text,
                    doc: field["doc"].as_str().unwrap_or_default().to_string(),
                    choices,
                });
            }
            infos.push(EventInfo { name: name.to_string(), about, fields });
        }
        infos
    })
}

fn field_kind(type_text: &str, types: &[Value]) -> (String, Vec<String>) {
    match type_text {
        "boolean" | "bool" => ("bool".to_string(), Vec::new()),
        "int" | "long" | "uint" | "ulong" | "float" | "double" | "number" => ("number".to_string(), Vec::new()),
        "string" => ("string".to_string(), Vec::new()),
        _ => {
            if type_text.contains('"') {
                let choices: Vec<String> = type_text
                    .split('|')
                    .filter_map(|part| {
                        let trimmed = part.trim();
                        trimmed.strip_prefix('"')?.strip_suffix('"').map(str::to_string)
                    })
                    .collect();
                if !choices.is_empty() {
                    return ("choice".to_string(), choices);
                }
            }
            if let Some(kind) = types.iter().find(|item| item["name"] == type_text) {
                let members: Vec<String> = kind["members"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(str::to_string)).collect();
                if !members.is_empty() {
                    if kind["kind"] == "union" && members.iter().all(|m| !m.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
                        return ("choice".to_string(), members);
                    }
                    return ("choice".to_string(), members);
                }
            }
            ("string".to_string(), Vec::new())
        }
    }
}

// ---- Debugger ----

fn debug_problem(error: studio_debug::DebugError) -> Vec<Problem> {
    vec![Problem::new(&error.code, error.message)]
}

/// The built module names scripts relative to the scripts folder; the Studio names them from the project.
fn source_name(file: &str) -> &str {
    file.strip_prefix("scripts/").unwrap_or(file)
}

fn project_file(file: &str) -> String {
    if file.is_empty() || file.starts_with("scripts/") {
        file.to_string()
    } else {
        format!("scripts/{file}")
    }
}

fn localized_state(mut state: StateSnapshot) -> StateSnapshot {
    if let Some(location) = state.location.as_mut() {
        location.file = project_file(&location.file);
    }
    for frame in state.call_stack.iter_mut() {
        frame.file = project_file(&frame.file);
    }
    state
}

fn open_debug(studio: &Studio, project: &Path, file: &str) -> Result<Arc<DebugRun>, Vec<Problem>> {
    script_path(project, file)?;
    let desired = studio.keep(|s: &mut Sessions| s.points.clone());
    let held = crate::build::hold(project)?;
    crate::build::build(studio, project, &held)?;
    let stem = file.strip_suffix(".ts").unwrap_or(file);
    let adc = crate::build::folder(project).join("build/adc").join(format!("{stem}.adc"));
    if !adc.is_file() {
        return Err(vec![Problem::new("E_DEBUG_BUILD", "The script was not built, so the debugger cannot open it.").at(file)]);
    }
    let session = Session::open(&adc, None, Duration::from_secs(10)).map_err(debug_problem)?;
    drop(held);
    let run = Arc::new(DebugRun {
        project: project.to_path_buf(),
        file: file.to_string(),
        session,
        applied: Mutex::new(BTreeMap::new()),
    });
    let mut applied = run.applied.lock().unwrap_or_else(|e| e.into_inner());
    for (point_file, lines) in &desired {
        for line in lines {
            if let Ok(info) = run.session.set_breakpoint(source_name(point_file), *line, WAIT) {
                applied.insert((point_file.clone(), *line), info);
            }
        }
    }
    drop(applied);
    studio.keep(|s: &mut Sessions| {
        s.debug = Some(run.clone());
    });
    Ok(run)
}

fn points_of(run: &DebugRun) -> Vec<PointView> {
    let applied = run.applied.lock().unwrap_or_else(|e| e.into_inner());
    applied
        .iter()
        .map(|((file, requested), info)| PointView {
            id: info.id,
            file: file.clone(),
            line: info.line,
            requested_line: *requested,
            moved: info.moved,
        })
        .collect()
}

fn points_of_desired(studio: &Studio) -> Vec<PointView> {
    let (run, desired) = studio.keep(|s: &mut Sessions| (s.debug.clone(), s.points.clone()));
    if let Some(run) = run {
        let applied = run.applied.lock().unwrap_or_else(|e| e.into_inner());
        let mut points = Vec::new();
        for (file, lines) in desired {
            for line in lines {
                let info = applied.get(&(file.clone(), line));
                points.push(match info {
                    Some(info) => PointView { id: info.id, file: file.clone(), line: info.line, requested_line: line, moved: info.moved },
                    None => PointView { id: 0, file: file.clone(), line, requested_line: line, moved: false },
                });
            }
        }
        return points;
    }
    desired.into_iter().flat_map(|(file, lines)| lines.into_iter().map(move |line| PointView { id: 0, file: file.clone(), line, requested_line: line, moved: false })).collect()
}

fn matching_debug(studio: &Studio, project: &Path, file: &str) -> Option<Arc<DebugRun>> {
    studio.keep(|s: &mut Sessions| {
        s.debug.as_ref().filter(|run| run.project == project && run.file == file).cloned()
    })
}

fn debug_break(studio: &Studio, file: &str, line: u32, on: bool) -> Answer {
    let project = studio.project()?;
    if line == 0 {
        return Err(vec![Problem::new("BAD_LINE", "A line starts at 1.")]);
    }
    if on {
        script_path(&project, file)?;
    }
    let run = studio.keep(|s: &mut Sessions| {
        if on {
            s.points.entry(file.to_string()).or_default().insert(line);
        } else {
            if let Some(lines) = s.points.get_mut(file) {
                lines.remove(&line);
                if lines.is_empty() {
                    s.points.remove(file);
                }
            }
        }
        s.debug.as_ref().filter(|run| run.project == project && run.file == file).cloned()
    });
    if let Some(run) = run {
        if on {
            match run.session.set_breakpoint(source_name(file), line, WAIT) {
                Ok(info) => {
                    let mut applied = run.applied.lock().unwrap_or_else(|e| e.into_inner());
                    applied.insert((file.to_string(), line), info);
                }
                Err(error) => {
                    studio.keep(|s: &mut Sessions| {
                        if let Some(lines) = s.points.get_mut(file) {
                            lines.remove(&line);
                            if lines.is_empty() {
                                s.points.remove(file);
                            }
                        }
                    });
                    return Err(debug_problem(error));
                }
            }
        } else {
            let mut applied = run.applied.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(info) = applied.remove(&(file.to_string(), line)) {
                run.session.clear_breakpoint(info.id, WAIT).map_err(debug_problem)?;
            }
        }
    }
    Ok(json!({ "breakpoints": points_of_desired(studio) }))
}

fn run_state(run: &DebugRun, result: Result<StateSnapshot, studio_debug::DebugError>) -> Result<StateSnapshot, Vec<Problem>> {
    match result {
        Ok(state) => Ok(localized_state(state)),
        Err(error) => match run.session.state(WAIT) {
            Ok(state) => Ok(localized_state(state)),
            Err(_) => Err(debug_problem(error)),
        },
    }
}

fn debug_run(studio: &Studio, file: &str) -> Answer {
    let project = studio.project()?;
    let existing = matching_debug(studio, &project, file);
    let run = match existing {
        Some(run) => {
            let state = run.session.state(WAIT).map_err(debug_problem)?;
            if matches!(state.status, Status::Done | Status::Error) {
                open_debug(studio, &project, file)?
            } else {
                run
            }
        }
        None => open_debug(studio, &project, file)?,
    };
    let state = run_state(&run, run.session.run(RUN_STEPS, WAIT))?;
    Ok(json!({ "state": state, "breakpoints": points_of(&run) }))
}

fn debug_step(studio: &Studio, mode: &str, file: Option<&str>) -> Answer {
    let project = studio.project()?;
    let mode = match mode {
        "over" => studio_debug::StepMode::Over,
        "into" => studio_debug::StepMode::Into,
        "out" => studio_debug::StepMode::Out,
        _ => return Err(vec![Problem::new(studio_core::E_USAGE, "A step is over, into or out.")]),
    };
    let run = match file.map(|file| matching_debug(studio, &project, file)).flatten() {
        Some(run) => run,
        None => {
            let file = file.ok_or_else(|| vec![Problem::new(studio_core::E_USAGE, "A step needs the script to debug.")])?;
            open_debug(studio, &project, file)?
        }
    };
    let result = match mode {
        studio_debug::StepMode::Over => run.session.step_over(RUN_STEPS, WAIT),
        studio_debug::StepMode::Into => run.session.step_in(RUN_STEPS, WAIT),
        studio_debug::StepMode::Out => run.session.step_out(RUN_STEPS, WAIT),
    };
    let state = run_state(&run, result)?;
    Ok(json!({ "state": state }))
}

fn debug_fire(studio: &Studio, event: &str, fields: Option<Value>, file: Option<&str>) -> Answer {
    let project = studio.project()?;
    let run = match file.map(|file| matching_debug(studio, &project, file)).flatten() {
        Some(run) => run,
        None => {
            let file = file.ok_or_else(|| vec![Problem::new(studio_core::E_USAGE, "Firing an event needs the script to debug.")])?;
            open_debug(studio, &project, file)?
        }
    };
    let current = run.session.state(WAIT).map_err(debug_problem)?;
    if current.status == Status::Ready {
        let _ = run.session.run(RUN_STEPS, WAIT);
        let after = localized_state(run.session.state(WAIT).map_err(debug_problem)?);
        if after.status == Status::Error {
            return Ok(json!({ "handlers": 0, "state": after, "error": after.error }));
        }
    }
    let fields = fields.unwrap_or_else(|| json!({}));
    match run.session.fire(event, fields, RUN_STEPS, WAIT) {
        Ok(mut outcome) => {
            outcome.state = localized_state(outcome.state);
            crate::value(outcome)
        }
        Err(error) => {
            let state = localized_state(run.session.state(WAIT).map_err(debug_problem)?);
            Ok(json!({
                "handlers": 0,
                "state": state,
                "error": { "code": error.code, "message": error.message },
            }))
        }
    }
}

// ---- Versions ----

fn git_path(studio: &Studio) -> Option<PathBuf> {
    studio.settings().git
}

fn git_problem(problem: studio_git::Problem) -> Vec<Problem> {
    vec![Problem { code: problem.code, message: problem.message, ..Default::default() }]
}

fn with_repository<T>(project: &Path, git: Option<&Path>, work: impl Fn() -> Result<T, studio_git::Problem>) -> Result<T, Vec<Problem>> {
    match work() {
        Err(problem) if problem.code == "E_NOT_REPOSITORY" || problem.code == "E_FOREIGN_REPOSITORY" => {
            studio_git::init(project, git).map_err(git_problem)?;
            work().map_err(git_problem)
        }
        other => other.map_err(git_problem),
    }
}

fn version_list(studio: &Studio) -> Answer {
    let project = studio.project()?;
    let git = git_path(studio);
    let mut versions = with_repository(&project, git.as_deref(), || studio_git::log(&project, git.as_deref(), None, 100))?;
    versions.sort_by(|a, b| b.date.cmp(&a.date).then(b.id.cmp(&a.id)));
    Ok(json!({ "versions": versions }))
}

fn version_save(studio: &Studio, message: &str) -> Answer {
    let message = message.trim();
    if message.is_empty() {
        return Err(vec![Problem::new(studio_core::E_VALUE, "A version needs a message.")]);
    }
    let project = studio.project()?;
    let git = git_path(studio);
    let status = with_repository(&project, git.as_deref(), || studio_git::status(&project, git.as_deref()))?;
    let mut paths = BTreeSet::new();
    for entry in status.entries {
        paths.insert(PathBuf::from(entry.path));
        if let Some(original) = entry.original_path {
            paths.insert(PathBuf::from(original));
        }
    }
    if paths.is_empty() {
        return Err(vec![Problem::new("E_NOTHING_TO_SAVE", "There is nothing new to save.")]);
    }
    let paths: Vec<PathBuf> = paths.into_iter().collect();
    let commit = with_repository(&project, git.as_deref(), || studio_git::commit(&project, git.as_deref(), message, &paths))?;
    let mut versions = with_repository(&project, git.as_deref(), || studio_git::log(&project, git.as_deref(), None, 100))?;
    versions.sort_by(|a, b| b.date.cmp(&a.date).then(b.id.cmp(&a.id)));
    Ok(json!({ "commit": commit, "versions": versions }))
}

fn version_diff(studio: &Studio, commit: Option<&str>, file: Option<&str>) -> Answer {
    let project = studio.project()?;
    let git = git_path(studio);
    let target = match (commit, file) {
        (Some(commit), _) => DiffTarget::Commit(commit),
        (None, Some(file)) => DiffTarget::File(Path::new(file)),
        _ => return Err(vec![Problem::new(studio_core::E_USAGE, "Give a version or a file.")]),
    };
    let diff = with_repository(&project, git.as_deref(), || studio_git::diff(&project, git.as_deref(), target))?;
    crate::value(diff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_events_come_with_their_fields() {
        let events = event_infos();
        assert!(events.iter().any(|info| info.name == "menu_open"));
        let menu = events.iter().find(|info| info.name == "menu_open").unwrap();
        let field = menu.fields.iter().find(|field| field.name == "menuId").unwrap();
        assert_eq!(field.kind, "string");
        assert!(!menu.fields.iter().any(|field| field.name == "kind"));
        let frame = events.iter().find(|info| info.name == "frame").unwrap();
        let place = frame.fields.iter().find(|field| field.name == "place").unwrap();
        assert_eq!(place.kind, "choice");
        assert_eq!(place.choices, ["menu", "race", "replay"]);
        assert!(events.iter().any(|info| info.name == "race_finish" && info.fields.iter().any(|f| f.kind == "bool")));
    }

    #[test]
    fn a_built_in_declaration_shows_the_lines_around_a_place() {
        let answer = peek_declaration("types/gtts.d.ts", Some(10), None).unwrap();
        assert!(answer["text"].as_str().unwrap().contains("declare module"));
        let by_offset = peek_declaration("types/gtts.d.ts", None, Some(0)).unwrap();
        assert_eq!(by_offset["line"], 1);
        assert!(peek_declaration("types/none.d.ts", Some(1), None).is_err());
    }
}
