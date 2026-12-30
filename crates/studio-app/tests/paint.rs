//! Paint area commands: colours in the row, layers of a design, preview and prepared paint UVs.

use std::fs;
use std::path::PathBuf;

use base64::Engine as _;
use serde_json::{json, Value};
use studio_app::Studio;

struct Temp {
    dir: PathBuf,
    studio: Studio,
}

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("studio-paint-cmd-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let t = Temp { studio: Studio::new(Some(dir.join("home"))), dir };
        t.ok("new_project", json!({ "folder": t.mod_dir(), "id": "my-mod", "name": "My mod", "author": "me" }));
        t
    }

    fn mod_dir(&self) -> PathBuf {
        self.dir.join("mod")
    }

    fn ok(&self, name: &str, fields: Value) -> Value {
        self.studio.call(name, fields).unwrap_or_else(|problems| panic!("{name}: {problems:?}"))
    }

    fn code(&self, name: &str, fields: Value) -> String {
        self.studio.call(name, fields).expect_err(name)[0].code.clone()
    }

    fn car(&self) -> Value {
        self.ok("project_info", json!({}))["cars"][0]["car"].clone()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn colours_are_added_copied_moved_and_removed() {
    let t = Temp::new("colours");
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    t.ok("add_colour", json!({ "car": "fox", "name": "Red", "paint": "#c8322a", "metallic": 0.4 }));
    assert_eq!(t.car()["colours"].as_array().unwrap().len(), 1);
    assert_eq!(t.car()["colours"][0]["name"], "Red");
    assert_eq!(t.code("add_colour", json!({ "car": "fox", "paint": "red" })), "E_VALUE");
    t.ok("add_layer", json!({ "car": "fox", "colour": 0, "kind": "stripes", "paint": "#101214", "position": [0, 1, 0], "direction": [0, 1, 0], "size": [1, 1], "count": 3 }));
    t.ok("copy_colour", json!({ "car": "fox", "colour": 0 }));
    let car = t.car();
    assert_eq!(car["colours"].as_array().unwrap().len(), 2);
    assert_eq!(car["colours"][1]["name"], "Red copy");
    assert_eq!(car["colours"][1]["layers"].as_array().unwrap().len(), 1);
    t.ok("move_colour", json!({ "car": "fox", "colour": 1, "to": 0 }));
    assert_eq!(t.car()["colours"][0]["name"], "Red copy");
    t.ok("remove_colour", json!({ "car": "fox", "colour": 0 }));
    assert_eq!(t.car()["colours"].as_array().unwrap().len(), 1);
    assert_eq!(t.code("remove_colour", json!({ "car": "fox", "colour": 0 })), "E_VALUE");
    assert_eq!(t.code("move_colour", json!({ "car": "fox", "colour": 0, "to": 4 })), "E_VALUE");
    // The whole row came back with one undo of the remove, and the file still parses.
    t.ok("undo", json!({}));
    assert_eq!(t.car()["colours"].as_array().unwrap().len(), 2);
    t.ok("check", json!({}));
}

#[test]
fn layers_move_turn_scale_mirror_reorder_and_remove() {
    let t = Temp::new("layers");
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    t.ok("add_colour", json!({ "car": "fox", "name": "White", "paint": "#ffffff" }));
    t.ok("add_layer", json!({ "car": "fox", "colour": 0, "kind": "stripes", "paint": "#000080", "position": [0, 1, 0], "direction": [0, 1, 0], "size": [1, 1.5], "count": 2 }));
    t.ok("add_layer", json!({ "car": "fox", "colour": 0, "kind": "text", "text": "GT", "paint": "#101010", "position": [0, 0.5, 1], "direction": [0, 0, 1], "size": [0.5, 0.2] }));
    let layers = |t: &Temp| t.car()["colours"][0]["layers"].as_array().unwrap().clone();
    assert_eq!(layers(&t).len(), 2);
    assert_eq!(layers(&t)[0]["kind"], "stripes");
    assert_eq!(layers(&t)[1]["kind"], "text");
    t.ok("move_layer", json!({ "car": "fox", "colour": 0, "layer": 1, "position": [0.2, 0.5, 1.2], "direction": [0, 0, 1] }));
    assert_eq!(layers(&t)[1]["position"], json!([0.2, 0.5, 1.2]));
    t.ok("turn_layer", json!({ "car": "fox", "colour": 0, "layer": 1, "turn": 30 }));
    assert_eq!(layers(&t)[1]["turn"], 30.0);
    t.ok("scale_layer", json!({ "car": "fox", "colour": 0, "layer": 1, "size": [1.2, 0.4] }));
    assert_eq!(layers(&t)[1]["size"], json!([1.2, 0.4]));
    t.ok("mirror_layer", json!({ "car": "fox", "colour": 0, "layer": 1, "also": true }));
    assert_eq!(layers(&t)[1]["mirror"], true);
    t.ok("mirror_layer", json!({ "car": "fox", "colour": 0, "layer": 1, "also": false }));
    assert!(layers(&t)[1].get("mirror").is_none_or(Value::is_null));
    // Studios before wrote `mirrored`.
    let file = t.mod_dir().join("cars/fox/car.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replacen("kind = \"text\"", "kind = \"text\"\nmirrored = true", 1)).unwrap();
    assert_eq!(layers(&t)[1]["mirrored"], true);
    t.ok("mirror_layer", json!({ "car": "fox", "colour": 0, "layer": 1, "also": true }));
    assert_eq!((&layers(&t)[1]["mirror"], layers(&t)[1].get("mirrored")), (&json!(true), None));
    fs::write(&file, text.replacen("kind = \"text\"", "kind = \"text\"\nmirrored = true", 1)).unwrap();
    t.ok("mirror_layer", json!({ "car": "fox", "colour": 0, "layer": 1, "also": false }));
    assert_eq!((layers(&t)[1].get("mirror"), layers(&t)[1].get("mirrored")), (None, None));
    t.ok("reorder_layer", json!({ "car": "fox", "colour": 0, "layer": 1, "to": 0 }));
    assert_eq!(layers(&t)[0]["kind"], "text");
    assert_eq!(layers(&t)[1]["kind"], "stripes");
    assert_eq!(t.code("reorder_layer", json!({ "car": "fox", "colour": 0, "layer": 0, "to": 5 })), "E_VALUE");
    assert_eq!(t.code("remove_layer", json!({ "car": "fox", "colour": 0, "layer": 9 })), "E_VALUE");
    t.ok("remove_layer", json!({ "car": "fox", "colour": 0, "layer": 0 }));
    assert_eq!(layers(&t).len(), 1);
    assert_eq!(layers(&t)[0]["kind"], "stripes");
    // A layer that makes no sense is refused and the file stays as it was.
    assert_eq!(t.code("move_layer", json!({ "car": "fox", "colour": 0, "layer": 0, "direction": [0, 0, 0] })), "E_PAINT_DIRECTION");
    assert_eq!(t.code("scale_layer", json!({ "car": "fox", "colour": 0, "layer": 0, "size": [0, 1] })), "E_PAINT_SIZE");
    let errors = t.studio.call("add_layer", json!({ "car": "fox", "colour": 0, "kind": "text", "text": "", "position": [0, 0, 0], "direction": [0, 1, 0], "size": [1, 1] })).unwrap_err();
    assert!(errors.iter().any(|p| p.code == "E_PAINT_TEXT" && p.key.as_deref() == Some("colours.0.layers.1.text")), "{errors:?}");
    let errors = t.studio.call("add_layer", json!({ "car": "fox", "colour": 0, "kind": "picture", "file": "../x.png", "position": [0, 0, 0], "direction": [0, 1, 0], "size": [1, 1] })).unwrap_err();
    assert!(errors.iter().any(|p| p.code == "E_PAINT_PATH" && p.key.as_deref() == Some("colours.0.layers.1.file")), "{errors:?}");
}

#[test]
fn a_sticker_keeps_the_shape_of_its_picture() {
    let t = Temp::new("sticker-shape");
    fs::create_dir_all(t.mod_dir().join("pictures")).unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAeAAAACICAIAAACwZq9BAAAA1UlEQVR42u3BMQEAAADCoPVPbQ0PoAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAIBXA/2mAAEl6ANzAAAAAElFTkSuQmCC")
        .unwrap();
    fs::write(t.mod_dir().join("pictures/banner.png"), png).unwrap();
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    t.ok("add_colour", json!({ "car": "fox", "name": "Red", "paint": "#ffffff" }));
    t.ok("add_layer", json!({ "car": "fox", "colour": 0, "kind": "picture", "file": "pictures/banner.png", "position": [0, 1, 0], "direction": [0, 1, 0] }));
    let size = &t.car()["colours"][0]["layers"][0]["size"];
    let (width, height) = (size[0].as_f64().unwrap(), size[1].as_f64().unwrap());
    assert!((width - 0.6).abs() < 0.001, "{size}");
    assert!((height - 0.6 * 136.0 / 480.0).abs() < 0.001, "{size}");
}

#[test]
fn a_car_keeps_at_most_32_colours() {
    let t = Temp::new("many");
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    for n in 0..32 {
        t.ok("add_colour", json!({ "car": "fox", "name": format!("C{n}"), "paint": "#ffffff" }));
    }
    assert_eq!(t.code("add_colour", json!({ "car": "fox", "paint": "#ffffff" })), "E_VALUE");
    assert_eq!(t.code("copy_colour", json!({ "car": "fox", "colour": 0 })), "E_VALUE");
}

// A sticker only reaches the surface around its hit: the other end of the car, the other door and the part
// under the roof get no texels. Runs on the example car when `TEST_MODELS` names the test models folder.
use carpaint::{bake_sized, Layer, PaintDesign};

/// Not in the repository: `TEST_MODELS` names the folder that has them, without it the test is skipped.
fn fixture(relative: &str) -> Option<Vec<u8>> {
    let path = PathBuf::from(std::env::var_os("TEST_MODELS")?).join(relative);
    std::fs::read(path).ok()
}

fn as_paint(glb: &[u8]) -> Vec<u8> {
    let mut model = carmesh::read_glb(glb).expect("a readable model");
    let mut changed = false;
    for material in &mut model.materials {
        let name = material.name.to_lowercase();
        if name.contains("paint") || name.contains("body") {
            let mut extra = material.extra.clone().unwrap_or_else(|| json!({}));
            extra["extras"] = json!({ "kind": "paint" });
            material.extra = Some(extra);
            changed = true;
        }
    }
    if changed { carmesh::write_glb(&model) } else { glb.to_vec() }
}

fn is_paint(material: &carmesh::Material) -> bool {
    let name = material.name.to_lowercase();
    name.contains("paint") || material.extra.as_ref().is_some_and(|e| e.get("extras").and_then(|x| x.get("kind")).and_then(Value::as_str) == Some("paint"))
}

const FRONT: usize = 0;
const REAR: usize = 1;
const LEFT: usize = 2;
const RIGHT: usize = 3;
const UPPER: usize = 4;
const LOWER: usize = 5;

fn denominator(points: &[[f32; 2]; 3]) -> f32 {
    (points[1][1] - points[2][1]) * (points[0][0] - points[2][0])
        + (points[2][0] - points[1][0]) * (points[0][1] - points[2][1])
}

fn barycentric(points: &[[f32; 2]; 3], point: [f32; 2], denominator: f32) -> Option<(f32, f32, f32)> {
    if denominator.abs() < 1e-12 {
        return None;
    }
    let a = ((points[1][1] - points[2][1]) * (point[0] - points[2][0])
        + (points[2][0] - points[1][0]) * (point[1] - points[2][1]))
        / denominator;
    let b = ((points[2][1] - points[0][1]) * (point[0] - points[2][0])
        + (points[0][0] - points[2][0]) * (point[1] - points[2][1]))
        / denominator;
    Some((a, b, 1.0 - a - b))
}

/// Which side of the middle each paint texel is on, in the car space: front/rear by z, left/right by x,
/// upper/lower by y. Chosen so the wheelbase's middle (x = 0, z = 0) splits every pair.
fn region_masks(glb: &[u8], uv_set: usize, side: u32) -> Vec<Vec<bool>> {
    let n = side as usize;
    let model = carmesh::read_glb(glb).expect("a readable baked model");
    let mut masks = vec![vec![false; n * n]; 6];
    for part in &model.parts {
        let uvs = match uv_set {
            0 => part.uvs.as_slice(),
            1 => part.uvs1.as_slice(),
            _ => part.uvs2.as_slice(),
        };
        if uvs.len() != part.positions.len() {
            continue;
        }
        for triangle in &part.triangles {
            if !triangle.material.and_then(|m| model.materials.get(m as usize)).is_some_and(is_paint) {
                continue;
            }
            let ids = triangle.v.map(|i| i as usize);
            let uv = ids.map(|i| [uvs[i][0] * side as f32 - 0.5, uvs[i][1] * side as f32 - 0.5]);
            let pos = ids.map(|i| part.positions[i]);
            let denom = denominator(&uv);
            if denom.abs() < 1e-12 {
                continue;
            }
            let min_x = uv.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
            let max_x = uv.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max).ceil().min(n as f32 - 1.0).max(0.0) as usize;
            let min_y = uv.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
            let max_y = uv.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max).ceil().min(n as f32 - 1.0).max(0.0) as usize;
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let Some((a, b, c)) = barycentric(&uv, [x as f32, y as f32], denom) else { continue };
                    if a < -1e-5 || b < -1e-5 || c < -1e-5 {
                        continue;
                    }
                    let p = std::array::from_fn::<f32, 3, _>(|axis| pos[0][axis] * a + pos[1][axis] * b + pos[2][axis] * c);
                    let texel = y * n + x;
                    if p[2] > 0.02 { masks[FRONT][texel] = true; }
                    if p[2] < -0.02 { masks[REAR][texel] = true; }
                    if p[0] < -0.02 { masks[LEFT][texel] = true; }
                    if p[0] > 0.02 { masks[RIGHT][texel] = true; }
                    if p[1] > 0.75 { masks[UPPER][texel] = true; }
                    if p[1] < 0.55 { masks[LOWER][texel] = true; }
                }
            }
        }
    }
    masks
}

fn white_texels(png: &[u8], masks: &[Vec<bool>], allowed: usize, wrong: usize) -> (usize, usize) {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).expect("a readable paint picture").to_rgba8();
    let n = image.width() as usize;
    let (mut allowed_count, mut wrong_count) = (0, 0);
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel[0] > 200 && pixel[1] > 200 && pixel[2] > 200 && pixel[3] > 128 {
            let texel = y as usize * n + x as usize;
            if masks[allowed][texel] { allowed_count += 1; }
            if masks[wrong][texel] { wrong_count += 1; }
        }
    }
    (allowed_count, wrong_count)
}

#[test]
fn a_sticker_only_reaches_the_surface_it_was_put_on() {
    let Some(glb) = fixture("freecars/car-concept.glb") else { return };
    let ready = as_paint(&glb);
    let (prepared, _) = match carpaint::unwrap(&ready) {
        Ok(unwrapped) => (unwrapped.model, unwrapped.uv_set),
        Err(_) => (ready, 0),
    };
    let dir = std::env::temp_dir().join(format!("studio-paint-reach-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("tail", [0.0, 0.55, -10.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0], REAR, FRONT, [0.7, 0.35]),
        ("front", [0.0, 0.55, 10.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0], FRONT, REAR, [0.7, 0.35]),
        ("left door", [-10.0, 0.55, 0.0], [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], LEFT, RIGHT, [0.7, 0.35]),
        ("right door", [10.0, 0.55, 0.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], RIGHT, LEFT, [0.7, 0.35]),
        ("roof", [0.0, 10.0, 0.0], [0.0, -1.0, 0.0], [0.0, 1.0, 0.0], UPPER, LOWER, [0.8, 0.4]),
        ("underside", [1.05, -10.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], LOWER, UPPER, [0.7, 0.35]),
    ];
    const SIDE: u32 = 512;
    let mut masks = None;
    for (name, origin, ray, normal, allowed, wrong, size) in cases {
        let hit = carpaint::pick(&prepared, carpaint::Ray { origin, direction: ray })
            .expect("the picker reads the car")
            .unwrap_or_else(|| panic!("{name}: the ray misses the car"));
        let layer = Layer::stripes("#ffffff", hit.point.map(f64::from), normal.map(f64::from), size.map(f64::from), 1);
        let design = PaintDesign { layers: vec![Layer::base("#000000"), layer], metallic: 0.0, pearl: 0.0, over_original: false };
        let baked = bake_sized(&prepared, &design, &dir, SIDE).expect("the sticker bakes");
        let masks = masks.get_or_insert_with(|| region_masks(&baked.model, baked.uv_set, SIDE));
        let (allowed_count, wrong_count) = white_texels(&baked.png, masks, allowed, wrong);
        assert_eq!(wrong_count, 0, "{name}: the sticker reaches {wrong_count} texels on the wrong side");
        assert!(allowed_count > 20, "{name}: the sticker only reaches {allowed_count} texels on its own side");
    }
    let _ = fs::remove_dir_all(&dir);
}
