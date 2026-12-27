//! `studio-core` — GT Beyond Studio core: the project on disk and the one set of operations.
//!
//! Design: `docs/plans/2026-12-26-studio.md` §4. Spec: `docs/obsidian/30 - Operations.md`.
//! Every change to a project is a named operation with typed arguments ([`Op`]), applied by
//! [`op::apply`] — the window, the command line and the MCP server all call this one function.

pub mod car;
pub mod journal;
pub mod op;
pub mod project;

pub use gtmod::json::Diagnostic;
pub use op::{apply, parse_op, CarField, Op, OpSuccess};

/// Exit codes as `gtmod`: 0 ok, 1 operation/check failure, 2 usage or internal.
pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

pub const E_INTERNAL: &str = "E_INTERNAL";
pub const E_NOT_IMPLEMENTED: &str = "E_NOT_IMPLEMENTED";

/// JSON response shape shared by every command (design §5: JSON on stdout, exit 0/1/2 as `gtmod`).
#[derive(Debug, Clone, serde::Serialize)]
pub struct Response {
    pub ok: bool,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
}

pub fn to_json(response: &Response) -> String {
    let mut s = serde_json::to_string(response).unwrap_or_else(|_| "{\"ok\":false}".to_string());
    s.push('\n');
    s
}

pub fn internal(error: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::simple(E_INTERNAL, error.to_string())
}

/// Write a file atomically: temp file in the same directory, then rename. A crash never leaves a
/// half-written project file (spec: `docs/obsidian/30 - Operations.md`).
pub fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> Result<(), Diagnostic> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(internal)?;
    std::fs::rename(&tmp, path).map_err(internal)?;
    Ok(())
}
