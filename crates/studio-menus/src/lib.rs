//! Menu pages as checked TOML, readable GTTS and the game's own screen layout.

mod file;
mod layout;
mod model;
mod script;
mod validate;

pub use file::{load, parse, render, save, PageFile, MAX_PAGE_FILE_BYTES};
pub use layout::{layout, LayoutRect, RectPart, PAGE_HEIGHT, PAGE_LEFT, PAGE_TOP, PAGE_WIDTH};
pub use model::{Action, Align, IconButton, Item, ItemKind, ItemValue, Page, Shape, Tile};
pub use script::{parts, permissions, tiles, to_script, try_to_script, ScriptParts};
pub use validate::check;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

pub type Diagnostic = Problem;

impl Problem {
    pub fn new(place: impl Into<String>, message: impl Into<String>) -> Self {
        let place = place.into();
        let is_file = place.contains('/') || place.contains('\\') || place.ends_with(".toml");
        Self {
            code: "E_MENU".into(),
            message: message.into(),
            file: is_file.then(|| place.clone()),
            line: None,
            column: None,
            key: (!is_file).then_some(place),
            severity: None,
        }
    }

    pub fn place(&self) -> String {
        match (&self.file, &self.key) {
            (Some(file), Some(key)) => format!("{file}:{key}"),
            (Some(file), None) => file.clone(),
            (None, Some(key)) => key.clone(),
            (None, None) => String::new(),
        }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let place = self.place();
        if place.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{place}: {}", self.message)
        }
    }
}

impl std::error::Error for Problem {}
