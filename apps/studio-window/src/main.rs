//! `gt-studio [folder]`: the window of GT Beyond Studio. What it does are the commands of `studio-app`; the page asks for
//! them by name, so an area needs nothing here.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod update;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;
use studio_app::Studio;
use studio_core::files;
use tauri::ipc::Response;
use tauri::{async_runtime, Emitter, Manager, RunEvent, State, WebviewWindow, WindowEvent};

/// Runs a command of the Studio; the page gets the same answer as the command line.
#[tauri::command]
async fn call(studio: State<'_, Arc<Studio>>, name: String, fields: Value) -> Result<Value, String> {
    let studio = studio.inner().clone();
    async_runtime::spawn_blocking(move || studio.reply(&name, fields)).await.map_err(|e| e.to_string())
}

/// The bytes of a file of the open project, without the detour over JSON.
#[tauri::command]
async fn file_bytes(studio: State<'_, Arc<Studio>>, file: String) -> Result<Response, String> {
    let studio = studio.inner().clone();
    let read = move || files::read(&studio.project()?, &file);
    let bytes = async_runtime::spawn_blocking(read).await.map_err(|e| e.to_string())?;
    bytes.map(Response::new).map_err(|problem| problem.message)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Folder,
    File,
    Save,
}

#[derive(Deserialize)]
struct Choice {
    kind: Kind,
    title: String,
    /// Endings of the files to show.
    #[serde(default)]
    types: Vec<String>,
}

/// The system's dialog for a file or folder; nothing when the user leaves it.
#[tauri::command]
async fn choose(window: WebviewWindow, choice: Choice) -> Option<String> {
    let mut dialog = rfd::AsyncFileDialog::new().set_parent(&window).set_title(&choice.title);
    if !choice.types.is_empty() {
        dialog = dialog.add_filter(choice.types.join(", "), &choice.types);
    }
    let chosen = match choice.kind {
        Kind::Folder => dialog.pick_folder().await,
        Kind::File => dialog.pick_file().await,
        Kind::Save => dialog.save_file().await,
    };
    chosen.map(|file| file.path().to_string_lossy().into_owned())
}

/// Several files at once.
#[tauri::command]
async fn choose_files(window: WebviewWindow, title: String, types: Vec<String>) -> Vec<String> {
    let dialog = rfd::AsyncFileDialog::new().set_parent(&window).set_title(&title).add_filter(types.join(", "), &types);
    let chosen = dialog.pick_files().await.unwrap_or_default();
    chosen.iter().map(|file| file.path().to_string_lossy().into_owned()).collect()
}

/// The lessons on the web, in the user's browser.
#[tauri::command]
fn open_tutorials(language: String) {
    let page = match language.as_str() {
        "es" | "fr" | "zh" => format!("/{language}/studio"),
        _ => "/studio".into(),
    };
    studio_app::open_in_browser(&format!("https://gtbeyond.android-dev-network.win{page}"));
}

/// Our Discord server and website, as the site has them (its src/address.ts), in the user's browser.
/// The page only says which of the two: no other address can be opened.
#[tauri::command]
fn open_community(place: String) {
    let address = match place.as_str() {
        "discord" => "https://discord.gg/bjzzBpYZb8",
        "website" => "https://gtbeyond.android-dev-network.win",
        _ => return,
    };
    studio_app::open_in_browser(address);
}

/// The page has something that is not saved: it is asked before the window closes.
#[derive(Default)]
struct AskFirst(AtomicBool);

#[tauri::command]
fn ask_before_closing(first: State<'_, AskFirst>, ask: bool) {
    first.0.store(ask, Ordering::Relaxed);
}

/// The page's answer to `close-asked`.
#[tauri::command]
fn close_window(window: WebviewWindow) -> Result<(), String> {
    window.destroy().map_err(|e| e.to_string())
}

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();
    if let Some(code) = studio_app::start(&args) {
        std::process::exit(code);
    }
    let studio = Arc::new(Studio::new(None));
    let at_the_end = studio.clone();
    if let Some(folder) = args.first() {
        if let Err(problem) = studio.use_project(Path::new(folder)) {
            eprintln!("gt-studio: {problem}");
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(studio)
        .manage(AskFirst::default())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<AskFirst>().0.load(Ordering::Relaxed) && window.emit("close-asked", ()).is_ok() {
                    api.prevent_close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            call, file_bytes, choose, choose_files, ask_before_closing, close_window, open_tutorials, open_community, update::update_look, update::update_install
        ])
        .build(tauri::generate_context!())
        .expect("the window could not be opened")
        .run(move |_, event| {
            if let RunEvent::Exit = event {
                at_the_end.close();
            }
        });
}
