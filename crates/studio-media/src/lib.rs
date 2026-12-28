//! Pictures and sounds for GT Beyond Studio, without window or project writes.
//!
//! Readers take bytes and explicit limits so `studio-import` can run them in its helper.
//! Project operations return changes for `studio-core` to apply with undo.

mod audio;
mod picture;
mod project;

pub use audio::*;
pub use picture::*;
pub use project::*;

use serde::{Deserialize, Serialize};

/// Resource limits for every foreign file. No reader allocates past these limits intentionally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub max_input_bytes: usize,
    pub max_pixels: u64,
    pub max_dimension: u32,
    pub max_svg_nodes: usize,
    pub max_audio_frames: u64,
    pub max_sample_rate: u32,
    pub max_channels: u16,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 32 * 1024 * 1024,
            max_pixels: 16 * 1024 * 1024,
            max_dimension: 8192,
            max_svg_nodes: 20_000,
            max_audio_frames: 48_000 * 600,
            max_sample_rate: 192_000,
            max_channels: 8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// A stable, plain-English problem, in the same shape as the other Studio area crates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(), message: message.into(), file: None, line: None,
            column: None, key: None, severity: None,
        }
    }

    pub fn in_file(mut self, file: impl Into<String>) -> Self {
        self.file = Some(file.into());
        self
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(file) = &self.file { write!(f, "{file}: ")?; }
        f.write_str(&self.message)
    }
}

impl std::error::Error for Problem {}
