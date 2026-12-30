//! Runs without the test harness: the import starts this same program as its helper, as the
//! Studio does.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

use carread::{CarFiles, GameCar, Stance};
use serde_json::{Value, json};
use studio_import::{Helper, ImportError, Limits, Report, import, import_with_limits};
use studio_media::{
    AddMedia, EngineLoad, EngineRecording, Fit, PictureAdd, PictureOptions, SoundFormat,
    SoundOptions, add, game_pictures,
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("import-helper") => std::process::exit(studio_import::helper_main(&args[1..])),
        #[cfg(target_os = "linux")]
        Some("probe") => return probe(Path::new(&args[1])),
        _ => {}
    }
    type Test = (&'static str, fn(&Path));
    let tests: &[Test] = &[
        (
            "glb_bakes_transforms_and_instances",
            glb_bakes_transforms_and_instances,
        ),
        (
            "a_track_keeps_its_shapes_once_and_where_they_stand",
            a_track_keeps_its_shapes_once_and_where_they_stand,
        ),
        (
            "gltf_reads_only_from_beside_the_file",
            gltf_reads_only_from_beside_the_file,
        ),
        (
            "obj_in_centimetres_and_z_up_comes_out_right",
            obj_in_centimetres_and_z_up_comes_out_right,
        ),
        ("fbx_text_and_binary", fbx_text_and_binary),
        (
            "hostile_models_are_refused_with_a_sentence",
            hostile_models_are_refused_with_a_sentence,
        ),
        (
            "a_helper_over_its_limits_ends_alone",
            a_helper_over_its_limits_ends_alone,
        ),
        (
            "mesh_tools_get_what_import_wrote",
            mesh_tools_get_what_import_wrote,
        ),
        (
            "a_returned_glb_is_checked_whole",
            a_returned_glb_is_checked_whole,
        ),
        ("each_picture_keeps_its_place", each_picture_keeps_its_place),
        (
            "pictures_and_sounds_are_read_by_the_helper",
            pictures_and_sounds_are_read_by_the_helper,
        ),
        (
            "a_hostile_picture_or_sound_ends_only_the_helper",
            a_hostile_picture_or_sound_ends_only_the_helper,
        ),
        (
            "psp_cars_are_looked_into_by_the_helper",
            psp_cars_are_looked_into_by_the_helper,
        ),
        (
            "hostile_svgs_end_in_a_sentence",
            hostile_svgs_end_in_a_sentence,
        ),
        (
            "svgs_of_a_mod_are_drawn_as_the_game_takes_them",
            svgs_of_a_mod_are_drawn_as_the_game_takes_them,
        ),
        (
            "an_obj_that_names_no_materials_file_is_read",
            an_obj_that_names_no_materials_file_is_read,
        ),
        (
            "sounds_come_out_as_the_game_takes_them",
            sounds_come_out_as_the_game_takes_them,
        ),
        (
            "a_damaged_ogg_takes_little_memory",
            a_damaged_ogg_takes_little_memory,
        ),
        #[cfg(target_os = "linux")]
        (
            "the_helper_cannot_open_files_or_sockets",
            the_helper_cannot_open_files_or_sockets,
        ),
    ];
    for (name, test) in tests {
        let dir = std::env::temp_dir().join(format!("studio-import-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("model")).unwrap();
        test(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        println!("test {name} ... ok");
    }
}

/// Write `bytes` as `dir/model/name` and import it.
fn run(dir: &Path, name: &str, bytes: &[u8]) -> Result<(Report, Value, Vec<u8>), ImportError> {
    let source = dir.join("model").join(name);
    std::fs::write(&source, bytes).unwrap();
    let out = dir.join("out.glb");
    let report = import(&source, &out)?;
    let glb = std::fs::read(&out).unwrap();
    let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let root = serde_json::from_slice(&glb[20..20 + length]).unwrap();
    let bin = glb[28 + length..].to_vec();
    Ok((report, root, bin))
}

/// All points of the node `name`.
fn points(root: &Value, bin: &[u8], name: &str) -> Vec<[f32; 3]> {
    let node = root["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == name)
        .expect(name);
    let mesh = &root["meshes"][node["mesh"].as_u64().unwrap() as usize];
    let mut out = Vec::new();
    for primitive in mesh["primitives"].as_array().unwrap() {
        let accessor =
            &root["accessors"][primitive["attributes"]["POSITION"].as_u64().unwrap() as usize];
        let view = &root["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let at = view["byteOffset"].as_u64().unwrap() as usize;
        let length = view["byteLength"].as_u64().unwrap() as usize;
        out.extend(bin[at..at + length].as_chunks::<12>().0.iter().map(|p| {
            std::array::from_fn(|i| f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap()))
        }));
    }
    out
}

fn assert_close(a: [f32; 3], b: [f32; 3]) {
    assert!(
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3),
        "{a:?} is not {b:?}"
    );
}

fn has(notes: &[studio_import::Note], code: &str) -> bool {
    notes.iter().any(|n| n.code == code)
}

fn glb(mut root: Value, bin: &[u8]) -> Vec<u8> {
    root["asset"] = json!({"version": "2.0"});
    let mut bin = bin.to_vec();
    bin.resize(bin.len().next_multiple_of(4), 0);
    if !bin.is_empty() && root.get("buffers").is_none() {
        root["buffers"] = json!([{"byteLength": bin.len()}]);
    }
    let mut text = root.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = Vec::new();
    let total = 28 + text.len() + bin.len();
    for word in [0x4654_6C67, 2, total as u32, text.len() as u32, 0x4E4F_534A] {
        out.extend(u32::to_le_bytes(word));
    }
    out.extend(text);
    out.extend(u32::to_le_bytes(bin.len() as u32));
    out.extend(u32::to_le_bytes(0x004E_4942));
    out.extend(bin);
    out
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn png() -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 10, 10, 255]))
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// A triangle, 2 m wide and 4 m long, facing up.
fn triangle() -> Vec<u8> {
    floats(&[-1.0, 0.0, -2.0, -1.0, 0.0, 2.0, 1.0, 0.0, -2.0])
}

/// A model of one triangle whose parts the test fills in.
fn one_triangle() -> Value {
    json!({
        "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "body", "mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
    })
}

fn glb_bakes_transforms_and_instances(dir: &Path) {
    let picture = png();
    let mut bin = triangle();
    bin.extend(&picture);
    let mut root = one_triangle();
    // Two wheels share one mesh under a moved and doubled parent; one of them is mirrored.
    root["nodes"] = json!([
        {"name": "car", "translation": [10, 1, 0], "scale": [2, 2, 2], "children": [1, 2]},
        {"name": "wheel", "mesh": 0},
        {"name": "wheel", "mesh": 0, "translation": [3, 0, 0], "scale": [-1, 1, 1]},
    ]);
    root["bufferViews"] = json!([
        {"buffer": 0, "byteLength": 36},
        {"buffer": 0, "byteOffset": 36, "byteLength": picture.len()},
    ]);
    root["meshes"][0]["primitives"][0]["material"] = json!(0);
    root["materials"] =
        json!([{"name": "Paint", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}]);
    root["textures"] = json!([{"source": 0}]);
    root["images"] = json!([{"bufferView": 1, "mimeType": "image/png", "name": "skin"}]);
    root["animations"] = json!([{}]);
    let (report, out, bin) = run(dir, "car.glb", &glb(root, &bin)).unwrap();

    assert_eq!(report.triangles, 2);
    assert_eq!(
        report
            .parts
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["wheel", "wheel 2"]
    );
    assert_eq!(report.materials, ["Paint"]);
    assert_eq!((report.pictures.len(), report.pictures[0].width), (1, 4));
    assert!(has(&report.changes, "W_IMPORT_ANIMATION") && report.missing.is_empty());
    // Width 10 (both wheels side by side), length 8; on the ground in the middle.
    assert_close(report.size, [10.0, 0.0, 8.0]);
    let (first, second) = (points(&out, &bin, "wheel"), points(&out, &bin, "wheel 2"));
    assert_close(first[0], [-5.0, 0.0, -4.0]);
    assert_close(second[0], [5.0, 0.0, -4.0]);
    // The mirrored one still faces up: its corners were put in the other order.
    let up = |p: &[[f32; 3]]| {
        let (a, b) = (
            [p[1][0] - p[0][0], p[1][2] - p[0][2]],
            [p[2][0] - p[0][0], p[2][2] - p[0][2]],
        );
        a[1] * b[0] - a[0] * b[1]
    };
    let indices = |name: &str| {
        let node = out["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["name"] == name)
            .unwrap();
        let primitive = &out["meshes"][node["mesh"].as_u64().unwrap() as usize]["primitives"][0];
        let accessor = &out["accessors"][primitive["indices"].as_u64().unwrap() as usize];
        let view = &out["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let at = view["byteOffset"].as_u64().unwrap() as usize;
        [0, 1, 2].map(|i| {
            u32::from_le_bytes(bin[at + i * 4..at + i * 4 + 4].try_into().unwrap()) as usize
        })
    };
    for (name, p) in [("wheel", &first), ("wheel 2", &second)] {
        let corners = indices(name).map(|i| p[i]);
        assert!(up(&corners) > 0.0, "{name} faces down");
    }
}

/// A track is not turned, moved or baked: one shape however often it stands, and a mirrored one faces up still.
fn a_track_keeps_its_shapes_once_and_where_they_stand(dir: &Path) {
    let picture = png();
    let mut bin = triangle();
    bin.extend(&picture);
    let mut root = one_triangle();
    root["nodes"] = json!([
        {"name": "road", "mesh": 0, "translation": [100, 2, 0]},
        {"name": "road", "mesh": 0, "translation": [200, 0, 0]},
        {"name": "grass", "mesh": 0, "scale": [-1, 1, 1]},
    ]);
    root["scenes"] = json!([{"nodes": [0, 1, 2]}]);
    root["bufferViews"] = json!([
        {"buffer": 0, "byteLength": 36},
        {"buffer": 0, "byteOffset": 36, "byteLength": picture.len()},
    ]);
    root["meshes"][0]["primitives"][0]["material"] = json!(0);
    root["materials"] =
        json!([{"name": "Tar", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}]);
    root["textures"] = json!([{"source": 0}]);
    root["images"] = json!([{"bufferView": 1, "mimeType": "image/png"}]);
    let source = dir.join("ring.glb");
    std::fs::write(&source, glb(root, &bin)).unwrap();
    let out = dir.join("model.glb");
    let report = studio_import::import_track(&source, &out).unwrap();
    assert_eq!(report.triangles, 2, "one shape, and one mirrored");
    let model = std::fs::read(&out).unwrap();

    let (geometry, _) = studio_import::track_geometry(&model, false).unwrap();
    assert_eq!(geometry.objects, ["road", "grass"]);
    assert_eq!((geometry.meshes.len(), geometry.placed.len()), (2, 3));
    assert!(geometry.pictures.is_empty() && geometry.meshes[0].normals.is_empty());
    // Where the file placed them, in the file's metres.
    let at = |i: usize| {
        geometry.placed[i].apply(geometry.meshes[geometry.placed[i].mesh as usize].points[0])
    };
    let plain = geometry.meshes[geometry.placed[0].mesh as usize].points[0];
    assert_close(at(0), [plain[0] + 100.0, plain[1] + 2.0, plain[2]]);
    for placed in &geometry.placed {
        let mesh = &geometry.meshes[placed.mesh as usize];
        let [a, b, c] = mesh.triangles[0].map(|i| placed.apply(mesh.points[i as usize]));
        let up = (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]);
        assert!(up > 0.0, "faces down");
    }

    let (scenery, _) = studio_import::track_geometry(&model, true).unwrap();
    assert_eq!(scenery.pictures.len(), 1);
    assert_eq!(
        scenery.pictures[0].rgba.len(),
        4 * (scenery.pictures[0].width * scenery.pictures[0].height) as usize
    );
    assert_eq!(scenery.materials[0].pictures[0], Some(0));
    assert_eq!(
        scenery.meshes[0].normals.len(),
        scenery.meshes[0].points.len()
    );

    std::fs::write(dir.join("ring.obj"), "v 0 0 0").unwrap();
    let refused = studio_import::import_track(&dir.join("ring.obj"), &out).unwrap_err();
    assert_eq!(refused.code, "E_IMPORT_TYPE");
}

fn gltf_reads_only_from_beside_the_file(dir: &Path) {
    let model = dir.join("model");
    std::fs::create_dir_all(model.join("textures")).unwrap();
    std::fs::write(model.join("points.bin"), triangle()).unwrap();
    std::fs::write(model.join("textures/my paint.png"), png()).unwrap();
    std::fs::write(
        model.join("logo.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg'/>",
    )
    .unwrap();
    std::fs::write(model.join("fake.png"), "<svg/>").unwrap();
    std::fs::write(dir.join("secret.png"), png()).unwrap();
    std::fs::write(dir.join("secret.bin"), triangle()).unwrap();
    let uris = [
        "textures/my%20paint.png",
        "../secret.png",
        "%2e%2e/other.png",
        "http://example.com/a.png",
        "logo.svg",
        "fake.png",
        "link.png",
    ];
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("secret.png"), model.join("link.png")).unwrap();
    let mut root = one_triangle();
    root["asset"] = json!({"version": "2.0"});
    root["buffers"] = json!([{"uri": "points.bin", "byteLength": 36}]);
    root["meshes"][0]["primitives"] = (0..uris.len())
        .map(|i| json!({"attributes": {"POSITION": 0}, "material": i}))
        .collect();
    root["materials"] = (0..uris.len())
        .map(|i| json!({"pbrMetallicRoughness": {"baseColorTexture": {"index": i}}}))
        .collect();
    root["textures"] = (0..uris.len()).map(|i| json!({"source": i})).collect();
    root["images"] = uris.iter().map(|u| json!({"uri": u})).collect();
    let (report, out, _) = run(dir, "car.gltf", root.to_string().as_bytes()).unwrap();
    // Only the picture beside the model came through.
    assert_eq!(report.pictures.len(), 1, "{:?}", report.pictures);
    assert_eq!(out["images"].as_array().unwrap().len(), 1);
    assert_eq!(report.missing.len(), uris.len() - 1, "{:?}", report.missing);

    for uri in [
        "../secret.bin",
        "http://example.com/points.bin",
        "/etc/passwd",
    ] {
        root["buffers"] = json!([{"uri": uri, "byteLength": 36}]);
        let error = run(dir, "car.gltf", root.to_string().as_bytes()).unwrap_err();
        assert_eq!(error.code, "E_IMPORT_MISSING", "{uri}: {error}");
    }
}

fn obj_in_centimetres_and_z_up_comes_out_right(dir: &Path) {
    std::fs::write(
        dir.join("model/car.mtl"),
        "newmtl Red\nKd 1 0 0\nmap_Kd C:\\Users\\me\\paint.png\n",
    )
    .unwrap();
    std::fs::write(dir.join("model/Paint.PNG"), png()).unwrap();
    // A wedge 180 cm wide, 450 cm long (front towards -y, as in Blender), 140 cm high.
    let obj = "mtllib car.mtl\no body\nusemtl Red\n\
        v -90 -225 0\nv 90 -225 0\nv 90 225 0\nv -90 225 0\nv 0 -225 140\n\
        vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
        f 1/1 4/4 3/3 2/2\nf 1/1 2/2 5/3\nf 2 3 5\n";
    let (report, out, bin) = run(dir, "car.obj", obj.as_bytes()).unwrap();
    assert_eq!(report.triangles, 4);
    assert_close(report.size, [1.8, 1.4, 4.5]);
    assert_eq!(report.materials, ["Red"]);
    assert_eq!(report.pictures.len(), 1, "{:?}", report.missing);
    assert!(has(&report.changes, "W_IMPORT_UPRIGHT") && has(&report.changes, "W_IMPORT_UNITS"));
    // The top point is above the front.
    let top = points(&out, &bin, "body")
        .into_iter()
        .max_by(|a, b| a[1].total_cmp(&b[1]))
        .unwrap();
    assert_close(top, [0.0, 1.4, 2.25]);

    std::fs::remove_file(dir.join("model/car.mtl")).unwrap();
    let (report, ..) = run(dir, "car.obj", obj.as_bytes()).unwrap();
    assert!(
        has(&report.missing, "W_IMPORT_MATERIALS_MISSING"),
        "{:?}",
        report.missing
    );
}

/// One node of an FBX file, written either as text or binary.
struct Fbx(&'static str, Vec<P>, Vec<Fbx>);

enum P {
    I(i32),
    L(i64),
    D(f64),
    /// Name and class of an object.
    N(&'static str, &'static str),
    S(&'static str),
    Ds(Vec<f64>),
    Is(Vec<i32>),
}

impl Fbx {
    fn text(&self, out: &mut String) {
        out.push_str(self.0);
        out.push_str(": ");
        let mut array = None;
        let props: Vec<String> = self
            .1
            .iter()
            .map(|p| match p {
                P::I(v) => v.to_string(),
                P::L(v) => v.to_string(),
                P::D(v) => v.to_string(),
                P::N(name, class) => format!("\"{class}::{name}\""),
                P::S(s) => format!("\"{s}\""),
                P::Ds(v) => {
                    array = Some(v.iter().map(f64::to_string).collect::<Vec<_>>());
                    format!("*{}", v.len())
                }
                P::Is(v) => {
                    array = Some(v.iter().map(i32::to_string).collect::<Vec<_>>());
                    format!("*{}", v.len())
                }
            })
            .collect();
        out.push_str(&props.join(", "));
        if let Some(values) = array {
            out.push_str(&format!(" {{\na: {}\n}}", values.join(",")));
        } else if !self.2.is_empty() || self.1.is_empty() {
            out.push_str(" {\n");
            self.2.iter().for_each(|c| c.text(out));
            out.push('}');
        }
        out.push('\n');
    }

    fn binary(&self, out: &mut Vec<u8>) {
        let start = out.len();
        let mut props = Vec::new();
        let string = |out: &mut Vec<u8>, bytes: &[u8]| {
            out.push(b'S');
            out.extend((bytes.len() as u32).to_le_bytes());
            out.extend(bytes);
        };
        let array = |out: &mut Vec<u8>, kind: u8, count: usize, data: Vec<u8>| {
            out.push(kind);
            for word in [count, 0, data.len()] {
                out.extend((word as u32).to_le_bytes());
            }
            out.extend(data);
        };
        for p in &self.1 {
            match p {
                P::I(v) => (props.push(b'I'), props.extend(v.to_le_bytes())).1,
                P::L(v) => (props.push(b'L'), props.extend(v.to_le_bytes())).1,
                P::D(v) => (props.push(b'D'), props.extend(v.to_le_bytes())).1,
                P::N(name, class) => string(&mut props, format!("{name}\0\x01{class}").as_bytes()),
                P::S(s) => string(&mut props, s.as_bytes()),
                P::Ds(v) => array(
                    &mut props,
                    b'd',
                    v.len(),
                    v.iter().flat_map(|v| v.to_le_bytes()).collect(),
                ),
                P::Is(v) => array(
                    &mut props,
                    b'i',
                    v.len(),
                    v.iter().flat_map(|v| v.to_le_bytes()).collect(),
                ),
            }
        }
        out.extend([0; 4]);
        out.extend((self.1.len() as u32).to_le_bytes());
        out.extend((props.len() as u32).to_le_bytes());
        out.push(self.0.len() as u8);
        out.extend(self.0.bytes());
        out.extend(props);
        if !self.2.is_empty() || self.1.is_empty() {
            self.2.iter().for_each(|c| c.binary(out));
            out.extend([0; 13]);
        }
        let end = (out.len() as u32).to_le_bytes();
        out[start..start + 4].copy_from_slice(&end);
    }
}

/// A box without lid, 180 x 450 x 140 cm, in a Z-up file with a red material.
fn fbx() -> Vec<Fbx> {
    use P::{D, Ds, I, Is, L, N, S};
    let int = |name, v| {
        Fbx(
            "P",
            vec![S(name), S("int"), S("Integer"), S(""), I(v)],
            vec![],
        )
    };
    let settings = vec![
        int("UpAxis", 2),
        int("UpAxisSign", 1),
        int("FrontAxis", 1),
        int("FrontAxisSign", -1),
        int("CoordAxis", 0),
        int("CoordAxisSign", 1),
        Fbx(
            "P",
            vec![
                S("UnitScaleFactor"),
                S("double"),
                S("Number"),
                S(""),
                D(1.0),
            ],
            vec![],
        ),
    ];
    let corners = vec![
        -90.0, -225.0, 0.0, 90.0, -225.0, 0.0, 90.0, 225.0, 0.0, -90.0, 225.0, 0.0, 0.0, -225.0,
        140.0,
    ];
    let red = Fbx(
        "P",
        vec![
            S("DiffuseColor"),
            S("Color"),
            S(""),
            S("A"),
            D(1.0),
            D(0.0),
            D(0.0),
        ],
        vec![],
    );
    let connect = |a, b| Fbx("C", vec![S("OO"), L(a), L(b)], vec![]);
    vec![
        Fbx(
            "FBXHeaderExtension",
            vec![],
            vec![Fbx("FBXVersion", vec![I(7400)], vec![])],
        ),
        Fbx(
            "GlobalSettings",
            vec![],
            vec![Fbx("Properties70", vec![], settings)],
        ),
        Fbx(
            "Objects",
            vec![],
            vec![
                Fbx(
                    "Geometry",
                    vec![L(1), N("", "Geometry"), S("Mesh")],
                    vec![
                        Fbx("Vertices", vec![Ds(corners)], vec![]),
                        // The last corner of each face is written as -index-1.
                        Fbx(
                            "PolygonVertexIndex",
                            vec![Is(vec![0, 3, 2, -2, 0, 1, -5])],
                            vec![],
                        ),
                    ],
                ),
                Fbx(
                    "Model",
                    vec![L(2), N("body", "Model"), S("Mesh")],
                    vec![Fbx("Version", vec![I(232)], vec![])],
                ),
                Fbx(
                    "Material",
                    vec![L(3), N("Paint", "Material"), S("")],
                    vec![Fbx("Properties70", vec![], vec![red])],
                ),
            ],
        ),
        Fbx(
            "Connections",
            vec![],
            vec![connect(1, 2), connect(2, 0), connect(3, 2)],
        ),
    ]
}

fn fbx_binary() -> Vec<u8> {
    let mut out = b"Kaydara FBX Binary  \0\x1a\0".to_vec();
    out.extend(7400u32.to_le_bytes());
    fbx().iter().for_each(|n| n.binary(&mut out));
    out.extend([0; 13]);
    out
}

fn fbx_text() -> String {
    let mut out = "; FBX 7.4.0 project file\n".to_owned();
    fbx().iter().for_each(|n| n.text(&mut out));
    out
}

fn fbx_text_and_binary(dir: &Path) {
    for bytes in [fbx_text().into_bytes(), fbx_binary()] {
        let (report, out, bin) = run(dir, "car.fbx", &bytes).unwrap();
        assert_eq!(report.triangles, 3);
        assert_close(report.size, [1.8, 1.4, 4.5]);
        assert_eq!(report.materials, ["Paint"]);
        assert_eq!(
            out["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"],
            json!([1.0, 0.0, 0.0, 1.0])
        );
        let top = points(&out, &bin, "body")
            .into_iter()
            .max_by(|a, b| a[1].total_cmp(&b[1]))
            .unwrap();
        assert_close(top, [0.0, 1.4, 2.25]);
    }
}

fn hostile_models_are_refused_with_a_sentence(dir: &Path) {
    let refused = |name: &str, bytes: &[u8], code: &str| {
        let error = run(dir, name, bytes).expect_err(name);
        assert_eq!(error.code, code, "{name}: {error}");
        assert!(error.message.ends_with('.'));
    };
    let with = |change: &dyn Fn(&mut Value)| {
        let mut root = one_triangle();
        change(&mut root);
        glb(root, &triangle())
    };

    let billion = with(&|r| {
        r["accessors"][0] =
            json!({"componentType": 5126, "count": 1_000_000_000u64, "type": "VEC3"})
    });
    refused("billion.glb", &billion, "E_IMPORT_TOO_BIG");
    let beyond = with(&|r| r["accessors"][0]["count"] = json!(4));
    refused("beyond.glb", &beyond, "E_IMPORT_DAMAGED");
    let view = with(&|r| r["bufferViews"][0]["byteOffset"] = json!(u64::MAX));
    refused("view.glb", &view, "E_IMPORT_DAMAGED");
    let ring = with(&|r| {
        r["nodes"] = json!([{"mesh": 0}, {"children": [2]}, {"children": [1]}]);
    });
    refused("ring.glb", &ring, "E_IMPORT_DAMAGED");
    let shared = with(&|r| r["nodes"] = json!([{"children": [2]}, {"children": [2]}, {"mesh": 0}]));
    refused("shared.glb", &shared, "E_IMPORT_DAMAGED");
    let missing = with(&|r| r["meshes"][0]["primitives"][0]["material"] = json!(9));
    refused("missing.glb", &missing, "E_IMPORT_DAMAGED");
    let compressed = with(&|r| r["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]));
    refused("compressed.glb", &compressed, "E_IMPORT_COMPRESSED");
    // 6000 instances of 1000 triangles.
    let many = with(&|r| {
        r["meshes"][0]["primitives"] = (0..1000)
            .map(|_| json!({"attributes": {"POSITION": 0}}))
            .collect();
        r["nodes"] = (0..6000).map(|_| json!({"mesh": 0})).collect();
        r["scenes"][0]["nodes"] = (0..6000).collect();
    });
    refused("many.glb", &many, "E_IMPORT_TOO_BIG");

    let svg = b"<?xml version='1.0'?><svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>";
    refused("picture.glb", svg, "E_IMPORT_DAMAGED");
    refused("picture.obj", svg, "E_IMPORT_EMPTY");
    refused("picture.svg", svg, "E_IMPORT_TYPE");
    refused("cut.fbx", &fbx_binary()[..200], "E_IMPORT_DAMAGED");
    let huge = fbx_text().replace("*15 {", "*2000000000 {");
    let error = run(dir, "huge.fbx", huge.as_bytes()).map(|(r, ..)| r.triangles);
    assert!(matches!(&error, Ok(0..=3) | Err(_)), "{error:?}");
    let wild = "v 0 0 0\nv 1 0 0\nv 0 0 4\nf 1 2 999999999\nf -7 -8 -9\nf 1 2 3\n";
    match run(dir, "wild.obj", wild.as_bytes()) {
        Ok((report, ..)) => assert!(report.triangles <= 3),
        Err(e) => assert_eq!(e.code, "E_IMPORT_DAMAGED"),
    }

    // A picture that claims to be enormous is left out; the model still comes.
    let mut enormous = png();
    enormous[16..20].copy_from_slice(&100_000u32.to_be_bytes());
    enormous[20..24].copy_from_slice(&100_000u32.to_be_bytes());
    let mut bin = triangle();
    bin.extend(&enormous);
    let mut root = one_triangle();
    root["bufferViews"] = json!([{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": enormous.len()}]);
    root["meshes"][0]["primitives"][0]["material"] = json!(0);
    root["materials"] = json!([{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}]);
    root["textures"] = json!([{"source": 0}]);
    root["images"] = json!([{"bufferView": 1}]);
    let (report, ..) = run(dir, "enormous.glb", &glb(root, &bin)).unwrap();
    assert!(report.pictures.is_empty() && has(&report.missing, "W_IMPORT_PICTURE_MISSING"));
}

fn a_helper_over_its_limits_ends_alone(dir: &Path) {
    let source = dir.join("model/car.glb");
    let out: PathBuf = dir.join("out.glb");
    let mut root = one_triangle();
    root["accessors"][0] = json!({"componentType": 5126, "count": 9_000_000, "type": "VEC3"});
    std::fs::write(&source, glb(root, &triangle())).unwrap();

    let slow = Limits {
        time: Duration::ZERO,
        ..Limits::default()
    };
    let error = import_with_limits(&source, &out, slow).unwrap_err();
    assert_eq!(error.code, "E_IMPORT_TIMEOUT", "{error}");
    // 108 MB of points do not fit in 64 MB: the helper dies, we do not.
    let small = Limits {
        memory: 64 << 20,
        ..Limits::default()
    };
    let error = import_with_limits(&source, &out, small).unwrap_err();
    assert_eq!(error.code, "E_IMPORT_CRASHED", "{error}");
    assert!(!out.exists());
}

/// Run by the test below in a process of its own: lock as the helper does, then try.
#[cfg(target_os = "linux")]
fn probe(file: &Path) {
    use std::net::{TcpListener, TcpStream, UdpSocket};
    use std::os::unix::net::UnixStream;

    let confinement = studio_import::lock(1 << 30, 60);
    println!("files locked {}", confinement.files);
    println!("network locked {}", confinement.network);
    let say = |what: &str, result: std::io::Result<()>| match result {
        Ok(()) => println!("{what}: POSSIBLE"),
        Err(e) => println!("{what}: {:?}", e.kind()),
    };
    say("read the given file", std::fs::read(file).map(drop));
    say("read /etc/passwd", std::fs::read("/etc/passwd").map(drop));
    say("list /", std::fs::read_dir("/").map(drop));
    say(
        "write a file",
        std::fs::write(file.with_extension("new"), "x"),
    );
    say("tcp connect", TcpStream::connect("127.0.0.1:9").map(drop));
    say("tcp listen", TcpListener::bind("127.0.0.1:0").map(drop));
    say("udp", UdpSocket::bind("127.0.0.1:0").map(drop));
    say("unix socket", UnixStream::pair().map(drop));
    say(
        "start a program",
        std::process::Command::new("/bin/true").status().map(drop),
    );
}

#[cfg(target_os = "linux")]
fn the_helper_cannot_open_files_or_sockets(dir: &Path) {
    let file = dir.join("model/given.txt");
    std::fs::write(&file, "x").unwrap();
    let probe = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("probe")
        .arg(&file)
        .output()
        .unwrap();
    let said = String::from_utf8(probe.stdout).unwrap();
    print!("{said}");
    assert!(probe.status.success(), "{:?}", probe.status);
    assert!(said.contains("files locked true") && said.contains("network locked true"));
    assert!(!said.contains("POSSIBLE"), "{said}");
    assert_eq!(said.matches("PermissionDenied").count(), 9, "{said}");
    assert!(!file.with_extension("new").exists());
}

/// The triangle with a material and a picture, self-contained.
fn textured() -> Vec<u8> {
    let picture = png();
    let mut bin = triangle();
    bin.extend(&picture);
    let mut root = one_triangle();
    root["bufferViews"] = json!([{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": picture.len()}]);
    root["meshes"][0]["primitives"][0]["material"] = json!(0);
    root["materials"] =
        json!([{"name": "Paint", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}]);
    root["textures"] = json!([{"source": 0}]);
    root["images"] = json!([{"bufferView": 1, "mimeType": "image/png"}]);
    glb(root, &bin)
}

fn mesh_tools_get_what_import_wrote(dir: &Path) {
    run(dir, "car.glb", &textured()).unwrap();
    let written = std::fs::read(dir.join("out.glb")).unwrap();
    let model = carmesh::read_glb(&written).unwrap();
    assert_eq!(model.parts.len(), 1);
    assert_eq!(model.parts[0].name, "body");
    assert_eq!(model.materials[0].name, "Paint");
    // What the mesh tools write back passes the check for returned models.
    let (repaired, _) = carmesh::repair(&written).unwrap();
    for glb in [written, repaired] {
        let report = Helper::default().check_model(&glb).unwrap();
        assert_eq!(
            (report.triangles, report.parts[0].name.as_str()),
            (1, "body")
        );
    }
}

fn a_returned_glb_is_checked_whole(_: &Path) {
    let check = |glb: &[u8]| Helper::default().check_model(glb);
    assert_eq!(check(&textured()).unwrap().materials, ["Paint"]);
    // A PSP car has more pictures than an imported model may keep.
    let many = {
        let picture = png();
        let mut bin = triangle();
        bin.extend(&picture);
        let mut root = one_triangle();
        root["bufferViews"] = json!([{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": picture.len()}]);
        root["images"] = (0..300).map(|_| json!({"bufferView": 1})).collect();
        glb(root, &bin)
    };
    assert_eq!(check(&many).unwrap().pictures.len(), 300);
    let with = |change: &dyn Fn(&mut Value)| {
        let mut root = one_triangle();
        change(&mut root);
        glb(root, &triangle())
    };
    // Things no surface uses are checked too: the mesh tools read the whole file.
    let unused_list = with(&|r| {
        let list = json!({"bufferView": 0, "componentType": 5126, "count": 99, "type": "VEC3"});
        r["accessors"].as_array_mut().unwrap().push(list);
    });
    let unused_view = with(&|r| {
        r["bufferViews"]
            .as_array_mut()
            .unwrap()
            .push(json!({"buffer": 0, "byteLength": 999}))
    });
    let broken_picture = with(&|r| r["images"] = json!([{"bufferView": 0}]));
    let outside = with(&|r| r["images"] = json!([{"uri": "paint.png"}]));
    for (name, glb) in [
        ("list", unused_list),
        ("view", unused_view),
        ("picture", broken_picture),
        ("uri", outside),
    ] {
        let error = check(&glb).expect_err(name);
        assert_eq!(error.code, "E_IMPORT_DAMAGED", "{name}: {error}");
    }
    assert_eq!(check(b"solid").unwrap_err().code, "E_IMPORT_TYPE");
}

/// Mono 8-bit sound of `frames` samples.
fn wav(frames: u32, rate: u32) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let format = hound::SampleFormat::Int;
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 8,
        sample_format: format,
    };
    let mut writer = hound::WavWriter::new(&mut out, spec).unwrap();
    for i in 0..frames {
        writer
            .write_sample(((i as f32 * 0.06).sin() * 100.0) as i8)
            .unwrap();
    }
    writer.finalize().unwrap();
    out.into_inner()
}

fn pictures_and_sounds_are_read_by_the_helper(dir: &Path) {
    let helper = Helper::default();
    let limits = studio_media::Limits::default();
    let svg: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'>\
        <rect width='8' height='8' fill='red'/></svg>";
    let pixels = helper.decode_picture(svg, limits).unwrap();
    assert_eq!(
        (pixels.width, pixels.height, &pixels.rgba[..4]),
        (8, 8, &[255, 0, 0, 255][..])
    );
    assert_eq!(
        helper.decode_picture(b"nonsense", limits).unwrap_err().code,
        "E_PICTURE_DECODE"
    );

    let audio = helper.decode_audio(&wav(800, 8000), limits).unwrap();
    assert_eq!(
        (audio.channels, audio.sample_rate, audio.samples.len()),
        (1, 8000, 800)
    );
    // The OGG encoder is C code: it must run under the lock too.
    let options = SoundOptions {
        format: SoundFormat::Ogg,
        ..SoundOptions::default()
    };
    assert!(
        helper
            .prepare_sound(&wav(8000, 44_100), &options, limits)
            .unwrap()
            .bytes
            .starts_with(b"OggS")
    );
    let recording = EngineRecording {
        source_name: "idle.wav".into(),
        bytes: wav(8000, 16_000),
        rpm: Some(1200),
        load: EngineLoad::On,
        gear: None,
        cylinders: 4,
    };
    let set = helper.prepare_engine_set(&[recording], limits).unwrap();
    assert!(set.len() == 1 && set[0].bytes.starts_with(b"RIFF"));

    let picture = AddMedia::Picture(PictureAdd {
        name: "logo".into(),
        source_name: "logo.svg".into(),
        bytes: svg.to_vec(),
        options: PictureOptions {
            width: 16,
            height: 16,
            replacement: false,
            fit: Fit::Contain,
        },
    });
    assert_eq!(add(dir, &picture, limits, &helper).unwrap().len(), 3);

    // The list of the game's dumped pictures, with more of them than one helper is given.
    let dump = dir.join("dump");
    std::fs::create_dir_all(&dump).unwrap();
    let keys: Vec<String> = (0..70).map(|i| format!("4x4-{i:016x}")).collect();
    for key in &keys {
        std::fs::write(dump.join(format!("{key}.png")), png()).unwrap();
    }
    std::fs::write(
        dump.join("pictures.tsv"),
        keys.iter()
            .map(|key| format!("{key}\t-\n"))
            .collect::<String>(),
    )
    .unwrap();
    let pictures = game_pictures(&dump, dir, "", &helper).unwrap();
    assert_eq!(pictures.len(), 70);
    assert!(
        pictures
            .iter()
            .all(|p| p.preview_png.starts_with(b"\x89PNG"))
    );
}

fn a_hostile_picture_or_sound_ends_only_the_helper(_: &Path) {
    let limits = studio_media::Limits::default();
    // Within every limit of the reader, yet 19,000 full-size shapes take many minutes to draw.
    let shapes = "<rect width='4096' height='4096' fill='red' opacity='0.5'/>".repeat(19_000);
    let slow = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='4096' height='4096'>{shapes}</svg>"
    );
    let impatient = Helper::new(Limits {
        time: Duration::from_secs(3),
        ..Limits::default()
    });
    let start = std::time::Instant::now();
    let error = impatient
        .decode_picture(slow.as_bytes(), limits)
        .unwrap_err();
    assert_eq!(error.code, "E_IMPORT_TIMEOUT", "{error}");
    assert!(start.elapsed() < Duration::from_secs(30));

    // Ten minutes of sound unpack to far more than the helper is given here: it dies of it.
    let small = Helper::new(Limits {
        memory: 128 << 20,
        ..Limits::default()
    });
    let error = small
        .decode_audio(&wav(28_000_000, 48_000), limits)
        .unwrap_err();
    assert_eq!(error.code, "E_IMPORT_CRASHED", "{error}");

    // We are still here, and the next job works.
    assert_eq!(
        Helper::default()
            .decode_audio(&wav(100, 8000), limits)
            .unwrap()
            .samples
            .len(),
        100
    );
}

/// Which of a material's pictures survive, where, and that a lost glow picture leaves no glow.
fn each_picture_keeps_its_place(dir: &Path) {
    let picture = png();
    let mut bin = triangle();
    // Two sets of coordinates.
    bin.extend(floats(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]));
    bin.extend(floats(&[0.5, 0.5, 0.6, 0.5, 0.5, 0.6]));
    bin.extend(&picture);
    let mut root = one_triangle();
    root["accessors"] = json!([
        {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
        {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"},
        {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2"},
    ]);
    root["bufferViews"] = json!([
        {"buffer": 0, "byteLength": 36},
        {"buffer": 0, "byteOffset": 36, "byteLength": 24},
        {"buffer": 0, "byteOffset": 60, "byteLength": 24},
        {"buffer": 0, "byteOffset": 84, "byteLength": picture.len()},
    ]);
    root["images"] = json!([{"bufferView": 3}]);
    root["textures"] = json!([{"source": 0}]);
    let at = |set: u32| json!({"index": 0, "texCoord": set});
    let tiled = json!({"index": 0, "extensions": {"KHR_texture_transform": {"scale": [30, 30]}}});
    let white = json!([1, 1, 1]);
    root["materials"] = json!([
        // Glows by a picture; its baked shadows sit on the other set.
        {"name": "rim", "emissiveFactor": white, "emissiveTexture": at(0), "occlusionTexture": at(1)},
        // The glow picture is on the set that is not used.
        {"name": "trim", "emissiveFactor": white, "emissiveTexture": at(1),
            "pbrMetallicRoughness": {"baseColorTexture": at(0)}},
        // One picture, repeated 30 times: moved in the coordinates.
        {"name": "cloth", "normalTexture": tiled},
        // Two pictures moved differently: each keeps its own movement.
        {"name": "paint", "normalTexture": tiled, "pbrMetallicRoughness": {"baseColorTexture": at(0)}},
    ]);
    root["meshes"][0]["primitives"] = (0..4)
        .map(|i| json!({"attributes": {"POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_1": 2}, "material": i}))
        .collect();
    let (_, out, bin) = run(dir, "car.glb", &glb(root, &bin)).unwrap();

    let materials = out["materials"].as_array().unwrap();
    let material = |name: &str| materials.iter().find(|m| m["name"] == name).unwrap();
    assert!(
        material("rim")["emissiveTexture"].is_object()
            && material("rim")["occlusionTexture"].is_null()
    );
    assert_eq!(material("rim")["emissiveFactor"], json!([1.0, 1.0, 1.0]));
    assert!(material("trim")["emissiveTexture"].is_null());
    assert_eq!(material("trim")["emissiveFactor"], json!([0.0, 0.0, 0.0]));
    // How far u reaches from the first to the second corner.
    let width = |primitive: usize| {
        let primitive = &out["meshes"][0]["primitives"][primitive];
        let accessor =
            &out["accessors"][primitive["attributes"]["TEXCOORD_0"].as_u64().unwrap() as usize];
        let view = &out["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let at = view["byteOffset"].as_u64().unwrap() as usize;
        f32::from_le_bytes(bin[at + 8..at + 12].try_into().unwrap())
    };
    assert_eq!((width(2), width(3)), (30.0, 1.0));
    assert!(material("cloth")["normalTexture"]["extensions"].is_null());
    let paint = material("paint");
    assert_eq!(
        paint["normalTexture"]["extensions"]["KHR_texture_transform"]["scale"],
        json!([30.0, 30.0])
    );
    assert!(paint["pbrMetallicRoughness"]["baseColorTexture"]["extensions"].is_null());
    assert_eq!(out["extensionsUsed"], json!(["KHR_texture_transform"]));
}

/// With `GT_PSP_GAME=<game>` also a real car, which must come out as without the helper.
fn psp_cars_are_looked_into_by_the_helper(_: &Path) {
    let junk = || vec![0x55; 256];
    let files = CarFiles {
        car: GameCar {
            id: "x".into(),
            name: "X".into(),
            maker: "x".into(),
            colours: Vec::new(),
        },
        stance: Stance {
            wheelbase: 2.5,
            track: [1.5, 1.5],
            ride: 0.125,
        },
        body: junk(),
        wheel: junk(),
        race_body: junk(),
        race_wheel: junk(),
        info: junk(),
    };
    let error = Helper::default().convert_car(files).unwrap_err();
    assert!(error.code.starts_with("E_PSP_"), "{error}");

    let Some(game) = std::env::var_os("GT_PSP_GAME") else {
        println!("GT_PSP_GAME is not set: no real car tried");
        return;
    };
    let game = PathBuf::from(game);
    let cars = carread::list_cars(&game).unwrap();
    let step = cars.len() / 8 + 1;
    for car in cars.iter().step_by(step) {
        let files = carread::car_files(&game, &car.id).unwrap();
        let direct = carread::convert(files.clone()).unwrap();
        let helper = Helper::default();
        let done = helper.convert_car(files).unwrap();
        assert!(done == direct, "{} differs", car.id);
        assert!(helper.warning().is_none());
        // The mesh tools read these models.
        helper
            .check_model(&done.menu.glb)
            .unwrap_or_else(|e| panic!("{}: {e}", car.id));
        println!(
            "{} ({}): {} bytes, {} parts",
            car.id,
            car.name,
            done.menu.glb.len(),
            done.menu.parts.len()
        );
    }
}

fn svg(body: &str) -> Vec<u8> {
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32'>{body}</svg>")
        .into_bytes()
}

/// Files that ended the Studio, or took gigabytes, when it drew them itself.
fn hostile_svgs_end_in_a_sentence(_: &Path) {
    let nested = format!(
        "{}<rect width='9' height='9'/>{}",
        "<g>".repeat(5000),
        "</g>".repeat(5000)
    );
    let curves = "C 1e9 1e9 -1e9 -1e9 0 0 ".repeat(1800);
    let mut uses = "<g id='a0'><rect width='1' height='1'/></g>".to_owned();
    for i in 1..8 {
        let twelve = format!("<use href='#a{}'/>", i - 1).repeat(12);
        uses += &format!("<g id='a{i}'>{twelve}</g>");
    }
    let flood = "<g filter='url(#f)'><rect width='9' height='9'/></g>".repeat(3);
    let hostile = [
        svg(&nested),
        // Panics in the drawing library.
        b"<svg viewBox='0 0 1e-30 1e-30' width='32' height='32'><path d='M1 1 L30 30 Q10 20 5 5 Z' stroke='#000' \
          transform='rotate(10)'/></svg>"
            .to_vec(),
        svg("<filter id='f'><feGaussianBlur stdDeviation='1e9'/></filter><g filter='url(#f)'><rect width='9' \
             height='9'/></g>"),
        svg(&format!("<filter id='f' x='-1000' y='-1000' width='2000' height='2000'><feFlood/></filter>{flood}")),
        svg("<g style='filter: blur(1000000px)'><rect width='9' height='9'/></g>"),
        svg("<path stroke='#000' stroke-width='1' stroke-dasharray='1e-6 1e-6' d='M0 0 H 1e7'/>"),
        svg(&format!("<path fill='none' stroke='#000' stroke-dasharray='1 1' d='M0 0 {curves}'/>")),
        svg("<pattern id='p' width='1e-9' height='1e-9' patternUnits='userSpaceOnUse'><rect width='1' height='1'/>\
             </pattern><rect width='30' height='30' fill='url(#p)'/>"),
        svg(&uses),
    ];
    let good = svg("<rect width='8' height='8' fill='red'/>");
    let mut pictures = hostile.to_vec();
    pictures.push(good);
    // A time limit of its own keeps the test short.
    let helper = Helper::new(Limits {
        time: Duration::from_secs(10),
        ..Limits::default()
    });
    let limits = studio_media::Limits::default();
    for made in [
        helper.thumbnails(&pictures, 32, limits),
        helper.draw_svgs(&pictures, limits),
    ] {
        assert_eq!(made.len(), pictures.len());
        // The good one still comes.
        assert!(made.last().unwrap().is_ok(), "{:?}", made.last());
        for (i, one) in made[..5].iter().enumerate() {
            let error = one.as_ref().expect_err(&format!("svg {i}"));
            assert!(error.message.ends_with('.'), "{error}");
        }
        for one in &made[2..5] {
            assert_eq!(one.as_ref().unwrap_err().code, "E_SVG_FILTER");
        }
    }
    #[cfg(target_os = "linux")]
    assert!(
        most_memory_of_a_helper() < 1200 << 20,
        "{}",
        most_memory_of_a_helper()
    );
}

/// The most memory any helper that has ended had in use.
#[cfg(target_os = "linux")]
fn most_memory_of_a_helper() -> u64 {
    // SAFETY: the structure is plain numbers and is written by the call.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `usage` is a valid out pointer.
    unsafe { libc::getrusage(libc::RUSAGE_CHILDREN, &mut usage) };
    usage.ru_maxrss as u64 * 1024
}

fn svgs_of_a_mod_are_drawn_as_the_game_takes_them(_: &Path) {
    let drawing = svg(
        "<defs><linearGradient id='g'><stop offset='0' stop-color='#f00'/></linearGradient></defs>\
                       <rect width='32' height='32' fill='url(#g)'/>",
    );
    let helper = Helper::default();
    let made = helper.draw_svgs(&[drawing, svg("")], studio_media::Limits::default());
    let png = made[0].as_ref().unwrap();
    assert_eq!(gtcore::picture::check("logo", png), Ok(()));
    // `gtmod build` knows it as its own and may draw it anew.
    assert!(gtcore::picture::made_from_svg(png));
    assert_eq!(made[1].as_ref().unwrap_err().code, "E_PICTURE_DECODE");
}

fn an_obj_that_names_no_materials_file_is_read(dir: &Path) {
    // Not one that ends in `\`: that joins the next line to this one.
    for named in ["/", "\\\\/", "..", "./"] {
        let obj = format!("v 0 0 0\nv 1 0 0\nv 0 0 4\nmtllib {named}\nf 1 2 3\n");
        let (report, ..) =
            run(dir, "car.obj", obj.as_bytes()).unwrap_or_else(|e| panic!("{named:?}: {e}"));
        assert_eq!(report.triangles, 1, "{named:?}");
    }
}

fn sounds_come_out_as_the_game_takes_them(_: &Path) {
    let tone = |channels: u16, rate: u32| {
        let mut out = Cursor::new(Vec::new());
        let format = hound::SampleFormat::Int;
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: format,
        };
        let mut writer = hound::WavWriter::new(&mut out, spec).unwrap();
        for i in 0..rate / 5 {
            let value =
                ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 9000.0) as i16;
            (0..channels).for_each(|_| writer.write_sample(value).unwrap());
        }
        writer.finalize().unwrap();
        out.into_inner()
    };
    let helper = Helper::default();
    for (channels, rate) in [(6, 48_000), (1, 176_400), (2, 4000)] {
        for format in [SoundFormat::Wav, SoundFormat::Ogg] {
            let options = SoundOptions {
                format,
                ..SoundOptions::default()
            };
            let sound = helper
                .prepare_sound(
                    &tone(channels, rate),
                    &options,
                    studio_media::Limits::default(),
                )
                .unwrap();
            let name = if format == SoundFormat::Wav {
                "a.wav"
            } else {
                "a.ogg"
            };
            assert_eq!(
                gtcore::sound::check(name, &sound.bytes),
                Ok(()),
                "{channels} channels, {rate} Hz"
            );
            // As long as before, and still the same tone.
            let audio = helper
                .decode_audio(&sound.bytes, studio_media::Limits::default())
                .unwrap();
            assert!((audio.seconds() - 0.2).abs() < 0.02, "{}", audio.seconds());
            let left: Vec<f32> = audio
                .samples
                .iter()
                .step_by(audio.channels.into())
                .copied()
                .collect();
            let crossings = left
                .windows(2)
                .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
                .count();
            assert!(
                (150..=200).contains(&crossings),
                "{crossings} at {channels} channels, {rate} Hz"
            );
        }
    }
}

/// Its header asks the Vorbis reader for 1.9 GB.
fn a_damaged_ogg_takes_little_memory(_: &Path) {
    let damaged = include_bytes!("fixtures/damaged.ogg");
    let error = Helper::default()
        .decode_audio(damaged, studio_media::Limits::default())
        .unwrap_err();
    assert!(error.message.ends_with('.'), "{error}");
    #[cfg(target_os = "linux")]
    assert!(
        most_memory_of_a_helper() < 1200 << 20,
        "{}",
        most_memory_of_a_helper()
    );
}
