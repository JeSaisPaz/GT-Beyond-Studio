//! Sounds: the mod's own sounds, and replacements of the game's menu sounds and music.

use std::collections::BTreeMap;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use studio_media::{
    AddMedia, GameSound, Limits, MediaDetail, MediaList, MediaTarget, SoundAdd, SoundOptions,
    SoundReplace, ReplaceMedia,
};

use super::media;
use crate::{Answer, Studio};

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// The mod's own sounds and its replacements of the game's sounds, with options and sizes.
    SoundList,
    /// The game's menu sounds and music, with whether the mod replaces each.
    SoundGameList,
    /// Add a sound to the mod from a WAV, OGG, FLAC or MP3 file on this PC.
    SoundAdd {
        source: PathBuf,
        /// 1 to 100 letters, digits or `_.-`; made from the file name if absent.
        name: Option<String>,
        /// Cut the silence at the start and end (default true).
        trim: Option<bool>,
        /// Even out the loudness (default true).
        normalize: Option<bool>,
        /// Play the whole sound again and again (default false).
        looped: Option<bool>,
        /// Start of the part kept, in frames (0 = the start).
        start: Option<u64>,
        /// End of the part kept, in frames (0 = the end).
        end: Option<u64>,
        /// auto, ogg or wav (default auto).
        format: Option<String>,
    },
    /// Change how one of the mod's sounds is made; it is made anew from its original.
    SoundEdit {
        name: String,
        trim: Option<bool>,
        normalize: Option<bool>,
        looped: Option<bool>,
        /// First frame kept; 0 is the start (absent leaves it).
        start: Option<u64>,
        end: Option<u64>,
        /// auto, ogg or wav (absent leaves it).
        format: Option<String>,
    },
    /// Give one of the mod's sounds another name.
    SoundRename { name: String, to: String },
    /// Take a sound out of the mod.
    SoundRemove { name: String },
    /// The waveform of a sound's original, for trimming: 320 peaks from 0 to 1, one for each part of the sound.
    SoundWave {
        name: String,
        /// The sound is a replacement of one of the game's (absent = one of the mod's own).
        game: Option<bool>,
    },
    /// Replace one of the game's sounds or pieces of music with a WAV, OGG, FLAC or MP3 file on this PC.
    GameSoundReplace {
        /// Name from the game's list: `ok`, `menu-0`, `racing-3`.
        name: String,
        source: PathBuf,
        trim: Option<bool>,
        normalize: Option<bool>,
        looped: Option<bool>,
        start: Option<u64>,
        end: Option<u64>,
        format: Option<String>,
    },
    /// Change how a replaced game sound is made.
    GameSoundEdit {
        name: String,
        trim: Option<bool>,
        normalize: Option<bool>,
        looped: Option<bool>,
        start: Option<u64>,
        end: Option<u64>,
        format: Option<String>,
    },
    /// Take a replacement of a game sound back out; the game plays its own sound again.
    GameSoundRemove { name: String },
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::SoundList => {
            let mut list = studio_media::list(&studio.project()?).map_err(|p| vec![media::problem(p)])?;
            list.damaged.retain(|problem| problem.file.as_deref().is_some_and(|file| file.starts_with("media/sounds/")));
            let MediaList { entries, damaged } = list;
            let entries: Vec<_> = entries.into_iter().filter(|e| matches!(
                e.target, MediaTarget::Sound { .. } | MediaTarget::SoundReplacement { .. }
            )).collect();
            Ok(json!(MediaList { entries, damaged }))
        }
        Do::SoundGameList => {
            let sounds: Vec<GameSound> = studio_media::game_sounds(&studio.project()?).map_err(|p| vec![media::problem(p)])?;
            crate::value(sounds)
        }
        Do::SoundAdd { source, name, trim, normalize, looped, start, end, format } => {
            let project = studio.project()?;
            let (source_name, bytes) = media::source(&source)?;
            let taken: BTreeMap<String, ()> = studio_media::list(&project).map_err(|p| vec![media::problem(p)])?
                .entries.into_iter().filter_map(|e| match e.target {
                    MediaTarget::Sound { name } => Some((name, ())),
                    _ => None,
                }).collect();
            let taken = taken.into_keys().collect();
            let name = name.unwrap_or_else(|| media::free_name(&source_name, false, &taken));
            let options = SoundOptions {
                trim: trim.unwrap_or(true), normalize: normalize.unwrap_or(true), looped: looped.unwrap_or(false),
                start: start.filter(|n| *n > 0), end: end.filter(|n| *n > 0),
                loop_start: None, loop_end: None,
                format: media::sound_format(format.as_deref().unwrap_or("auto"))?,
            };
            let media = AddMedia::Sound(SoundAdd { name: name.clone(), source_name, bytes, options });
            let changes = studio_media::add(&project, &media, Limits::default(), &media::readers())
                .map_err(|p| vec![media::problem(p)])?;
            let mut done = media::committed(studio, "put_file", &name, changes)?;
            done["name"] = json!(name);
            Ok(done)
        }
        Do::SoundEdit { name, trim, normalize, looped, start, end, format } => {
            let options = merged_options(&studio.project()?, &MediaTarget::Sound { name: name.clone() },
                trim, normalize, looped, start, end, format)?;
            edit(studio, &MediaTarget::Sound { name: name.clone() }, options, &name)
        }
        Do::SoundRename { name, to } => {
            let project = studio.project()?;
            let changes = studio_media::rename(&project, &MediaTarget::Sound { name }, &to)
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "rename", &to, changes)
        }
        Do::SoundRemove { name } => {
            let project = studio.project()?;
            let changes = studio_media::remove(&project, &MediaTarget::Sound { name: name.clone() })
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "remove", &name, changes)
        }
        Do::SoundWave { name, game } => {
            let project = studio.project()?;
            let target = if game.unwrap_or(false) {
                MediaTarget::SoundReplacement { name }
            } else {
                MediaTarget::Sound { name }
            };
            let limits = Limits::default();
            let original = studio_media::original_bytes(&project, &target, limits.max_input_bytes as u64)
                .map_err(|p| vec![media::problem(p)])?.ok_or_else(|| {
                    vec![studio_core::Problem::new("E_MEDIA_ORIGINAL", "This sound has no original in the project to draw its waveform from.")]
                })?;
            let audio = media::readers().decode_audio(&original, limits)
                .map_err(|e| vec![studio_core::Problem::new(&e.code, e.message)])?;
            crate::value(waveform(&audio))
        }
        Do::GameSoundReplace { name, source, trim, normalize, looped, start, end, format } => {
            let project = studio.project()?;
            let known = studio_media::game_sounds(&project).map_err(|p| vec![media::problem(p)])?;
            let entry = known.iter().find(|s| s.name == name).ok_or_else(|| {
                vec![studio_core::Problem::new("E_MEDIA_NAME", "The game has no sound or music of that name.").at("sounds/replace")]
            })?;
            let (source_name, bytes) = media::source(&source)?;
            let options = SoundOptions {
                trim: trim.unwrap_or(true), normalize: normalize.unwrap_or(true), looped: looped.unwrap_or(!entry.effect),
                start: start.filter(|n| *n > 0), end: end.filter(|n| *n > 0),
                loop_start: None, loop_end: None,
                format: media::sound_format(format.as_deref().unwrap_or("auto"))?,
            };
            let media = ReplaceMedia::Sound(SoundReplace { name: name.clone(), source_name, bytes, options });
            let changes = studio_media::replace(&project, &media, Limits::default(), &media::readers())
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "put_file", &name, changes)
        }
        Do::GameSoundEdit { name, trim, normalize, looped, start, end, format } => {
            let options = merged_options(&studio.project()?, &MediaTarget::SoundReplacement { name: name.clone() },
                trim, normalize, looped, start, end, format)?;
            edit(studio, &MediaTarget::SoundReplacement { name: name.clone() }, options, &name)
        }
        Do::GameSoundRemove { name } => {
            let project = studio.project()?;
            let changes = studio_media::remove(&project, &MediaTarget::SoundReplacement { name: name.clone() })
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "remove", &name, changes)
        }
    }
}

fn edit(studio: &Studio, target: &MediaTarget, options: SoundOptions, about: &str) -> Answer {
    let project = studio.project()?;
    let changes = studio_media::edit_sound(&project, target, options, Limits::default(), &media::readers())
        .map_err(|p| vec![media::problem(p)])?;
    media::committed(studio, "write_file", about, changes)
}

/// The options a sound has now, with the ones given here on top. `start` and `end` of 0 clear the trim mark.
fn merged_options(project: &std::path::Path, target: &MediaTarget, trim: Option<bool>, normalize: Option<bool>, looped: Option<bool>, start: Option<u64>, end: Option<u64>, format: Option<String>) -> Result<SoundOptions, Vec<studio_core::Problem>> {
    let list = studio_media::list(project).map_err(|p| vec![media::problem(p)])?;
    let current = list.entries.into_iter().find_map(|entry| {
        if &entry.target != target { return None; }
        match entry.detail {
            MediaDetail::Sound { options, .. } => Some(options),
            _ => None,
        }
    }).ok_or_else(|| vec![studio_core::Problem::new("E_MEDIA_ORIGINAL", "This sound has no original in the project to make it from. Drop the sound in again.")])?;
    let format = match format {
        Some(text) => media::sound_format(&text)?,
        None => current.format,
    };
    Ok(SoundOptions {
        trim: trim.unwrap_or(current.trim),
        normalize: normalize.unwrap_or(current.normalize),
        looped: looped.unwrap_or(current.looped),
        start: match start { Some(0) => None, Some(n) => Some(n), None => current.start },
        end: match end { Some(0) => None, Some(n) => Some(n), None => current.end },
        loop_start: current.loop_start,
        loop_end: current.loop_end,
        format,
    })
}

struct Wave {
    frames: u64,
    sample_rate: u32,
    channels: u16,
    peak: f32,
    peaks: Vec<f32>,
}

fn waveform(audio: &studio_media::Audio) -> Wave {
    const BUCKETS: usize = 320;
    let channels = usize::from(audio.channels.max(1));
    let frames = audio.frames() as usize;
    let mut peak = 0.0f32;
    let mut peaks = vec![0.0f32; BUCKETS];
    if frames > 0 {
        for frame in 0..frames {
            let mut value = 0.0f32;
            for channel in 0..channels {
                value = value.max(audio.samples[frame * channels + channel].abs());
            }
            peak = peak.max(value);
            let bucket = frame * BUCKETS / frames;
            if value > peaks[bucket] { peaks[bucket] = value; }
        }
        if peak > 0.0 {
            for value in &mut peaks { *value = (*value / peak).clamp(0.0, 1.0); }
        }
    }
    Wave { frames: frames as u64, sample_rate: audio.sample_rate, channels: audio.channels, peak, peaks }
}

impl serde::Serialize for Wave {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("Wave", 5)?;
        out.serialize_field("frames", &self.frames)?;
        out.serialize_field("sample_rate", &self.sample_rate)?;
        out.serialize_field("channels", &self.channels)?;
        out.serialize_field("peak", &self.peak)?;
        out.serialize_field("peaks", &self.peaks)?;
        out.end()
    }
}
