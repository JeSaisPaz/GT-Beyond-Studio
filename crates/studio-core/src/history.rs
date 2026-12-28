//! Every change to a project goes through [`commit`], which keeps what the files held before. `.studio/history/` has one
//! small file for each step, the contents by their hash (a model that comes back costs nothing), and `at`, the number of
//! the last step that is in effect: the steps after it are what `redo` brings back.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gtcore::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::files::{self, no_link, read_if, resolve, write_atomic, Lock};
use crate::{Change, Problem, Result};

pub const E_NOTHING_TO_UNDO: &str = "E_NOTHING_TO_UNDO";
pub const E_NOTHING_TO_REDO: &str = "E_NOTHING_TO_REDO";
/// The files are no longer what the step found: somebody else changed them.
pub const E_CHANGED_OUTSIDE: &str = "E_CHANGED_OUTSIDE";

/// The name of a step the Studio adds when files changed without it, so that undo loses nothing of them.
pub const OUTSIDE: &str = "outside";

const MAX_STEPS: usize = 500;
const MAX_BYTES: u64 = 2 << 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub number: u64,
    /// Seconds since 1970.
    pub time: u64,
    /// The command that made it.
    pub what: String,
    /// What it was about, for people: a car, a file.
    #[serde(default)]
    pub about: String,
    pub files: Vec<Kept>,
}

/// One file of a step: the hashes of what it held, `None` when it was not there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub file: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// The steps, oldest first, and the number of the last one in effect.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Steps {
    pub at: u64,
    pub steps: Vec<Step>,
}

fn folder(project: &Path) -> PathBuf {
    project.join(".studio").join("history")
}

fn step_file(project: &Path, number: u64) -> PathBuf {
    folder(project).join(format!("{number:08}.json"))
}

fn content_file(project: &Path, hash: &str) -> PathBuf {
    folder(project).join("content").join(hash)
}

/// Held while files and steps are written.
fn lock(project: &Path) -> Result<Lock> {
    let lock = files::lock(project, "lock")?;
    no_link(&folder(project))?;
    no_link(&folder(project).join("content"))?;
    Ok(lock)
}

/// To be held from reading what a change is made of until it is committed: the window, the command line and assistants
/// work on one project at once, and of two changes to the same file the later would undo the earlier.
pub fn edit(project: &Path) -> Result<Lock> {
    files::lock(project, "edit")
}

fn numbers(project: &Path) -> Vec<u64> {
    let mut found: Vec<u64> = fs::read_dir(folder(project))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".json")?.parse().ok())
        .collect();
    found.sort_unstable();
    found
}

fn at(project: &Path) -> u64 {
    fs::read_to_string(folder(project).join("at")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}

fn set_at(project: &Path, number: u64) -> Result<()> {
    write_atomic(&folder(project).join("at"), number.to_string().as_bytes())
}

fn load(project: &Path, number: u64) -> Result<Step> {
    let path = step_file(project, number);
    let bytes = fs::read(&path).map_err(|e| Problem::io(path.display(), e))?;
    serde_json::from_slice(&bytes).map_err(|e| Problem::io(path.display(), e))
}

pub fn steps(project: &Path) -> Steps {
    // A step that cannot be read is left out; undo names it when it comes to it.
    Steps { at: at(project), steps: numbers(project).into_iter().filter_map(|n| load(project, n).ok()).collect() }
}

fn keep(project: &Path, bytes: &Option<Vec<u8>>) -> Result<Option<String>> {
    let Some(bytes) = bytes else { return Ok(None) };
    let hash = sha256_hex(bytes);
    let path = content_file(project, &hash);
    if !path.is_file() {
        write_atomic(&path, bytes)?;
    }
    Ok(Some(hash))
}

fn kept(project: &Path, hash: &Option<String>) -> Result<Option<Vec<u8>>> {
    let Some(hash) = hash else { return Ok(None) };
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Problem::new(crate::E_VALUE, "The history of this project is damaged."));
    }
    let path = content_file(project, hash);
    fs::read(&path).map(Some).map_err(|e| Problem::io(path.display(), e))
}

fn put(project: &Path, file: &str, content: Option<&[u8]>) -> Result<()> {
    let path = resolve(project, file)?;
    match content {
        Some(bytes) => write_atomic(&path, bytes),
        None => {
            match fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(Problem::io(file, e)),
                _ => {}
            }
            // The folders it leaves empty go too, but not the project's own at the top (`cars`, `menus`).
            let mut folder = path.parent();
            while let Some(dir) = folder.filter(|dir| dir.parent().is_some_and(|up| up != project) && *dir != project) {
                if fs::remove_dir(dir).is_err() {
                    break;
                }
                folder = dir.parent();
            }
            Ok(())
        }
    }
}

/// Writes all of `files`; when one fails, those before it get back what they held.
fn put_all(project: &Path, files: &[(String, Option<Vec<u8>>)]) -> Result<()> {
    let mut done: Vec<(&str, Option<Vec<u8>>)> = Vec::new();
    for (file, content) in files {
        let step = read_if(project, file).and_then(|held| {
            put(project, file, content.as_deref())?;
            Ok(held)
        });
        match step {
            Ok(held) => done.push((file, held)),
            Err(e) => {
                for (file, held) in done.iter().rev() {
                    let _ = put(project, file, held.as_deref());
                }
                return Err(e);
            }
        }
    }
    Ok(())
}

fn add(project: &Path, what: &str, about: &str, files: Vec<Kept>) -> Result<Step> {
    let last = at(project);
    for number in numbers(project).into_iter().filter(|n| *n > last) {
        let _ = fs::remove_file(step_file(project, number));
    }
    let step = Step { number: last + 1, time: now(), what: what.into(), about: about.into(), files };
    write_atomic(&step_file(project, step.number), &serde_json::to_vec(&step).expect("a step is JSON"))?;
    Ok(step)
}

/// Puts a step in after the one in effect. The steps taken back stay behind it, and the first of them that has one of its
/// files goes on from what it left there.
fn insert_outside(project: &Path, files: Vec<Kept>) -> Result<Step> {
    let last = at(project);
    let mut later = Vec::new();
    for number in numbers(project).into_iter().filter(|n| *n > last) {
        later.push(load(project, number)?);
    }
    for outside in &files {
        if let Some(next) = later.iter_mut().flat_map(|step| &mut step.files).find(|k| k.file == outside.file) {
            next.before = outside.after.clone();
        }
    }
    let save = |step: &Step| write_atomic(&step_file(project, step.number), &serde_json::to_vec(step).expect("a step is JSON"));
    // From the last on, so that none is written over before it has its new place.
    for step in later.iter_mut().rev() {
        step.number += 1;
        save(step)?;
    }
    let step = Step { number: last + 1, time: now(), what: OUTSIDE.into(), about: String::new(), files };
    save(&step)?;
    Ok(step)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Makes `changes` to the project as one step. Files that already hold what they shall are left alone; the answer names
/// the changed ones and is empty when there were none.
pub fn commit(project: &Path, what: &str, about: &str, changes: Vec<Change>) -> Result<Vec<String>> {
    let _lock = lock(project)?;
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    let mut contents = Vec::new();
    for Change { file, content } in changes {
        if !seen.insert(file.clone()) {
            return Err(Problem::new(crate::E_VALUE, format!("{file} is named twice in one step.")));
        }
        let before = read_if(project, &file)?;
        if before != content {
            files.push(Kept { before: keep(project, &before)?, after: keep(project, &content)?, file: file.clone() });
            contents.push((file, content));
        }
    }
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let step = add(project, what, about, files)?;
    if let Err(e) = put_all(project, &contents) {
        let _ = fs::remove_file(step_file(project, step.number));
        return Err(e);
    }
    set_at(project, step.number)?;
    tidy(project);
    Ok(contents.into_iter().map(|(file, _)| file).collect())
}

/// Takes the last step back. Files of it that changed without the Studio since then come back first, as a step of their
/// own, so nothing is lost; the number of the step in effect stays the same then.
pub fn undo(project: &Path) -> Result<Step> {
    let _lock = lock(project)?;
    let last = at(project);
    if last == 0 || !step_file(project, last).is_file() {
        return Err(Problem::new(E_NOTHING_TO_UNDO, "There is nothing to undo."));
    }
    let mut step = load(project, last)?;
    let mut outside = Vec::new();
    for kept in &step.files {
        let now = read_if(project, &kept.file)?;
        if now.as_deref().map(sha256_hex) != kept.after {
            outside.push(Kept { file: kept.file.clone(), before: kept.after.clone(), after: keep(project, &now)? });
        }
    }
    if !outside.is_empty() {
        step = insert_outside(project, outside)?;
    }
    let mut files = Vec::new();
    for k in &step.files {
        files.push((k.file.clone(), kept(project, &k.before)?));
    }
    put_all(project, &files)?;
    set_at(project, step.number - 1)?;
    Ok(step)
}

/// Makes the step again that was taken back last.
pub fn redo(project: &Path) -> Result<Step> {
    let _lock = lock(project)?;
    let next = at(project) + 1;
    if !step_file(project, next).is_file() {
        return Err(Problem::new(E_NOTHING_TO_REDO, "There is nothing to redo."));
    }
    let step = load(project, next)?;
    let mut files = Vec::new();
    for k in &step.files {
        if read_if(project, &k.file)?.as_deref().map(sha256_hex) != k.before {
            let text = format!("{} was changed by another program, so this step cannot be made again.", k.file);
            return Err(Problem::new(E_CHANGED_OUTSIDE, text).at(&k.file));
        }
        files.push((k.file.clone(), kept(project, &k.after)?));
    }
    put_all(project, &files)?;
    set_at(project, next)?;
    Ok(step)
}

/// Forgets the oldest steps when there are too many, and the contents no step names any more.
fn tidy(project: &Path) {
    let steps = steps(project).steps;
    let sizes: std::collections::BTreeMap<String, u64> = fs::read_dir(folder(project).join("content"))
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let e = e.ok()?;
            Some((e.file_name().to_str()?.to_string(), e.metadata().ok()?.len()))
        })
        .collect();
    // From the newest back, as long as there is room; the newest stays in any case.
    let mut named = BTreeSet::new();
    let mut bytes = 0;
    let mut keep = 0;
    for step in steps.iter().rev() {
        for hash in step.files.iter().flat_map(|k| [&k.before, &k.after]).flatten() {
            if named.insert(hash.clone()) {
                bytes += sizes.get(hash).copied().unwrap_or(0);
            }
        }
        if keep > 0 && (keep == MAX_STEPS || bytes > MAX_BYTES) {
            break;
        }
        keep += 1;
    }
    let (old, kept) = steps.split_at(steps.len() - keep);
    if old.is_empty() {
        // Contents of redo steps that `add` dropped are found by the next clean-up.
        return;
    }
    let named: BTreeSet<&String> = kept.iter().flat_map(|s| &s.files).flat_map(|k| [&k.before, &k.after]).flatten().collect();
    for step in old {
        let _ = fs::remove_file(step_file(project, step.number));
    }
    for hash in sizes.keys().filter(|hash| !named.contains(hash)) {
        let _ = fs::remove_file(content_file(project, hash));
    }
}
