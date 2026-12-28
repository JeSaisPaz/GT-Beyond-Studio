//! `studio-blender` — "to Blender and back" for GT Beyond Studio (design §5).
//!
//! Plain functions for the Studio core (no window code, no printing):
//! [`find`] lists installed Blender 4.2 or newer, newest first; [`open`] starts one on a model
//! and returns a [`Handle`] whose [`Handle::poll`] reports a saved model, a closed Blender or a
//! problem. The old model is kept beside the new one and both paths are returned, never deleted,
//! so the project's undo can put the old model back.

pub mod blender;
pub mod glb;
pub mod script;
pub mod session;

pub use blender::{find, find_with, Blender, Search, Version, MIN_VERSION};
pub use glb::{check_glb, MAX_MODEL_BYTES};
pub use script::{blender_command, open, script_file, Handle, Event};
pub use session::{BackEvent, Watch};

/// Where to get Blender when none is installed. The window shows it in the sentence for people.
pub const DOWNLOAD_URL: &str = "https://www.blender.org/download/";

/// One problem in the shape Studio uses: a stable code and one plain English sentence.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Problem {
    pub code: String,
    pub message: String,
}

impl Problem {
    pub fn new(code: &str, message: impl Into<String>) -> Problem {
        Problem { code: code.to_string(), message: message.into() }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Problem {}

/// The sentence for the window when no Blender 4.2 or newer was found, with the download address.
pub fn not_found_problem() -> Problem {
    Problem::new(
        "E_BLENDER_NOT_FOUND",
        format!(
            "Blender {} or newer was not found. Download it from {} and try again.",
            MIN_VERSION, DOWNLOAD_URL
        ),
    )
}

pub(crate) fn io_problem(path: &std::path::Path, source: std::io::Error) -> Problem {
    Problem::new(
        "E_IO",
        format!("Could not read or write {}: {}.", path.display(), source),
    )
}
