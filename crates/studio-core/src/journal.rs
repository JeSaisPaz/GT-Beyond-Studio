//! The undo journal: `.studio/undo.jsonl`, one JSON line per applied operation (Main's call,
//! `docs/obsidian/01 - Decisions.md`). `build/` outputs are regenerable and never journaled.

use std::io::Write;
use std::path::{Path, PathBuf};

use gtmod::json::Diagnostic;
use serde::{Deserialize, Serialize};

use crate::car;
use crate::op::OpSuccess;
use crate::{atomic_write, internal};

pub const E_JOURNAL: &str = "E_JOURNAL";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub seq: u64,
    pub op: String,
    pub reverse: Reverse,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reverse {
    /// `add_car` created this file; undo deletes it (and the directory if it became empty).
    DeleteFile { file: String },
    /// `set_car_data` changed this value; undo restores the old value and default mark.
    SetTomlValue {
        file: String,
        section: String,
        key: String,
        old: Option<f64>,
        old_defaulted: bool,
    },
}

impl Reverse {
    pub fn file(&self) -> &str {
        match self {
            Reverse::DeleteFile { file } => file,
            Reverse::SetTomlValue { file, .. } => file,
        }
    }
}

fn journal_path(project: &Path) -> PathBuf {
    project.join(".studio").join("undo.jsonl")
}

fn read_lines(project: &Path) -> Result<Vec<String>, Diagnostic> {
    match std::fs::read_to_string(journal_path(project)) {
        Ok(text) => Ok(text.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(internal(e)),
    }
}

/// Append one reverse patch to the journal.
pub fn append(project: &Path, op: &str, reverse: Reverse) -> Result<(), Diagnostic> {
    let path = journal_path(project);
    std::fs::create_dir_all(path.parent().expect("journal path has a parent")).map_err(internal)?;
    let seq = read_lines(project)?.len() as u64 + 1;
    let line = serde_json::to_string(&Entry { seq, op: op.to_string(), reverse }).map_err(internal)?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(internal)?;
    writeln!(f, "{line}").map_err(internal)?;
    Ok(())
}

/// `undo`: apply the last reverse patch and remove it from the journal.
pub fn undo_last(project: &Path) -> Result<OpSuccess, Diagnostic> {
    let mut lines = read_lines(project)?;
    let Some(last) = lines.pop() else {
        return Err(Diagnostic::simple(E_JOURNAL, "nothing to undo"));
    };
    let entry: Entry = serde_json::from_str(&last)
        .map_err(|e| Diagnostic::simple(E_JOURNAL, format!("corrupt journal line: {e}")))?;
    apply_reverse(project, &entry.reverse)?;
    let rest = lines.join("\n");
    let bytes = if rest.is_empty() { Vec::new() } else { format!("{rest}\n").into_bytes() };
    atomic_write(&journal_path(project), &bytes)?;
    Ok(OpSuccess { op: "undo".to_string(), files: vec![entry.reverse.file().to_string()] })
}

fn apply_reverse(project: &Path, reverse: &Reverse) -> Result<(), Diagnostic> {
    match reverse {
        Reverse::DeleteFile { file } => {
            let path = project.join(file);
            if path.exists() {
                std::fs::remove_file(&path).map_err(internal)?;
                // Remove the car directory only if it became empty.
                if let Some(parent) = path.parent() {
                    let _ = std::fs::remove_dir(parent);
                }
            }
            Ok(())
        }
        Reverse::SetTomlValue { file, section, key, old, old_defaulted } => {
            car::restore_value(project, file, section, key, *old, *old_defaulted)
        }
    }
}
