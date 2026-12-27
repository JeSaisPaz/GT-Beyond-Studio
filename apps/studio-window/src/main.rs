//! `gt-studio` — the GT Beyond Studio window (design §4, §7). Every command is a thin wrapper
//! over `studio-core`: the window, the CLI and the MCP server share the one apply path.

mod commands;

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::op,
            commands::undo,
            commands::check,
            commands::build,
            commands::new_project,
            commands::project_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running GT Beyond Studio");
}
