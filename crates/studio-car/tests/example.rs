use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::json;
use studio_car::{build_car, check, propose, render_proposal};
use studio_render::{Background, Camera, FreeCamera, RenderOptions};

fn part_name(kind: gtcar::PartKind) -> &'static str {
    match kind {
        gtcar::PartKind::Body => "body",
        gtcar::PartKind::WheelFrontLeft => "wheel_fl",
        gtcar::PartKind::WheelFrontRight => "wheel_fr",
        gtcar::PartKind::WheelRearLeft => "wheel_rl",
        gtcar::PartKind::WheelRearRight => "wheel_rr",
        gtcar::PartKind::Glass => "glass",
        gtcar::PartKind::HeadLight => "head_light",
        gtcar::PartKind::TailLight => "tail_light",
        gtcar::PartKind::BrakeLight => "brake_light",
        gtcar::PartKind::ReverseLight => "reverse_light",
        gtcar::PartKind::Indicator => "indicator",
        gtcar::PartKind::NumberPlate => "plate",
        gtcar::PartKind::Interior => "interior",
        gtcar::PartKind::SteeringWheel => "steering_wheel",
        gtcar::PartKind::SpeedNeedle => "needle_speed",
        gtcar::PartKind::EngineSpeedNeedle => "needle_rpm",
    }
}

/// Turns the finished game file back into a GLB only so the renderer can look at what was built.
fn preview_glb(car: &gtcar::Car) -> Vec<u8> {
    let mut model = studio_mesh::Model::default();
    let mut used = std::collections::BTreeMap::<&str, usize>::new();
    for part in &car.parts {
        let base = part_name(part.kind);
        let count = used.entry(base).or_default();
        let name = if *count == 0 { base.to_string() } else { format!("{base}_{}", *count) };
        *count += 1;
        let mut out = studio_mesh::Part { name, ..Default::default() };
        for mesh in part.levels.first().into_iter().flatten() {
            let start = out.positions.len() as u32;
            for vertex in &mesh.vertices {
                out.positions.push([
                    vertex.position[0] + part.pivot[0],
                    vertex.position[1] + part.pivot[1],
                    vertex.position[2] + part.pivot[2],
                ]);
                out.normals.push(vertex.normal);
                out.uvs.push(vertex.uv);
            }
            for triangle in mesh.indices.chunks_exact(3) {
                out.triangles.push(studio_mesh::Triangle {
                    v: [triangle[0] + start, triangle[1] + start, triangle[2] + start],
                    material: Some(mesh.material),
                });
            }
        }
        model.parts.push(out);
    }

    let mut normal_pictures = BTreeSet::new();
    let mut surface_pictures = BTreeSet::new();
    let mut colour_pictures = BTreeSet::new();
    for material in &car.materials {
        if let Some(index) = material.normal_picture {
            normal_pictures.insert(index);
        }
        if let Some(index) = material.surface_picture {
            surface_pictures.insert(index);
        }
        if let Some(index) = material.colour_picture {
            colour_pictures.insert(index);
        }
    }
    let mut images = Vec::new();
    let mut textures = Vec::new();
    let mut image_bytes = Vec::new();
    for (index, picture) in car.pictures.iter().enumerate() {
        let rgba = decode_picture_width(picture, normal_pictures.contains(&(index as u32)));
        let image = image::RgbaImage::from_raw(picture.width, picture.height, rgba).expect("picture size");
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image).write_to(&mut bytes, image::ImageFormat::Png).expect("PNG picture");
        images.push(json!({ "mimeType": "image/png" }));
        textures.push(json!({ "source": image_bytes.len() }));
        image_bytes.push(Some(bytes.into_inner()));
    }
    model.glb.root = serde_json::Map::new();
    model.glb.root.insert("images".to_string(), serde_json::Value::Array(images));
    model.glb.root.insert("textures".to_string(), serde_json::Value::Array(textures));
    model.glb.image_bytes = image_bytes;

    for (index, source) in car.materials.iter().enumerate() {
        let paint = (source.kind == gtcar::MaterialKind::Paint).then(|| car.colours.first()).flatten();
        let base_colour = match paint {
            Some(colour) => [colour.paint[0], colour.paint[1], colour.paint[2], 1.0],
            None => source.colour,
        };
        let metallic = paint.map_or(source.metal, |colour| colour.metallic);
        let mut extra = serde_json::Map::new();
        let mut pbr = serde_json::Map::new();
        pbr.insert("baseColorFactor".to_string(), json!(base_colour));
        pbr.insert("metallicFactor".to_string(), json!(metallic));
        pbr.insert("roughnessFactor".to_string(), json!(source.roughness));
        if let Some(picture) = source.colour_picture {
            pbr.insert("baseColorTexture".to_string(), json!({ "index": picture }));
        }
        if let Some(picture) = source.surface_picture {
            pbr.insert("metallicRoughnessTexture".to_string(), json!({ "index": picture }));
        }
        extra.insert("pbrMetallicRoughness".to_string(), serde_json::Value::Object(pbr));
        if let Some(picture) = source.normal_picture {
            extra.insert("normalTexture".to_string(), json!({ "index": picture }));
        }
        if source.glow.iter().any(|value| *value > 0.0) {
            extra.insert("emissiveFactor".to_string(), json!(source.glow));
        }
        if source.two_sided {
            extra.insert("doubleSided".to_string(), json!(true));
        }
        if source.cut_out {
            extra.insert("alphaMode".to_string(), json!("MASK"));
        } else if source.kind == gtcar::MaterialKind::Glass || base_colour[3] < 1.0 {
            extra.insert("alphaMode".to_string(), json!("BLEND"));
        }
        model.materials.push(studio_mesh::Material {
            name: format!("material_{index}"),
            base_color: base_colour,
            metallic,
            roughness: source.roughness,
            emissive: source.glow,
            double_sided: source.two_sided,
            extra: Some(serde_json::Value::Object(extra)),
        });
    }
    studio_mesh::write_glb(&model)
}

fn decode_picture_width(picture: &gtcar::Picture, normal: bool) -> Vec<u8> {
    let (width, height) = (picture.width as usize, picture.height as usize);
    let blocks_wide = width.div_ceil(4);
    let block_count = blocks_wide * height.div_ceil(4);
    let mut rgba = vec![0u8; width * height * 4];
    for (block_index, block) in picture.blocks.chunks_exact(16).take(block_count).enumerate() {
        let block_x = block_index % blocks_wide * 4;
        let block_y = block_index / blocks_wide * 4;
        let mut pixels = [0u8; 16 * 4];
        if picture.format == gtcar::PictureFormat::Colour {
            bcdec_rs::bc7(block, &mut pixels, 16);
        } else {
            let mut pairs = [0u8; 16 * 2];
            bcdec_rs::bc5(block, &mut pairs, 8, false);
            for pair in 0..16 {
                let (first, second) = (pairs[pair * 2], pairs[pair * 2 + 1]);
                let pixel = if normal { [first, second, 255, 255] } else { [0, first, second, 255] };
                pixels[pair * 4..pair * 4 + 4].copy_from_slice(&pixel);
            }
        }
        for pixel in 0..16 {
            let (x, y) = (block_x + pixel % 4, block_y + pixel / 4);
            if x < width && y < height {
                rgba[(y * width + x) * 4..(y * width + x) * 4 + 4]
                    .copy_from_slice(&pixels[pixel * 4..pixel * 4 + 4]);
            }
        }
    }
    rgba
}

fn render_to(glb: &[u8], out: &Path, camera: Camera, background: Background) {
    let options = RenderOptions {
        width: 1280,
        height: 720,
        samples: 4,
        threads: 0,
        camera,
        background,
        part: None,
        wireframe: false,
        wheel_markers: false,
    };
    let picture = studio_render::render_bytes(glb, &options).expect("render preview picture");
    picture.write_png(out).expect("write preview picture");
    eprintln!("wrote {}", out.display());
}

fn problem_line(problem: &studio_car::Problem) -> String {
    let severity = problem.severity.as_deref().unwrap_or("error");
    let location = match (&problem.file, &problem.key) {
        (Some(file), Some(key)) => format!("{file} [{key}]"),
        (Some(file), None) => file.clone(),
        (None, Some(key)) => key.clone(),
        (None, None) => "car".into(),
    };
    format!("{severity} {} {location}: {}", problem.code, problem.message)
}

#[test]
#[ignore = "set GT_CAR_EXAMPLE to the CC BY car-concept.glb; optionally set GT_CAR_EXAMPLE_OUT or GT_CAR_EXAMPLE_DIR"]
fn example_car_builds_into_a_readable_gtcar() {
    let source = std::env::var("GT_CAR_EXAMPLE").expect("GT_CAR_EXAMPLE names the example GLB");
    let glb = std::fs::read(&source).expect("read example GLB");
    let mut proposal = propose(&glb).expect("propose example car");
    proposal.car.car.name = "Concept".into();
    proposal.car.car.maker = Some("honda".into());
    // The model carries three KHR_materials_variants; the car is sold in each of its paint variants.
    let colour = |name: &str, value: &str, pearl_colour: Option<&str>, pearl: f32| studio_core::car::Colour {
        name: name.into(),
        colour: value.into(),
        metallic: 1.0,
        pearl_colour: pearl_colour.map(str::to_string),
        pearl,
        design: Default::default(),
        layers: Vec::new(),
    };
    proposal.car.colours = vec![
        colour("Carmine Candy", "#d50000", None, 0.0),
        colour("Pearly Swirly", "#bcbcbc", Some("#ffffff"), 0.8),
        colour("Torched Graphite", "#6c6c6c", None, 0.0),
    ];
    let manifest = &proposal.car;
    let problems = check(manifest, &glb, None);
    assert!(!problems.iter().any(|problem| !problem.is_warning()), "example check: {problems:#?}");
    let lods: Vec<Vec<u8>> = if std::env::var("GT_CAR_EXAMPLE_LODS").is_ok() {
        studio_mesh::make_lods(&glb).expect("make LODs").to_vec()
    } else {
        Vec::new()
    };
    let built = build_car("concept", manifest, &glb, &lods, &|_| None).expect("build example car");
    let bytes = &built.files.iter().find(|(name, _)| name == "concept.gtcar").expect("main gtcar").1;
    let car = gtcar::read(bytes).expect("gtcar::read accepts the example build");
    for kind in [
        gtcar::PartKind::Body,
        gtcar::PartKind::WheelFrontLeft,
        gtcar::PartKind::WheelFrontRight,
        gtcar::PartKind::WheelRearLeft,
        gtcar::PartKind::WheelRearRight,
        gtcar::PartKind::SteeringWheel,
        gtcar::PartKind::Interior,
    ] {
        assert_eq!(car.parts.iter().filter(|part| part.kind == kind).count(), 1, "part {kind:?}");
    }
    let wheel_entries = [
        ("fl", gtcar::PartKind::WheelFrontLeft, manifest.wheels.fl.as_ref()),
        ("fr", gtcar::PartKind::WheelFrontRight, manifest.wheels.fr.as_ref()),
        ("rl", gtcar::PartKind::WheelRearLeft, manifest.wheels.rl.as_ref()),
        ("rr", gtcar::PartKind::WheelRearRight, manifest.wheels.rr.as_ref()),
    ];
    let mut wheel_report = Vec::new();
    for (slot, kind, wheel) in wheel_entries {
        let wheel = wheel.expect("proposed wheel");
        let part = car.parts.iter().find(|part| part.kind == kind).expect("built wheel");
        for (actual, expected) in part.pivot.into_iter().zip(wheel.centre) {
            assert!((actual - expected).abs() < 1e-4, "{slot} centre {:?} is not {:?}", part.pivot, wheel.centre);
        }
        let outer = part
            .levels
            .first()
            .into_iter()
            .flatten()
            .flat_map(|mesh| mesh.vertices.iter())
            .map(|vertex| (vertex.position[1].powi(2) + vertex.position[2].powi(2)).sqrt())
            .fold(0.0f32, f32::max);
        assert!(outer > 0.2, "{slot} has a real wheel: {outer}");
        wheel_report.push(format!(
            "{slot} centre {:?} radius {:.4} outer {:.4}",
            part.pivot, wheel.radius, outer
        ));
    }
    let head_lights = car.parts.iter().filter(|part| part.kind == gtcar::PartKind::HeadLight).count();
    let tail_lights = car.parts.iter().filter(|part| part.kind == gtcar::PartKind::TailLight).count();
    assert!(head_lights > 0 && tail_lights > 0, "lights marked: head {head_lights}, tail {tail_lights}");
    let glass_parts = car.parts.iter().filter(|part| part.kind == gtcar::PartKind::Glass).count();
    assert_eq!(glass_parts, 1, "glass marked");
    let glass_material = car.materials.iter().find(|material| material.kind == gtcar::MaterialKind::Glass).expect("glass material");
    assert!(glass_material.colour[3] < 0.5, "glass is see-through: {:?}", glass_material.colour);
    let mut level_triangles = Vec::new();
    for level in 0..gtcar::MAX_LEVELS {
        let count: usize = car
            .parts
            .iter()
            .filter_map(|part| part.levels.get(level))
            .flatten()
            .map(|mesh| mesh.indices.len() / 3)
            .sum();
        level_triangles.push(count);
    }
    let triangles = level_triangles[0];
    assert!(triangles > 200_000, "the whole example was built, not a placeholder: {triangles}");
    if lods.is_empty() {
        assert_eq!(level_triangles[1..], [0, 0, 0], "no simpler levels were asked for");
    } else {
        let body = car.parts.iter().find(|part| part.kind == gtcar::PartKind::Body).unwrap();
        assert_eq!(body.levels.len(), lods.len() + 1, "the body carries every simpler level");
        assert!(level_triangles[0] > level_triangles[1] && level_triangles[1] > level_triangles[2], "levels get simpler: {level_triangles:?}");
        assert!(level_triangles[1] > 0, "the simpler levels are real meshes: {level_triangles:?}");
    }
    assert_eq!(car.materials.iter().filter(|material| material.kind == gtcar::MaterialKind::Paint).count(), 1, "only the main paint takes the chosen colour");
    assert_eq!(car.materials.iter().filter(|material| material.kind == gtcar::MaterialKind::Light).count(), 3, "head, brake and signal lights keep their glow");
    assert_eq!(car.colours.len(), 3, "the model's three colour variants");
    let names: Vec<&str> = car.colours.iter().map(|colour| colour.name.as_str()).collect();
    assert_eq!(names, ["Carmine Candy", "Pearly Swirly", "Torched Graphite"]);
    assert_eq!(car.colours[0].colour_hex(), "#d50000");
    assert!((car.colours[1].pearl_strength - 0.8).abs() < 1e-5, "the pearl keeps its iridescence strength");
    assert!(car.eye.is_some(), "the driver's eye comes from the steering wheel");
    for part in &car.parts {
        for mesh in part.levels.iter().flatten() {
            assert!((mesh.material as usize) < car.materials.len());
            assert!(!mesh.indices.is_empty());
        }
    }
    for problem in built.warnings.iter() {
        eprintln!("warning: {}", problem_line(problem));
    }
    if let Ok(output) = std::env::var("GT_CAR_EXAMPLE_OUT") {
        let output = PathBuf::from(output);
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&output, bytes).unwrap();
        eprintln!("wrote {} bytes to {} with {} warnings", bytes.len(), output.display(), built.warnings.len());
    }
    if let Ok(directory) = std::env::var("GT_CAR_EXAMPLE_DIR") {
        let directory = PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("car-concept.toml"), render_proposal(&proposal).expect("render proposal")).unwrap();
        let mut report = String::new();
        for problem in problems.iter().chain(built.warnings.iter()) {
            report.push_str(&problem_line(problem));
            report.push('\n');
        }
        report.push_str(&format!(
            "parts: body 1, wheels 4, glass {glass_parts}, interior {}, steering wheel {}, needles {}, head lights {}, tail lights {}\nmaterials: paint {}, metal {}, chrome {}, glass {}, rubber {}, plastic {}, light {}\ncolours: {:?}\ntriangles: {triangles}\ntriangles per level: {level_triangles:?}\nwheels:\n  {}\neye: {:?}\n",
            car.parts.iter().filter(|part| part.kind == gtcar::PartKind::Interior).count(),
            car.parts.iter().filter(|part| part.kind == gtcar::PartKind::SteeringWheel).count(),
            car.parts.iter().filter(|part| matches!(part.kind, gtcar::PartKind::SpeedNeedle | gtcar::PartKind::EngineSpeedNeedle)).count(),
            head_lights,
            tail_lights,
            car.materials.iter().filter(|material| material.kind == gtcar::MaterialKind::Paint).count(),
            car.materials.iter().filter(|material| material.kind == gtcar::MaterialKind::Metal).count(),
            car.materials.iter().filter(|material| material.kind == gtcar::MaterialKind::Chrome).count(),
            car.materials.iter().filter(|material| material.kind == gtcar::MaterialKind::Glass).count(),
            car.materials.iter().filter(|material| material.kind == gtcar::MaterialKind::Rubber).count(),
            car.materials.iter().filter(|material| material.kind == gtcar::MaterialKind::Plastic).count(),
            car.materials.iter().filter(|material| material.kind == gtcar::MaterialKind::Light).count(),
            car.colours.iter().map(|colour| (colour.name.as_str(), colour.paint, colour.metallic)).collect::<Vec<_>>(),
            wheel_report.join("\n  "),
            car.eye,
        ));
        std::fs::write(directory.join("checks.txt"), report).unwrap();
        std::fs::write(directory.join("car-concept.gtcar"), bytes).unwrap();
        let preview = preview_glb(&car);
        std::fs::write(directory.join("preview.glb"), &preview).unwrap();
        let background = Background::Colour([0.82, 0.85, 0.9]);
        render_to(&glb, &directory.join("original-front.png"), Camera::ThreeQuarterFront, background);
        render_to(&preview, &directory.join("built-front.png"), Camera::ThreeQuarterFront, background);
        render_to(&preview, &directory.join("built-side.png"), Camera::Left, background);
        render_to(&preview, &directory.join("built-rear.png"), Camera::ThreeQuarterRear, background);
        if let Some(eye) = car.eye {
            let camera = Camera::Free(FreeCamera {
                eye: eye.position,
                target: [eye.position[0] + eye.direction[0], eye.position[1] + eye.direction[1], eye.position[2] + eye.direction[2]],
                up: [0.0, 1.0, 0.0],
                fov_y: 65.0,
                near: 0.01,
            });
            render_to(&preview, &directory.join("built-driver-eye.png"), camera, background);
        }
    }
}

#[test]
#[ignore = "set GT_CAR_OTHER (another free car GLB) and/or GT_CAR_PSP (a PSP car GLB); optionally set GT_CAR_OTHER_DIR"]
fn another_free_car_and_a_psp_car_build_into_readable_gtcars() {
    let directory = std::env::var_os("GT_CAR_OTHER_DIR").map(PathBuf::from);
    for (label, variable, id) in [("free", "GT_CAR_OTHER", "other_car"), ("psp", "GT_CAR_PSP", "psp_car")] {
        let Ok(source) = std::env::var(variable) else { continue };
        if source.is_empty() {
            continue;
        }
        let glb = std::fs::read(&source).unwrap_or_else(|error| panic!("{label}: read {source}: {error}"));
        let proposal = propose(&glb).unwrap_or_else(|problems| panic!("{label}: propose: {problems:#?}"));
        let manifest = &proposal.car;
        let problems = check(manifest, &glb, None);
        assert!(!problems.iter().any(|problem| !problem.is_warning()), "{label} check errors: {problems:#?}");
        let lods: Vec<Vec<u8>> = if std::env::var("GT_CAR_OTHER_LODS").is_ok() {
            studio_mesh::make_lods(&glb).unwrap_or_else(|error| panic!("{label}: LODs: {error:?}")).to_vec()
        } else {
            Vec::new()
        };
        let built = build_car(id, manifest, &glb, &lods, &|_| None).unwrap_or_else(|problems| panic!("{label}: build: {problems:#?}"));
        let bytes = &built.files.iter().find(|(name, _)| name == &format!("{id}.gtcar")).unwrap_or_else(|| panic!("{label}: no car file")).1;
        let car = gtcar::read(bytes).unwrap_or_else(|error| panic!("{label}: gtcar::read: {}", error.0));
        assert_eq!(car.parts.iter().filter(|part| part.kind == gtcar::PartKind::Body).count(), 1, "{label}: body");
        for kind in [
            gtcar::PartKind::WheelFrontLeft,
            gtcar::PartKind::WheelFrontRight,
            gtcar::PartKind::WheelRearLeft,
            gtcar::PartKind::WheelRearRight,
        ] {
            assert_eq!(car.parts.iter().filter(|part| part.kind == kind).count(), 1, "{label}: {kind:?}");
        }
        let triangles: usize = car.parts.iter().filter_map(|part| part.levels.first()).flatten().map(|mesh| mesh.indices.len() / 3).sum();
        assert!(triangles > 0, "{label}: has triangles");
        assert!(!car.colours.is_empty(), "{label}: has colours");
        for part in &car.parts {
            for mesh in part.levels.iter().flatten() {
                assert!((mesh.material as usize) < car.materials.len(), "{label}: material index");
                assert!(!mesh.indices.is_empty(), "{label}: mesh indices");
            }
        }
        eprintln!("{label}: {triangles} triangles, {} parts, {} materials, {} colours, {} warnings", car.parts.len(), car.materials.len(), car.colours.len(), built.warnings.len());
        if let Some(directory) = &directory {
            let directory = directory.join(label);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join(format!("{id}.toml")), render_proposal(&proposal).expect("render proposal")).unwrap();
            std::fs::write(directory.join(format!("{id}.gtcar")), bytes).unwrap();
            let mut report = String::new();
            for problem in problems.iter().chain(built.warnings.iter()) {
                report.push_str(&problem_line(problem));
                report.push('\n');
            }
            report.push_str(&format!(
                "parts: {}\nmaterials: {}\ncolours: {}\ntriangles: {triangles}\n",
                car.parts.len(),
                car.materials.len(),
                car.colours.len()
            ));
            std::fs::write(directory.join("checks.txt"), report).unwrap();
            let preview = preview_glb(&car);
            std::fs::write(directory.join("preview.glb"), &preview).unwrap();
            let background = Background::Colour([0.82, 0.85, 0.9]);
            render_to(&preview, &directory.join("front.png"), Camera::ThreeQuarterFront, background);
            render_to(&preview, &directory.join("side.png"), Camera::Left, background);
            render_to(&preview, &directory.join("rear.png"), Camera::ThreeQuarterRear, background);
        }
    }
}

trait ColourHex {
    fn colour_hex(&self) -> String;
}

impl ColourHex for gtcar::Colour {
    fn colour_hex(&self) -> String {
        let channel = |value: f32| {
            let value = value.clamp(0.0, 1.0);
            let srgb = if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 };
            (srgb * 255.0).round() as u8
        };
        format!("#{:02x}{:02x}{:02x}", channel(self.paint[0]), channel(self.paint[1]), channel(self.paint[2]))
    }
}
