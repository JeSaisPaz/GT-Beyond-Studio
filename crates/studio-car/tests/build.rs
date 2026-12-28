mod common;

use studio_car::build_car;

fn file<'a>(built: &'a studio_car::Built, name: &str) -> &'a [u8] {
    &built.files.iter().find(|(path, _)| path == name).unwrap_or_else(|| panic!("missing {name}: {:?}", built.files.iter().map(|f| &f.0).collect::<Vec<_>>())).1
}

#[test]
fn builds_a_small_car_that_gtcar_read_accepts() {
    let built = build_car("test_car", &common::manifest(), &common::small_car(), &[], &|_| None).expect("build car");
    assert!(built.warnings.is_empty(), "warnings: {:?}", built.warnings);
    let car = gtcar::read(file(&built, "test_car.gtcar")).expect("gtcar::read accepts the build");
    for kind in [
        gtcar::PartKind::Body,
        gtcar::PartKind::WheelFrontLeft,
        gtcar::PartKind::WheelFrontRight,
        gtcar::PartKind::WheelRearLeft,
        gtcar::PartKind::WheelRearRight,
        gtcar::PartKind::Glass,
        gtcar::PartKind::HeadLight,
        gtcar::PartKind::SteeringWheel,
        gtcar::PartKind::SpeedNeedle,
    ] {
        assert_eq!(car.parts.iter().filter(|part| part.kind == kind).count(), 1, "part {kind:?}");
    }
    let fl = car.parts.iter().find(|part| part.kind == gtcar::PartKind::WheelFrontLeft).unwrap();
    assert_eq!(fl.pivot, [0.8, 0.32, 1.3]);
    let steering = car.parts.iter().find(|part| part.kind == gtcar::PartKind::SteeringWheel).unwrap();
    let turn = steering.turn.expect("steering turn");
    assert_eq!(turn.axis, [0.0, 0.0, -1.0]);
    assert_eq!(turn.values, [-1.0, 1.0]);
    assert!((turn.angles[0] + 450f32.to_radians()).abs() < 1e-5);
    assert_eq!(car.materials.len(), 5);
    assert_eq!(car.materials[common::PAINT as usize].kind, gtcar::MaterialKind::Paint);
    assert_eq!(car.materials[common::GLASS as usize].kind, gtcar::MaterialKind::Glass);
    assert_eq!(car.materials[common::RUBBER as usize].kind, gtcar::MaterialKind::Rubber);
    assert_eq!(car.materials[common::LIGHT as usize].kind, gtcar::MaterialKind::Light);
    assert_eq!(car.materials[common::PLASTIC as usize].kind, gtcar::MaterialKind::Plastic);
    assert_eq!(car.colours.len(), 1);
    assert_eq!(car.colours[0].name, "Red");
    assert!(!car.colours[0].design);
    for part in &car.parts {
        for level in &part.levels {
            for mesh in level {
                assert!(!mesh.indices.is_empty());
                assert!((mesh.material as usize) < car.materials.len());
                assert!(mesh.vertices.iter().all(|v| v.position.iter().all(|x| x.is_finite())));
            }
        }
    }
}

#[test]
fn builds_exterior_lods_external_pictures_and_paint_sidecars() {
    let mut manifest = common::manifest();
    manifest.colours[0].design.insert("Paint".into(), "stripe.png".into());
    manifest.materials.get_mut("Paint").unwrap().picture = Some("override.png".into());
    let mut lod = common::model();
    for part in &mut lod.parts {
        part.triangles = part.triangles.iter().step_by(2).copied().collect();
    }
    let picture = |name: &str| (name == "stripe.png" || name == "override.png").then(common::png);
    let built = build_car("test_car", &manifest, &common::small_car(), &[studio_mesh::write_glb(&lod)], &picture).expect("build with LOD and pictures");
    let car = gtcar::read(file(&built, "test_car.gtcar")).expect("read main car");
    let body = car.parts.iter().find(|part| part.kind == gtcar::PartKind::Body).unwrap();
    assert_eq!(body.levels.len(), 2);
    let steering = car.parts.iter().find(|part| part.kind == gtcar::PartKind::SteeringWheel).unwrap();
    assert_eq!(steering.levels.len(), 1, "interior has one level");
    assert!(car.colours[0].design);
    assert!(car.materials[common::PAINT as usize].colour_picture.is_some());
    let design = gtcar::read_design(file(&built, "test_car.0.gtpaint")).expect("read paint design");
    assert_eq!(design.pictures.len(), 1);
    assert_eq!(design.pictures[0].0, common::PAINT);
    assert_eq!(design.pictures[0].1.format, gtcar::PictureFormat::Colour);
}

#[test]
fn turns_a_steered_wheel_back_about_its_pivot() {
    let pivot = [0.8f32, 0.32, 1.3];
    let mut model = common::model();
    let wheel = model.parts.iter_mut().find(|part| part.name == "wheel_fl").unwrap();
    let (sin, cos) = 30.0f32.to_radians().sin_cos();
    for position in &mut wheel.positions {
        let x = position[0] - pivot[0];
        let z = position[2] - pivot[2];
        position[0] = pivot[0] + x * cos - z * sin;
        position[2] = pivot[2] + x * sin + z * cos;
    }
    let glb = studio_mesh::write_glb(&model);
    let built = build_car("test_car", &common::manifest(), &glb, &[], &|_| None).expect("build steered wheel");
    assert!(
        built.warnings.iter().any(|problem| problem.code == "W_CAR_WHEEL_TURN"),
        "steered wheel warning: {:?}",
        built.warnings
    );
    let car = gtcar::read(file(&built, "test_car.gtcar")).expect("read car");
    let part = car.parts.iter().find(|part| part.kind == gtcar::PartKind::WheelFrontLeft).unwrap();
    let vertices: Vec<_> = part.levels[0].iter().flat_map(|mesh| &mesh.vertices).collect();
    let widest = |axis: usize| vertices.iter().map(|vertex| vertex.position[axis].abs()).fold(0.0f32, f32::max);
    assert!((widest(0) - 0.1).abs() < 1e-3, "the wheel's axle lies on X: x extent {}", widest(0));
    assert!((widest(2) - 0.32).abs() < 1e-3, "the wheel stands straight: z extent {}", widest(2));
}

#[test]
fn packs_a_paint_design_baked_by_studio_paint() {
    let mut manifest = common::manifest();
    manifest.colours[0].design.insert("Paint".into(), "design.png".into());
    let glb = common::textured_car();
    let design = studio_paint::PaintDesign {
        layers: vec![
            studio_paint::Layer::base("#1144cc"),
            studio_paint::Layer::stripes("#ffffff", [0.0, 0.9, 0.0], [0.0, 1.0, 0.0], [0.9, 0.5], 2),
        ],
        metallic: 0.4,
        pearl: 0.0,
    };
    let baked = studio_paint::bake_preview(&glb, &design, std::path::Path::new(".")).expect("bake paint design");
    let built = build_car("test_car", &manifest, &glb, &[], &|name| {
        (name == "design.png").then(|| baked.png.clone())
    })
    .expect("build with a baked paint design");
    let car = gtcar::read(file(&built, "test_car.gtcar")).expect("read main car");
    assert!(car.colours[0].design);
    let sidecar = gtcar::read_design(file(&built, "test_car.0.gtpaint")).expect("read baked paint design");
    assert_eq!(sidecar.pictures.len(), 1);
    assert_eq!(sidecar.pictures[0].0, common::PAINT);
    assert_eq!(
        (sidecar.pictures[0].1.width, sidecar.pictures[0].1.height),
        (studio_paint::PREVIEW_TEXTURE_SIZE, studio_paint::PREVIEW_TEXTURE_SIZE)
    );
}

#[test]
fn builds_embedded_colour_normal_and_surface_pictures() {
    let built = build_car("test_car", &common::manifest(), &common::textured_car(), &[], &|_| None).expect("build textured car");
    let car = gtcar::read(file(&built, "test_car.gtcar")).expect("read textured car");
    let paint = &car.materials[common::PAINT as usize];
    for (index, format) in [
        (paint.colour_picture, gtcar::PictureFormat::Colour),
        (paint.normal_picture, gtcar::PictureFormat::Pair),
        (paint.surface_picture, gtcar::PictureFormat::Pair),
    ] {
        let index = index.expect("material picture");
        assert_eq!(car.pictures[index as usize].format, format);
    }
}

#[test]
fn bakes_uv_transforms_material_extensions_and_driver_eye() {
    let mut manifest = common::manifest();
    manifest.materials.get_mut("Light").unwrap().glow = None;
    let built = build_car("test_car", &manifest, &common::textured_car(), &[], &|_| None).expect("build transformed car");
    let car = gtcar::read(file(&built, "test_car.gtcar")).expect("read transformed car");
    let body = car.parts.iter().find(|part| part.kind == gtcar::PartKind::Body).unwrap();
    let paint = body.levels[0].iter().find(|mesh| mesh.material == common::PAINT).unwrap();
    let uv = paint.vertices[0].uv;
    assert!((uv[0] + 0.4).abs() < 1e-5 && (uv[1] + 2.8).abs() < 1e-5, "transformed uv: {uv:?}");
    assert_eq!(car.materials[common::GLASS as usize].colour[3], 0.0, "full transmission is transparent");
    let glow = car.materials[common::LIGHT as usize].glow;
    assert!((glow[0] - 3.0).abs() < 1e-5 && (glow[1] - 2.7).abs() < 1e-5 && (glow[2] - 2.1).abs() < 1e-5, "emissive strength: {glow:?}");
    let eye = car.eye.expect("driver eye");
    for (actual, expected) in eye.position.into_iter().zip([0.35, 1.05, -0.15]) {
        assert!((actual - expected).abs() < 1e-5, "eye position: {:?}", eye.position);
    }
    assert_eq!(eye.direction, [0.0, 0.0, 1.0]);
}

#[test]
fn rejects_missing_lod_nodes_and_picture_files() {
    let mut lod = common::model();
    lod.parts.retain(|part| part.name != "wheel_fl");
    let errors = build_car("test_car", &common::manifest(), &common::small_car(), &[studio_mesh::write_glb(&lod)], &|_| None)
        .expect_err("missing LOD node");
    assert!(errors.iter().any(|p| p.code == "E_CAR_LOD"), "LOD errors: {errors:?}");

    let mut manifest = common::manifest();
    manifest.colours[0].design.insert("Paint".into(), "missing.png".into());
    let errors = build_car("test_car", &manifest, &common::small_car(), &[], &|_| None).expect_err("missing picture");
    assert!(errors.iter().any(|p| p.code == "E_CAR_PICTURE"), "picture errors: {errors:?}");
}
