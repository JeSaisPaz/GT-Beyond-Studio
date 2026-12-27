//! `gtstudio new`: the project on disk (design §4.1). Delegates the mod scaffold to `gtmod new`
//! (shared code, pinned tag — design §4), then adds the Studio layer.

use std::path::Path;

use gtmod::json::Diagnostic;

use crate::{to_json, Response, EXIT_OK};

pub const STUDIO_TOML: &str = "# GT Beyond Studio project file: format version and open pages only.\n# Nothing a build needs (design 4.1).\nformat = 1\nopen_pages = []\n";

/// Directories of the Studio layer (design §4.1). `build/` is made by the Studio, never edited.
const STUDIO_DIRS: &[&str] = &["cars", "pictures", "menus", "championships", "sounds", "build", ".studio"];

/// `gtstudio new <dir> --id <id> [--name <name>] [--author <author>]` → (stdout JSON, exit code).
pub fn new(dir: &str, id: &str, name: Option<&str>, author: Option<&str>) -> (String, i32) {
    let mut args = vec!["new".to_string(), dir.to_string(), "--id".to_string(), id.to_string()];
    if let Some(n) = name {
        args.push("--name".to_string());
        args.push(n.to_string());
    }
    if let Some(a) = author {
        args.push("--author".to_string());
        args.push(a.to_string());
    }
    // shortcut: gtmod finds api/ and tools/gtts/ through its own cargo git checkout or
    // GT_REPO_ROOT, and the GTTS compiler needs node + typescript at runtime; upgrade in M1 when
    // the Studio pins its own declarations and compiler runtime (docs/obsidian/10, task T4).
    let (json, code) = gtmod::execute(&args);
    if code != 0 {
        return (json, code);
    }

    let root = Path::new(dir);
    let mut files: Vec<String> = serde_json::from_str::<serde_json::Value>(&json)
        .ok()
        .and_then(|v| v.get("files").cloned())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();

    for d in STUDIO_DIRS {
        if let Err(e) = std::fs::create_dir_all(root.join(d)) {
            return studio_error(format!("cannot create {d}/: {e}"));
        }
    }
    if let Err(e) = std::fs::write(root.join("studio.toml"), STUDIO_TOML) {
        return studio_error(format!("cannot write studio.toml: {e}"));
    }
    files.push("studio.toml".to_string());

    (
        to_json(&Response {
            ok: true,
            command: "new".to_string(),
            op: None,
            files,
            diagnostics: Vec::new(),
        }),
        EXIT_OK,
    )
}

fn studio_error(message: String) -> (String, i32) {
    (
        to_json(&Response {
            ok: false,
            command: "new".to_string(),
            op: None,
            files: Vec::new(),
            diagnostics: vec![Diagnostic::simple(crate::E_INTERNAL, message)],
        }),
        crate::EXIT_FAILED,
    )
}
