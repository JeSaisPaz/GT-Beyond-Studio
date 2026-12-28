//! Car colours and paint designs, mouse picking, clean UVs and CPU paint baking.
//! The crate has no window code and never writes except to an explicit `save` path.

use std::fmt;

use serde::{Deserialize, Serialize};

mod bake;
mod file;
mod glb;
mod math;
mod pick;

pub use bake::{bake, bake_image, bake_preview, bake_sized, FULL_TEXTURE_SIZE, PREVIEW_TEXTURE_SIZE};
pub use file::{check, check_design, load, parse, render, save, try_render};
pub use glb::{unwrap, UnwrapResult};
pub use pick::pick;

pub const MAX_COLOURS: usize = 32;
pub const MAX_LAYERS: usize = 64;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// A stable, located problem. Array indices in `key` are zero-based.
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

    pub(crate) fn at(code: &str, message: impl Into<String>, key: impl Into<String>) -> Self {
        let mut problem = Self::new(code, message);
        problem.key = Some(key.into());
        problem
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SolidPaint {
    pub colour: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub metallic: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pearl: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PaintDesign {
    #[serde(default)]
    pub layers: Vec<Layer>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub metallic: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pearl: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum ColourPaint {
    Solid(SolidPaint),
    Design(PaintDesign),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Colour {
    pub name: String,
    #[serde(flatten)]
    pub paint: ColourPaint,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaintFile {
    #[serde(default = "format_version")]
    pub format: u32,
    #[serde(default)]
    pub colours: Vec<Colour>,
    #[serde(skip)]
    pub(crate) source: Option<String>,
}

fn format_version() -> u32 {
    1
}

impl PartialEq for PaintFile {
    fn eq(&self, other: &Self) -> bool {
        self.format == other.format && self.colours == other.colours
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    #[default]
    Base,
    Stripes,
    Picture,
    Text,
}

/// One paint layer. `check` validates the fields used by its `kind`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub kind: LayerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: f64,
    #[serde(default, alias = "mirrored", skip_serializing_if = "is_false")]
    pub mirror: bool,
    #[serde(default = "full_opacity", skip_serializing_if = "is_full_opacity")]
    pub opacity: f64,
    #[serde(default = "two_stripes", skip_serializing_if = "is_two_stripes")]
    pub count: usize,
}

fn full_opacity() -> f64 {
    1.0
}

fn two_stripes() -> usize {
    2
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_full_opacity(value: &f64) -> bool {
    *value == 1.0
}

fn is_two_stripes(value: &usize) -> bool {
    *value == 2
}

impl Layer {
    pub fn base(colour: impl Into<String>) -> Self {
        Self {
            kind: LayerKind::Base,
            colour: Some(colour.into()),
            ..Self::empty(LayerKind::Base)
        }
    }

    pub fn picture(file: impl Into<String>, position: [f64; 3], direction: [f64; 3], size: [f64; 2]) -> Self {
        Self {
            kind: LayerKind::Picture,
            file: Some(file.into()),
            position: Some(position),
            direction: Some(direction),
            size: Some(size),
            ..Self::empty(LayerKind::Picture)
        }
    }

    pub fn text(text: impl Into<String>, position: [f64; 3], direction: [f64; 3], size: [f64; 2]) -> Self {
        Self {
            kind: LayerKind::Text,
            text: Some(text.into()),
            colour: Some("#000000".into()),
            position: Some(position),
            direction: Some(direction),
            size: Some(size),
            ..Self::empty(LayerKind::Text)
        }
    }

    pub fn stripes(colour: impl Into<String>, position: [f64; 3], direction: [f64; 3], size: [f64; 2], count: usize) -> Self {
        Self {
            kind: LayerKind::Stripes,
            colour: Some(colour.into()),
            position: Some(position),
            direction: Some(direction),
            size: Some(size),
            count,
            ..Self::empty(LayerKind::Stripes)
        }
    }

    fn empty(kind: LayerKind) -> Self {
        Self {
            kind,
            colour: None,
            file: None,
            text: None,
            position: None,
            direction: None,
            size: None,
            turn: 0.0,
            mirror: false,
            opacity: 1.0,
            count: 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BakeResult {
    /// The painted texture as PNG bytes.
    pub png: Vec<u8>,
    /// A renderable GLB with this texture assigned to every paint material.
    /// Save this returned model when `unwrapped` is true to keep the clean UV set.
    /// An unchanged `bake_preview` leaves this empty instead of copying the model.
    pub model: Vec<u8>,
    pub uv_set: usize,
    pub unwrapped: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Ray {
    pub origin: [f32; 3],
    pub direction: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub part: String,
}

pub(crate) fn line_column(source: &str, at: usize) -> (usize, usize) {
    let at = at.min(source.len());
    let before = &source[..at];
    let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = before.rsplit_once('\n').map_or(before, |(_, tail)| tail).chars().count() + 1;
    (line, column)
}
