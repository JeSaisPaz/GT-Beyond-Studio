//! The project folder of GT Beyond Studio, its files, and the one way to change them.
//!
//! `docs/obsidian/30 - Operations.md` is the contract. [`history::commit`] is the only function that changes a project:
//! whoever wants to change files hands [`Change`]s to it and gets undo for them.

pub mod files;
pub mod history;
pub mod kit;
pub mod project;
pub mod set;

/// Wrong use: an unknown command, a missing or mistyped field.
pub const E_USAGE: &str = "E_USAGE";
/// A path that leaves the project or that a mod cannot have.
pub const E_PATH: &str = "E_PATH";
pub const E_MISSING: &str = "E_MISSING";
pub const E_EXISTS: &str = "E_EXISTS";
/// A file of a game disc, or made from one.
pub const E_DISC: &str = "E_DISC_CONTENT";

pub type Result<T> = std::result::Result<T, Problem>;

pub use carpaint::problem::{E_IO, E_TOML, E_VALUE};
pub use carpaint::{Problem, car};

/// What `gtmod` says about a mod, in the Studio's terms.
pub fn of_gtmod(d: gtmod::json::Diagnostic) -> Problem {
    Problem { file: d.file, line: d.line, column: d.col, key: d.key, ..Problem::new(&d.code, d.message) }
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
