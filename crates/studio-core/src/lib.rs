//! The project folder of GT Beyond Studio, its files, and the one way to change them.
//!
//! `docs/obsidian/30 - Operations.md` is the contract. [`history::commit`] is the only function that changes a project:
//! whoever wants to change files hands [`Change`]s to it and gets undo for them.

pub mod car;
pub mod files;
pub mod history;
pub mod kit;
pub mod project;
pub mod set;

use serde::{Deserialize, Serialize};

/// Wrong use: an unknown command, a missing or mistyped field.
pub const E_USAGE: &str = "E_USAGE";
pub const E_IO: &str = "E_IO";
/// A path that leaves the project or that a mod cannot have.
pub const E_PATH: &str = "E_PATH";
pub const E_MISSING: &str = "E_MISSING";
pub const E_EXISTS: &str = "E_EXISTS";
pub const E_TOML: &str = "E_TOML";
pub const E_VALUE: &str = "E_VALUE";

pub type Result<T> = std::result::Result<T, Problem>;

/// Something wrong, in one sentence for people, and where. The crates of the areas have structs of the same shape.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// Stable; the window looks for a text `problem.<code>` in the user's language.
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// From 1, as `column`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// The value it is about, dotted: `wheels.fl.radius`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// `error` or `warning`; absent = error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
}

impl Problem {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Problem { code: code.into(), message: message.into(), ..Default::default() }
    }

    pub fn io(what: impl std::fmt::Display, error: impl std::fmt::Display) -> Self {
        Self::new(E_IO, format!("{what}: {error}"))
    }

    pub fn at(mut self, file: impl Into<String>) -> Self {
        self.file = Some(file.into());
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn warning(mut self) -> Self {
        self.severity = Some("warning".into());
        self
    }

    pub fn is_warning(&self) -> bool {
        self.severity.as_deref() == Some("warning")
    }

    /// What makes a mod wrong; warnings and notes (`good`) do not.
    pub fn is_error(&self) -> bool {
        matches!(self.severity.as_deref(), None | Some("error"))
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Problem {}

/// `?` in a function that may find several.
impl From<Problem> for Vec<Problem> {
    fn from(one: Problem) -> Self {
        vec![one]
    }
}

impl From<gtcore::CoreError> for Problem {
    fn from(e: gtcore::CoreError) -> Self {
        Problem::new(&e.code, e.message)
    }
}

impl From<gtmod::json::Diagnostic> for Problem {
    fn from(d: gtmod::json::Diagnostic) -> Self {
        Problem { file: d.file, line: d.line, column: d.col, key: d.key, ..Problem::new(&d.code, d.message) }
    }
}

/// The new content of one file of the project; `None` takes the file out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Relative to the project, with `/`.
    pub file: String,
    pub content: Option<Vec<u8>>,
}

impl Change {
    pub fn put(file: impl Into<String>, content: impl Into<Vec<u8>>) -> Self {
        Change { file: file.into(), content: Some(content.into()) }
    }

    pub fn remove(file: impl Into<String>) -> Self {
        Change { file: file.into(), content: None }
    }
}
