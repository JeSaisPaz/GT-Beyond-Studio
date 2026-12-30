//! Race tracks through the commands. Runs without the test harness: the model is read by this same program in its
//! locked-in mode, as the Studio does.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde_json::{Value, json};
use studio_app::Studio;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = studio_app::start(&args) {
        std::process::exit(code);
    }
    let root = std::env::temp_dir().join(format!("studio-tracks-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    a_track_from_model_to_mod(&root);
    println!("test a_track_from_model_to_mod ... ok");
    let _ = fs::remove_dir_all(&root);
}

fn ok(studio: &Studio, command: &str, fields: Value) -> Value {
    studio
        .call(command, fields)
        .unwrap_or_else(|p| panic!("{command}: {p:?}"))
}

fn wrong(studio: &Studio, command: &str, fields: Value) -> String {
    studio
        .call(command, fields)
        .err()
        .unwrap_or_else(|| panic!("{command} was taken"))[0]
        .code
        .clone()
}

/// A ring of road with a start strip, as glTF: names say what is what.
fn model(path: &Path) {
    const SEGMENTS: u32 = 96;
    let mut bin = Vec::new();
    let (mut views, mut accessors, mut meshes, mut nodes) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut add = |name: &str, points: Vec<[f32; 3]>, triangles: Vec<[u32; 3]>| {
        let mut list = |bytes: Vec<u8>,
                        component: u32,
                        count: usize,
                        kind: &str,
                        bin: &mut Vec<u8>| {
            views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()}));
            bin.extend(bytes);
            accessors.push(json!({"bufferView": views.len() - 1, "componentType": component, "count": count, "type": kind}));
            accessors.len() - 1
        };
        let position = list(
            points
                .iter()
                .flatten()
                .flat_map(|v| v.to_le_bytes())
                .collect(),
            5126,
            points.len(),
            "VEC3",
            &mut bin,
        );
        let indices = list(
            triangles
                .iter()
                .flatten()
                .flat_map(|v| v.to_le_bytes())
                .collect(),
            5125,
            3 * triangles.len(),
            "SCALAR",
            &mut bin,
        );
        nodes.push(json!({"name": name, "mesh": meshes.len()}));
        meshes.push(
            json!({"primitives": [{"attributes": {"POSITION": position}, "indices": indices}]}),
        );
    };
    let ring = |inner: f64, outer: f64| {
        let points = (0..SEGMENTS)
            .flat_map(|i| {
                let angle = std::f64::consts::TAU * f64::from(i) / f64::from(SEGMENTS);
                [inner, outer].map(|r| [(r * angle.cos()) as f32, 0.0, (r * angle.sin()) as f32])
            })
            .collect::<Vec<_>>();
        let triangles = (0..SEGMENTS)
            .flat_map(|i| {
                let (a, b) = (2 * i, 2 * ((i + 1) % SEGMENTS));
                [[a, b, a + 1], [a + 1, b, b + 1]]
            })
            .collect::<Vec<_>>();
        (points, triangles)
    };
    let (points, triangles) = ring(115.0, 125.0);
    add("asphalt", points, triangles);
    let (points, triangles) = ring(125.0, 130.0);
    add("grass", points, triangles);
    add(
        "start",
        vec![
            [110.0, 0.02, 0.0],
            [130.0, 0.02, 0.0],
            [110.0, 0.02, 2.0],
            [130.0, 0.02, 2.0],
        ],
        vec![[0, 2, 1], [1, 2, 3]],
    );
    let mut root = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": (0..nodes.len()).collect::<Vec<_>>()}],
        "nodes": nodes, "meshes": meshes, "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": bin.len()}],
    })
    .to_string()
    .into_bytes();
    root.resize(root.len().next_multiple_of(4), b' ');
    let mut glb = Vec::new();
    for word in [
        0x4654_6C67,
        2,
        (12 + 8 + root.len() + 8 + bin.len()) as u32,
        root.len() as u32,
        0x4E4F_534A,
    ] {
        glb.extend(u32::to_le_bytes(word));
    }
    glb.extend(root);
    glb.extend((bin.len() as u32).to_le_bytes());
    glb.extend(0x004E_4942u32.to_le_bytes());
    glb.extend(bin);
    fs::write(path, glb).unwrap();
}

fn kinds(checks: &Value) -> Vec<&str> {
    checks["faults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["kind"].as_str().unwrap())
        .collect()
}

/// "Test in the game": the game gets the mod, a mod of the Studio's own that starts the race, and the track's files.
fn the_test_race(studio: &Studio, root: &Path) {
    let data = root.join("data");
    fs::create_dir_all(data.join("build")).unwrap();
    fs::create_dir_all(data.join("game")).unwrap();
    fs::write(data.join("build/EBOOT.dec.BIN"), b"x").unwrap();
    let program = gtcore::launch::GameFiles::built(&data).unwrap().executable;
    fs::write(&program, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    }
    ok(
        studio,
        "set_setting",
        json!({"name": "game", "value": data}),
    );
    ok(studio, "start_game", json!({"track": "my-ring"}));
    let profile: Value = serde_json::from_slice(
        &fs::read(data.join("profiles/studio/profile.resolved.json")).unwrap(),
    )
    .unwrap();
    let ids: Vec<_> = profile["mods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["track-test", "studio-track-test"]);
    let script =
        fs::read_to_string(root.join("settings/studio-track-test/scripts/main.ts")).unwrap();
    assert!(
        script.contains("courseId: \"track-test:my-ring\""),
        "{script}"
    );
    assert_eq!(script.matches("carId:").count(), 3, "three opponents");
    // The game's own files of the track were made before the start, as by the launcher.
    assert!(data.join("tracks/track-test.my-ring.txt").is_file());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while ok(studio, "game_state", json!({}))["running"] == true {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn a_track_from_model_to_mod(root: &Path) {
    let studio = Studio::new(Some(root.join("settings")));
    let project: PathBuf = root.join("project");
    ok(
        &studio,
        "new_project",
        json!({"folder": project, "id": "track-test", "name": "Track test", "author": "t"}),
    );
    let source = root.join("ring.glb");
    model(&source);

    assert_eq!(
        wrong(&studio, "add_track", json!({"id": "Bad Id", "name": "x"})),
        "E_VALUE"
    );
    ok(
        &studio,
        "add_track",
        json!({"id": "my-ring", "name": "My Ring", "source": source}),
    );
    assert_eq!(
        wrong(
            &studio,
            "add_track",
            json!({"id": "my-ring", "name": "again"})
        ),
        "E_EXISTS"
    );
    let info = ok(&studio, "project_info", json!({}));
    assert_eq!(
        info["tracks"],
        json!([{"id": "my-ring", "name": "My Ring", "has_model": true}])
    );

    // `asphalt` is no name the Studio knows, so there is no road until the author says so.
    let checks = ok(&studio, "track_checks", json!({"track": "my-ring"}));
    assert!(
        kinds(&checks).contains(&"no_road") && checks["course"].is_null(),
        "{}",
        checks["faults"]
    );
    assert_eq!(
        wrong(&studio, "build_track", json!({"track": "my-ring"})),
        "E_TRACK"
    );
    ok(
        &studio,
        "mark_track_object",
        json!({"track": "my-ring", "object": "asphalt", "means": "road"}),
    );
    let checks = ok(&studio, "track_checks", json!({"track": "my-ring"}));
    let length = checks["course"]["length"].as_f64().expect("a course");
    assert!((length - 754.0).abs() < 25.0, "{length}");
    assert!(
        !ok(&studio, "track_view", json!({"track": "my-ring"}))["shapes"]
            .as_str()
            .unwrap()
            .is_empty()
    );

    // A held point moves the line there; another direction forgets it.
    let side = |checks: &Value| checks["course"]["line"][20].as_array().unwrap().clone();
    let free = side(&checks);
    let at = free[0].as_f64().unwrap();
    ok(
        &studio,
        "set_track_line",
        json!({"track": "my-ring", "points": [{"at": at, "side": 0.0}]}),
    );
    assert_ne!(
        side(&ok(&studio, "track_checks", json!({"track": "my-ring"}))),
        free
    );
    assert_eq!(
        wrong(
            &studio,
            "set_track_line",
            json!({"track": "my-ring", "points": [{"at": 1.0, "side": 2.0}]})
        ),
        "E_VALUE"
    );
    ok(
        &studio,
        "set_track",
        json!({"track": "my-ring", "turned": true, "reverse": true, "country": "CH"}),
    );
    let checks = ok(&studio, "track_checks", json!({"track": "my-ring"}));
    assert_eq!(checks["settings"]["fixed"], json!([]));

    ok(
        &studio,
        "set_track_times",
        json!({"track": "my-ring", "times": [{"name": "Day"}, {"name": "Night", "night": true, "lamps": true}]}),
    );
    ok(
        &studio,
        "set_track_lamps",
        json!({"track": "my-ring", "lamps": [{"at": [120.0, 8.0, 0.0]}]}),
    );
    let built = ok(&studio, "build_track", json!({"track": "my-ring"}));
    assert_eq!(built["cost"]["lamps"], 1);

    ok(&studio, "build", json!({}));
    let out = project.join("build/mod");
    let reader = gttrack::Reader::open(out.join("tracks/my-ring.gttrack")).unwrap();
    reader.check(&gttrack::Job::default()).unwrap();
    let track = reader.track();
    assert_eq!(track.times.len(), 2);
    assert_eq!(track.lines.len(), 2);
    assert!(
        !out.join("tracks/my-ring").exists(),
        "the author's model stays out of the mod"
    );
    assert!(
        fs::read_to_string(out.join("mod.toml"))
            .unwrap()
            .contains("^1.8")
    );

    // Without a picture of the author the menus get the one taken from the view.
    assert!(track.menu.is_empty());
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(64, 36, image::Rgba([1, 2, 3, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(png.get_ref());
    ok(
        &studio,
        "keep_track_picture",
        json!({"track": "my-ring", "data": data}),
    );
    ok(&studio, "build", json!({}));
    let menu = gttrack::Reader::open(out.join("tracks/my-ring.gttrack")).unwrap();
    assert_eq!(
        (menu.track().menu.len(), menu.track().menu[0].width),
        (1, 64)
    );

    the_test_race(&studio, root);

    // A track the launcher made of a disc image: its header says so.
    let marked = root.join("disc.gttrack");
    let mut bytes = b"gttrack\0".to_vec();
    bytes.resize(56, 0);
    bytes[24] = 1;
    fs::write(&marked, &bytes).unwrap();
    let put = json!({"file": "tracks/disc.gttrack", "source": marked});
    assert_eq!(wrong(&studio, "put_file", put.clone()), "E_DISC_CONTENT");
    assert!(!project.join("tracks/disc.gttrack").exists());
    assert_eq!(
        wrong(
            &studio,
            "import_track",
            json!({"track": "my-ring", "source": marked})
        ),
        "E_DISC_CONTENT"
    );
    // Put there by hand, it does not get into the finished mod either.
    fs::write(project.join("tracks/disc.gttrack"), &bytes).unwrap();
    assert!(studio.call("build", json!({})).is_err());
    fs::remove_file(project.join("tracks/disc.gttrack")).unwrap();
    bytes[24] = 0;
    fs::write(&marked, &bytes).unwrap();
    ok(&studio, "put_file", put);
    ok(&studio, "remove", json!({"file": "tracks/disc.gttrack"}));

    // Another model in place of the file: the track is read anew. And it can be taken away.
    ok(&studio, "remove_track", json!({"track": "my-ring"}));
    assert!(!project.join("tracks/my-ring/model.glb").exists());
    ok(&studio, "build", json!({}));
    assert!(!out.join("tracks/my-ring.gttrack").exists());
}
