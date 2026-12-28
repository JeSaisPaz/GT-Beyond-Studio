mod common;

use std::time::{Duration, Instant};

use common::*;
use studio_paint::{
    bake_preview, bake_sized, check, load, parse, pick, render, save, unwrap, ColourPaint, Layer,
    PaintDesign, PaintFile, Ray,
};

fn design(layer: Layer) -> PaintDesign {
    PaintDesign {
        layers: vec![Layer::base("#ffffff"), layer],
        ..Default::default()
    }
}

fn picture_layer(position: [f64; 3], direction: [f64; 3]) -> Layer {
    Layer::picture("sticker.png", position, direction, [0.5, 0.5])
}

fn decode(bytes: &[u8]) -> image::RgbaImage {
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .unwrap()
        .to_rgba8()
}

fn sample_file() -> &'static str {
    r##"# paint colours kept by the Studio
format = 1

[[colours]]
name = "Red" # solid comment
colour = "#ff0000"
metallic = 0.25
pearl = 0.5

[[colours]]
name = "Club"
metallic = 0.1
pearl = 0.2

[[colours.layers]]
kind = "base"
colour = "#ffffff"

[[colours.layers]]
kind = "stripes"
colour = "#0000ff"
position = [0.0, 1.0, 0.0]
direction = [0.0, 1.0, 0.0]
size = [1.5, 2.0]
count = 2

[[colours.layers]]
kind = "picture"
file = "sticker.png" # picture comment
position = [0.0, 0.5, 1.0]
direction = [0.0, 0.0, 1.0]
size = [0.4, 0.3]
turn = 15.0
mirror = true
opacity = 0.8

[[colours.layers]]
kind = "text"
text = "GT Beyond"
colour = "#000000"
position = [0.0, 0.4, 1.0]
direction = [0.0, 0.0, 1.0]
size = [0.8, 0.2]
"##
}

#[test]
fn parse_check_render_and_save_keep_comments() {
    let old = sample_file();
    let mut file = parse(old).unwrap();
    assert!(check(&file).is_empty());
    assert_eq!(file.colours.len(), 2);
    file.colours[0].name = "Blue".into();
    let ColourPaint::Design(design) = &mut file.colours[1].paint else {
        panic!("second colour should be a design")
    };
    design.layers[2].opacity = 0.5;
    let text = render(old, &file);
    assert!(text.contains("# paint colours kept by the Studio"));
    assert!(text.contains("# solid comment"));
    assert!(text.contains("# picture comment"));
    assert!(text.contains("name = \"Blue\""));
    assert!(text.contains("opacity = 0.5"));
    assert!(text.contains("size = [0.4, 0.3]"));
    assert!(!text.contains("0.400000"));
    assert_eq!(parse(&text).unwrap().colours[0].name, "Blue");

    let dir = temp_dir();
    let path = dir.join("paint.toml");
    std::fs::write(&path, old).unwrap();
    let mut loaded = load(&path).unwrap();
    loaded.colours[0].name = "Green".into();
    save(&loaded, &path).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("# solid comment"));
    assert!(saved.contains("name = \"Green\""));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn semantic_errors_have_plain_messages_and_locations() {
    let bad = sample_file().replace("opacity = 0.8", "opacity = 1.8");
    let errors = parse(&bad).unwrap_err();
    let opacity = errors.iter().find(|p| p.code == "E_PAINT_OPACITY").unwrap();
    assert_eq!(opacity.key.as_deref(), Some("colours.1.layers.2.opacity"));
    assert!(opacity.line.unwrap() > 0);
    assert!(opacity.message.contains("between 0 and 1"));

    let mut many = String::from("format = 1\n");
    for index in 0..33 {
        many.push_str(&format!("[[colours]]\nname = \"C{index}\"\ncolour = \"#ffffff\"\n"));
    }
    let errors = parse(&many).unwrap_err();
    assert!(errors.iter().any(|p| p.code == "E_PAINT_COLOURS" && p.key.as_deref() == Some("colours")));

    let bad_path = sample_file().replace("file = \"sticker.png\"", "file = \"../sticker.png\"");
    let errors = parse(&bad_path).unwrap_err();
    assert!(errors.iter().any(|p| p.code == "E_PAINT_PATH" && p.key.as_deref() == Some("colours.1.layers.2.file")));
}

#[test]
fn pick_returns_point_normal_and_part() {
    let glb = cube_glb(UvMode::Clean);
    let hit = pick(
        &glb,
        Ray { origin: [0.2, 0.3, 5.0], direction: [0.0, 0.0, -1.0] },
    )
    .unwrap()
    .unwrap();
    assert!((hit.point[0] - 0.2).abs() < 1e-5);
    assert!((hit.point[1] - 0.3).abs() < 1e-5);
    assert!((hit.point[2] - 1.0).abs() < 1e-5);
    assert!((hit.normal[2] - 1.0).abs() < 1e-5);
    assert_eq!(hit.part, "body");
    assert!(pick(&glb, Ray { origin: [0., 0., 5.], direction: [0., 1., 0.] }).unwrap().is_none());
}

#[test]
fn pick_turns_inward_vertex_normals_toward_the_viewer() {
    let hit = pick(
        &cube_glb_inward_normals(),
        Ray { origin: [0.0, 5.0, 0.0], direction: [0.0, -1.0, 0.0] },
    ).unwrap().unwrap();
    assert!((hit.point[1] - 1.0).abs() < 1e-5);
    assert!(hit.normal[1] > 0.99, "normal pointed into the car: {:?}", hit.normal);
}

#[test]
fn picture_sticker_appears_once_at_the_right_place_and_size() {
    let dir = temp_dir();
    png(&dir.join("sticker.png"), [255, 0, 0, 255]);
    let result = bake_sized(
        &cube_glb(UvMode::Clean),
        &design(picture_layer([0., 0., 1.01], [0., 0., 1.])),
        &dir,
        300,
    )
    .unwrap();
    assert!(!result.unwrapped);
    assert_eq!(result.uv_set, 0);
    let image = decode(&result.png);
    assert_eq!(image.dimensions(), (300, 300));
    let red = red_pixels(&image);
    assert!(!red.is_empty());
    assert!(red.iter().all(|&(x, y)| x < 100 && y < 100), "sticker leaked onto another cube face");
    let (min_x, min_y, max_x, max_y) = bounds(&red);
    assert!((min_x..=max_x).count() >= 20 && (min_x..=max_x).count() <= 30);
    assert!((min_y..=max_y).count() >= 20 && (min_y..=max_y).count() <= 30);
    assert!((min_x + max_x) / 2 >= 45 && (min_x + max_x) / 2 <= 55);
    assert!((min_y + max_y) / 2 >= 45 && (min_y + max_y) / 2 <= 55);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn turned_translucent_sticker_has_the_right_bounds_and_blend() {
    let dir = temp_dir();
    png(&dir.join("sticker.png"), [255, 0, 0, 255]);
    let mut layer = Layer::picture("sticker.png", [0., 0., 1.01], [0., 0., 1.], [1.0, 0.5]);
    layer.turn = 90.0;
    layer.opacity = 0.5;
    let result = bake_sized(&cube_glb(UvMode::Clean), &design(layer), &dir, 300).unwrap();
    let image = decode(&result.png);
    let pink: Vec<_> = image.enumerate_pixels().filter(|(_, _, p)| {
        p[0] > 200 && p[1] > 80 && p[1] < 180 && p[2] == p[1] && p[3] > 200
    }).map(|(x, y, _)| (x, y)).collect();
    assert!(!pink.is_empty());
    assert!(pink.iter().all(|&(x, y)| x < 100 && y < 100));
    let (min_x, min_y, max_x, max_y) = bounds(&pink);
    assert!((min_x..=max_x).count() >= 20 && (min_x..=max_x).count() <= 30);
    assert!((min_y..=max_y).count() >= 45 && (min_y..=max_y).count() <= 55);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn mirrored_picture_appears_on_the_other_side() {
    let dir = temp_dir();
    let sticker = image::RgbaImage::from_fn(4, 1, |x, _y| {
        if x < 2 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 255]) }
    });
    sticker.save(dir.join("sticker.png")).unwrap();
    let mut layer = picture_layer([1.01, 0., 0.], [1., 0., 0.]);
    layer.size = Some([1.0, 1.0]);
    layer.mirror = true;
    let result = bake_sized(&cube_glb(UvMode::Clean), &design(layer), &dir, 300).unwrap();
    let image = decode(&result.png);
    for (name, x0, y0) in [("original +X side", 200, 0), ("mirrored -X side", 0, 100)] {
        let (mut red_x, mut red_n, mut blue_x, mut blue_n) = (0.0f32, 0, 0.0f32, 0);
        for (x, y, p) in image.enumerate_pixels() {
            if x < x0 || x >= x0 + 100 || y < y0 || y >= y0 + 100 {
                continue;
            }
            if p[0] > 200 && p[2] < 80 {
                red_x += x as f32;
                red_n += 1;
            } else if p[2] > 200 && p[0] < 80 {
                blue_x += x as f32;
                blue_n += 1;
            }
        }
        assert!(red_n > 20 && blue_n > 20, "{name}: missing the red or blue half ({red_n}, {blue_n})");
        assert!(blue_x / blue_n as f32 > red_x / red_n as f32 + 1.0, "{name}: the picture is mirrored there");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn paint_behind_another_paint_surface_is_not_reached() {
    let dir = temp_dir();
    let layer = Layer::stripes("#ff0000", [0., 0., 1.01], [0., 0., 1.], [1.5, 1.5], 1);
    let result = bake_sized(&two_sheets_glb(), &design(layer), &dir, 300).unwrap();
    let image = decode(&result.png);
    let red = red_pixels(&image);
    assert!(red.iter().filter(|&&(x, _)| x < 140).count() > 100, "missing the nearer sheet");
    assert!(red.iter().all(|&(x, _)| x < 140), "paint went through to the sheet behind: {:?}", red.iter().find(|&&(x, _)| x >= 140));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn text_sticker_uses_the_shipped_font() {
    let dir = temp_dir();
    let layer = Layer::text("GT", [0., 0., 1.01], [0., 0., 1.], [1.0, 0.5]);
    let result = bake_sized(&cube_glb(UvMode::Clean), &design(layer), &dir, 300).unwrap();
    let image = decode(&result.png);
    let dark: Vec<_> = image
        .enumerate_pixels()
        .filter(|(_, _, p)| p[0] < 100 && p[1] < 100 && p[2] < 100 && p[3] > 200)
        .map(|(x, y, _)| (x, y))
        .collect();
    assert!(!dark.is_empty());
    assert!(dark.iter().all(|&(x, y)| x < 100 && y < 100));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn stripes_are_baked_as_separate_bands() {
    let dir = temp_dir();
    let mut paint = design(Layer::stripes(
        "#ff0000",
        [0., 0., 1.01],
        [0., 0., 1.],
        [1.5, 1.5],
        2,
    ));
    paint.layers[0] = Layer::base("#0000ff");
    let result = bake_sized(&cube_glb(UvMode::Clean), &paint, &dir, 300).unwrap();
    let image = decode(&result.png);
    let mut runs = 0;
    let mut in_red = false;
    for x in 0..100 {
        let p = image.get_pixel(x, 50);
        let red = p[0] > 200 && p[1] < 80 && p[2] < 80;
        if red && !in_red {
            runs += 1;
        }
        in_red = red;
    }
    assert_eq!(runs, 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn overlapping_uv_gets_a_clean_second_set_stored_in_the_model() {
    let dir = temp_dir();
    png(&dir.join("sticker.png"), [255, 0, 0, 255]);
    let paint = design(picture_layer([0., 0., 1.01], [0., 0., 1.]));
    let first = bake_sized(&cube_glb(UvMode::Overlap), &paint, &dir, 300).unwrap();
    assert!(first.unwrapped);
    assert_eq!(first.uv_set, 1);
    assert!(first.note.as_deref().unwrap().contains("TEXCOORD_1"));
    let json = glb_json(&first.model);
    assert!(json["meshes"][0]["primitives"][0]["attributes"].get("TEXCOORD_1").is_some());
    assert_eq!(json["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["texCoord"], 1);
    let first_count = red_pixels(&decode(&first.png)).len();
    assert!(first_count > 100);

    let second = bake_sized(&first.model, &paint, &dir, 300).unwrap();
    assert!(!second.unwrapped);
    assert_eq!(second.uv_set, 1);
    let second_count = red_pixels(&decode(&second.png)).len();
    assert!(second_count.abs_diff(first_count) < 30, "clean UV bake changed: {first_count} vs {second_count}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn missing_and_mirrored_uv_are_unwrapped() {
    let dir = temp_dir();
    png(&dir.join("sticker.png"), [255, 0, 0, 255]);
    let paint = design(picture_layer([0., 0., 1.01], [0., 0., 1.]));
    let missing = unwrap(&cube_glb(UvMode::Missing)).unwrap();
    assert_eq!(missing.uv_set, 0);
    assert!(glb_json(&missing.model)["meshes"][0]["primitives"][0]["attributes"].get("TEXCOORD_0").is_some());
    let mirrored = bake_sized(&cube_glb(UvMode::Mirrored), &paint, &dir, 300).unwrap();
    assert!(mirrored.unwrapped);
    assert_eq!(mirrored.uv_set, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn preview_is_small_and_under_100_ms_and_full_supports_4096() {
    let dir = temp_dir();
    png(&dir.join("sticker.png"), [255, 0, 0, 255]);
    let glb = cube_glb(UvMode::Clean);
    let paint = design(picture_layer([0., 0., 1.01], [0., 0., 1.]));
    bake_preview(&glb, &paint, &dir).unwrap();
    let start = Instant::now();
    let preview = bake_preview(&glb, &paint, &dir).unwrap();
    let elapsed = start.elapsed();
    assert_eq!(decode(&preview.png).dimensions(), (256, 256));
    assert!(elapsed < Duration::from_millis(100), "preview took {elapsed:?}");
    let full = bake_sized(&glb, &paint, &dir, 4096).unwrap();
    assert_eq!(&full.png[16..24], &[0, 0, 16, 0, 0, 0, 16, 0]);
    assert!(bake_sized(&glb, &paint, &dir, 4097).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn preview_skips_unchanged_model_but_returns_a_needed_unwrap() {
    let dir = temp_dir();
    png(&dir.join("sticker.png"), [255, 0, 0, 255]);
    let paint = design(picture_layer([0., 0., 1.01], [0., 0., 1.]));
    let first = bake_preview(&cube_glb(UvMode::Overlap), &paint, &dir).unwrap();
    assert!(first.unwrapped);
    assert!(!first.model.is_empty());
    let start = Instant::now();
    let second = bake_preview(&first.model, &paint, &dir).unwrap();
    assert!(!second.unwrapped);
    assert!(second.model.is_empty(), "an unchanged preview does not need to copy and re-embed the model");
    assert!(start.elapsed() < Duration::from_millis(100));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn invalid_model_and_missing_sticker_are_located_errors() {
    let dir = temp_dir();
    let paint = design(picture_layer([0., 0., 1.01], [0., 0., 1.]));
    let error = bake_sized(b"not a glb", &paint, &dir, 256).unwrap_err();
    assert_eq!(error[0].code, "E_GLB");
    let error = bake_sized(&cube_glb(UvMode::Clean), &paint, &dir, 256).unwrap_err();
    assert!(error.iter().any(|p| p.code == "E_PAINT_ASSET" && p.key.as_deref() == Some("layers.1.file")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn solid_and_design_colours_are_distinct() {
    let file: PaintFile = parse(sample_file()).unwrap();
    assert!(matches!(file.colours[0].paint, ColourPaint::Solid(_)));
    assert!(matches!(file.colours[1].paint, ColourPaint::Design(_)));
}

#[test]
fn bake_image_gives_the_picture_without_the_model_when_the_layout_is_ready() {
    let dir = temp_dir();
    png(&dir.join("sticker.png"), [255, 0, 0, 255]);
    let paint = design(picture_layer([0., 0., 1.01], [0., 0., 1.]));
    let glb = cube_glb(UvMode::Clean);
    let image = studio_paint::bake_image(&glb, &paint, &dir, 128).unwrap();
    assert!(image.model.is_empty(), "no model copy needed for a preview");
    assert_eq!(decode(&image.png).dimensions(), (128, 128));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn check_design_is_public_for_the_car_file_checks() {
    let paint = design(Layer::picture("sticker.png", [0., 0., 1.], [0., 0., 1.], [0.5, 0.5]));
    assert!(studio_paint::check_design(&paint).is_empty());
    let mut bad = paint.clone();
    bad.layers[1].size = Some([0., 1.]);
    let found = studio_paint::check_design(&bad);
    assert!(found.iter().any(|p| p.code == "E_PAINT_SIZE" && p.key.as_deref() == Some("layers.1.size")), "{found:?}");
}
