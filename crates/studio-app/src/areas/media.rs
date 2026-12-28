//! Helpers shared by the pictures and sounds areas: problems, changes, names and source files.

use std::collections::BTreeSet;
use std::path::Path;

use studio_import::Helper;
use studio_media::{Fit, SoundFormat};

use crate::{Answer, Studio};

pub fn problem(one: studio_media::Problem) -> studio_core::Problem {
    studio_core::Problem {
        code: one.code,
        message: one.message,
        file: one.file,
        line: one.line.map(|n| n as u32),
        column: one.column.map(|n| n as u32),
        key: one.key,
        severity: one.severity.map(|s| match s {
            studio_media::Severity::Error => "error".into(),
            studio_media::Severity::Warning => "warning".into(),
        }),
    }
}

pub fn changes(all: Vec<studio_media::Change>) -> Vec<studio_core::Change> {
    all.into_iter().map(|change| match change {
        studio_media::Change::Put { file, bytes } => studio_core::Change::put(file, bytes),
        studio_media::Change::Remove { file } => studio_core::Change::remove(file),
    }).collect()
}

pub fn readers() -> Helper {
    Helper::new(studio_import::Limits::default())
}

/// The name the file had and its bytes, for a file the user chose anywhere on this PC.
pub fn source(path: &Path) -> Result<(String, Vec<u8>), Vec<studio_core::Problem>> {
    let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
        vec![studio_core::Problem::new(studio_core::E_VALUE, "This file has no name.")]
    })?;
    let bytes = studio_core::files::read_outside(path).map_err(|p| vec![p])?;
    Ok((name.to_string(), bytes))
}

pub fn fit(text: &str) -> Result<Fit, studio_core::Problem> {
    match text {
        "crop" => Ok(Fit::Crop),
        "contain" => Ok(Fit::Contain),
        _ => Err(studio_core::Problem::new(studio_core::E_VALUE, "Fit must be crop or contain.")),
    }
}

pub fn sound_format(text: &str) -> Result<SoundFormat, studio_core::Problem> {
    match text {
        "auto" => Ok(SoundFormat::Auto),
        "ogg" => Ok(SoundFormat::Ogg),
        "wav" => Ok(SoundFormat::Wav),
        _ => Err(studio_core::Problem::new(studio_core::E_VALUE, "Format must be auto, ogg or wav.")),
    }
}

/// A name the game accepts, made from the source file's name, that no picture or sound of the mod has yet.
pub fn free_name(source_name: &str, picture: bool, taken: &BTreeSet<String>) -> String {
    let max = if picture { 32 } else { 100 };
    let stem = Path::new(source_name).file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let mut base: String = stem.chars().map(|c| {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-') { c } else { '_' }
    }).collect();
    if !base.as_bytes().first().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        base = format!("{}_{base}", if picture { "picture" } else { "sound" });
    }
    if base.is_empty() { base = if picture { "picture".into() } else { "sound".into() }; }
    base.truncate(max);
    if !taken.contains(&base) { return base; }
    for n in 2..10_000 {
        let suffix = format!("_{n}");
        let keep = max.saturating_sub(suffix.len()).max(1);
        let candidate = format!("{}{suffix}", &base[..base.floor_char_boundary(keep)]);
        if !taken.contains(&candidate) { return candidate; }
    }
    base
}

/// Takes the new content of the project and gives the answer of a command that changed it.
pub fn committed(studio: &Studio, what: &str, about: &str, changes: Vec<studio_media::Change>) -> Answer {
    studio.commit(what, about, self::changes(changes))
}
