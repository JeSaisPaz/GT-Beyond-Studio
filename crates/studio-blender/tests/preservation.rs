#![cfg(unix)]

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};
use studio_blender::{check_glb, find, MAX_MODEL_BYTES};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!(
            "studio-blender-preserve-{}-{tag}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const PNG: [u8; 70] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
    0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 252, 207, 192, 80,
    15, 0, 4, 133, 1, 128, 132, 169, 140, 33, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn pad4(bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    while out.len() % 4 != 0 {
        out.push(0);
    }
    out
}

fn build_glb(document: &Value, bin: &[u8]) -> Vec<u8> {
    let mut json = serde_json::to_vec(document).unwrap();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let bin = pad4(bin);
    let total = (12 + 8 + json.len() + 8 + bin.len()) as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

fn parse_glb(bytes: &[u8]) -> (Value, Vec<u8>) {
    assert_eq!(&bytes[0..4], b"glTF");
    let total = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    assert_eq!(total, bytes.len());
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json_start = 20;
    let document: Value = serde_json::from_slice(&bytes[json_start..json_start + json_len]).unwrap();
    let bin_start = json_start + json_len + 8;
    let bin_len = u32::from_le_bytes(bytes[json_start + json_len..json_start + json_len + 4].try_into().unwrap()) as usize;
    (document, bytes[bin_start..bin_start + bin_len].to_vec())
}

fn marker(kind: &str, index: usize, name: Option<&str>) -> Value {
    Value::String(serde_json::to_string(&json!({"kind": kind, "index": index, "name": name})).unwrap())
}

fn names(document: &Value, section: &str) -> HashMap<Option<String>, usize> {
    let mut counter = HashMap::new();
    for item in document[section].as_array().unwrap() {
        *counter.entry(item.get("name").and_then(Value::as_str).map(str::to_string)).or_default() += 1;
    }
    counter
}

/// A model with duplicate and long node/material names, material extensions Blender 4.2 does
/// not know (iridescence, its picture) and an emissive strength pair.
fn rich_model() -> (Value, Vec<u8>) {
    let long_node = "N".repeat(80);
    let long_material = "M".repeat(80);
    let long_utf = "é".repeat(40);
    let mut positions = Vec::new();
    for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for v in p {
            positions.extend_from_slice(&v.to_le_bytes());
        }
    }
    let image0_offset = positions.len();
    let mut bin = positions.clone();
    bin.extend_from_slice(&PNG);
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let image1_offset = bin.len();
    bin.extend_from_slice(&PNG);
    let bin = pad4(&bin);
    let _ = image0_offset;

    let document = json!({
        "asset": {"version": "2.0", "generator": "studio-blender test"},
        "scene": 0,
        "scenes": [{"nodes": [0, 1, 2, 3, 4, 5]}],
        "nodes": [
            {"name": "Wheel", "mesh": 0},
            {"name": "Wheel", "mesh": 1},
            {"name": long_node, "mesh": 2},
            {"name": format!("{long_node}A"), "mesh": 3},
            {"name": "Body", "mesh": 4},
            {"name": long_utf, "mesh": 5}
        ],
        "meshes": (0..6).map(|i| json!({
            "name": format!("Mesh{i}"),
            "primitives": [{"attributes": {"POSITION": 0}, "material": i, "mode": 4}]
        })).collect::<Vec<_>>(),
        "materials": [
            {"name": "Paint", "pbrMetallicRoughness": {
                "baseColorFactor": [0.7, 0.1, 0.1, 1.0],
                "baseColorTexture": {"index": 0}
            }},
            {"name": "Paint", "pbrMetallicRoughness": {
                "baseColorFactor": [0.2, 0.3, 0.4, 1.0]
            }},
            {"name": long_material, "pbrMetallicRoughness": {"roughnessFactor": 0.4}},
            {"name": "Pearl", "pbrMetallicRoughness": {
                "baseColorFactor": [0.5, 0.5, 0.5, 1.0], "roughnessFactor": 0.35
            }, "extensions": {
                "KHR_materials_clearcoat": {"clearcoatFactor": 0.1},
                "KHR_materials_iridescence": {
                    "iridescenceFactor": 0.8,
                    "iridescenceIor": 1.2,
                    "iridescenceThicknessMinimum": 820,
                    "iridescenceThicknessMaximum": 920,
                    "iridescenceThicknessTexture": {
                        "extensions": {"KHR_texture_transform": {"scale": [2, 2]}},
                        "index": 1
                    }
                }
            }},
            {"name": "Light", "emissiveFactor": [0.8, 0.35, 0.0], "extensions": {
                "KHR_materials_emissive_strength": {"emissiveStrength": 2}
            }},
            {"doubleSided": true, "pbrMetallicRoughness": {
                "baseColorFactor": [0.1, 0.2, 0.3, 1.0]
            }}
        ],
        "textures": [
            {"source": 0, "sampler": 0},
            {"source": 1, "sampler": 0}
        ],
        "images": [
            {"bufferView": 1, "mimeType": "image/png"},
            {"bufferView": 2, "mimeType": "image/png"}
        ],
        "samplers": [{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}],
        "accessors": [{
            "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
            "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]
        }],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 70},
            {"buffer": 0, "byteOffset": image1_offset, "byteLength": 70}
        ],
        "buffers": [{"byteLength": bin.len()}],
        "extensionsUsed": [
            "KHR_materials_clearcoat",
            "KHR_materials_emissive_strength",
            "KHR_materials_iridescence",
            "KHR_texture_transform"
        ]
    });
    (document, bin)
}

/// What Blender 4.2's export would look like without our restoration: renamed/truncated names
/// with marker extras, iridescence dropped, emissive normalised and the iridescence picture gone.
fn blender_like_export(old: &Value, old_bin: &[u8]) -> (Value, Vec<u8>) {
    let old_nodes = old["nodes"].as_array().unwrap();
    let old_materials = old["materials"].as_array().unwrap();
    let node_order = [2usize, 0, 1, 3, 4, 5];
    let node_names = [
        "N".repeat(63),
        "Wheel".to_string(),
        "Wheel.001".to_string(),
        format!("{}.001", "N".repeat(59)),
        "Body".to_string(),
        "é".repeat(30),
    ];
    let nodes: Vec<Value> = node_order
        .iter()
        .enumerate()
        .map(|(pos, &oi)| {
            json!({
                "name": node_names[pos],
                "mesh": old_nodes[oi]["mesh"],
                "extras": {"_gtstudio_origin": marker("node", oi, old_nodes[oi]["name"].as_str())}
            })
        })
        .collect();

    let material_order = [3usize, 4, 0, 1, 2, 5];
    let material_names = ["Pearl", "Light", "Paint", "Paint.001", &"M".repeat(63), "Material_5"];
    // old material index -> exported material index
    let mut material_map = vec![0usize; 6];
    for (new_index, &old_index) in material_order.iter().enumerate() {
        material_map[old_index] = new_index;
    }
    let materials: Vec<Value> = material_order
        .iter()
        .enumerate()
        .map(|(pos, &oi)| {
            let mut material = old_materials[oi].clone();
            material["name"] = Value::String(material_names[pos].to_string());
            let old_name = old_materials[oi].get("name").and_then(Value::as_str);
            material["extras"] = json!({"_gtstudio_origin": marker("material", oi, old_name)});
            if oi == 3 {
                material["extensions"].as_object_mut().unwrap().remove("KHR_materials_iridescence");
            }
            if oi == 4 {
                material["emissiveFactor"] = json!([1.0, 0.4375, 0.0]);
                material["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"] = json!(1.6);
            }
            material
        })
        .collect();

    let meshes: Vec<Value> = old["meshes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mesh| {
            let mut mesh = mesh.clone();
            for primitive in mesh["primitives"].as_array_mut().unwrap() {
                let old_mat = primitive["material"].as_u64().unwrap() as usize;
                primitive["material"] = json!(material_map[old_mat]);
            }
            mesh
        })
        .collect();

    let exported_bin = old_bin[..108].to_vec();
    let document = json!({
        "asset": {"version": "2.0", "generator": "Blender glTF Exporter"},
        "scene": 0,
        "scenes": [{"nodes": [0, 1, 2, 3, 4, 5]}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "textures": [old["textures"][0]],
        "images": [old["images"][0]],
        "samplers": old["samplers"],
        "accessors": old["accessors"],
        "bufferViews": [old["bufferViews"][0], old["bufferViews"][1]],
        "buffers": [{"byteLength": exported_bin.len()}],
        "extensionsUsed": [
            "KHR_materials_clearcoat",
            "KHR_materials_emissive_strength",
            "KHR_texture_transform"
        ],
        "extensionsRequired": ["KHR_texture_transform"]
    });
    (document, exported_bin)
}

fn assert_preserved(old: &Value, old_bin: &[u8], new: &Value, new_bin: &[u8]) {
    assert_eq!(names(old, "nodes"), names(new, "nodes"), "node names changed");
    assert_eq!(names(old, "materials"), names(new, "materials"), "material names changed");
    assert_eq!(old["materials"].as_array().unwrap().len(), new["materials"].as_array().unwrap().len());

    let find_material = |doc: &Value, name: &str| -> Value {
        doc["materials"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m.get("name").and_then(Value::as_str) == Some(name))
            .unwrap_or_else(|| panic!("material {name} missing"))
            .clone()
    };
    let old_pearl = find_material(old, "Pearl");
    let new_pearl = find_material(new, "Pearl");
    let old_ext = old_pearl["extensions"].as_object().unwrap();
    let new_ext = new_pearl["extensions"].as_object().unwrap();
    assert!(new_ext.contains_key("KHR_materials_clearcoat"));
    let old_irid = old_ext["KHR_materials_iridescence"].as_object().unwrap();
    let new_irid = new_ext
        .get("KHR_materials_iridescence")
        .and_then(Value::as_object)
        .expect("iridescence extension restored");
    for key in [
        "iridescenceFactor",
        "iridescenceIor",
        "iridescenceThicknessMinimum",
        "iridescenceThicknessMaximum",
    ] {
        assert_eq!(old_irid[key], new_irid[key], "iridescence {key}");
    }
    let old_tex_info = &old_irid["iridescenceThicknessTexture"];
    let new_tex_info = &new_irid["iridescenceThicknessTexture"];
    assert_eq!(
        old_tex_info["extensions"], new_tex_info["extensions"],
        "texture transform of the restored iridescence picture"
    );
    let old_tex_index = old_tex_info["index"].as_u64().unwrap() as usize;
    let old_source = old["textures"][old_tex_index]["source"].as_u64().unwrap() as usize;
    let old_view = &old["bufferViews"][old["images"][old_source]["bufferView"].as_u64().unwrap() as usize];
    let old_offset = old_view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let old_len = old_view["byteLength"].as_u64().unwrap() as usize;
    let old_pixels = &old_bin[old_offset..old_offset + old_len];
    let new_tex_index = new_tex_info["index"].as_u64().unwrap() as usize;
    let new_source = new["textures"][new_tex_index]["source"].as_u64().unwrap() as usize;
    let new_view = &new["bufferViews"][new["images"][new_source]["bufferView"].as_u64().unwrap() as usize];
    let new_offset = new_view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let new_len = new_view["byteLength"].as_u64().unwrap() as usize;
    assert_eq!(old_pixels, &new_bin[new_offset..new_offset + new_len], "iridescence picture bytes");

    let old_light = find_material(old, "Light");
    let new_light = find_material(new, "Light");
    assert_eq!(old_light["emissiveFactor"], new_light["emissiveFactor"]);
    assert_eq!(
        old_light["extensions"]["KHR_materials_emissive_strength"],
        new_light["extensions"]["KHR_materials_emissive_strength"]
    );

    for extension in old["extensionsUsed"].as_array().unwrap() {
        let name = extension.as_str().unwrap();
        assert!(
            new["extensionsUsed"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e.as_str() == Some(name)),
            "extensionsUsed has {name}"
        );
    }
    assert_eq!(
        old.get("extensionsRequired"),
        new.get("extensionsRequired"),
        "extensionsRequired kept as the original"
    );
    for section in ["nodes", "materials"] {
        for item in new[section].as_array().unwrap() {
            if let Some(extras) = item.get("extras").and_then(Value::as_object) {
                assert!(!extras.contains_key("_gtstudio_origin"), "marker left in {section}");
            }
        }
    }
}

#[test]
fn script_restores_names_and_material_data_from_the_old_model() {
    let temp = TempDir::new("script");
    let (old_json, old_bin) = rich_model();
    let old_path = temp.join("model.orig.glb");
    fs::write(&old_path, build_glb(&old_json, &old_bin)).unwrap();
    let old_raw = fs::read(&old_path).unwrap();
    let (_, old_bin) = parse_glb(&old_raw);

    let (exported_json, exported_bin) = blender_like_export(&old_json, &old_bin);
    let exported_path = temp.join("blender-export.glb");
    fs::write(&exported_path, build_glb(&exported_json, &exported_bin)).unwrap();
    let out_path = temp.join("patched.glb");

    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/gt_studio_blender.py");
    let harness = r#"
import sys, types, importlib.util
sys.dont_write_bytecode = True
script, old_path, exported_path, out_path = sys.argv[1:5]
bpy = types.ModuleType("bpy")
class Dummy: pass
bpy.types = types.SimpleNamespace(
    Operator=Dummy, Panel=Dummy,
    TOPBAR_MT_file=types.SimpleNamespace(append=lambda f: None),
)
bpy.utils = types.SimpleNamespace(register_class=lambda c: None)
sys.modules["bpy"] = bpy
spec = importlib.util.spec_from_file_location("gt_studio_blender", script)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
old = mod.read_glb(old_path)
marker = mod.choose_marker(old["json"])
doc, bin_start, bin_len = mod.read_glb_chunks(exported_path)
ctx = mod.restore_export(doc, old, marker, bin_len)
mod.rebuild_glb(old_path, exported_path, bin_start, bin_len, doc, ctx, out_path)
"#;
    let output = Command::new("python3")
        .arg("-c")
        .arg(harness)
        .arg(&script)
        .arg(&old_path)
        .arg(&exported_path)
        .arg(&out_path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "python harness failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    check_glb(&out_path).unwrap();
    let (new_json, new_bin) = parse_glb(&fs::read(&out_path).unwrap());
    assert_preserved(&old_json, &old_bin, &new_json, &new_bin);
}

#[test]
fn blender_roundtrip_keeps_names_and_materials() {
    let user = std::env::var_os("STUDIO_BLENDER").map(PathBuf::from);
    let found = find(user.as_deref());
    let Some(blender) = found.into_iter().next() else {
        if user.is_some() {
            panic!("STUDIO_BLENDER is set but no Blender 4.2 or newer was found there");
        }
        eprintln!("Blender not found (set STUDIO_BLENDER); skipping real roundtrip test");
        return;
    };
    let temp = TempDir::new("real");
    let (old_json, old_bin) = rich_model();
    let model = temp.join("model.glb");
    let original = build_glb(&old_json, &old_bin);
    fs::write(&model, &original).unwrap();
    let (_, old_bin) = parse_glb(&original);

    let script = studio_blender::script_file().unwrap();
    let output = Command::new(&blender.path)
        .arg("--background")
        .arg("--python")
        .arg(&script)
        .arg("--python-expr")
        .arg("import bpy; print('SEND_RESULT', bpy.ops.gtstudio.send_back())")
        .arg("--")
        .arg(&model)
        .output()
        .unwrap();
    let _ = fs::remove_file(&script);
    assert!(
        output.status.success(),
        "Blender failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let returned = fs::read(&model).unwrap();
    assert_ne!(returned, original, "Blender did not replace the model: {}", String::from_utf8_lossy(&output.stdout));
    check_glb(&model).unwrap();
    let (new_json, new_bin) = parse_glb(&returned);
    assert_preserved(&old_json, &old_bin, &new_json, &new_bin);
}

#[test]
fn model_size_limit_is_checked_before_reading() {
    let temp = TempDir::new("too-big");
    let model = temp.join("model.glb");
    let (document, bin) = rich_model();
    let base = build_glb(&document, &bin);
    let json_len = u32::from_le_bytes(base[12..16].try_into().unwrap()) as u64;
    let prefix_len = 12 + 8 + json_len;
    let bin_len = MAX_MODEL_BYTES; // 512 MiB, still a u32 and a multiple of 4
    let total = prefix_len + 8 + bin_len;
    let mut file = fs::File::create(&model).unwrap();
    {
        use std::io::{Seek, SeekFrom, Write};
        file.write_all(b"glTF").unwrap();
        file.write_all(&2u32.to_le_bytes()).unwrap();
        file.write_all(&(total as u32).to_le_bytes()).unwrap();
        file.write_all(&(json_len as u32).to_le_bytes()).unwrap();
        file.write_all(b"JSON").unwrap();
        file.write_all(&base[20..20 + json_len as usize]).unwrap();
        file.write_all(&(bin_len as u32).to_le_bytes()).unwrap();
        file.write_all(b"BIN\0").unwrap();
        file.seek(SeekFrom::Start(total - 1)).unwrap();
        file.write_all(&[0u8]).unwrap();
    }
    assert_eq!(fs::metadata(&model).unwrap().len(), total);

    // This is a structurally complete GLB by header and chunk lengths, but over the limit.
    let problem = check_glb(&model).unwrap_err();
    assert_eq!(problem.code, "E_GLB_TOO_BIG");
    let problem = studio_blender::Watch::new(&model).unwrap_err();
    assert_eq!(problem.code, "E_GLB_TOO_BIG");
    let files: Vec<PathBuf> = fs::read_dir(&temp.0).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(files, vec![model.clone()], "no backup made for a refused model");
    let blender = studio_blender::Blender {
        path: temp.join("missing-blender"),
        version: studio_blender::Version { major: 4, minor: 5, patch: 0 },
    };
    let problem = studio_blender::open(&blender, &model).err().unwrap();
    assert_eq!(problem.code, "E_GLB_TOO_BIG");
}
