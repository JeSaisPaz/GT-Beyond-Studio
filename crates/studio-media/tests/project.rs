use image::ImageEncoder;
use std::path::Path;
use studio_media::{add, edit_picture, edit_sound, game_picture_images, game_picture_index, game_pictures, game_sounds, list, original_bytes, replacement_size, remove, rename, replace, AddMedia, Change, EngineLoad, EngineRecording, EngineSetAdd, Limits, MediaDetail, MediaTarget, PictureAdd, PictureOptions, PictureReplace, ReplaceMedia, SoundAdd, SoundOptions, SoundReplace, Fit, InProcess, SoundFormat};

fn png() -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(32, 16, image::Rgba([20, 40, 60, 255]));
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(image.as_raw(), 32, 16, image::ExtendedColorType::Rgba8).unwrap();
    bytes
}

fn wav() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(&mut bytes, hound::WavSpec {
        channels: 1, sample_rate: 44_100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int,
    }).unwrap();
    for i in 0..8_820 {
        writer.write_sample(((i as f32 * 0.05).sin() * 10_000.0) as i16).unwrap();
    }
    writer.finalize().unwrap();
    bytes.into_inner()
}

fn apply(project: &Path, changes: Vec<Change>) {
    for change in changes {
        match change {
            Change::Put { file, bytes } => {
                let path = project.join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, bytes).unwrap();
            }
            Change::Remove { file } => { let _ = std::fs::remove_file(project.join(file)); }
        }
    }
}

fn picture_add() -> AddMedia {
    AddMedia::Picture(PictureAdd {
        name: "menu".into(), source_name: "author.png".into(), bytes: png(),
        options: PictureOptions { width: 32, height: 16, replacement: false, fit: Fit::Contain },
    })
}

#[test]
fn add_replace_list_and_remove_return_clean_change_lists() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    let changes = add(project, &picture_add(), Limits::default(), &InProcess).unwrap();
    assert!(!project.join("media").exists(), "the area crate must not write the project");
    let paths: Vec<_> = changes.iter().map(|c| match c { Change::Put { file, .. } | Change::Remove { file } => file.as_str() }).collect();
    assert_eq!(paths, ["media/pictures/menu.png", "media/pictures/menu.toml", "pictures/menu.png"]);
    apply(project, changes);

    let replacement = ReplaceMedia::Picture(PictureReplace {
        key: "64x64-0123456789abcdef".into(), source_name: "author.png".into(), bytes: png(), size: (64, 64), fit: Fit::Crop,
    });
    apply(project, replace(project, &replacement, Limits::default(), &InProcess).unwrap());
    apply(project, add(project, &AddMedia::Sound(SoundAdd {
        name: "click".into(), source_name: "click.wav".into(), bytes: wav(), options: SoundOptions::default(),
    }), Limits::default(), &InProcess).unwrap());
    apply(project, replace(project, &ReplaceMedia::Sound(SoundReplace {
        name: "menu".into(), source_name: "menu.wav".into(), bytes: wav(), options: SoundOptions::default(),
    }), Limits::default(), &InProcess).unwrap());

    let listed = list(project).unwrap();
    assert_eq!(listed.entries.len(), 4);
    assert!(listed.entries.iter().any(|e| e.target == MediaTarget::PictureReplacement { key: "64x64-0123456789abcdef".into() }));

    let changes = remove(project, &MediaTarget::Picture { name: "menu".into() }).unwrap();
    let paths: Vec<_> = changes.iter().map(|c| match c { Change::Put { file, .. } | Change::Remove { file } => file.as_str() }).collect();
    assert_eq!(paths, ["pictures/menu.png", "media/pictures/menu.png", "media/pictures/menu.toml"]);
}

#[test]
fn removing_a_hand_copied_sound_leaves_the_game_replacement_of_that_name() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    std::fs::create_dir_all(project.join("sounds/replace")).unwrap();
    std::fs::write(project.join("sounds/cup.wav"), b"own").unwrap();
    std::fs::write(project.join("sounds/replace/cup.wav"), b"game").unwrap();
    let changes = remove(project, &MediaTarget::Sound { name: "cup".into() }).unwrap();
    let removed: Vec<_> = changes.iter().map(|change| match change {
        Change::Remove { file } => file.clone(),
        other => panic!("unexpected change {other:?}"),
    }).collect();
    assert_eq!(removed, ["sounds/cup.wav"]);
    assert!(project.join("sounds/replace/cup.wav").is_file(), "the game replacement stays");
}

#[test]
fn engine_set_uses_nested_names_exact_rpm_and_one_gain() {
    let temp = tempfile::tempdir().unwrap();
    let recording = |source_name: &str| EngineRecording {
        source_name: source_name.into(), bytes: wav(), rpm: Some(3012), load: EngineLoad::On,
        gear: None, cylinders: 4,
    };
    let changes = add(temp.path(), &AddMedia::EngineSet(EngineSetAdd {
        car: "roadster".into(), recordings: vec![recording("one.wav"), recording("two.wav")],
    }), Limits::default(), &InProcess).unwrap_err();
    assert_eq!(changes.code, "E_MEDIA_EXISTS");

    let changes = add(temp.path(), &AddMedia::EngineSet(EngineSetAdd {
        car: "roadster".into(), recordings: vec![recording("one.wav")],
    }), Limits::default(), &InProcess).unwrap();
    assert!(changes.iter().any(|c| matches!(c, Change::Put { file, .. } if file == "sounds/engine/roadster/on_3012.wav")));
}

#[test]
fn game_catalogue_has_size_search_previews_and_replacement_state() {
    let temp = tempfile::tempdir().unwrap();
    let dump = temp.path().join("dump");
    let project = temp.path().join("project");
    std::fs::create_dir_all(&dump).unwrap();
    std::fs::create_dir_all(project.join("pictures/replace")).unwrap();
    let key = "64x64-0123456789abcdef";
    std::fs::write(dump.join("pictures.tsv"), format!("{key}\t-\n")).unwrap();
    std::fs::write(dump.join(format!("{key}.png")), png()).unwrap();
    std::fs::write(project.join("pictures/replace").join(format!("{key}.png")), png()).unwrap();

    let all = game_pictures(&dump, &project, "", &InProcess).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].width, all[0].height), (64, 64));
    assert_eq!(all[0].name, key);
    assert!(all[0].replaced);
    assert!(!all[0].preview_png.is_empty());
    let decoded = studio_media::decode_picture(&all[0].preview_png, Limits::default()).unwrap();
    assert!(decoded.width <= 64 && decoded.height <= 64);
    assert!(game_pictures(&dump, &project, "no-match", &InProcess).unwrap().is_empty());
}

#[test]
fn unsafe_names_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let mut asset = picture_add();
    let AddMedia::Picture(picture) = &mut asset else { unreachable!() };
    picture.name = "../escape".into();
    assert_eq!(add(temp.path(), &asset, Limits::default(), &InProcess).unwrap_err().code, "E_MEDIA_NAME");
}

#[test]
fn auto_shape_refit_and_rename_keep_the_original_and_come_clean() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    let mut add = picture_add();
    let AddMedia::Picture(picture) = &mut add else { unreachable!() };
    picture.options = PictureOptions { width: 0, height: 0, replacement: false, fit: Fit::Contain };
    apply(project, studio_media::add(project, &add, Limits::default(), &InProcess).unwrap());
    let listed = list(project).unwrap();
    let entry = listed.entries.iter().find(|e| e.target == MediaTarget::Picture { name: "menu".into() }).unwrap();
    let MediaDetail::Picture { options, source_width, source_height } = entry.detail else { panic!("no picture detail") };
    assert_eq!((options.width, options.height), (32, 16), "the picture keeps its own shape");
    assert_eq!((source_width, source_height), (32, 16));
    let original = original_bytes(project, &entry.target, 1 << 20).unwrap().unwrap();

    let refit = PictureOptions { width: 8, height: 8, replacement: false, fit: Fit::Crop };
    let changes = edit_picture(project, &entry.target, refit, Limits::default(), &InProcess).unwrap();
    apply(project, changes);
    let png = std::fs::read(project.join("pictures/menu.png")).unwrap();
    let decoded = studio_media::decode_png(&png, Limits::default()).unwrap();
    assert_eq!((decoded.width, decoded.height), (8, 8));
    assert_eq!(original_bytes(project, &entry.target, 1 << 20).unwrap().unwrap(), original, "the original stays byte for byte");

    let changes = rename(project, &MediaTarget::Picture { name: "menu".into() }, "logo").unwrap();
    apply(project, changes);
    assert!(!project.join("pictures/menu.png").exists());
    assert!(!project.join("media/pictures/menu.toml").exists());
    assert!(project.join("media/pictures/logo.png").exists());
    let listed = list(project).unwrap();
    let renamed = listed.entries.iter().find(|e| e.target == MediaTarget::Picture { name: "logo".into() }).unwrap();
    let MediaDetail::Picture { options, .. } = renamed.detail else { panic!("no detail") };
    assert_eq!((options.width, options.height), (8, 8));
    assert_eq!(rename(project, &MediaTarget::Picture { name: "logo".into() }, "logo").unwrap(), Vec::new());
}

#[test]
fn replacement_refits_to_its_key_shape_and_sound_edits_move_the_file() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    let key = "64x64-0123456789abcdef";
    apply(project, replace(project, &ReplaceMedia::Picture(PictureReplace {
        key: key.into(), source_name: "author.png".into(), bytes: png(), size: (64, 64), fit: Fit::Contain,
    }), Limits::default(), &InProcess).unwrap());
    let target = MediaTarget::PictureReplacement { key: key.into() };
    let changes = edit_picture(project, &target, PictureOptions { width: 0, height: 0, replacement: true, fit: Fit::Crop },
        Limits::default(), &InProcess).unwrap();
    apply(project, changes);
    let listed = list(project).unwrap();
    let entry = listed.entries.iter().find(|e| e.target == target).unwrap();
    let MediaDetail::Picture { options, .. } = &entry.detail else { panic!("no detail") };
    assert_eq!((options.width, options.height, options.fit), (64, 64, Fit::Crop));

    let sound = studio_media::add(project, &AddMedia::Sound(SoundAdd {
        name: "click".into(), source_name: "click.wav".into(), bytes: wav(), options: SoundOptions::default(),
    }), Limits::default(), &InProcess).unwrap();
    apply(project, sound);
    let target = MediaTarget::Sound { name: "click".into() };
    let crop = SoundOptions { trim: false, normalize: false, looped: false, start: Some(1_000), end: Some(8_820),
        loop_start: None, loop_end: None, format: SoundFormat::Wav };
    let changes = edit_sound(project, &target, crop, Limits::default(), &InProcess).unwrap();
    assert!(changes.iter().any(|c| matches!(c, Change::Remove { file } if file == "sounds/click.ogg")), "the old .ogg goes when the format changes");
    apply(project, changes);
    let wav_bytes = std::fs::read(project.join("sounds/click.wav")).unwrap();
    let decoded = studio_media::decode_audio(&wav_bytes, Limits::default()).unwrap();
    assert_eq!(decoded.frames(), 7_820);
    let listed = list(project).unwrap();
    let entry = listed.entries.iter().find(|e| e.target == target).unwrap();
    let MediaDetail::Sound { options, frames, .. } = &entry.detail else { panic!("no sound detail") };
    assert_eq!((options.start, options.end, *frames), (Some(1_000), Some(8_820), 7_820));
}

#[test]
fn a_palette_without_a_size_replaces_every_size_of_a_paint() {
    let temp = tempfile::tempdir().unwrap();
    let (project, dump) = (temp.path(), temp.path().join("dump"));
    std::fs::create_dir_all(&dump).unwrap();
    let paint = "p-0123456789abcdef-00ff03";
    let rows = [("64x64-0123456789abcdef", "64x64"), ("256x128-0123456789abcdef", "256x128"), ("32x16-0123456789abcdef", "32x16")];
    let index: String = rows.iter().map(|(key, size)| format!("{key}\t{paint}-{size}\n")).collect();
    std::fs::write(dump.join("pictures.tsv"), index + "512x512-0123456789abcdef\tp-0123456789abcdee-00ff03-512x512\n").unwrap();
    assert_eq!(replacement_size(&dump, paint).unwrap(), (256, 128), "made for the largest");
    assert_eq!(replacement_size(&dump, "8x8-0123456789abcdef").unwrap(), (8, 8));
    assert_eq!(replacement_size(&dump, "p-0123456789abcdaa-00ff03").unwrap_err().code, "E_GAME_PICTURES");
    for wrong in ["p-0123456789abcdef", "../p-0123456789abcdef-00ff03", "8x8"] {
        assert_eq!(replacement_size(&dump, wrong).unwrap_err().code, "E_MEDIA_NAME", "{wrong}");
    }

    let target = MediaTarget::PictureReplacement { key: paint.into() };
    apply(project, replace(project, &ReplaceMedia::Picture(PictureReplace {
        key: paint.into(), source_name: "author.png".into(), bytes: png(), size: (256, 128), fit: Fit::Contain,
    }), Limits::default(), &InProcess).unwrap());
    assert!(project.join(format!("pictures/replace/{paint}.png")).is_file());
    let shown = game_picture_index(&dump, project, "").unwrap();
    assert_eq!(shown.iter().filter(|picture| picture.replaced).count(), 3, "all sizes, and not the other palette");
    let options = PictureOptions { width: 0, height: 0, replacement: true, fit: Fit::Crop };
    apply(project, edit_picture(project, &target, options, Limits::default(), &InProcess).unwrap());
    let listed = list(project).unwrap();
    let MediaDetail::Picture { options, .. } = &listed.entries[0].detail else { panic!("no detail") };
    assert_eq!((options.width, options.height, options.fit), (256, 128, Fit::Crop));
    apply(project, remove(project, &target).unwrap());
    assert!(list(project).unwrap().entries.is_empty());
}

#[test]
fn game_sounds_and_palette_replaced_marks_are_listed() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    std::fs::create_dir_all(project.join("sounds/replace")).unwrap();
    std::fs::write(project.join("sounds/replace/ok.ogg"), b"OggS").unwrap();
    std::fs::write(project.join("sounds/replace/menu-0.wav"), b"RIFF").unwrap();
    let sounds = game_sounds(project).unwrap();
    assert_eq!(sounds.iter().filter(|s| s.effect).count(), 7);
    assert!(sounds.iter().any(|s| s.name == "ok" && s.replaced));
    assert!(sounds.iter().any(|s| s.name == "menu-0" && s.replaced && s.group == "menu"));
    assert!(sounds.iter().any(|s| s.name == "racing-27" && !s.replaced && s.track == Some(27)));
    assert!(!sounds.iter().any(|s| s.name == "racing-28"));
    assert_eq!(sounds.iter().map(|s| s.name.clone()).collect::<Vec<_>>(), studio_media::game_sound_names());

    let dump = project.join("dump");
    std::fs::create_dir_all(&dump).unwrap();
    let key = "64x64-0123456789abcdef";
    let palette = "p-0123456789abcdef-00ff03-64x64";
    std::fs::write(dump.join("pictures.tsv"), format!("{key}\t{palette}\n")).unwrap();
    std::fs::write(dump.join(format!("{key}.png")), png()).unwrap();
    std::fs::create_dir_all(project.join("pictures/replace")).unwrap();
    std::fs::write(project.join("pictures/replace").join(format!("{palette}.png")), png()).unwrap();
    let index = game_picture_index(&dump, project, "0123456789abcdef").unwrap();
    assert_eq!(index.len(), 1);
    assert_eq!(index[0].key, key);
    assert_eq!(index[0].palette_key.as_deref(), Some(palette));
    assert!(index[0].replaced, "a replacement under the palette key marks its picture");
    assert!(game_picture_index(&dump, project, "nothing").unwrap().is_empty());

    // The game goes on writing: the newest comes first, and a row that is not whole yet hides none of the others.
    let newer = "32x32-00000000000000aa";
    std::fs::write(dump.join("pictures.tsv"), format!("{key}\t{palette}\nbroken\n{newer}\t-\n128x128-00000000000000")).unwrap();
    let keys: Vec<String> = game_picture_index(&dump, project, "").unwrap().into_iter().map(|p| p.key).collect();
    assert_eq!(keys, [newer, key]);
    std::fs::remove_file(dump.join("pictures.tsv")).unwrap();
    assert_eq!(game_picture_index(&dump, project, "").unwrap_err().code, "E_NO_GAME_PICTURES");
    let preview = game_picture_images(&dump, &[key.to_string()], Some(96), Limits::default(), &InProcess).remove(0).unwrap();
    let decoded = studio_media::decode_picture(&preview, Limits::default()).unwrap();
    assert!(decoded.width <= 96 && decoded.height <= 96);
}
