//! Paths and files of a project. Projects come from strangers: a path stays inside, a link is not followed, and
//! nothing is read without a limit.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use gtcore::archive::{validate_entry_name, Limits};
use serde::Serialize;

use crate::{Problem, Result, E_MISSING, E_PATH};

/// The largest file a project may hold; a mod's file may have 64 MiB, a model to work on may be larger.
pub const MAX_FILE: u64 = 256 << 20;
pub const MAX_TEXT: u64 = 4 << 20;
const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 16;

/// Made by the Studio or by git; no part of the author's files.
const NOT_THE_AUTHORS: [&str; 4] = [".studio", ".git", "build", "node_modules"];

/// The place of `file` on the disk: inside the project, not through a link.
pub fn resolve(project: &Path, file: &str) -> Result<PathBuf> {
    let refuse = |why: &str| Err(Problem::new(E_PATH, format!("\"{file}\" cannot be a file of the project: {why}.")));
    if validate_entry_name(file, &Limits::default()).is_err() {
        return refuse("the name is empty, too long, leads out of the project or has characters that a mod cannot use");
    }
    if NOT_THE_AUTHORS.iter().any(|own| file.split('/').next().is_some_and(|first| first.eq_ignore_ascii_case(own))) {
        return refuse("the Studio keeps this folder for itself");
    }
    let mut path = project.to_path_buf();
    for part in file.split('/') {
        path.push(part);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return refuse("it is a link to another place");
        }
    }
    Ok(path)
}

/// One of the project's locks, `.studio/<name>`; whoever wants it too waits, in this program or another, until it is
/// dropped or its program ends.
pub struct Lock(fs::File);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub fn lock(project: &Path, name: &str) -> Result<Lock> {
    let folder = project.join(".studio");
    no_link(&folder)?;
    let path = folder.join(name);
    no_link(&path)?;
    let open = || {
        fs::create_dir_all(&folder)?;
        let file = fs::File::options().write(true).create(true).truncate(false).open(&path)?;
        file.lock()?;
        Ok(Lock(file))
    };
    open().map_err(|e: std::io::Error| Problem::io(path.display(), e))
}

/// Refuses a link where the Studio keeps files of its own: it writes and removes them, and a stranger's project must not
/// lead that elsewhere.
pub fn no_link(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        let text = format!("{} is a link to another place, and the Studio only writes into the project itself. Remove the link.", path.display());
        return Err(Problem::new(E_PATH, text));
    }
    Ok(())
}

/// [`no_link`] for a folder and everything in it; it need not be there.
pub fn no_links_in(folder: &Path) -> Result<()> {
    let mut left = vec![folder.to_path_buf()];
    while let Some(path) = left.pop() {
        no_link(&path)?;
        if path.is_dir() {
            for entry in fs::read_dir(&path).map_err(|e| Problem::io(path.display(), e))? {
                left.push(entry.map_err(|e| Problem::io(path.display(), e))?.path());
            }
        }
    }
    Ok(())
}

/// The bytes of a file, `None` when it is not there.
pub fn read_if(project: &Path, file: &str) -> Result<Option<Vec<u8>>> {
    read_path(&resolve(project, file)?, file, MAX_FILE)
}

pub fn read(project: &Path, file: &str) -> Result<Vec<u8>> {
    read_if(project, file)?.ok_or_else(|| Problem::new(E_MISSING, format!("There is no file {file} in this project.")).at(file))
}

pub fn read_text(project: &Path, file: &str) -> Result<String> {
    let bytes = read_path(&resolve(project, file)?, file, MAX_TEXT)?
        .ok_or_else(|| Problem::new(E_MISSING, format!("There is no file {file} in this project.")).at(file))?;
    String::from_utf8(bytes).map_err(|_| Problem::new(crate::E_VALUE, format!("{file} is not a text file.")).at(file))
}

/// A file anywhere on this PC that the user chose. What is of a game disc, or converted from one, is not taken.
pub fn read_outside(path: &Path) -> Result<Vec<u8>> {
    let name = path.display().to_string();
    let bytes = read_path(path, &name, MAX_FILE)?.ok_or_else(|| Problem::new(E_MISSING, format!("There is no file {name}.")))?;
    not_of_a_disc(path, &bytes)?;
    Ok(bytes)
}

/// Refuses the file at `path`, whose bytes, or first [`gtcore::disc_content::HEAD`] of them, are `bytes`, when it is of
/// a game disc.
pub fn not_of_a_disc(path: &Path, bytes: &[u8]) -> Result<()> {
    let file = path.file_name().and_then(|f| f.to_str()).unwrap_or_default();
    match gtcore::disc_content::found(file, bytes) {
        None => Ok(()),
        Some(what) => {
            let name = path.display().to_string();
            let text = format!("{name} is {what}. What comes from a game disc cannot be put into a mod.");
            Err(Problem::new(crate::E_DISC, text).at(&name))
        }
    }
}

fn read_path(path: &Path, name: &str, limit: u64) -> Result<Option<Vec<u8>>> {
    let too_big = || Problem::new(crate::E_VALUE, format!("{name} is larger than {} MB.", limit >> 20)).at(name);
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Problem::io(name, e)),
    };
    let meta = file.metadata().map_err(|e| Problem::io(name, e))?;
    if !meta.is_file() {
        return Err(Problem::new(E_PATH, format!("{name} is not a file.")).at(name));
    }
    if meta.len() > limit {
        return Err(too_big());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|e| Problem::io(name, e))?;
    if bytes.len() as u64 > limit {
        return Err(too_big());
    }
    Ok(Some(bytes))
}

/// Writes beside the target and renames, so that a crash never leaves half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let fail = |e: std::io::Error| Problem::io(path.display(), e);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(fail)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".part-{}", std::process::id()));
    let part = path.with_file_name(name);
    let written = fs::File::create(&part)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&part, path));
    written.map_err(|e| {
        let _ = fs::remove_file(&part);
        fail(e)
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileEntry {
    pub file: String,
    pub size: u64,
    /// Milliseconds since 1970.
    pub modified: u64,
}

/// The author's files, sorted by path; links are left out.
pub fn list(project: &Path) -> Result<Vec<FileEntry>> {
    let mut found = Vec::new();
    walk(project, "", 0, &mut found)?;
    found.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(found)
}

/// The files at `file`: itself, or everything in the folder of that name.
pub fn under(project: &Path, file: &str) -> Result<Vec<String>> {
    let path = resolve(project, file)?;
    if path.is_file() {
        return Ok(vec![file.to_string()]);
    }
    let mut found = Vec::new();
    if path.is_dir() {
        walk(&path, file, 1, &mut found)?;
    }
    if found.is_empty() {
        return Err(Problem::new(E_MISSING, format!("There is no file {file} in this project.")).at(file));
    }
    Ok(found.into_iter().map(|entry| entry.file).collect())
}

fn walk(folder: &Path, prefix: &str, depth: usize, found: &mut Vec<FileEntry>) -> Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    for entry in fs::read_dir(folder).map_err(|e| Problem::io(folder.display(), e))? {
        let Ok(entry) = entry else { continue };
        // A name that is not Unicode cannot be in a mod.
        let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
        let Ok(meta) = entry.path().symlink_metadata() else { continue };
        let file = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        if meta.is_dir() {
            if depth > 0 || !NOT_THE_AUTHORS.contains(&name.as_str()) {
                walk(&entry.path(), &file, depth + 1, found)?;
            }
        } else if meta.is_file() && !name.contains(".part-") {
            if found.len() == MAX_FILES {
                return Err(Problem::new(E_PATH, format!("This folder has more than {MAX_FILES} files; is it the right one?")));
            }
            let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            found.push(FileEntry { file, size: meta.len(), modified: modified.map_or(0, |d| d.as_millis() as u64) });
        }
    }
    Ok(())
}
