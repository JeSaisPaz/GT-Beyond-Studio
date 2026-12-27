//! Window commands: thin wrappers over `studio-core` and `gtmod`, returning the same JSON the
//! CLI prints (design §4: one set of operations; §5: JSON on stdout). The frontend holds the
//! open project path and passes it with each call.

use std::path::Path;

/// Apply one operation. `json` is the Op JSON (see docs/obsidian/30 - Operations.md).
#[tauri::command]
pub fn op(project: String, json: String) -> String {
    studio_core::op::run_op(Path::new(&project), &json, "op").0
}

#[tauri::command]
pub fn undo(project: String) -> String {
    studio_core::op::run_op(Path::new(&project), "{\"op\":\"undo\"}", "undo").0
}

#[tauri::command]
pub fn check(project: String) -> String {
    gtmod::execute(&["check".to_string(), project]).0
}

#[tauri::command]
pub fn build(project: String) -> String {
    gtmod::execute(&["build".to_string(), project]).0
}

#[tauri::command]
pub fn new_project(dir: String, id: String, name: Option<String>, author: Option<String>) -> String {
    studio_core::project::new(&dir, &id, name.as_deref(), author.as_deref()).0
}

#[tauri::command]
pub fn project_info(project: String) -> String {
    match studio_core::project::info(Path::new(&project)) {
        Ok(info) => serde_json::to_string(&info).unwrap_or_else(|_| "{}".to_string()),
        Err(d) => serde_json::to_string(&studio_core::Response {
            ok: false,
            command: "project_info".to_string(),
            op: None,
            files: Vec::new(),
            diagnostics: vec![d],
        })
        .unwrap_or_else(|_| "{}".to_string()),
    }
}
