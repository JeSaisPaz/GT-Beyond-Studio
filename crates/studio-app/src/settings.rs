//! What the Studio remembers between two starts: recent projects, language, where the game is.

use std::env::var_os;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use studio_core::{files, Problem};

const RECENT: usize = 12;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// en, es, fr or zh; `None` = the system's.
    pub language: Option<String>,
    /// Goes into new mods.
    pub author: Option<String>,
    /// The data folder of GT Beyond, or a developer's game program; `None` = where the launcher keeps it.
    pub game: Option<PathBuf>,
    pub blender: Option<PathBuf>,
    pub git: Option<PathBuf>,
    /// The projects opened last, the newest first.
    pub recent: Vec<PathBuf>,
}

/// `%APPDATA%\GT Beyond Studio`, `~/.config/GT Beyond Studio`, or `GT_STUDIO_HOME`.
pub fn folder() -> PathBuf {
    if let Some(home) = var_os("GT_STUDIO_HOME").filter(|v| !v.is_empty()) {
        return home.into();
    }
    let base = if cfg!(windows) {
        var_os("APPDATA").map(PathBuf::from)
    } else {
        let set = var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        set.or_else(|| std::env::home_dir().map(|home| home.join(".config")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("GT Beyond Studio")
}

/// Where a new mod goes unless its author says otherwise.
pub fn mods_folder() -> PathBuf {
    dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("GT Beyond mods")
}

impl Settings {
    /// A missing or damaged file is a fresh start; it holds nothing that cannot be made again.
    pub fn load(folder: &Path) -> Settings {
        fs::read(folder.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, folder: &Path) -> Result<(), Problem> {
        files::write_atomic(&folder.join("settings.json"), &serde_json::to_vec_pretty(self).expect("settings are JSON"))
    }

    pub fn opened(&mut self, project: &Path) {
        self.recent.retain(|p| p != project);
        self.recent.insert(0, project.into());
        self.recent.truncate(RECENT);
    }
}
