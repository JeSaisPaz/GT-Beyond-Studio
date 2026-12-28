//! Finding installed Blender 4.2 or newer and reading its version.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The oldest Blender that has everything the script needs (glTF export, UI menus).
pub const MIN_VERSION: Version = Version { major: 4, minor: 2, patch: 0 };

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.patch == 0 {
            write!(f, "{}.{}", self.major, self.minor)
        } else {
            write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
        }
    }
}

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Version, D::Error> {
        let text = String::deserialize(deserializer)?;
        parse_version(&text).ok_or_else(|| serde::de::Error::custom("not a Blender version"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Blender {
    pub path: PathBuf,
    pub version: Version,
}

/// Where to look. Tests fill this with made-up folders; [`Search::system`] fills it from the
/// real computer.
#[derive(Debug, Clone, Default)]
pub struct Search {
    /// A path the user set: the program itself, or the folder that holds it. It wins over
    /// installed copies.
    pub user: Option<PathBuf>,
    /// Content of the PATH variable (each entry is a folder).
    pub path: Vec<PathBuf>,
    /// Windows `Program Files` folders; Blender is under `Blender Foundation\Blender <ver>`.
    pub program_files: Vec<PathBuf>,
    /// Linux flatpak export folders (`.../exports/bin` holding `org.blender.Blender`).
    pub flatpak: Vec<PathBuf>,
    /// Linux snap bin folders (`/snap/bin` holding `blender`).
    pub snap: Vec<PathBuf>,
    /// Steam root folders; Blender is under `steamapps/common/Blender`, plus `libraryfolders.vdf`.
    pub steam: Vec<PathBuf>,
    /// Direct paths to `blender` / `blender.exe` found elsewhere (the Windows registry).
    pub extra: Vec<PathBuf>,
}

impl Search {
    /// The real computer's usual places.
    pub fn system() -> Search {
        let mut search = Search {
            path: std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).collect())
                .unwrap_or_default(),
            ..Search::default()
        };
        #[cfg(windows)]
        {
            let pf = std::env::var_os("ProgramFiles").map(PathBuf::from);
            let pf86 = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from);
            let pf64 = std::env::var_os("ProgramW6432").map(PathBuf::from);
            search
                .program_files
                .extend(pf.iter().chain(pf86.iter()).chain(pf64.iter()).cloned());
            if search.program_files.is_empty() {
                search.program_files.push(PathBuf::from(r"C:\Program Files"));
                search.program_files.push(PathBuf::from(r"C:\Program Files (x86)"));
            }
            let steam: Vec<PathBuf> = search.program_files.iter().map(|pf| pf.join("Steam")).collect();
            search.steam.extend(steam);
            search.extra.extend(windows_registry_candidates());
        }
        #[cfg(not(windows))]
        {
            if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
                search.flatpak.push(home.join(".local/share/flatpak/exports/bin"));
                search.steam.push(home.join(".steam/steam"));
                search.steam.push(home.join(".local/share/Steam"));
                search.steam.push(home.join(".steam/root"));
            }
            search.flatpak.push(PathBuf::from("/var/lib/flatpak/exports/bin"));
            search.snap.push(PathBuf::from("/snap/bin"));
        }
        search
    }
}

/// Installed Blender 4.2 or newer, newest first. `user_path`, when set (the program or its
/// folder), is the only one looked at. Empty means no usable Blender: show
/// [`crate::not_found_problem`] in the window.
pub fn find(user_path: Option<&Path>) -> Vec<Blender> {
    let mut search = Search::system();
    search.user = user_path.map(Path::to_path_buf);
    find_with(&search)
}

/// Same as [`find`] over the places given by `search`.
pub fn find_with(search: &Search) -> Vec<Blender> {
    if let Some(user) = &search.user {
        let Some(path) = resolve_user_path(user) else { return Vec::new() };
        let Some(version) = candidate_version(&path, version_from_name(&parent_name(&path))) else {
            return Vec::new();
        };
        return if version >= MIN_VERSION {
            vec![Blender { path, version }]
        } else {
            Vec::new()
        };
    }

    let mut candidates: Vec<(PathBuf, Option<Version>, usize)> = Vec::new();
    let mut push = |path: PathBuf, name_version: Option<Version>| {
        if path.is_file() && !candidates.iter().any(|(p, _, _)| *p == path) {
            let order = candidates.len();
            candidates.push((path, name_version, order));
        }
    };

    for root in &search.program_files {
        let base = root.join("Blender Foundation");
        if let Ok(entries) = std::fs::read_dir(&base) {
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.to_lowercase().starts_with("blender ") {
                    continue;
                }
                let version = version_from_name(&name);
                push(dir.join("blender.exe"), version);
                push(dir.join("blender"), version);
            }
        }
    }
    for path in &search.extra {
        push(path.clone(), version_from_name(&parent_name(path)));
    }
    for dir in &search.path {
        push(dir.join(blender_exe()), None);
    }
    for dir in &search.flatpak {
        push(dir.join("org.blender.Blender"), None);
    }
    for dir in &search.snap {
        push(dir.join("blender"), None);
    }
    let mut steam_libraries: Vec<PathBuf> = Vec::new();
    for root in &search.steam {
        steam_libraries.push(root.clone());
        steam_libraries.extend(steam_library_folders(root));
    }
    for root in steam_libraries {
        push(root.join("steamapps/common/Blender").join(blender_exe()), None);
    }

    let mut found: Vec<(Version, usize, Blender)> = Vec::new();
    for (path, name_version, order) in candidates {
        let Some(version) = candidate_version(&path, name_version) else {
            continue;
        };
        if version >= MIN_VERSION {
            found.push((version, order, Blender { path, version }));
        }
    }
    // Newest first; equal versions keep the order they were found in.
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.into_iter().map(|(_, _, blender)| blender).collect()
}

fn parent_name(path: &Path) -> String {
    path.parent()
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn resolve_user_path(user: &Path) -> Option<PathBuf> {
    let path = if user.is_dir() { user.join(blender_exe()) } else { user.to_path_buf() };
    if path.is_file() { Some(path) } else { None }
}

fn blender_exe() -> &'static str {
    if cfg!(windows) { "blender.exe" } else { "blender" }
}

/// Version from the installed program (`blender --version`); when that cannot run, use the
/// version in the folder name (`Blender 4.5`).
fn candidate_version(path: &Path, name_version: Option<Version>) -> Option<Version> {
    probe_version(path).or(name_version)
}

fn probe_version(path: &Path) -> Option<Version> {
    let mut command = Command::new(path);
    command.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().ok()?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    parse_version_output(&text)
}

/// The first line `Blender 4.2...` of `blender --version`.
pub fn parse_version_output(text: &str) -> Option<Version> {
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("Blender ") else { continue };
        if let Some(version) = parse_version(rest) {
            return Some(version);
        }
    }
    None
}

/// Version in an install folder name such as `Blender 4.5`, `Blender 4.2.1`, `Blender 5.0`.
pub fn version_from_name(name: &str) -> Option<Version> {
    let lower = name.to_lowercase();
    let at = lower.find("blender")? + "blender".len();
    parse_version(&lower[at..])
}

/// Version from a bare number such as `4.2.9` or `Blender 4.2.9 LTS`.
pub fn parse_version(text: &str) -> Option<Version> {
    if let Some(rest) = text.trim().strip_prefix("Blender ") {
        return parse_version(rest);
    }
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let mut numbers = text[start..]
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty());
    let major: u16 = numbers.next()?.parse().ok()?;
    let minor: u16 = numbers.next().unwrap_or("0").parse().ok()?;
    let patch: u16 = numbers.next().unwrap_or("0").parse().ok()?;
    Some(Version { major, minor, patch })
}

fn steam_library_folders(root: &Path) -> Vec<PathBuf> {
    let vdf = root.join("steamapps/libraryfolders.vdf");
    let Ok(text) = std::fs::read_to_string(&vdf) else { return Vec::new() };
    vdf_path_values(&text)
}

/// `"path"  "D:\\SteamLibrary"` lines of Steam's libraryfolders.vdf.
fn vdf_path_values(text: &str) -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let rest = line
            .strip_prefix("\"path\"")
            .or_else(|| line.strip_prefix("\"Path\""));
        let Some(rest) = rest else { continue };
        let Some(value) = quoted_value(rest) else { continue };
        if !value.is_empty() {
            libraries.push(PathBuf::from(value.replace("\\\\", "\\")));
        }
    }
    libraries
}

fn quoted_value(text: &str) -> Option<String> {
    let text = text.trim_start();
    let mut chars = text.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut value = String::new();
    for ch in chars {
        if ch == '"' {
            return Some(value);
        }
        value.push(ch);
    }
    None
}

#[cfg(windows)]
fn windows_registry_candidates() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let keys = [
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\blender.exe",
        r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\blender.exe",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths\blender.exe",
        r"HKCR\blendfile\shell\open\command",
        r"HKCU\SOFTWARE\Classes\blendfile\shell\open\command",
    ];
    for key in keys {
        let Ok(output) = Command::new("reg").args(["query", key, "/ve"]).output() else { continue };
        let text = String::from_utf8_lossy(&output.stdout);
        for line in text.lines() {
            let Some(last) = line.find("REG_SZ").or_else(|| line.find("REG_EXPAND_SZ")) else {
                continue;
            };
            let value = &line[last..];
            let value = value.split_once(' ').map(|(_, rest)| rest.trim()).unwrap_or("");
            if let Some(path) = registry_program_path(value) {
                found.push(path);
            }
        }
    }
    found
}

/// Pull `blender.exe` out of a registry value: `"C:\...\blender.exe"` or
/// `"C:\...\blender.exe" "%1"`.
#[cfg(windows)]
fn registry_program_path(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    let path = if let Some(rest) = value.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest)
    } else {
        let lower = value.to_ascii_lowercase();
        let end = lower.find("blender.exe").map(|i| i + "blender.exe".len())?;
        &value[..end]
    };
    if path.to_ascii_lowercase().ends_with("blender.exe") {
        Some(PathBuf::from(path))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_blender_version_lines() {
        assert_eq!(
            parse_version_output("Blender 4.2.9\n\tbuild date: 2025-01-01\n"),
            Some(Version { major: 4, minor: 2, patch: 9 })
        );
        assert_eq!(
            parse_version_output("Blender 5.0\n"),
            Some(Version { major: 5, minor: 0, patch: 0 })
        );
        assert_eq!(parse_version_output("no version here\n"), None);
    }

    #[test]
    fn reads_version_from_folder_names() {
        assert_eq!(
            version_from_name("Blender 4.5"),
            Some(Version { major: 4, minor: 5, patch: 0 })
        );
        assert_eq!(
            version_from_name("Blender 4.2.1"),
            Some(Version { major: 4, minor: 2, patch: 1 })
        );
        assert_eq!(version_from_name("org.blender.Blender"), None);
    }

    #[test]
    fn reads_steam_library_paths() {
        let text = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/games/Steam with space\"\n\t}\n}\n";
        assert_eq!(vdf_path_values(text), vec![PathBuf::from("/games/Steam with space")]);
    }
}
