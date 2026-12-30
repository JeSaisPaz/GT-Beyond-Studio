//! Liveries through the commands. Runs without the test harness: cars and pictures are read by this same program in its
//! locked-in mode, as the Studio does. With `GT_BEYOND_HOME=<data folder of a built GT Beyond>` also a car of the game.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{json, Value};
use studio_app::Studio;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = studio_app::start(&args) {
        std::process::exit(code);
    }
    let root = std::env::temp_dir().join(format!("studio-liveries-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let game = std::env::var_os("GT_BEYOND_HOME").map(PathBuf::from);
    let tests: [(&str, &dyn Fn(&Path)); 10] = [
        ("without_a_built_game_the_list_says_what_to_do", &without_a_built_game_the_list_says_what_to_do),
        ("undo_takes_back_one_layer", &undo_takes_back_one_layer),
        ("layers_of_a_livery_are_as_those_of_a_car", &layers_of_a_livery_are_as_those_of_a_car),
        ("a_picture_comes_in_as_the_launcher_takes_it", &a_picture_comes_in_as_the_launcher_takes_it),
        ("a_build_asks_for_a_game_that_paints", &a_build_asks_for_a_game_that_paints),
        ("a_test_names_every_livery_that_cannot_be_painted", &a_test_names_every_livery_that_cannot_be_painted),
        ("a_car_of_an_installed_mod_is_painted", &a_car_of_an_installed_mod_is_painted),
        ("a_car_its_mod_changed_is_said_and_can_be_kept", &a_car_its_mod_changed_is_said_and_can_be_kept),
        ("the_last_livery_for_a_mod_leaves_it_needed_and_says_so", &the_last_livery_for_a_mod_leaves_it_needed_and_says_so),
        ("a_test_takes_the_mods_along_that_it_needs", &a_test_takes_the_mods_along_that_it_needs),
    ];
    let with_game: [(&str, &dyn Fn(&Path, &Path)); 14] = [
        ("the_games_cars_are_listed", &the_games_cars_are_listed),
        ("cars_of_mods_are_listed_too", &cars_of_mods_are_listed_too),
        ("a_colour_is_one_step", &a_colour_is_one_step),
        ("the_project_never_holds_the_model", &the_project_never_holds_the_model),
        ("a_name_never_comes_back_for_another_car", &a_name_never_comes_back_for_another_car),
        ("a_layer_that_nobody_sees_is_said", &a_layer_that_nobody_sees_is_said),
        ("the_car_of_races_can_be_seen", &the_car_of_races_can_be_seen),
        ("a_test_shows_how_far_it_is_and_can_be_stopped", &a_test_shows_how_far_it_is_and_can_be_stopped),
        ("what_one_colour_does_to_a_car_is_said", &what_one_colour_does_to_a_car_is_said),
        ("a_copied_car_keeps_its_windows_in_paint", &a_copied_car_keeps_its_windows_in_paint),
        ("a_mod_asks_for_the_game_its_cars_need", &a_mod_asks_for_the_game_its_cars_need),
        ("an_older_studios_copy_learns_its_colours", &an_older_studios_copy_learns_its_colours),
        ("a_picture_on_an_own_model_covers_the_colour_or_not", &a_picture_on_an_own_model_covers_the_colour_or_not),
        ("a_car_whose_windows_an_older_studio_closed_is_named", &a_car_whose_windows_an_older_studio_closed_is_named),
    ];
    let run = |name: &str, test: &dyn Fn(&Path)| {
        if args.first().is_some_and(|wanted| !name.contains(wanted.as_str())) {
            return;
        }
        let started = Instant::now();
        test(&root.join(name));
        println!("test {name} ... ok ({:.1} s)", started.elapsed().as_secs_f32());
    };
    for (name, test) in tests {
        run(name, test);
    }
    for (name, test) in with_game {
        match &game {
            Some(game) => run(name, &|dir| test(dir, game)),
            // `tools/release/release.sh` sets it: a release needs them all.
            None if std::env::var_os("GT_ALL_TESTS").is_some() => panic!("{name} needs GT_BEYOND_HOME"),
            None => println!("test {name} ... skipped, GT_BEYOND_HOME is not set"),
        }
    }
    let _ = fs::remove_dir_all(&root);
}

struct Temp {
    dir: PathBuf,
    studio: Studio,
}

impl Temp {
    /// A new mod, and the data folder of a game to work with.
    fn new(dir: &Path, game: &Path) -> Temp {
        let t = Temp { studio: Studio::new(Some(dir.join("home"))), dir: dir.into() };
        t.ok("set_setting", json!({ "name": "game", "value": game }));
        t.ok("new_project", json!({ "folder": t.project(), "id": "my-mod", "name": "My mod", "author": "me" }));
        t
    }

    fn without_game(dir: &Path) -> Temp {
        let data = dir.join("data");
        fs::create_dir_all(data.join("game")).unwrap();
        Temp::new(dir, &data)
    }

    /// A livery as if its author had a game.
    fn with_livery(dir: &Path) -> Temp {
        let t = Temp::without_game(dir);
        t.write("liveries/night.toml", format!("schema = \"gt.livery.v1\"\nname = \"Night\"\ncar = \"integra_r_98\"\ncar_sha256 = \"{}\"\nbase = \"#1c4fa0\"\n", "0".repeat(64)));
        t
    }

    fn project(&self) -> PathBuf {
        self.dir.join("mod")
    }

    fn write(&self, file: &str, content: impl AsRef<[u8]>) {
        let path = self.project().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn ok(&self, name: &str, fields: Value) -> Value {
        self.studio.call(name, fields).unwrap_or_else(|problems| panic!("{name}: {problems:?}"))
    }

    fn code(&self, name: &str, fields: Value) -> String {
        self.studio.call(name, fields).expect_err(name)[0].code.clone()
    }

    fn livery(&self) -> Value {
        self.ok("project_info", json!({}))["liveries"][0].clone()
    }

    fn layers_of(&self, livery: &Value) -> Vec<Value> {
        let all = self.ok("project_info", json!({}))["liveries"].clone();
        all.as_array().unwrap().iter().find(|one| one["id"] == *livery).unwrap()["livery"]["layer"].as_array().unwrap().clone()
    }

    fn layers(&self) -> Vec<Value> {
        self.livery()["livery"]["layer"].as_array().cloned().unwrap_or_default()
    }
}

/// A game in `dir` that does nothing but end, with the disc of `game` if there is one.
fn stand_in(dir: &Path, game: Option<&Path>) -> PathBuf {
    let data = dir.join("data");
    fs::create_dir_all(data.join("build")).unwrap();
    fs::create_dir_all(data.join("game")).unwrap();
    fs::write(data.join("build/EBOOT.dec.BIN"), b"x").unwrap();
    let program = gtcore::launch::GameFiles::built(&data).unwrap().executable;
    fs::write(&program, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{symlink, PermissionsExt};
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        for entry in game.into_iter().flat_map(|game| fs::read_dir(game.join("game")).unwrap()) {
            let entry = entry.unwrap();
            symlink(fs::canonicalize(entry.path()).unwrap(), data.join("game").join(entry.file_name())).unwrap();
        }
    }
    data
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    // Not flat, so that a large one is a large file.
    let noise = |x: u32, y: u32| (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)).wrapping_mul(0x9e37_79b1).to_le_bytes();
    image::RgbaImage::from_fn(width, height, |x, y| image::Rgba(noise(x, y))).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// Every file under `folder`, whoever made it.
fn all_files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() { found.extend(all_files(&path)) } else { found.push(path) }
    }
    found
}

fn without_a_built_game_the_list_says_what_to_do(dir: &Path) {
    let t = Temp::without_game(dir);
    for (name, fields) in [("list_paintable_cars", json!({})), ("add_livery", json!({ "car": "integra_r_98", "name": "Night" }))] {
        let problem = &t.studio.call(name, fields).unwrap_err()[0];
        assert_eq!(problem.code, "E_GAME_NOT_BUILT");
        assert!(problem.message.contains("choose your disc"), "{problem:?}");
    }
    assert_eq!(t.ok("project_info", json!({}))["liveries"], json!([]));
}

fn undo_takes_back_one_layer(dir: &Path) {
    let t = Temp::with_livery(dir);
    t.ok("add_layer", json!({ "livery": "night", "kind": "stripes", "paint": "#e06010", "position": [0, 1, 0], "size": [0.5, 4] }));
    t.ok("add_layer", json!({ "livery": "night", "kind": "shape", "shape": "circle", "paint": "#ffffff", "position": [0.8, 0.6, 0], "direction": [1, 0, 0], "size": [0.4, 0.4] }));
    assert_eq!(t.layers().iter().map(|layer| layer["kind"].clone()).collect::<Vec<_>>(), ["stripes", "shape"]);
    t.ok("move_layer", json!({ "livery": "night", "layer": 1, "position": [0.8, 0.7, 0.1] }));
    t.ok("undo", json!({}));
    assert_eq!(t.layers()[1]["position"], json!([0.8, 0.6, 0.0]));
    t.ok("undo", json!({}));
    assert_eq!((t.layers().len(), &t.layers()[0]["kind"]), (1, &json!("stripes")));
    t.ok("redo", json!({}));
    assert_eq!(t.layers().len(), 2);
}

fn layers_of_a_livery_are_as_those_of_a_car(dir: &Path) {
    let t = Temp::with_livery(dir);
    let text = |words: &str| json!({ "livery": "night", "kind": "text", "text": words, "position": [0, 1, 0] });
    t.ok("add_layer", text("GT"));
    let size = |t: &Temp| [0, 1].map(|n| t.layers()[0]["size"][n].as_f64().unwrap());
    let [short, high] = size(&t);
    t.ok("write_layer", json!({ "livery": "night", "layer": 0, "text": "GT BEYOND" }));
    // The letters keep their shape: more of them are wider and as high.
    assert!(size(&t)[0] > 3.0 * short && size(&t)[1] == high, "{:?} after {short} {high}", size(&t));
    t.ok("turn_layer", json!({ "livery": "night", "layer": 0, "turn": 30 }));
    t.ok("scale_layer", json!({ "livery": "night", "layer": 0, "size": [1.2, 0.4] }));
    t.ok("mirror_layer", json!({ "livery": "night", "layer": 0, "also": true }));
    let layer = t.layers()[0].clone();
    assert_eq!((&layer["text"], &layer["turn"], &layer["size"], &layer["mirror"]), (&json!("GT BEYOND"), &json!(30.0), &json!([1.2, 0.4]), &json!(true)));
    t.ok("add_layer", json!({ "livery": "night", "kind": "stripes", "position": [0, 1, 0] }));
    t.ok("reorder_layer", json!({ "livery": "night", "layer": 1, "to": 0 }));
    assert_eq!(t.layers()[0]["kind"], "stripes");
    t.ok("remove_layer", json!({ "livery": "night", "layer": 0 }));
    assert_eq!(t.layers().len(), 1);

    // What is wrong is said as for a car, and the file stays as it was.
    assert_eq!(t.code("move_layer", json!({ "livery": "night", "layer": 0, "direction": [0, 0, 0] })), "E_PAINT_DIRECTION");
    let wrong = t.studio.call("scale_layer", json!({ "livery": "night", "layer": 0, "size": [0, 1] })).unwrap_err();
    assert_eq!((wrong[0].code.as_str(), wrong[0].key.as_deref(), wrong[0].file.as_deref()), ("E_PAINT_SIZE", Some("layer.0.size"), Some("liveries/night.toml")));
    assert_eq!(t.code("remove_layer", json!({ "livery": "night", "layer": 7 })), "E_VALUE");
    assert_eq!(t.code("add_layer", json!({ "livery": "night", "kind": "shape", "shape": "blob" })), "E_USAGE");
    assert_eq!(t.code("add_layer", text("赛车")), "E_PAINT_LETTER");
    assert_eq!(t.code("write_layer", json!({ "livery": "night", "layer": 0, "text": "赛车" })), "E_PAINT_LETTER");
    assert_eq!(t.code("add_layer", json!({ "livery": "none", "kind": "stripes" })), "E_MISSING");
    // Either a colour of a car or a livery.
    assert_eq!(t.code("add_layer", json!({ "kind": "stripes" })), "E_USAGE");
    assert_eq!(t.code("add_layer", json!({ "car": "fox", "kind": "stripes" })), "E_USAGE");
    assert_eq!(t.code("add_layer", json!({ "car": "fox", "colour": 0, "livery": "night", "kind": "stripes" })), "E_USAGE");
    // The base colour is not one of the 64 layers.
    for _ in 1..64 {
        t.ok("add_layer", json!({ "livery": "night", "kind": "stripes", "position": [0, 1, 0] }));
    }
    assert_eq!(t.code("add_layer", json!({ "livery": "night", "kind": "stripes", "position": [0, 1, 0] })), "E_VALUE");

    t.ok("remove_livery", json!({ "livery": "night" }));
    assert_eq!(t.ok("project_info", json!({}))["liveries"], json!([]));
}

fn a_picture_comes_in_as_the_launcher_takes_it(dir: &Path) {
    let t = Temp::with_livery(dir);
    let source = dir.join("Mein Logo.png");
    fs::write(&source, png(3000, 1500)).unwrap();
    let file = t.ok("add_livery_picture", json!({ "source": source }))["file"].as_str().unwrap().to_string();
    assert!(file.starts_with("liveries/") && file.ends_with(".png"), "{file}");
    let bytes = fs::read(t.project().join(&file)).unwrap();
    gtcore::picture::check_sticker(&bytes).unwrap();
    t.ok("add_layer", json!({ "livery": "night", "kind": "picture", "file": file, "position": [0, 1, 0] }));
    let size = t.layers()[0]["size"].clone();
    assert_eq!(size[0].as_f64().unwrap() / size[1].as_f64().unwrap(), 2.0);
    // The second of that name does not take the place of the first.
    assert_ne!(t.ok("add_livery_picture", json!({ "source": source }))["file"], json!(file));
    // The launcher looks in the folder of the liveries only.
    t.write("pictures/other.png", png(8, 8));
    for file in ["pictures/other.png", "liveries/none.png", "../x.png"] {
        assert_eq!(t.code("add_layer", json!({ "livery": "night", "kind": "picture", "file": file })), "E_PAINT_PATH", "{file}");
    }
}

fn a_build_asks_for_a_game_that_paints(dir: &Path) {
    let t = Temp::with_livery(dir);
    // Before the first build too.
    t.ok("check", json!({}));
    t.ok("build", json!({}));
    // The author's own file stays.
    let api = |file: &str| gtcore::Manifest::load(t.project().join(file)).unwrap().api;
    assert_eq!((api("").as_str(), api("build/mod").as_str()), ("^1", "^1.6"));
    assert!(t.project().join("build/mod/liveries/night.toml").is_file());
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    t.write("cars/fox/model.glb", b"glTF");
    assert_eq!(t.code("add_livery", json!({ "car": "integra_r_98", "name": "Day" })), "E_LIVERY_MODEL");
}

fn the_games_cars_are_listed(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    let cars = t.ok("list_paintable_cars", json!({}));
    let cars = cars.as_array().unwrap();
    assert!(cars.len() > 800, "{}", cars.len());
    let integra = cars.iter().find(|car| car["id"] == "integra_r_98").unwrap();
    assert!(integra["name"].as_str().unwrap().contains("INTEGRA") && integra["maker"] == "Honda", "{integra}");
    assert_eq!(t.code("add_livery", json!({ "car": "no_such_car", "name": "x" })), "E_PSP_NO_CAR");
}

/// Installs the mod `fox-pack` in the game at `data`: a car with a model of its own, and one with that of a car of the game.
/// Its body is `length` long and see-through red with a picture on it.
fn install_foxes(data: &Path, length: f32, more: &str) {
    use gtcar::{Car, Colour, Material, MaterialKind, Mesh, Part, PartKind, Picture, Vertex};
    let mut mesh = Mesh::default();
    for axis in 0..3 {
        for side in [-0.5f32, 0.5] {
            let (u, v, first) = ((axis + 1) % 3, (axis + 2) % 3, mesh.vertices.len() as u32);
            let size = [1.7, 1.0, length];
            for (a, b) in [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                let mut position = [0.0, 0.7, 0.0];
                position[axis] += side * size[axis];
                position[u] += (a - 0.5) * size[u];
                position[v] += (b - 0.5) * size[v];
                mesh.vertices.push(Vertex { position, uv: [a, b], ..Vertex::default() });
            }
            let corners = if side > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
            mesh.indices.extend(corners.map(|corner| first + corner));
        }
    }
    let paint = Material {
        kind: MaterialKind::Paint, colour: [1.0; 4], glow: [0.0; 3], roughness: 0.4, metal: 0.0, colour_picture: Some(0), normal_picture: None,
        surface_picture: None, two_sided: false, cut_out: false, game_light: false,
    };
    let dots: Vec<u8> = (0..64u8).flat_map(|n| [255, 255, 0, if n < 8 { 255 } else { 0 }]).collect();
    let mut wheel = Mesh { material: 1, ..mesh.clone() };
    wheel.vertices.iter_mut().for_each(|vertex| vertex.position = vertex.position.map(|v| v / 8.0));
    let part = |kind, pivot, mesh: &Mesh| Part { kind, pivot, turn: None, levels: vec![vec![mesh.clone()]] };
    use PartKind::{Body, WheelFrontLeft, WheelFrontRight, WheelRearLeft, WheelRearRight};
    let wheels = [(WheelFrontLeft, 0.8, 1.2), (WheelFrontRight, -0.8, 1.2), (WheelRearLeft, 0.8, -1.2), (WheelRearRight, -0.8, -1.2)];
    let car = Car {
        parts: std::iter::once(part(Body, [0.0; 3], &mesh)).chain(wheels.map(|(kind, x, z)| part(kind, [x, 0.3, z], &wheel))).collect(),
        materials: vec![paint, Material { kind: MaterialKind::Rubber, colour_picture: None, ..paint }],
        pictures: vec![Picture::colour(8, 8, &dots).unwrap()],
        colours: vec![Colour { name: "Red".into(), paint: [1.0, 0.0, 0.0], metallic: 0.0, pearl: [0.0; 3], pearl_strength: 0.0, design: false }],
        eye: None,
    };
    let dir = data.join("mods/fox-pack/1.0.0");
    fs::create_dir_all(dir.join("cars")).unwrap();
    fs::create_dir_all(dir.join("patches")).unwrap();
    fs::write(dir.join("mod.toml"), format!("id = \"fox-pack\"\nname = \"Foxes\"\nversion = \"1.0.0\"\nauthor = \"t\"\ngame = \"UCES01245@2.00\"\napi = \"^1.7\"\n{more}")).unwrap();
    fs::write(dir.join("cars/fox.gtcar"), gtcar::write(&car).unwrap()).unwrap();
    let cars = r#"{"format":"gt.content.v1","table":"car","ops":[
        {"op":"upsert","row":"fox","fields":{"like":"s2000_99","name":"Fox","model":"cars/fox.gtcar"}},
        {"op":"upsert","row":"plain","fields":{"like":"integra_r_98","name":"Plain fox"}},
        {"op":"upsert","row":"l_night","fields":{"like":"fox-pack:fox","name":"Night","model":"made:night"}}]}"#;
    fs::write(dir.join("patches/cars.json"), cars).unwrap();
}

fn cars_of_mods_are_listed_too(dir: &Path, game: &Path) {
    let data = stand_in(dir, Some(game));
    install_foxes(&data, 4.0, "");
    let t = Temp::new(dir, &data);
    let cars = t.ok("list_paintable_cars", json!({}));
    let cars = cars.as_array().unwrap();
    let first: Vec<_> = cars[..3].iter().map(|car| (car["id"].as_str().unwrap(), car["name"].as_str().unwrap(), car["maker"].as_str().unwrap())).collect();
    // Not the one that is painted already.
    assert_eq!(first[..2], [("fox-pack:fox", "Fox", "Foxes"), ("fox-pack:plain", "Plain fox", "Foxes")]);
    assert!(!first[2].0.contains(':') && cars.len() > 800);
    // One with the model of the game's car is painted as that one.
    let id = t.ok("add_livery", json!({ "car": "fox-pack:plain", "name": "Night", "paint": "#1c4fa0" }))["livery"].clone();
    t.ok("add_layer", json!({ "livery": id, "kind": "text", "text": "GT" }));
    let shown = t.ok("show_livery", json!({ "livery": id }));
    assert_eq!((&shown["changed"], &shown["over_one_colour"]), (&json!(false), &Value::Null));
    t.ok("render_livery", json!({ "livery": id }));
}

fn a_car_of_an_installed_mod_is_painted(dir: &Path) {
    let data = stand_in(dir, None);
    install_foxes(&data, 4.0, "");
    let t = Temp::new(dir, &data);
    let manifest = |file: &str| gtcore::Manifest::load(t.project().join(file)).unwrap();
    let before = fs::read(t.project().join("mod.toml")).unwrap();
    let id = t.ok("add_livery", json!({ "car": "fox-pack:fox", "name": "Night" }))["livery"].clone();
    assert_eq!(manifest("").depends, ["fox-pack"]);
    assert_eq!((&t.livery()["livery"]["car"], &t.livery()["livery"]["base"]), (&json!("fox-pack:fox"), &json!("#ff0000")));
    t.ok("undo", json!({}));
    assert_eq!(fs::read(t.project().join("mod.toml")).unwrap(), before, "one step");
    t.ok("redo", json!({}));

    // On the roof, where it finds the paint by itself.
    t.ok("add_layer", json!({ "livery": id, "kind": "stripes", "paint": "#ffffff" }));
    assert_eq!(t.layers()[0]["position"], json!([0.0, 1.2, 0.0]));
    let shown = t.ok("show_livery", json!({ "livery": id }));
    assert_eq!((&shown["changed"], &shown["over_one_colour"]["what"]), (&json!(false), &json!("pictures")));
    assert_eq!(shown["car"]["materials"].as_object().unwrap().values().filter(|is| is["kind"] == "paint").count(), 1);
    let dots = pixels(&t.ok("paint_preview", json!({ "livery": id, "size": 256 })));
    let has = |dots: &image::RgbaImage, colour: [u8; 3]| dots.pixels().filter(|dot| dot.0[..3] == colour).count() > 100;
    assert!([[255, 0, 0], [255, 255, 0], [255, 255, 255]].into_iter().all(|colour| has(&dots, colour)));
    let done = t.ok("paint_livery", json!({ "livery": id, "paint": "#1c4fa0" }));
    assert_eq!(done["over_one_colour"]["what"], "pictures");
    let dots = pixels(&t.ok("paint_preview", json!({ "livery": id, "size": 256 })));
    assert!(has(&dots, [0x1c, 0x4f, 0xa0]) && !has(&dots, [255, 255, 0]));
    for race in [false, true] {
        assert!(t.ok("render_livery", json!({ "livery": id, "race": race }))["data"].as_str().unwrap().len() > 1000);
    }

    // The mod asks for a GT Beyond that knows such cars, and holds nothing of this one.
    t.ok("build", json!({}));
    assert_eq!((manifest("").api.as_str(), manifest("build/mod").api.as_str()), ("^1", "^1.7"));
    assert!(all_files(&t.project()).iter().all(|file| !file.to_string_lossy().ends_with(".gtcar")));
    assert_eq!(t.code("add_livery", json!({ "car": "fox-pack:l_night", "name": "x" })), "E_LIVERY_OTHER_CAR");
    assert_eq!(t.code("add_livery", json!({ "car": "wolf-pack:wolf", "name": "x" })), "E_DEP_MISSING");
}

fn a_car_its_mod_changed_is_said_and_can_be_kept(dir: &Path) {
    let data = stand_in(dir, None);
    install_foxes(&data, 4.0, "");
    let t = Temp::new(dir, &data);
    let id = t.ok("add_livery", json!({ "car": "fox-pack:fox", "name": "Night" }))["livery"].clone();
    t.ok("add_layer", json!({ "livery": id, "kind": "stripes" }));
    install_foxes(&data, 4.4, "");
    let seen = || {
        let shown = t.ok("show_livery", json!({ "livery": id }));
        (shown["changed"].clone(), shown["car_sha256"].clone())
    };
    let (changed, looked_at) = seen();
    assert_eq!(changed, true);
    t.ok("render_livery", json!({ "livery": id }));
    // Changed once more before he says so: that car he has not seen.
    install_foxes(&data, 4.8, "");
    assert_eq!(t.code("accept_livery_car", json!({ "livery": id, "car_sha256": looked_at })), "E_CAR_CHANGED");
    let (changed, looked_at) = seen();
    assert_eq!(changed, true);
    t.ok("accept_livery_car", json!({ "livery": id, "car_sha256": looked_at }));
    assert_eq!(seen(), (json!(false), looked_at));
    fs::remove_dir_all(data.join("mods")).unwrap();
    assert_eq!(t.code("show_livery", json!({ "livery": id })), "E_DEP_MISSING");
}

fn the_last_livery_for_a_mod_leaves_it_needed_and_says_so(dir: &Path) {
    let data = stand_in(dir, None);
    install_foxes(&data, 4.0, "");
    let t = Temp::new(dir, &data);
    t.ok("set", json!({ "file": "mod.toml", "key": ["depends"], "value": ["other-mod"] }));
    let [one, two] = ["One", "Two"].map(|name| t.ok("add_livery", json!({ "car": "fox-pack:fox", "name": name }))["livery"].clone());
    assert_eq!(t.ok("remove_livery", json!({ "livery": one })).get("still_needs"), None, "the other one needs it");
    let needs = t.ok("remove_livery", json!({ "livery": two }))["still_needs"].clone();
    assert_eq!(needs, json!({ "mod": "fox-pack", "name": "Foxes", "others": ["other-mod"] }));
    let depends = || gtcore::Manifest::load(t.project()).unwrap().depends;
    assert_eq!(depends(), ["other-mod", "fox-pack"], "nothing goes without a word");
    t.ok("set", json!({ "file": "mod.toml", "key": ["depends"], "value": needs["others"] }));
    assert_eq!(depends(), ["other-mod"]);
}

fn a_test_takes_the_mods_along_that_it_needs(dir: &Path) {
    let data = stand_in(dir, None);
    install_foxes(&data, 4.0, "");
    let t = Temp::new(dir, &data);
    t.ok("add_livery", json!({ "car": "fox-pack:fox", "name": "Night" }));
    t.ok("start_game", json!({}));
    let profile: Value = serde_json::from_slice(&fs::read(data.join("profiles/studio/profile.resolved.json")).unwrap()).unwrap();
    let ids: Vec<_> = profile["mods"].as_array().unwrap().iter().map(|one| one["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["fox-pack", "my-mod"]);
    let until = Instant::now() + std::time::Duration::from_secs(20);
    while t.ok("game_state", json!({}))["running"] == true {
        assert!(Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    install_foxes(&data, 4.0, "unsafe = true\n");
    assert_eq!(t.code("start_game", json!({})), "E_NEEDS_PERMISSION");
    fs::remove_dir_all(data.join("mods")).unwrap();
    assert_eq!(t.code("start_game", json!({})), "E_DEP_MISSING");
}

fn a_colour_is_one_step(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    let id = t.ok("add_livery", json!({ "car": "integra_r_98", "name": "Nacht é 中" }))["livery"].as_str().unwrap().to_string();
    let livery = t.livery()["livery"].clone();
    let own = livery["base"].clone();
    assert_eq!((t.livery()["id"].as_str(), &livery["name"], livery.get("over_original")), (Some(id.as_str()), &json!("Nacht é 中"), None));
    // A second of the same name is another livery.
    assert_ne!(t.ok("add_livery", json!({ "car": "integra_r_98", "name": "Nacht é 中" }))["livery"], json!(id));
    t.ok("undo", json!({}));
    t.ok("paint_livery", json!({ "livery": id, "paint": "#e06010" }));
    assert_eq!((&t.livery()["livery"]["base"], &t.livery()["livery"]["over_original"]), (&json!("#e06010"), &json!(false)));
    t.ok("paint_livery", json!({ "livery": id }));
    assert_eq!((&t.livery()["livery"]["base"], t.livery()["livery"].get("over_original")), (&own, None));
    t.ok("undo", json!({}));
    t.ok("undo", json!({}));
    assert_eq!(t.livery()["livery"], livery);
}

fn the_project_never_holds_the_model(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    let id = t.ok("add_livery", json!({ "car": "integra_r_98", "name": "Night", "paint": "#1c4fa0" }))["livery"].clone();
    let source = dir.join("own.png");
    fs::write(&source, png(64, 64)).unwrap();
    let file = t.ok("add_livery_picture", json!({ "source": source }))["file"].clone();
    // Without a place a layer lies on the car where it looks to.
    t.ok("add_layer", json!({ "livery": id, "kind": "picture", "file": file, "direction": [1, 0, 0] }));
    let side = t.layers()[0]["position"][0].as_f64().unwrap();
    assert!((0.6..1.0).contains(&side), "{side}");
    t.ok("add_layer", json!({ "livery": id, "kind": "text", "text": "GT", "paint": "#ffffff" }));
    let roof = t.layers()[1]["position"][1].as_f64().unwrap();
    assert!((1.1..1.5).contains(&roof), "{roof}");

    let shown = t.ok("show_livery", json!({ "livery": id }));
    assert!(shown["model"].as_str().unwrap().len() > 10_000 && shown["car"]["materials"].is_object());
    let small = t.ok("paint_preview", json!({ "livery": id, "size": 256 }));
    let plain = t.ok("paint_preview", json!({ "livery": id, "size": 256, "layers": [] }));
    assert_ne!(small["data"], plain["data"]);
    assert!(t.ok("render_livery", json!({ "livery": id }))["data"].as_str().unwrap().len() > 10_000);
    // Not where the build would take it along, whatever the way there is called.
    for out in ["night.png", "liveries/night.png", "../mod/night.png", "build/night.png", "../none/../mod/night.png", "none/night.png"] {
        assert_eq!(t.code("render_livery", json!({ "livery": id, "out": t.project().join(out) })), "E_VALUE", "{out}");
    }
    t.ok("render_livery", json!({ "livery": id, "out": dir.join("night.png") }));
    assert!(dir.join("night.png").is_file());
    t.ok("build", json!({}));

    let own = [fs::read(t.project().join(file.as_str().unwrap())).unwrap()];
    for path in all_files(&t.project()) {
        let bytes = fs::read(&path).unwrap();
        let name = path.to_string_lossy().to_lowercase();
        assert!([".glb", ".gltf", ".gtcar", ".gtpaint"].iter().all(|end| !name.ends_with(end)), "{name}");
        assert!([&b"glTF"[..], b"gtcar\0", b"gtpaint\0"].iter().all(|start| !bytes.starts_with(start)), "{name}");
        assert!(!bytes.starts_with(b"\x89PNG") || own.contains(&bytes), "{name} is a picture the author did not make");
    }
}

fn a_test_names_every_livery_that_cannot_be_painted(dir: &Path) {
    let t = Temp::with_livery(dir);
    t.write("liveries/day.toml", fs::read_to_string(t.project().join("liveries/night.toml")).unwrap().replace("Night", "Day"));
    t.ok("set_setting", json!({ "name": "game", "value": stand_in(dir, None) }));
    let problems = t.studio.call("start_game", json!({})).unwrap_err();
    let files: Vec<_> = problems.iter().map(|p| p.file.as_deref()).collect();
    assert_eq!(files, [Some("liveries/day.toml"), Some("liveries/night.toml")], "{problems:?}");
}

fn a_name_never_comes_back_for_another_car(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    let add = |car: &str, name: &str| t.ok("add_livery", json!({ "car": car, "name": name }))["livery"].as_str().unwrap().to_string();
    let integra = add("integra_r_98", "Night");
    t.ok("remove_livery", json!({ "livery": integra }));
    let cobra = add("ac_427_sc_66", "Night");
    assert_ne!(integra, cobra);
    t.ok("remove_livery", json!({ "livery": cobra }));
    assert_eq!(add("integra_r_98", "Night"), integra);
    // Windows has no files of these names.
    for name in ["Aux", "Con", "Nul"] {
        add("integra_r_98", name);
    }
}

fn a_layer_that_nobody_sees_is_said(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    let id = t.ok("add_livery", json!({ "car": "integra_r_98", "name": "Night" }))["livery"].clone();
    let said = |answer: Value| answer["problems"].as_array().into_iter().flatten().map(|p| (p["code"].clone(), p["severity"].clone(), p["key"].clone())).collect::<Vec<_>>();
    let unseen = |n: usize| vec![(json!("W_PAINT_UNSEEN"), json!("warning"), json!(format!("layer.{n}")))];
    assert_eq!(said(t.ok("add_layer", json!({ "livery": id, "kind": "stripes" }))), []);
    assert_eq!(said(t.ok("add_layer", json!({ "livery": id, "kind": "stripes", "position": [0, 50, 0] }))), unseen(1));
    assert_eq!(said(t.ok("paint_preview", json!({ "livery": id, "size": 512 }))), unseen(1));
    assert_eq!(said(t.ok("render_livery", json!({ "livery": id }))), unseen(1));
    assert_eq!(said(t.ok("move_layer", json!({ "livery": id, "layer": 1, "position": [0, 1, 1] }))), []);
    assert_eq!(said(t.ok("move_layer", json!({ "livery": id, "layer": 0, "direction": [0, -1, 0] }))), unseen(0));
    // The middle of an open car is no place for it.
    let id = t.ok("add_livery", json!({ "car": "ac_427_sc_66", "name": "Open" }))["livery"].clone();
    assert_eq!(said(t.ok("add_layer", json!({ "livery": id, "kind": "text", "text": "27" }))), []);
    // Nor is it if some of a large one lies on the frame of the windscreen.
    t.ok("add_layer", json!({ "livery": id, "kind": "shape", "shape": "circle" }));
    let places: Vec<f64> = t.layers_of(&id).iter().map(|layer| layer["position"][2].as_f64().unwrap().abs()).collect();
    assert_eq!(places, [1.2, 1.2]);
}

/// Only of the cars it is true for, and only over one colour.
fn what_one_colour_does_to_a_car_is_said(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    let what = |answer: &Value| answer["over_one_colour"]["what"].clone();
    // One colour; numbers; a road car; a race car of the game without numbers.
    for (car, wanted) in [("cobra_67", json!("trim")), ("impreza_lm_race_00", json!("stickers")), ("integra_r_98", Value::Null), ("r_gt_00", Value::Null)] {
        let own = t.ok("add_livery", json!({ "car": car, "name": "Own" }));
        assert_eq!(what(&own), Value::Null, "{car}");
        assert_eq!(what(&t.ok("show_livery", json!({ "livery": own["livery"] }))), wanted, "{car}");
        assert_eq!(what(&t.ok("paint_livery", json!({ "livery": own["livery"], "paint": "#1c4fa0" }))), wanted, "{car}");
        assert_eq!(what(&t.ok("paint_livery", json!({ "livery": own["livery"] }))), Value::Null, "{car}");
        assert_eq!(what(&t.ok("add_livery", json!({ "car": car, "name": "Blue", "paint": "#1c4fa0" }))), wanted, "{car}");
    }
}

fn the_car_of_races_can_be_seen(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    let id = t.ok("add_livery", json!({ "car": "ac_427_sc_66", "name": "Night", "paint": "#1c4fa0" }))["livery"].clone();
    let side = |race: bool| t.ok("render_livery", json!({ "livery": id, "from": "top", "race": race }))["data"].clone();
    // The Cobra has a closed roof there.
    assert_ne!(side(true), side(false));
}

fn a_test_shows_how_far_it_is_and_can_be_stopped(dir: &Path, game: &Path) {
    let t = Temp::new(dir, &stand_in(dir, Some(game)));
    for name in ["One", "Two", "Three"] {
        t.ok("add_livery", json!({ "car": "integra_r_98", "name": name, "paint": "#1c4fa0" }));
    }
    let starting = || t.ok("game_state", json!({}))["starting"].clone();
    assert_eq!(starting(), Value::Null);
    std::thread::scope(|threads| {
        let start = threads.spawn(|| t.studio.call("start_game", json!({})));
        let until = Instant::now() + std::time::Duration::from_secs(60);
        while starting()["total"] != 3 {
            assert!(Instant::now() < until && !start.is_finished(), "nothing was painted");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // One start at a time.
        assert_eq!(t.code("start_game", json!({})), "E_GAME_BUSY");
        t.ok("stop_game", json!({}));
        assert_eq!(start.join().unwrap().unwrap_err()[0].code, "E_CANCELLED");
    });
    assert_eq!(starting(), Value::Null);
    // What was painted is kept, and the rest follows.
    t.ok("start_game", json!({}));
}

fn pixels(answer: &Value) -> image::RgbaImage {
    use base64::Engine;
    let png = base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap()).unwrap();
    image::load_from_memory(&png).unwrap().to_rgba8()
}

fn a_copied_car_keeps_its_windows_in_paint(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    t.ok("add_game_car", json!({ "id": "fox", "name": "Fox", "from": "integra_r_98" }));
    let model = t.project().join("cars/fox/model.glb");
    let before = fs::read(&model).unwrap();
    // The rims go with the car's colour; they take none of another one.
    let materials = carmesh::read_glb(&before).unwrap().materials;
    let change: Vec<&Value> = materials.iter().map(|m| &m.extra.as_ref().unwrap()["extras"]).filter(|extra| extra["shows"].is_object()).collect();
    assert!(change.len() > 1 && change.iter().all(|extra| extra["primer"].is_u64()), "{change:?}");
    let side = |colour: usize| pixels(&t.ok("render_car", json!({ "car": "fox", "colour": colour, "from": "right" })));
    let [white, black] = [1, 2].map(side);
    assert_eq!(t.ok("prepare_paint", json!({ "car": "fox" }))["prepared"], false);
    assert_eq!(fs::read(&model).unwrap(), before);
    assert_eq!(t.ok("check", json!({}))["problems"].as_array().unwrap().iter().filter(|p| p["code"] == "W_PAINT_HOLES").count(), 0);

    // The view gets a model with the layout of the painted picture, and that picture has the holes.
    assert!(t.ok("show_paint", json!({ "car": "fox" }))["model"].as_str().unwrap().len() > 10_000);
    let holes = |answer: Value| pixels(&answer).pixels().filter(|p| p[3] < 128).count();
    let shown = |fields: Value| holes(t.ok("paint_preview", [json!({ "car": "fox", "colour": 0, "size": 1024 }), fields].iter().flat_map(|v| v.as_object().unwrap().clone()).collect()));
    assert!(shown(json!({})) > 1_000 && shown(json!({ "layers": [] })) > 1_000);

    t.ok("add_layer", json!({ "car": "fox", "colour": 0, "kind": "text", "text": "GT", "paint": "#ff0000", "direction": [-1, 0, 0] }));
    assert!(shown(json!({})) > 1_000);
    let differs = |a: &image::RgbaImage, b: &image::RgbaImage| a.pixels().zip(b.pixels()).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 40)).count();
    let all = (white.width() * white.height()) as usize;
    assert!((100..all / 50).contains(&differs(&white, &side(1))), "{} of {all}", differs(&white, &side(1)));
    // The other colours are as they were, though the model has the new layout.
    assert!(differs(&black, &side(2)) < all / 200, "{} of {all}", differs(&black, &side(2)));

    // Another colour than the game's is on the car, and so is a new one; windows and lamps stay.
    t.ok("set", json!({ "file": "cars/fox/car.toml", "key": ["colours", 1, "colour"], "value": "#1040d0" }));
    t.ok("add_colour", json!({ "car": "fox", "name": "Green", "paint": "#109030" }));
    for (at, channel) in [(2, 2), (5, 1)] {
        let car = side(at);
        let painted = car.pixels().filter(|p| (0..3).all(|i| i == channel || p[channel] > p[i].saturating_add(40))).count();
        let dark = car.pixels().filter(|p| p.0[..3].iter().all(|v| *v < 60)).count();
        assert!(painted > all / 20 && dark > all / 100, "colour {at}: {painted} painted, {dark} dark of {all}");
    }
    assert!(shown(json!({ "colour": 2, "paint": "#ff00ff" })) > 1_000);
}

/// `model` with the `extras` of its materials changed.
fn change_extras(model: &Path, change: impl Fn(&mut Value)) {
    let mut mesh = carmesh::read_glb(&fs::read(model).unwrap()).unwrap();
    mesh.materials.iter_mut().for_each(|material| change(&mut material.extra.as_mut().unwrap()["extras"]));
    fs::write(model, carmesh::write_glb(&mesh)).unwrap();
}

/// GT Beyond 0.5.0 refuses the car files of a copy, of paint with holes and of one picture on several paints. Its players
/// get every other mod.
fn a_mod_asks_for_the_game_its_cars_need(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    let write_api = |api: &str| t.ok("set", json!({ "file": "mod.toml", "key": ["api"], "value": api }));
    let built = || {
        t.ok("build", json!({}));
        gtcore::Manifest::load(t.project().join("build/mod")).unwrap().api
    };
    t.ok("add_game_car", json!({ "id": "fox", "name": "Fox", "from": "integra_r_98" }));
    let model = t.project().join("cars/fox/model.glb");
    // The second time the car comes from `build/cars`.
    for (own, asked) in [("^1", "^1.6"), ("^1", "^1.6"), ("^1.4", "^1.6"), ("^1.7", "^1.7"), (">=1.6, <3", ">=1.6, <3")] {
        write_api(own);
        assert_eq!(built(), asked, "a copy, {own}");
        assert_eq!(gtcore::Manifest::load(t.project()).unwrap().api, own);
    }
    write_api("^1");
    // An author's own model: windows cut out of its paint, then none.
    change_extras(&model, |extras| *extras = json!({}));
    assert_eq!(built(), "^1.6", "holes");
    let mut mesh = carmesh::read_glb(&fs::read(&model).unwrap()).unwrap();
    for material in &mut mesh.materials {
        material.extra.as_mut().unwrap().as_object_mut().unwrap().remove("alphaMode");
    }
    fs::write(&model, carmesh::write_glb(&mesh)).unwrap();
    assert_eq!([built(), built()], ["^1", "^1"], "a plain model");
    write_api("^1.4");
    assert_eq!(built(), "^1.4");
    // Its layers are one picture for all of its paint.
    t.ok("add_layer", json!({ "car": "fox", "colour": 0, "kind": "stripes", "paint": "#ff0000" }));
    assert_eq!(built(), "^1.6", "layers");
}

fn share(picture: &image::RgbaImage, is: impl Fn([u8; 3]) -> bool) -> f32 {
    picture.pixels().filter(|p| is([p[0], p[1], p[2]])).count() as f32 / (picture.width() * picture.height()) as f32
}

/// The project comes from Studio 0.2.0 itself if `GT_STUDIO_020` names its `gtstudio`; else a copy of today without its marks.
fn an_older_studios_copy_learns_its_colours(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    if let Some(older) = std::env::var_os("GT_STUDIO_020") {
        let made = std::process::Command::new(older)
            .env("GT_STUDIO_HOME", dir.join("home"))
            .args(["--project".as_ref(), t.project().as_os_str()])
            .args(["add_game_car", "--id", "fox", "--name", "Fox", "--from", "integra_r_98"])
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
    } else {
        t.ok("add_game_car", json!({ "id": "fox", "name": "Fox", "from": "integra_r_98" }));
        change_extras(&t.project().join("cars/fox/model.glb"), |extras| {
            extras.as_object_mut().unwrap().retain(|name, _| name == "kind" || name == "light");
        });
    }
    let model = t.project().join("cars/fox/model.glb");
    let older = fs::read(&model).unwrap();
    let warned = |answer: Value| answer["problems"].as_array().unwrap().iter().filter(|p| p["code"] == "W_PAINT_OLD_COPY").count();
    let text = |colour: usize| json!({ "car": "fox", "colour": colour, "kind": "text", "text": "GT", "paint": "#ff0000", "direction": [-1, 0, 0] });
    let design = |t: &Temp| t.ok("project_info", json!({}))["cars"][0]["car"]["colours"][1]["design"].clone();

    // Without the game nobody can tell. It is said, and the colour keeps the pictures it has.
    let empty = dir.join("empty");
    fs::create_dir_all(empty.join("game")).unwrap();
    t.ok("set_setting", json!({ "name": "game", "value": empty }));
    t.ok("open_project", json!({ "folder": t.project() }));
    assert_eq!(fs::read(&model).unwrap(), older);
    assert_eq!([warned(t.ok("show_paint", json!({ "car": "fox" }))), warned(t.ok("check", json!({})))], [1, 1]);
    let named = design(&t);
    let black = pixels(&t.ok("paint_preview", json!({ "car": "fox", "colour": 1, "size": 512 })));
    t.ok("add_layer", text(1));
    assert_eq!(design(&t), named);
    let with_text = pixels(&t.ok("paint_preview", json!({ "car": "fox", "colour": 1, "size": 512 })));
    let light = |picture: &image::RgbaImage| share(picture, |p| p.iter().all(|v| *v > 140));
    assert!((light(&black) - light(&with_text)).abs() < 0.02, "{} {}", light(&black), light(&with_text));
    t.ok("undo", json!({}));

    t.ok("set_setting", json!({ "name": "game", "value": game }));
    t.ok("open_project", json!({ "folder": t.project() }));
    assert!(fs::read(&model).unwrap() != older, "not marked");
    assert_eq!([warned(t.ok("show_paint", json!({ "car": "fox" }))), warned(t.ok("check", json!({})))], [0, 0]);
    let side = |colour: usize| pixels(&t.ok("render_car", json!({ "car": "fox", "colour": colour, "from": "right" })));
    let before = [1, 2, 3, 4].map(side);
    t.ok("add_layer", text(1));
    t.ok("add_colour", json!({ "car": "fox", "name": "Green", "paint": "#109030" }));
    for (n, before) in before.iter().enumerate() {
        let after = side(n + 1);
        let changed = before.pixels().zip(after.pixels()).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 40)).count();
        let all = (after.width() * after.height()) as usize;
        assert!(changed < all / 50 && (n != 1 || changed > 100), "colour {n}: {changed} of {all}");
    }
    let green = share(&side(5), |p| p[1] > p[0].saturating_add(40) && p[1] > p[2].saturating_add(40));
    assert!(green > 0.05, "{green}");
    // One whose pictures are others by now is not looked at again until something of it changes.
    let shot = fs::read(&model).unwrap();
    let mut painted = carmesh::read_glb(&older).unwrap();
    let grey = {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(8, 8, |x, y| image::Rgba([90 + x as u8, 91, 92 + y as u8, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    };
    painted.glb.image_bytes.iter_mut().for_each(|picture| *picture = Some(grey.clone()));
    let other = carmesh::write_glb(&painted);
    fs::write(&model, &other).unwrap();
    let known = || fs::read_dir(dir.join("home/unknown-copies")).map_or(0, |all| all.count());
    assert_eq!(known(), 0);
    for _ in 0..2 {
        t.ok("open_project", json!({ "folder": t.project() }));
        assert!(fs::read(&model).unwrap() == other);
        assert_eq!((known(), warned(t.ok("show_paint", json!({ "car": "fox" })))), (1, 1));
    }
    // Back to what the game has, it is known again.
    fs::write(&model, &older).unwrap();
    t.ok("open_project", json!({ "folder": t.project() }));
    assert_eq!((known(), warned(t.ok("show_paint", json!({ "car": "fox" })))), (1, 0));
    fs::write(&model, shot).unwrap();
    // Once is enough.
    let marked = fs::read(&model).unwrap();
    t.ok("open_project", json!({ "folder": t.project() }));
    assert_eq!(fs::read(&model).unwrap(), marked);
}

/// Opening Paint changes nothing that the author sees; he says whether the colour shows. Layers lie on top either way, in
/// the view as in the game.
fn a_picture_on_an_own_model_covers_the_colour_or_not(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    t.ok("add_game_car", json!({ "id": "fox", "name": "Fox", "from": "integra_r_98" }));
    assert_eq!(t.code("keep_paint_picture", json!({ "car": "fox", "keep": false })), "E_VALUE");
    change_extras(&t.project().join("cars/fox/model.glb"), |extras| *extras = json!({}));
    t.ok("set", json!({ "file": "cars/fox/car.toml", "key": ["colours", 0, "colour"], "value": "#1040d0" }));
    let blue = |p: [u8; 3]| p[2] > p[0].saturating_add(50) && p[2] > p[1].saturating_add(30);
    let red = |p: [u8; 3]| p[0] > p[1].saturating_add(90) && p[0] > p[2].saturating_add(90);
    let build = || pixels(&t.ok("render_car", json!({ "car": "fox", "colour": 1, "from": "right" })));
    let view = || pixels(&t.ok("paint_preview", json!({ "car": "fox", "colour": 0, "size": 512 })));

    let before = build();
    assert!(share(&before, blue) < 0.01);
    let said = t.ok("prepare_paint", json!({ "car": "fox" }));
    assert_eq!((&said["prepared"], &said["picture"]), (&json!(false), &json!(true)));
    assert_eq!(build(), before);
    // Around the pieces of the paint its picture has the colour too.
    let around = share(&view(), blue);

    t.ok("add_layer", json!({ "car": "fox", "colour": 0, "kind": "shape", "shape": "circle", "paint": "#ff0000", "direction": [-1, 0, 0] }));
    let [covered, covered_view] = [build(), view()];
    assert!(share(&covered, red) > share(&before, red) + 0.003 && share(&covered, blue) < 0.01);
    assert!(share(&covered_view, red) > 0.002 && share(&covered_view, blue) < around + 0.01);

    t.ok("keep_paint_picture", json!({ "car": "fox", "keep": false }));
    assert_eq!(t.ok("show_paint", json!({ "car": "fox" }))["picture"], false);
    let [seen, seen_view] = [build(), view()];
    assert!(share(&seen, blue) > 0.05 && share(&seen_view, blue) > around + 0.1, "{} {} {around}", share(&seen, blue), share(&seen_view, blue));
    assert!((share(&seen, red) - share(&covered, red)).abs() < 0.003 && share(&seen_view, red) > 0.002);
    // The holes for the windows are of that picture too.
    let clear = |picture: &image::RgbaImage| picture.pixels().filter(|p| p[3] < 128).count();
    assert_eq!(clear(&seen_view), clear(&covered_view));

    t.ok("keep_paint_picture", json!({ "car": "fox", "keep": true }));
    assert_eq!(build(), covered);
}

fn a_car_whose_windows_an_older_studio_closed_is_named(dir: &Path, game: &Path) {
    let t = Temp::new(dir, game);
    t.ok("add_game_car", json!({ "id": "fox", "name": "Fox", "from": "integra_r_98" }));
    let model = t.project().join("cars/fox/model.glb");
    let mut mesh = carmesh::read_glb(&fs::read(&model).unwrap()).unwrap();
    for material in &mut mesh.materials {
        let extra = material.extra.as_mut().unwrap();
        if extra["extras"]["kind"] == "paint" {
            extra["pbrMetallicRoughness"].as_object_mut().unwrap().remove("baseColorTexture");
        }
    }
    fs::write(&model, carmesh::write_glb(&mesh)).unwrap();
    for (name, fields) in [("check", json!({})), ("show_paint", json!({ "car": "fox" }))] {
        let found = t.ok(name, fields)["problems"].clone();
        let named = |p: &Value| p["code"] == "W_PAINT_HOLES" && p["file"] == "cars/fox/model.glb";
        assert_eq!(found.as_array().unwrap().iter().filter(|p| named(p)).count(), 1, "{name}: {found}");
    }
}
