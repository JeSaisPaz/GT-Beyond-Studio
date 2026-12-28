//! `championships/<id>.toml`: plain data, located problems and readable GTTS generation.
//!
//! `parse`/`render` are the text interface used by the Studio. Path functions are conveniences;
//! the crate never writes anywhere except the explicit output passed to `save`.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use toml_edit::Document;

mod check;
mod courses;
mod render;
mod script;

pub use check::{check, check_all};
pub use courses::{Course, courses};
pub use render::{render, try_render};
pub use script::{ScriptParts, parts, permissions, tiles, to_script, try_to_script};

const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// A stable, located problem. `key` uses zero-based array indices, as in `rounds.2.laps`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Problem {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
}

impl Problem {
    pub(crate) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            file: None,
            line: None,
            column: None,
            key: None,
            severity: None,
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(file) = &self.file {
            write!(f, "{file}")?;
            if let Some(line) = self.line {
                write!(f, ":{line}")?;
                if let Some(column) = self.column {
                    write!(f, ":{column}")?;
                }
            }
            write!(f, ": ")?;
        }
        if let Some(key) = &self.key {
            write!(f, "{key}: ")?;
        }
        f.write_str(&self.message)
    }
}

impl std::error::Error for Problem {}

/// A car supplied by the caller's catalogue. `colours` is the number sold for that car.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CarInfo {
    pub id: String,
    pub maker: String,
    pub colours: u32,
}

/// The catalogues against which a file is checked. No game or disc is read by this crate.
#[derive(Debug, Clone, Copy)]
pub struct Lists<'a> {
    pub cars: Option<&'a [CarInfo]>,
    pub courses: &'a [String],
    pub pictures: Option<&'a [String]>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Once,
    Always,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    #[serde(default)]
    pub cars: Option<Vec<String>>,
    #[serde(default)]
    pub makers: Option<Vec<String>>,
    #[serde(default)]
    pub max_power_ps: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Opponent {
    pub car: String,
    pub skill: i64,
    #[serde(default)]
    pub colour: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub course: String,
    #[serde(default)]
    pub reverse: bool,
    pub laps: i64,
    #[serde(default)]
    pub player_car: Option<String>,
    #[serde(default)]
    pub opponents: Vec<Opponent>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Prize {
    #[serde(default)]
    pub credits: Option<i64>,
    #[serde(default)]
    pub car: Option<String>,
}

/// The owned JSON/TOML model. Source metadata is skipped by serde and ignored by equality.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChampionshipData {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub picture: Option<String>,
    #[serde(default)]
    pub drivers: Vec<String>,
    #[serde(default)]
    pub entry_fee: Option<i64>,
    #[serde(default)]
    pub repeat: Repeat,
    pub points: Vec<i64>,
    #[serde(default)]
    pub entry: Entry,
    pub rounds: Vec<Round>,
    #[serde(default)]
    pub prizes: Vec<Prize>,
    #[serde(skip)]
    pub(crate) source: Option<String>,
    #[serde(skip)]
    pub(crate) file: Option<String>,
}

impl ChampionshipData {
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl PartialEq for ChampionshipData {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.name == other.name
            && self.description == other.description
            && self.picture == other.picture
            && self.drivers == other.drivers
            && self.entry_fee == other.entry_fee
            && self.repeat == other.repeat
            && self.points == other.points
            && self.entry == other.entry
            && self.rounds == other.rounds
            && self.prizes == other.prizes
    }
}

impl Eq for ChampionshipData {}

pub(crate) fn line_column(source: &str, mut at: usize) -> (usize, usize) {
    at = at.min(source.len());
    while at > 0 && !source.is_char_boundary(at) {
        at -= 1;
    }
    let before = &source[..at];
    let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = before.rsplit_once('\n').map_or(before, |(_, tail)| tail).chars().count() + 1;
    (line, column)
}

pub(crate) fn located(
    code: &str,
    message: impl Into<String>,
    file: Option<&str>,
    source: &str,
    span: Option<std::ops::Range<usize>>,
    key: Option<String>,
) -> Problem {
    let (line, column) = span.map(|span| line_column(source, span.start)).unzip();
    Problem {
        code: code.into(),
        message: message.into(),
        file: file.map(str::to_owned),
        line,
        column,
        key,
        severity: None,
    }
}

fn quoted<'a>(message: &'a str) -> Option<&'a str> {
    message.split('`').nth(1)
}

fn schema_message(message: &str) -> String {
    if message.starts_with("invalid type:") {
        let expected = if message.contains("expected i64") {
            "a whole number"
        } else if message.contains("expected a string") {
            "text"
        } else if message.contains("expected a boolean") {
            "true or false"
        } else if message.contains("expected a sequence") {
            "a list"
        } else {
            "the type shown in the manual"
        };
        return format!("this value has the wrong type; use {expected} here");
    }
    if message.starts_with("missing field") {
        return format!("missing required field '{}'; add it", quoted(message).unwrap_or("unknown"));
    }
    if message.starts_with("unknown field") {
        return format!("unknown field '{}'; remove it", quoted(message).unwrap_or("unknown"));
    }
    if message.starts_with("unknown variant") {
        return format!("unknown value '{}'; use 'once' or 'always'", quoted(message).unwrap_or("unknown"));
    }
    message.to_string()
}

fn schema_problem(text: &str, error: &toml_edit::de::Error) -> Problem {
    let message = error.message();
    let key = if message.starts_with("missing field") || message.starts_with("unknown field") {
        quoted(message).map(str::to_owned)
    } else {
        None
    };
    located("E_CHAMP_SCHEMA", schema_message(message), None, text, error.span(), key)
}

/// Parse TOML text. The id is deliberately not a TOML field; path `load` takes it from the name.
pub fn parse(text: &str) -> Result<ChampionshipData, Vec<Problem>> {
    if text.len() > MAX_FILE_BYTES as usize {
        return Err(vec![Problem::new("E_CHAMP_IO", "the file is larger than 1 MiB")]);
    }
    let document = text.parse::<Document<String>>().map_err(|error| {
        vec![located("E_CHAMP_TOML", error.message(), None, text, error.span(), None)]
    })?;
    if let Some(item) = document.as_table().get("id") {
        return Err(vec![located(
            "E_CHAMP_SCHEMA",
            "unknown field `id`; the id comes from the championship's file name",
            None,
            text,
            item.span(),
            Some("id".into()),
        )]);
    }
    let mut data: ChampionshipData = toml_edit::de::from_document(document)
        .map_err(|error| vec![schema_problem(text, &error)])?;
    data.source = Some(text.to_string());
    Ok(data)
}

fn read_text(path: &Path) -> Result<String, Problem> {
    let file = path.to_string_lossy().into_owned();
    let io_error = |error: std::io::Error| {
        let mut problem = Problem::new("E_CHAMP_IO", format!("cannot read this file: {error}"));
        problem.file = Some(file.clone());
        problem
    };
    let input = fs::File::open(path).map_err(io_error)?;
    let mut bytes = Vec::new();
    input.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(io_error)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        let mut problem = Problem::new("E_CHAMP_IO", "the file is larger than 1 MiB");
        problem.file = Some(file);
        return Err(problem);
    }
    String::from_utf8(bytes).map_err(|_| {
        let mut problem = Problem::new("E_CHAMP_IO", "the file is not UTF-8 text");
        problem.file = Some(file);
        problem
    })
}

/// Read a file and take its id from `<id>.toml`. Library rules are checked separately by `check`.
pub fn load(path: impl AsRef<Path>) -> Result<ChampionshipData, Vec<Problem>> {
    let path = path.as_ref();
    let text = read_text(path).map_err(|error| vec![error])?;
    let mut data = parse(&text).map_err(|errors| {
        errors
            .into_iter()
            .map(|mut problem| {
                if problem.file.is_none() {
                    problem.file = Some(path.to_string_lossy().into_owned());
                }
                problem
            })
            .collect::<Vec<_>>()
    })?;
    data.id = path.file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    data.file = Some(path.to_string_lossy().into_owned());
    Ok(data)
}

/// Render and atomically write only the explicit output path. The Studio normally calls `render`.
pub fn save(data: &ChampionshipData, path: impl AsRef<Path>) -> Result<(), Problem> {
    let path = path.as_ref();
    let old = if path.exists() { read_text(path)? } else { String::new() };
    let rendered = try_render(&old, data).map_err(|errors| {
        errors.into_iter().next().unwrap_or_else(|| Problem::new("E_CHAMP_SCHEMA", "cannot render the championship"))
    })?;
    let file = path.to_string_lossy().into_owned();
    let name = path.file_name().map_or_else(|| "championship.toml".into(), |name| name.to_string_lossy());
    let temporary = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut output = OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        output.write_all(rendered.as_bytes())?;
        output.sync_all()?;
        drop(output);
        fs::rename(&temporary, path)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        let mut problem = Problem::new("E_CHAMP_IO", format!("cannot save this file: {error}"));
        problem.file = Some(file);
        return Err(problem);
    }
    Ok(())
}
