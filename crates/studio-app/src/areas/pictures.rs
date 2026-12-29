//! Pictures: the mod's own pictures, and replacements of the game's pictures.

use std::collections::BTreeSet;
use std::path::PathBuf;

use base64::Engine;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use studio_media::{
    AddMedia, GamePictureMeta, Limits, MediaList, MediaTarget, PictureAdd, PictureOptions,
    PictureReplace, ReplaceMedia,
};

use super::media;
use crate::{Answer, Studio};

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// The mod's own pictures and its replacements of the game's pictures, with size and fit.
    PictureList,
    /// Add a picture to the mod from a file on this PC. Its size follows the picture unless width and height are given.
    PictureAdd {
        source: PathBuf,
        /// 1 to 32 small letters, digits or `_.-`, first a letter or digit; made from the file name if absent.
        name: Option<String>,
        /// Wide side in pixels; absent with height keeps the picture's own shape.
        width: Option<u32>,
        height: Option<u32>,
        /// crop fills the size and cuts the rest; contain keeps it all.
        fit: Option<String>,
    },
    /// Change the shape and fit of one of the mod's pictures; it is made anew from its original.
    PictureFit {
        name: String,
        /// Absent with height keeps the picture's own shape.
        width: Option<u32>,
        height: Option<u32>,
        fit: String,
    },
    /// Give one of the mod's pictures another name.
    PictureRename { name: String, to: String },
    /// Take a picture out of the mod.
    PictureRemove { name: String },
    /// A small PNG of a picture in the project, as base64, for the grid.
    PictureThumb {
        /// File of the project: `pictures/logo.png`.
        file: String,
        /// Longest side, 16 to 512 pixels.
        side: Option<u32>,
    },
    /// Small PNGs of several pictures of the project at once, in the same order; null for one that cannot be read.
    PictureThumbs {
        files: Vec<String>,
        /// Longest side, 16 to 512 pixels.
        side: Option<u32>,
    },
    /// The game's own pictures, the newest first: those that were on the screen in any game started with `start_game`. The
    /// names say nothing; `game_picture_image` shows one, `find_picture` and `picture_at` tell which are at a place of the screen.
    GamePictures {
        /// Part of a key.
        search: Option<String>,
    },
    /// One game picture as base64 PNG, as the game wrote it, or as a small preview for the grid.
    GamePictureImage {
        key: String,
        small: Option<bool>,
    },
    /// Several game pictures at once, in the same order; null for one that cannot be read.
    GamePicturePreviews {
        keys: Vec<String>,
        /// Small previews for the grid (default false = the pictures as the game wrote them).
        small: Option<bool>,
    },
    /// Replace one of the game's pictures with a file on this PC, fitted to its shape.
    GamePictureReplace {
        /// The `name` that `find_picture` and `picture_at` give; or the key from the game's list, or its palette key (`p-...`),
        /// without its size for all sizes of a car's paint.
        key: String,
        source: PathBuf,
        /// crop fills the shape and cuts the rest; contain keeps it all (absent = crop).
        fit: Option<String>,
    },
    /// Change how a replaced game picture is fitted to the game's shape.
    GamePictureFit { key: String, fit: String },
    /// Take a replacement of a game picture back out; the game shows its own picture again.
    GamePictureRemove { key: String },
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    match command {
        Do::PictureList => {
            let mut list = studio_media::list(&studio.project()?).map_err(|p| vec![media::problem(p)])?;
            list.damaged.retain(|problem| problem.file.as_deref().is_some_and(|file| file.starts_with("media/pictures/")));
            let MediaList { entries, damaged } = list;
            let entries: Vec<_> = entries.into_iter().filter(|e| matches!(
                e.target, MediaTarget::Picture { .. } | MediaTarget::PictureReplacement { .. }
            )).collect();
            Ok(json!(MediaList { entries, damaged }))
        }
        Do::PictureAdd { source, name, width, height, fit } => {
            let project = studio.project()?;
            let (source_name, bytes) = media::source(&source)?;
            let taken: BTreeSet<String> = studio_media::list(&project).map_err(|p| vec![media::problem(p)])?
                .entries.into_iter().filter_map(|e| match e.target {
                    MediaTarget::Picture { name } => Some(name),
                    _ => None,
                }).collect();
            let name = name.unwrap_or_else(|| media::free_name(&source_name, true, &taken));
            let media = AddMedia::Picture(PictureAdd {
                name: name.clone(), source_name, bytes,
                options: PictureOptions {
                    width: width.unwrap_or(0), height: height.unwrap_or(0), replacement: false,
                    fit: media::fit(fit.as_deref().unwrap_or("contain"))?,
                },
            });
            let changes = studio_media::add(&project, &media, Limits::default(), &media::readers())
                .map_err(|p| vec![media::problem(p)])?;
            let mut done = media::committed(studio, "put_file", &name, changes)?;
            done["name"] = json!(name);
            Ok(done)
        }
        Do::PictureFit { name, width, height, fit } => {
            let project = studio.project()?;
            let target = MediaTarget::Picture { name: name.clone() };
            let options = PictureOptions {
                width: width.unwrap_or(0), height: height.unwrap_or(0), replacement: false,
                fit: media::fit(&fit)?,
            };
            let changes = studio_media::edit_picture(&project, &target, options, Limits::default(), &media::readers())
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "write_file", &name, changes)
        }
        Do::PictureRename { name, to } => {
            let project = studio.project()?;
            let changes = studio_media::rename(&project, &MediaTarget::Picture { name }, &to)
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "rename", &to, changes)
        }
        Do::PictureRemove { name } => {
            let project = studio.project()?;
            let changes = studio_media::remove(&project, &MediaTarget::Picture { name: name.clone() })
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "remove", &name, changes)
        }
        Do::PictureThumb { file, side } => {
            let project = studio.project()?;
            let path = studio_core::files::resolve(&project, &file)?;
            let png = thumbnails(&[Some(path)], side.unwrap_or(128))
                .pop()
                .unwrap_or_else(|| Err(unreadable()))
                .map_err(|p| vec![media::problem(p).at(file.as_str())])?;
            Ok(json!({ "data": base64::engine::general_purpose::STANDARD.encode(png) }))
        }
        Do::PictureThumbs { files, side } => {
            let project = studio.project()?;
            let paths: Vec<_> = files.iter().map(|file| studio_core::files::resolve(&project, file).ok()).collect();
            let all: Vec<Option<String>> = thumbnails(&paths, side.unwrap_or(128))
                .into_iter()
                .map(|png| Some(base64::engine::general_purpose::STANDARD.encode(png.ok()?)))
                .collect();
            crate::value(all)
        }
        Do::GamePictures { search } => {
            let project = studio.project()?;
            let dump = studio.game_pictures();
            let list: Vec<GamePictureMeta> = studio_media::game_picture_index(&dump, &project, &search.unwrap_or_default())
                .map_err(|p| vec![media::problem(p)])?;
            crate::value(list)
        }
        Do::GamePictureImage { key, small } => {
            let dump = studio.game_pictures();
            let side = small.unwrap_or(false).then_some(96);
            let png = studio_media::game_picture_images(&dump, &[key], side, Limits::default(), &media::readers())
                .pop()
                .unwrap_or_else(|| Err(unreadable()))
                .map_err(|p| vec![media::problem(p)])?;
            Ok(json!({ "data": base64::engine::general_purpose::STANDARD.encode(png) }))
        }
        Do::GamePicturePreviews { keys, small } => {
            let dump = studio.game_pictures();
            let side = small.unwrap_or(false).then_some(96);
            let all: Vec<Option<String>> =
                studio_media::game_picture_images(&dump, &keys, side, Limits::default(), &media::readers())
                    .into_iter()
                    .map(|png| Some(base64::engine::general_purpose::STANDARD.encode(png.ok()?)))
                    .collect();
            crate::value(all)
        }
        Do::GamePictureReplace { key, source, fit } => {
            let project = studio.project()?;
            let size = studio_media::replacement_size(&studio.game_pictures(), &key).map_err(|p| vec![media::problem(p)])?;
            let (source_name, bytes) = media::source(&source)?;
            let media = ReplaceMedia::Picture(PictureReplace {
                key: key.clone(), source_name, bytes, size,
                fit: media::fit(fit.as_deref().unwrap_or("crop"))?,
            });
            let changes = studio_media::replace(&project, &media, Limits::default(), &media::readers())
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "put_file", &key, changes)
        }
        Do::GamePictureFit { key, fit } => {
            let project = studio.project()?;
            let target = MediaTarget::PictureReplacement { key: key.clone() };
            let options = PictureOptions { width: 0, height: 0, replacement: true, fit: media::fit(&fit)? };
            let changes = studio_media::edit_picture(&project, &target, options, Limits::default(), &media::readers())
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "write_file", &key, changes)
        }
        Do::GamePictureRemove { key } => {
            let project = studio.project()?;
            let changes = studio_media::remove(&project, &MediaTarget::PictureReplacement { key: key.clone() })
                .map_err(|p| vec![media::problem(p)])?;
            media::committed(studio, "remove", &key, changes)
        }
    }
}

fn unreadable() -> studio_media::Problem {
    studio_media::Problem::new("E_PICTURE_DECODE", "This picture cannot be read.")
}

/// Small PNGs of pictures of the project, drawn by the locked-in helper: they may come from anyone.
fn thumbnails(paths: &[Option<PathBuf>], side: u32) -> Vec<Result<Vec<u8>, studio_media::Problem>> {
    let limits = Limits::default();
    let read: Vec<Option<Vec<u8>>> = paths
        .iter()
        .map(|path| {
            let path = path.as_ref()?;
            let length = std::fs::metadata(path).ok()?.len();
            (length <= limits.max_input_bytes as u64).then(|| std::fs::read(path).ok()).flatten()
        })
        .collect();
    let present: Vec<Vec<u8>> = read.iter().flatten().cloned().collect();
    let mut made = media::readers().thumbnails(&present, side.clamp(16, 512), limits).into_iter();
    read.iter()
        .map(|bytes| match bytes {
            Some(_) => match made.next() {
                Some(Ok(png)) => Ok(png),
                Some(Err(e)) => Err(studio_media::Problem::new(&e.code, e.message)),
                None => Err(unreadable()),
            },
            None => Err(unreadable()),
        })
        .collect()
}
