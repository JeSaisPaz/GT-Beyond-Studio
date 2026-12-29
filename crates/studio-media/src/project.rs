use crate::{prepare_engine_set, prepare_picture, prepare_sound, thumbnail, EngineLoad, EngineRecording, Fit, Limits, PictureOptions, PreparedEngine, PreparedPicture, PreparedSound, Problem, SoundOptions};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

/// Who reads the bytes of strangers' pictures and sounds. The Studio gives `studio_import::Helper`,
/// which reads them in a locked-in process.
pub trait Readers {
    fn picture(&self, bytes: &[u8], options: &PictureOptions, limits: Limits) -> Result<PreparedPicture, Problem>;
    fn sound(&self, bytes: &[u8], options: &SoundOptions, limits: Limits) -> Result<PreparedSound, Problem>;
    fn engine_set(&self, recordings: &[EngineRecording], limits: Limits) -> Result<Vec<PreparedEngine>, Problem>;
    /// A PNG of each picture that fits `side` x `side`, in the same order, or why there is none.
    fn thumbnails(&self, pictures: &[Vec<u8>], side: u32, limits: Limits) -> Vec<Result<Vec<u8>, Problem>>;
}

/// Reads in this process: only for tests and for files the Studio made itself.
pub struct InProcess;

impl Readers for InProcess {
    fn picture(&self, bytes: &[u8], options: &PictureOptions, limits: Limits) -> Result<PreparedPicture, Problem> {
        prepare_picture(bytes, options, limits)
    }

    fn sound(&self, bytes: &[u8], options: &SoundOptions, limits: Limits) -> Result<PreparedSound, Problem> {
        prepare_sound(bytes, options, limits)
    }

    fn engine_set(&self, recordings: &[EngineRecording], limits: Limits) -> Result<Vec<PreparedEngine>, Problem> {
        prepare_engine_set(recordings, limits)
    }

    fn thumbnails(&self, pictures: &[Vec<u8>], side: u32, limits: Limits) -> Vec<Result<Vec<u8>, Problem>> {
        pictures.iter().map(|bytes| thumbnail(bytes, side, limits)).collect()
    }
}

/// A project change for `studio-core` to apply atomically with undo. Paths always use `/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Change {
    Put { file: String, bytes: Vec<u8> },
    Remove { file: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MediaTarget {
    Picture { name: String },
    PictureReplacement { key: String },
    Sound { name: String },
    SoundReplacement { name: String },
    Engine { car: String, load: EngineLoad, gear: Option<u8>, rpm: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureAdd {
    pub name: String,
    pub source_name: String,
    pub bytes: Vec<u8>,
    pub options: PictureOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureReplace {
    pub key: String,
    pub source_name: String,
    pub bytes: Vec<u8>,
    /// Of the game's picture (`replacement_size`).
    pub size: (u32, u32),
    pub fit: Fit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoundAdd {
    pub name: String,
    pub source_name: String,
    pub bytes: Vec<u8>,
    pub options: SoundOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoundReplace {
    pub name: String,
    pub source_name: String,
    pub bytes: Vec<u8>,
    pub options: SoundOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineSetAdd {
    pub car: String,
    pub recordings: Vec<EngineRecording>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AddMedia {
    Picture(PictureAdd),
    Sound(SoundAdd),
    EngineSet(EngineSetAdd),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplaceMedia {
    Picture(PictureReplace),
    Sound(SoundReplace),
}

/// What the Studio made of a piece of media: its settings and source shape, or `Unknown` when
/// the file was put into the mod by another program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MediaDetail {
    Picture {
        options: PictureOptions,
        source_width: u32,
        source_height: u32,
    },
    Sound {
        options: SoundOptions,
        frames: u64,
        sample_rate: u32,
        channels: u16,
    },
    Engine {
        rpm: u32,
        load: EngineLoad,
        gear: Option<u8>,
        cylinders: u8,
        frames: u64,
        sample_rate: u32,
        gain: f32,
    },
    Unknown,
}

impl Default for MediaDetail {
    fn default() -> Self { Self::Unknown }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaEntry {
    pub target: MediaTarget,
    pub generated: String,
    pub original: Option<String>,
    pub settings: Option<String>,
    #[serde(default)]
    pub detail: MediaDetail,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MediaList {
    pub entries: Vec<MediaEntry>,
    #[serde(default)]
    pub damaged: Vec<Problem>,
}

/// One picture of the game, without its pixels: the grid reads previews apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamePictureMeta {
    pub key: String,
    pub name: String,
    pub palette_key: Option<String>,
    pub width: u32,
    pub height: u32,
    pub replaced: bool,
}

/// A sound or piece of music of the game that a mod may replace (`gtcore::sound`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSound {
    /// File name without its ending: `ok`, `menu-0`, `racing-3`; `""` is no sound.
    pub name: String,
    /// Music group: `menu`, `racing`, `finish_1`; empty for a menu effect.
    pub group: String,
    /// Track number inside its group; `None` for a menu effect.
    pub track: Option<u32>,
    pub effect: bool,
    pub replaced: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamePicture {
    pub key: String,
    /// The game exports no display names, so the stable key is also the name.
    pub name: String,
    pub palette_key: Option<String>,
    pub width: u32,
    pub height: u32,
    pub preview_png: Vec<u8>,
    pub replaced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SettingsKind {
    Picture {
        options: PictureOptions,
        source_width: u32,
        source_height: u32,
    },
    Sound {
        options: SoundOptions,
        frames: u64,
        sample_rate: u32,
        channels: u16,
    },
    Engine {
        rpm: u32,
        load: EngineLoad,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gear: Option<u8>,
        cylinders: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        guessed_frequency_hz: Option<f64>,
        gain: f32,
        frames: u64,
        sample_rate: u32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredSettings {
    target: MediaTarget,
    original: String,
    generated: String,
    settings: SettingsKind,
}

fn name_error() -> Problem {
    Problem::new("E_MEDIA_NAME", "Use a short file name with only letters, digits, dots, underscores, or dashes.")
}

fn valid_component(name: &str, max: usize, picture_name: bool) -> bool {
    !name.is_empty() && name.len() <= max && name != "." && name != ".."
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        && (!picture_name || name.as_bytes()[0].is_ascii_digit() || name.as_bytes()[0].is_ascii_lowercase())
}

fn check_component(name: &str, max: usize, picture_name: bool) -> Result<(), Problem> {
    if valid_component(name, max, picture_name) { Ok(()) } else { Err(name_error()) }
}

fn extension(source_name: &str, allowed: &[&str]) -> Result<String, Problem> {
    let ext = Path::new(source_name).extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    if allowed.contains(&ext.as_str()) { Ok(ext) } else {
        Err(Problem::new("E_MEDIA_FORMAT", "This source file type is not supported for this media area."))
    }
}

fn safe_relative(file: &str) -> Result<(), Problem> {
    let path = Path::new(file);
    if file.is_empty() || path.is_absolute() || path.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(Problem::new("E_MEDIA_PATH", "A media settings file contains an unsafe path."));
    }
    Ok(())
}

fn put(file: String, bytes: Vec<u8>) -> Change { Change::Put { file, bytes } }

fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>, Problem> {
    let length = std::fs::metadata(path)
        .map_err(|_| Problem::new("E_MEDIA_READ", "A media file could not be read."))?.len();
    if length > max { return Err(Problem::new("E_MEDIA_LIMIT", "A media file is too large to read safely.")); }
    let bytes = std::fs::read(path).map_err(|_| Problem::new("E_MEDIA_READ", "A media file could not be read."))?;
    if bytes.len() as u64 > max { return Err(Problem::new("E_MEDIA_LIMIT", "A media file is too large to read safely.")); }
    Ok(bytes)
}

fn count_files(root: &Path, recursive: bool, limit: usize) -> Result<usize, Problem> {
    let mut count = 0usize;
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        let read = match std::fs::read_dir(&directory) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(Problem::new("E_MEDIA_READ", "A media folder could not be read.")),
        };
        for entry in read {
            let entry = entry.map_err(|_| Problem::new("E_MEDIA_READ", "A media folder could not be read."))?;
            let kind = entry.file_type().map_err(|_| Problem::new("E_MEDIA_READ", "A media file could not be read."))?;
            if kind.is_dir() && recursive { directories.push(entry.path()); }
            if kind.is_file() {
                count += 1;
                if count > limit { return Err(Problem::new("E_MEDIA_COUNT", "This project has reached the game's media file limit.")); }
            }
        }
    }
    Ok(count)
}

fn ensure_new(project: &Path, files: &[String]) -> Result<(), Problem> {
    if files.iter().any(|file| project.join(file).exists()) {
        return Err(Problem::new("E_MEDIA_EXISTS", "A media file with this name already exists in the project."));
    }
    Ok(())
}

fn settings_bytes(settings: &StoredSettings) -> Result<Vec<u8>, Problem> {
    toml_edit::ser::to_string_pretty(settings)
        .map(String::into_bytes)
        .map_err(|_| Problem::new("E_MEDIA_SETTINGS", "The media settings could not be written."))
}

fn picture_changes(project: &Path, target: MediaTarget, name: &str, source_name: &str, bytes: &[u8], options: PictureOptions, limits: Limits, replacement: bool, readers: &dyn Readers) -> Result<Vec<Change>, Problem> {
    check_component(name, if replacement { 100 } else { 32 }, !replacement)?;
    if replacement { check_game_key(name)?; }
    let prepared = readers.picture(bytes, &options, limits)?;
    let mut options = options;
    if !replacement && options.width == 0 && options.height == 0 {
        options.width = prepared.width;
        options.height = prepared.height;
    }
    let generated = if replacement { format!("pictures/replace/{name}.png") } else { format!("pictures/{name}.png") };
    let ext = extension(source_name, &["png", "jpg", "jpeg", "tga", "svg"])?;
    let original = format!("media/pictures/{name}.{ext}");
    let settings_file = format!("media/pictures/{name}.toml");
    ensure_new(project, &[generated.clone(), original.clone(), settings_file.clone()])?;
    let folder = if replacement { "pictures/replace" } else { "pictures" };
    if count_files(&project.join(folder), false, 1000)? >= 1000 {
        return Err(Problem::new("E_MEDIA_COUNT", "A mod can hold at most 1000 pictures of this kind."));
    }
    let settings = StoredSettings {
        target, original: original.clone(), generated: generated.clone(),
        settings: SettingsKind::Picture { options, source_width: prepared.source_width, source_height: prepared.source_height },
    };
    Ok(vec![put(original, bytes.to_vec()), put(settings_file, settings_bytes(&settings)?), put(generated, prepared.png)])
}

fn sound_changes(project: &Path, target: MediaTarget, name: &str, source_name: &str, bytes: &[u8], options: SoundOptions, limits: Limits, replacement: bool, readers: &dyn Readers) -> Result<Vec<Change>, Problem> {
    check_component(name, 100, false)?;
    let prepared = readers.sound(bytes, &options, limits)?;
    let ext = prepared.format.extension();
    let generated = if replacement { format!("sounds/replace/{name}.{ext}") } else { format!("sounds/{name}.{ext}") };
    let source_ext = extension(source_name, &["wav", "ogg", "flac", "mp3"])?;
    let media_folder = if replacement { "media/sounds/replace" } else { "media/sounds" };
    let original = format!("{media_folder}/{name}.{source_ext}");
    let settings_file = format!("{media_folder}/{name}.toml");
    ensure_new(project, &[generated.clone(), original.clone(), settings_file.clone()])?;
    let folder = if replacement { "sounds/replace" } else { "sounds" };
    if count_files(&project.join(folder), false, 64)? >= 64 {
        return Err(Problem::new("E_MEDIA_COUNT", "A mod can hold at most 64 ordinary sounds."));
    }
    let settings = StoredSettings {
        target, original: original.clone(), generated: generated.clone(),
        settings: SettingsKind::Sound { options, frames: prepared.frames, sample_rate: prepared.sample_rate, channels: prepared.channels },
    };
    Ok(vec![put(original, bytes.to_vec()), put(settings_file, settings_bytes(&settings)?), put(generated, prepared.bytes)])
}

fn engine_stem(load: EngineLoad, gear: Option<u8>, rpm: u32) -> String {
    match gear {
        Some(gear) => format!("g{gear}_{}_{rpm}", load.as_str()),
        None => format!("{}_{rpm}", load.as_str()),
    }
}

fn engine_changes(project: &Path, add: &EngineSetAdd, limits: Limits, readers: &dyn Readers) -> Result<Vec<Change>, Problem> {
    check_component(&add.car, 100, false)?;
    if add.recordings.iter().any(|r| r.gear.is_some_and(|g| !(1..=16).contains(&g))) {
        return Err(Problem::new("E_MEDIA_NAME", "An engine gear must be from 1 to 16."));
    }
    let prepared = readers.engine_set(&add.recordings, limits)?;
    if count_files(&project.join("sounds/engine"), true, 1024)? + prepared.len() > 1024 {
        return Err(Problem::new("E_MEDIA_COUNT", "A mod can hold at most 1024 engine recordings."));
    }
    let mut changes = Vec::new();
    let mut new_files = Vec::new();
    let mut added_seconds = 0.0;
    for (recording, output) in add.recordings.iter().zip(&prepared) {
        let stem = engine_stem(output.load, output.gear, output.rpm);
        let generated = format!("sounds/engine/{}/{stem}.wav", add.car);
        let source_ext = extension(&recording.source_name, &["wav", "ogg", "flac", "mp3"])?;
        let original = format!("media/sounds/engine/{}/{stem}.{source_ext}", add.car);
        let settings_file = format!("media/sounds/engine/{}/{stem}.toml", add.car);
        new_files.extend([generated.clone(), original.clone(), settings_file.clone()]);
        added_seconds += output.frames as f64 / f64::from(output.sample_rate);
        let target = MediaTarget::Engine { car: add.car.clone(), load: output.load, gear: output.gear, rpm: output.rpm };
        let settings = StoredSettings {
            target, original: original.clone(), generated: generated.clone(),
            settings: SettingsKind::Engine {
                rpm: output.rpm, load: output.load, gear: output.gear, cylinders: recording.cylinders,
                guessed_frequency_hz: output.guessed_frequency_hz, gain: output.gain,
                frames: output.frames, sample_rate: output.sample_rate,
            },
        };
        changes.push(put(original, recording.bytes.clone()));
        changes.push(put(settings_file, settings_bytes(&settings)?));
        changes.push(put(generated, output.bytes.clone()));
    }
    ensure_new(project, &new_files)?;
    let existing_seconds = engine_seconds(&project.join("media/sounds/engine").join(&add.car))?;
    if existing_seconds + added_seconds > 300.0 {
        return Err(Problem::new("E_MEDIA_COUNT", "All recordings for one car's engine may last at most 300 seconds."));
    }
    Ok(changes)
}

fn engine_seconds(root: &Path) -> Result<f64, Problem> {
    let mut seconds = 0.0;
    for file in files_recursive(root, 2048)? {
        if file.extension().and_then(|s| s.to_str()) != Some("toml") { continue; }
        let bytes = read_limited(&file, 1024 * 1024)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| Problem::new("E_MEDIA_SETTINGS", "A media settings file is not UTF-8."))?;
        let settings: StoredSettings = toml_edit::de::from_str(text)
            .map_err(|_| Problem::new("E_MEDIA_SETTINGS", "A media settings file is not valid."))?;
        if let SettingsKind::Engine { frames, sample_rate, .. } = settings.settings {
            if sample_rate != 0 { seconds += frames as f64 / f64::from(sample_rate); }
        }
    }
    Ok(seconds)
}

/// Build changes for a new own picture, own sound, or engine speed set. Nothing is written here.
pub fn add(project: &Path, media: &AddMedia, limits: Limits, readers: &dyn Readers) -> Result<Vec<Change>, Problem> {
    match media {
        AddMedia::Picture(add) => {
            let mut options = add.options;
            options.replacement = false;
            picture_changes(project, MediaTarget::Picture { name: add.name.clone() }, &add.name, &add.source_name, &add.bytes, options, limits, false, readers)
        }
        AddMedia::Sound(add) => sound_changes(project, MediaTarget::Sound { name: add.name.clone() }, &add.name, &add.source_name, &add.bytes, add.options, limits, false, readers),
        AddMedia::EngineSet(add) => engine_changes(project, add, limits, readers),
    }
}

/// Build changes for a replacement of a picture or sound belonging to the game.
pub fn replace(project: &Path, media: &ReplaceMedia, limits: Limits, readers: &dyn Readers) -> Result<Vec<Change>, Problem> {
    match media {
        ReplaceMedia::Picture(replace) => {
            let (width, height) = replace.size;
            let options = PictureOptions { width, height, replacement: true, fit: replace.fit };
            picture_changes(project, MediaTarget::PictureReplacement { key: replace.key.clone() }, &replace.key, &replace.source_name, &replace.bytes, options, limits, true, readers)
        }
        ReplaceMedia::Sound(replace) => sound_changes(project, MediaTarget::SoundReplacement { name: replace.name.clone() }, &replace.name, &replace.source_name, &replace.bytes, replace.options, limits, true, readers),
    }
}

fn files_recursive(root: &Path, limit: usize) -> Result<Vec<PathBuf>, Problem> {
    let mut files = Vec::new();
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        let read = match std::fs::read_dir(&directory) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(Problem::new("E_MEDIA_READ", "A media folder could not be read.")),
        };
        for entry in read {
            let entry = entry.map_err(|_| Problem::new("E_MEDIA_READ", "A media folder could not be read."))?;
            let kind = entry.file_type().map_err(|_| Problem::new("E_MEDIA_READ", "A media file could not be read."))?;
            if kind.is_dir() { directories.push(entry.path()); }
            if kind.is_file() {
                files.push(entry.path());
                if files.len() + directories.len() > limit {
                    return Err(Problem::new("E_MEDIA_COUNT", "The media folder has too many files to read safely."));
                }
            }
        }
    }
    files.sort();
    Ok(files)
}

fn relative(project: &Path, path: &Path) -> Result<String, Problem> {
    let relative = path.strip_prefix(project).map_err(|_| Problem::new("E_MEDIA_PATH", "A media path leaves the project."))?;
    let text = relative.to_str().ok_or_else(|| Problem::new("E_MEDIA_PATH", "A media path is not valid UTF-8."))?;
    safe_relative(text)?;
    Ok(text.replace('\\', "/"))
}

struct SettingsScan {
    valid: Vec<(String, StoredSettings)>,
    damaged: Vec<Problem>,
}

fn read_one_settings(path: &Path) -> Result<StoredSettings, Problem> {
    let bytes = read_limited(path, 1024 * 1024)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| Problem::new("E_MEDIA_SETTINGS", "A media settings file is not UTF-8."))?;
    let settings: StoredSettings = toml_edit::de::from_str(text)
        .map_err(|_| Problem::new("E_MEDIA_SETTINGS", "A media settings file is not valid."))?;
    safe_relative(&settings.original)?;
    safe_relative(&settings.generated)?;
    if !settings.original.starts_with("media/")
        || !(settings.generated.starts_with("pictures/") || settings.generated.starts_with("sounds/"))
    { return Err(Problem::new("E_MEDIA_PATH", "A media settings file contains an unexpected path.")); }
    Ok(settings)
}

fn scan_settings(project: &Path) -> Result<SettingsScan, Problem> {
    let mut valid = Vec::new();
    let mut damaged = Vec::new();
    for root in [project.join("media/pictures"), project.join("media/sounds")] {
        for path in files_recursive(&root, 4096)? {
            if path.extension().and_then(|s| s.to_str()) != Some("toml") { continue; }
            let file = relative(project, &path)?;
            match read_one_settings(&path) {
                Ok(settings) => {
                    valid.push((file, settings));
                    if valid.len() > 4096 { return Err(Problem::new("E_MEDIA_COUNT", "The media folder has too many settings files.")); }
                }
                Err(problem) => damaged.push(problem.in_file(file)),
            }
        }
    }
    Ok(SettingsScan { valid, damaged })
}

fn read_settings(project: &Path) -> Result<Vec<(String, StoredSettings)>, Problem> {
    Ok(scan_settings(project)?.valid)
}

fn parse_engine_target(car: &str, stem: &str) -> Option<MediaTarget> {
    let (prefix, rpm) = stem.rsplit_once('_')?;
    let rpm = rpm.parse().ok()?;
    let (gear, load) = match prefix {
        "on" => (None, EngineLoad::On),
        "off" => (None, EngineLoad::Off),
        _ => {
            let (gear, load) = prefix.rsplit_once('_')?;
            let gear = gear.strip_prefix('g')?.parse().ok()?;
            let load = match load { "on" => EngineLoad::On, "off" => EngineLoad::Off, _ => return None };
            (Some(gear), load)
        }
    };
    Some(MediaTarget::Engine { car: car.into(), load, gear, rpm })
}

fn target_for_generated(file: &str) -> Option<MediaTarget> {
    let path = Path::new(file);
    let stem = path.file_stem()?.to_str()?;
    let parts: Option<Vec<_>> = path.components().map(|c| c.as_os_str().to_str()).collect();
    let parts = parts?;
    match parts.as_slice() {
        ["pictures", "replace", _] => Some(MediaTarget::PictureReplacement { key: stem.into() }),
        ["pictures", _] => Some(MediaTarget::Picture { name: stem.into() }),
        ["sounds", "replace", _] => Some(MediaTarget::SoundReplacement { name: stem.into() }),
        ["sounds", "engine", car, _] => parse_engine_target(car, stem),
        ["sounds", _] => Some(MediaTarget::Sound { name: stem.into() }),
        _ => None,
    }
}

/// List generated media and its original/settings paths, including files added outside the Studio.
pub fn list(project: &Path) -> Result<MediaList, Problem> {
    let scan = scan_settings(project)?;
    let mut entries: Vec<MediaEntry> = scan.valid.iter().map(|(file, settings)| MediaEntry {
        target: settings.target.clone(), generated: settings.generated.clone(),
        original: Some(settings.original.clone()), settings: Some(file.clone()),
        detail: match &settings.settings {
            SettingsKind::Picture { options, source_width, source_height } => MediaDetail::Picture {
                options: *options, source_width: *source_width, source_height: *source_height,
            },
            SettingsKind::Sound { options, frames, sample_rate, channels } => MediaDetail::Sound {
                options: *options, frames: *frames, sample_rate: *sample_rate, channels: *channels,
            },
            SettingsKind::Engine { rpm, load, gear, cylinders, gain, frames, sample_rate, .. } => MediaDetail::Engine {
                rpm: *rpm, load: *load, gear: *gear, cylinders: *cylinders, frames: *frames, sample_rate: *sample_rate, gain: *gain,
            },
        },
    }).collect();
    let known: HashSet<String> = entries.iter().map(|entry| entry.generated.clone()).collect();
    for root in [project.join("pictures"), project.join("sounds")] {
        for path in files_recursive(&root, 4096)? {
            let file = relative(project, &path)?;
            if known.contains(&file) { continue; }
            if let Some(target) = target_for_generated(&file) {
                let detail = match &target {
                    MediaTarget::PictureReplacement { key } => game_key_size(key).map(|(width, height)| MediaDetail::Picture {
                        options: PictureOptions { width, height, replacement: true, fit: Fit::Contain },
                        source_width: width, source_height: height,
                    }).unwrap_or_default(),
                    _ => MediaDetail::Unknown,
                };
                entries.push(MediaEntry { target, generated: file, original: None, settings: None, detail });
            }
        }
    }
    entries.sort_by(|a, b| a.generated.cmp(&b.generated));
    Ok(MediaList { entries, damaged: scan.damaged })
}

/// The stored settings of one target and the file they live in.
fn settings_for(project: &Path, target: &MediaTarget) -> Result<Option<(String, StoredSettings)>, Problem> {
    Ok(read_settings(project)?.into_iter().find(|(_, stored)| &stored.target == target))
}

/// The original bytes of a target, when it has one. Files put in by another program have none.
pub fn original_bytes(project: &Path, target: &MediaTarget, limit: u64) -> Result<Option<Vec<u8>>, Problem> {
    let Some((_, stored)) = settings_for(project, target)? else { return Ok(None) };
    let path = project.join(&stored.original);
    if !path.is_file() { return Ok(None); }
    Ok(Some(read_limited(&path, limit)?))
}

/// Give an own picture or sound another name. Replacements keep the game's name.
pub fn rename(project: &Path, target: &MediaTarget, new_name: &str) -> Result<Vec<Change>, Problem> {
    let (old_name, picture) = match target {
        MediaTarget::Picture { name } => (name.clone(), true),
        MediaTarget::Sound { name } => (name.clone(), false),
        _ => return Err(Problem::new("E_MEDIA_RENAME", "The game's own pictures and sounds cannot be renamed.")),
    };
    check_component(new_name, if picture { 32 } else { 100 }, picture)?;
    if old_name == new_name { return Ok(Vec::new()); }
    let Some((settings_file, mut stored)) = settings_for(project, target)? else {
        // A file put in by another program: rename the generated file and leave it as it is.
        let folder = if picture { "pictures" } else { "sounds" };
        let old_file = match target {
            MediaTarget::Sound { .. } => files_recursive(&project.join(folder), 128)?.into_iter()
                .filter_map(|path| relative(project, &path).ok())
                .find(|file| Path::new(file).file_stem().and_then(|s| s.to_str()) == Some(old_name.as_str())),
            _ => Some(format!("{folder}/{old_name}.png")),
        };
        let Some(old_file) = old_file.filter(|file| project.join(file).is_file()) else {
            return Err(Problem::new("E_MEDIA_MISSING", "There is no such picture or sound in this project."));
        };
        let ext = Path::new(&old_file).extension().and_then(|s| s.to_str()).unwrap_or("png");
        let new_file = format!("{folder}/{new_name}.{ext}");
        ensure_new(project, std::slice::from_ref(&new_file))?;
        let bytes = read_limited(&project.join(&old_file), 32 * 1024 * 1024)?;
        return Ok(vec![Change::Remove { file: old_file }, put(new_file, bytes)]);
    };
    let folder = if picture { "pictures" } else { "sounds" };
    let ext = Path::new(&stored.generated).extension().and_then(|s| s.to_str()).unwrap_or("png");
    let new_generated = format!("{folder}/{new_name}.{ext}");
    let original_ext = Path::new(&stored.original).extension().and_then(|s| s.to_str()).unwrap_or("png");
    let media_folder = Path::new(&stored.original).parent().and_then(|p| p.to_str()).unwrap_or("media").replace('\\', "/");
    let new_original = format!("{media_folder}/{new_name}.{original_ext}");
    let new_settings = format!("{media_folder}/{new_name}.toml");
    ensure_new(project, &[new_generated.clone(), new_original.clone(), new_settings.clone()])?;
    let generated_bytes = read_limited(&project.join(&stored.generated), 32 * 1024 * 1024)?;
    let original = read_limited(&project.join(&stored.original), 32 * 1024 * 1024)?;
    let old_generated = stored.generated.clone();
    let old_original = stored.original.clone();
    stored.target = match target {
        MediaTarget::Picture { .. } => MediaTarget::Picture { name: new_name.into() },
        _ => MediaTarget::Sound { name: new_name.into() },
    };
    stored.generated = new_generated.clone();
    stored.original = new_original.clone();
    Ok(vec![
        Change::Remove { file: old_generated },
        Change::Remove { file: old_original },
        Change::Remove { file: settings_file },
        put(new_generated, generated_bytes),
        put(new_original, original),
        put(new_settings, settings_bytes(&stored)?),
    ])
}

/// Make an own picture or a replacement anew from its original with the chosen shape and fit.
pub fn edit_picture(project: &Path, target: &MediaTarget, options: PictureOptions, limits: Limits, readers: &dyn Readers) -> Result<Vec<Change>, Problem> {
    let (settings_file, mut stored) = settings_for(project, target)?.ok_or_else(|| {
        Problem::new("E_MEDIA_ORIGINAL", "This picture has no original in the project to make it from. Drop the picture in again.")
    })?;
    let replacement = matches!(target, MediaTarget::PictureReplacement { .. });
    let mut options = options;
    options.replacement = replacement;
    if replacement {
        // Of the game's picture; the name need not tell it.
        let SettingsKind::Picture { options: made, .. } = &stored.settings else { return Err(name_error()) };
        options.width = made.width;
        options.height = made.height;
    }
    let original = read_limited(&project.join(&stored.original), limits.max_input_bytes as u64)?;
    let prepared = readers.picture(&original, &options, limits)?;
    if !replacement && options.width == 0 && options.height == 0 {
        options.width = prepared.width;
        options.height = prepared.height;
    }
    stored.settings = SettingsKind::Picture { options, source_width: prepared.source_width, source_height: prepared.source_height };
    Ok(vec![
        put(stored.generated.clone(), prepared.png),
        put(settings_file, settings_bytes(&stored)?),
    ])
}

/// Make an own sound or a replacement anew from its original with the chosen options.
pub fn edit_sound(project: &Path, target: &MediaTarget, options: SoundOptions, limits: Limits, readers: &dyn Readers) -> Result<Vec<Change>, Problem> {
    let (settings_file, mut stored) = settings_for(project, target)?.ok_or_else(|| {
        Problem::new("E_MEDIA_ORIGINAL", "This sound has no original in the project to make it from. Drop the sound in again.")
    })?;
    let original = read_limited(&project.join(&stored.original), limits.max_input_bytes as u64)?;
    let prepared = readers.sound(&original, &options, limits)?;
    let replacement = matches!(target, MediaTarget::SoundReplacement { .. });
    let old_generated = stored.generated.clone();
    let ext = prepared.format.extension();
    let stem = Path::new(&stored.generated).file_stem().and_then(|s| s.to_str()).ok_or_else(|| {
        Problem::new("E_MEDIA_PATH", "A media settings file contains an unexpected path.")
    })?;
    let folder = if replacement { "sounds/replace" } else { "sounds" };
    let new_generated = format!("{folder}/{stem}.{ext}");
    let mut changes = Vec::new();
    if new_generated != old_generated {
        if project.join(&new_generated).exists() {
            return Err(Problem::new("E_MEDIA_EXISTS", "A media file with this name already exists in the project."));
        }
        changes.push(Change::Remove { file: old_generated });
    }
    stored.generated = new_generated.clone();
    stored.settings = SettingsKind::Sound {
        options, frames: prepared.frames, sample_rate: prepared.sample_rate, channels: prepared.channels,
    };
    changes.push(put(new_generated, prepared.bytes));
    changes.push(put(settings_file, settings_bytes(&stored)?));
    Ok(changes)
}

/// Return generated, original, and settings removals. Missing files are simply omitted.
pub fn remove(project: &Path, target: &MediaTarget) -> Result<Vec<Change>, Problem> {
    let settings = read_settings(project)?;
    let mut changes = Vec::new();
    let mut found = false;
    for (settings_file, stored) in settings {
        if &stored.target == target {
            found = true;
            for file in [stored.generated, stored.original, settings_file] {
                if project.join(&file).exists() { changes.push(Change::Remove { file }); }
            }
        }
    }
    if found { return Ok(changes); }

    let candidates: Vec<String> = match target {
        MediaTarget::Picture { name } => { check_component(name, 32, true)?; vec![format!("pictures/{name}.png")] }
        MediaTarget::PictureReplacement { key } => { check_game_key(key)?; vec![format!("pictures/replace/{key}.png")] }
        MediaTarget::Sound { name } | MediaTarget::SoundReplacement { name } => {
            check_component(name, 100, false)?;
            let folder = if matches!(target, MediaTarget::Sound { .. }) { "sounds" } else { "sounds/replace" };
            files_recursive(&project.join(folder), 128)?.into_iter().filter_map(|path| {
                let file = relative(project, &path).ok()?;
                if Path::new(&file).parent() != Some(Path::new(folder)) { return None; }
                if path.file_stem().and_then(|s| s.to_str()) == Some(name.as_str()) { Some(file) } else { None }
            }).collect()
        }
        MediaTarget::Engine { car, load, gear, rpm } => {
            check_component(car, 100, false)?;
            let stem = engine_stem(*load, *gear, *rpm);
            files_recursive(&project.join("sounds/engine").join(car), 128)?.into_iter().filter_map(|path| {
                if path.file_stem().and_then(|s| s.to_str()) == Some(stem.as_str()) {
                    relative(project, &path).ok()
                } else { None }
            }).collect()
        }
    };
    for file in candidates {
        if project.join(&file).exists() { changes.push(Change::Remove { file }); }
    }
    Ok(changes)
}

fn size(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once('x')?;
    let width: u32 = width.parse().ok()?;
    let height: u32 = height.parse().ok()?;
    (width > 0 && height > 0 && width <= 2048 && height <= 2048
        && width.is_power_of_two() && height.is_power_of_two()).then_some((width, height))
}

fn hex(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Return the dimensions encoded in a game texture key and reject keys unsafe as file names.
pub fn game_key_size(key: &str) -> Result<(u32, u32), Problem> {
    let invalid = || Problem::new("E_MEDIA_NAME", "This is not a valid game picture key.");
    if let Some(rest) = key.strip_prefix("p-") {
        let parts: Vec<_> = rest.split('-').collect();
        if parts.len() != 3 || !hex(parts[0], 16) || !hex(parts[1], 6) {
            return Err(invalid());
        }
        return size(parts[2]).ok_or_else(invalid);
    }
    let (dimensions, id) = key.split_once('-').ok_or_else(invalid)?;
    if !hex(id, 16) { return Err(invalid()); }
    size(dimensions).ok_or_else(invalid)
}

/// Whether a replacement may have this name: that of a picture or of a palette. A palette's may lack the size, and one file
/// then stands for all of them: a car's paint comes in several (GT Beyond, `find` in `runtime/ge/hdtex.hpp`).
fn check_game_key(key: &str) -> Result<(), Problem> {
    let any_size = key.starts_with("p-") && game_key_size(&format!("{key}-1x1")).is_ok();
    if any_size { Ok(()) } else { game_key_size(key).map(|_| ()) }
}

/// The shape a replacement of this name is made for: the one in the name, else that of the largest picture with this
/// palette among those the game has shown.
pub fn replacement_size(dump: &Path, key: &str) -> Result<(u32, u32), Problem> {
    if let Ok(size) = game_key_size(key) { return Ok(size); }
    check_game_key(key)?;
    read_game_list(dump)?.into_iter()
        .filter(|(_, palette, ..)| palette.as_deref().and_then(without_size) == Some(key))
        .map(|(.., width, height)| (width, height))
        .max_by_key(|(width, height)| width * height)
        .ok_or_else(|| Problem::new("E_GAME_PICTURES", "This picture of the game is not in the list yet. Let the game show it for a moment and try again."))
}

fn without_size(palette: &str) -> Option<&str> {
    palette.rsplit_once('-').map(|(name, _)| name)
}

/// The game's sounds a mod may replace: those `gtts:sound` plays by name and the music groups
/// (`rust/gtcore/src/sound.rs`). The game's "return" makes no sound, so there is nothing to replace.
const EFFECTS: [&str; 7] = ["ok", "cancel", "cursor", "start", "coin", "count_s", "count_d"];
const GROUPS: [(&str, u32); 46] = [
    ("racing", 28), ("menu", 1), ("license_bronze", 1), ("license_silver", 1), ("license_gold", 1),
    ("quick_before", 1), ("start", 2), ("quick_after", 1), ("before_race", 1), ("license_failed", 1),
    ("prize", 1), ("finish_1", 1), ("finish_2", 1), ("finish_3", 1), ("finish_4", 1), ("finish_5", 1),
    ("finish_6", 1), ("finish_drift_1", 1), ("finish_other", 1), ("mission", 1), ("dealer", 1),
    ("arcade", 1), ("license_start", 1), ("online", 1), ("title", 1), ("theater", 1), ("event_0", 1),
    ("event_1", 1), ("event_2", 1), ("event_3", 1), ("event_4", 1), ("event_5", 1), ("event_6", 1),
    ("event_7", 1), ("event_8", 1), ("event_9", 1), ("event_10", 1), ("event_11", 1), ("event_12", 1),
    ("event_13", 1), ("event_14", 1), ("event_15", 1), ("event_16", 1), ("option", 1), ("manual", 1), ("jackpot", 1),
];

/// The names of game sounds that a mod may replace, in the order the Studio lists them.
pub fn game_sound_names() -> Vec<String> {
    let mut names: Vec<String> = EFFECTS.iter().map(|name| (*name).to_string()).collect();
    for (group, count) in GROUPS {
        for track in 0..count { names.push(format!("{group}-{track}")); }
    }
    names
}

/// The sounds and music of the game, with whether this project replaces each.
pub fn game_sounds(project: &Path) -> Result<Vec<GameSound>, Problem> {
    let mut sounds = Vec::new();
    for name in EFFECTS {
        sounds.push(GameSound {
            name: name.into(), group: String::new(), track: None, effect: true,
            replaced: replacement_sound_exists(project, name),
        });
    }
    for (group, count) in GROUPS {
        for track in 0..count {
            let name = format!("{group}-{track}");
            sounds.push(GameSound {
                name: name.clone(), group: group.into(), track: Some(track), effect: false,
                replaced: replacement_sound_exists(project, &name),
            });
        }
    }
    Ok(sounds)
}

fn replacement_sound_exists(project: &Path, name: &str) -> bool {
    ["ogg", "wav"].iter().any(|ext| project.join(format!("sounds/replace/{name}.{ext}")).is_file())
}

/// The rows of `pictures.tsv`, `key<TAB>palette-and-size` or `key<TAB>-`, the newest first. The game may be writing it: a row
/// that is not whole yet is left out, as is a damaged one.
fn read_game_list(dump: &Path) -> Result<Vec<(String, Option<String>, u32, u32)>, Problem> {
    let none = || Problem::new(
        "E_NO_GAME_PICTURES",
        "No picture of the game is here yet. Start the game from Test (start_game) and visit the screens you want to change: their pictures appear here.",
    );
    let file = dump.join("pictures.tsv");
    if !file.exists() { return Err(none()); }
    let bytes = read_limited(&file, 64 * 1024 * 1024)
        .map_err(|_| Problem::new("E_GAME_PICTURES", "The list of the game's pictures could not be read."))?;
    let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |end| end + 1);
    let mut seen = std::collections::HashSet::new();
    let rows: Vec<_> = String::from_utf8_lossy(&bytes[..whole]).lines().rev().filter_map(|line| {
        let (key, palette) = line.split_once('\t')?;
        let (width, height) = game_key_size(key).ok()?;
        let palette = (palette != "-").then_some(palette);
        if palette.is_some_and(|p| game_key_size(p).is_err()) || !seen.insert(key.to_string()) { return None; }
        Some((key.to_string(), palette.map(str::to_owned), width, height))
    }).collect();
    if rows.is_empty() { return Err(none()); }
    Ok(rows)
}

fn replacement_picture_exists(project: &Path, key: &str, palette: Option<&str>) -> bool {
    [Some(key), palette, palette.and_then(without_size)].into_iter().flatten()
        .any(|name| project.join("pictures/replace").join(format!("{name}.png")).is_file())
}

/// The game's pictures for the grid: no pixels, search by key or palette, and whether the mod replaces each.
pub fn game_picture_index(dump: &Path, project: &Path, search: &str) -> Result<Vec<GamePictureMeta>, Problem> {
    let query = search.to_lowercase();
    let mut pictures = Vec::new();
    for (key, palette_key, width, height) in read_game_list(dump)? {
        if !query.is_empty() && !key.to_lowercase().contains(&query)
            && !palette_key.as_ref().is_some_and(|p| p.to_lowercase().contains(&query)) { continue; }
        let replaced = replacement_picture_exists(project, &key, palette_key.as_deref());
        pictures.push(GamePictureMeta { name: key.clone(), key, palette_key, width, height, replaced });
    }
    Ok(pictures)
}

/// Pictures of the game as the game wrote them, each opened by `readers` first; with `side`, small versions
/// of them. In the order of `keys`.
pub fn game_picture_images(
    dump: &Path,
    keys: &[String],
    side: Option<u32>,
    limits: Limits,
    readers: &dyn Readers,
) -> Vec<Result<Vec<u8>, Problem>> {
    let unreadable = |key: &str| {
        Problem::new("E_GAME_PICTURES", "A game picture could not be read.").in_file(format!("{key}.png"))
    };
    let mut all = Vec::with_capacity(keys.len());
    for batch in keys.chunks(64) {
        let read: Vec<Result<Vec<u8>, Problem>> = batch
            .iter()
            .map(|key| {
                game_key_size(key)?;
                read_limited(&dump.join(format!("{key}.png")), limits.max_input_bytes as u64)
                    .ok()
                    .filter(|bytes| bytes.starts_with(b"\x89PNG"))
                    .ok_or_else(|| unreadable(key))
            })
            .collect();
        let present: Vec<Vec<u8>> = read.iter().filter_map(|r| r.as_ref().ok().cloned()).collect();
        let mut small = readers.thumbnails(&present, side.unwrap_or(16), limits).into_iter();
        all.extend(read.into_iter().zip(batch).map(|(bytes, key)| {
            let bytes = bytes?;
            let small = small.next().ok_or_else(|| unreadable(key))??;
            Ok(if side.is_some() { small } else { bytes })
        }));
    }
    all
}

/// Index `gtmod pictures <out>`: stable key/name, size, a small PNG preview, search, and replacement state.
pub fn game_pictures(
    dump: &Path,
    project: &Path,
    search: &str,
    readers: &dyn Readers,
) -> Result<Vec<GamePicture>, Problem> {
    let query = search.to_lowercase();
    let mut pictures: Vec<GamePicture> = Vec::new();
    // The files read and not yet looked at, of the last `waiting.len()` pictures.
    let mut waiting = Vec::new();
    let mut waiting_bytes = 0;
    let look = |pictures: &mut Vec<GamePicture>, waiting: &mut Vec<Vec<u8>>| -> Result<(), Problem> {
        let previews = readers.thumbnails(waiting, 64, Limits::default());
        let first = pictures.len() - waiting.len();
        for (picture, preview_png) in pictures[first..].iter_mut().zip(previews) {
            picture.preview_png = preview_png?;
        }
        waiting.clear();
        Ok(())
    };
    for (key, palette_key, width, height) in read_game_list(dump)? {
        if !query.is_empty() && !key.to_lowercase().contains(&query)
            && !palette_key.as_ref().is_some_and(|p| p.to_lowercase().contains(&query)) { continue; }
        let path = dump.join(format!("{key}.png"));
        let bytes = read_limited(&path, Limits::default().max_input_bytes as u64)
            .map_err(|_| Problem::new("E_GAME_PICTURES", "A game picture preview could not be read.").in_file(format!("{key}.png")))?;
        waiting_bytes += bytes.len();
        waiting.push(bytes);
        let replaced = replacement_picture_exists(project, &key, palette_key.as_deref());
        pictures.push(GamePicture {
            key: key.clone(), name: key, palette_key,
            width, height, preview_png: Vec::new(), replaced,
        });
        if waiting.len() == 64 || waiting_bytes >= 64 << 20 {
            look(&mut pictures, &mut waiting)?;
            waiting_bytes = 0;
        }
    }
    if !waiting.is_empty() {
        look(&mut pictures, &mut waiting)?;
    }
    Ok(pictures)
}
