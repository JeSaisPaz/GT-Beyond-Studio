//! FBX (binary and text) and OBJ with its MTL, read by ufbx (MIT, built from source). ufbx is
//! given the bytes of the model and of the MTL; it opens no file.

use std::collections::HashMap;

use glam::{DMat4, DVec3, DVec4};

use crate::gltf::{cofactor, generic};
use crate::scene::{Files, Material, Prim, REPEAT, Scene, smooth_normals};
use crate::{ImportError, safe_name};

const CLAMP: u32 = 33071;

pub(crate) fn read(
    name: &str,
    main: Vec<u8>,
    obj: bool,
    files: &mut dyn Files,
    scene: &mut Scene,
) -> Result<(), ImportError> {
    let memory = ufbx::AllocatorOpts {
        memory_limit: 1 << 30,
        ..Default::default()
    };
    let memory_again = ufbx::AllocatorOpts {
        memory_limit: 1 << 30,
        ..Default::default()
    };
    // The MTL of an OBJ is looked up here and handed over, so ufbx opens nothing: on some
    // names (`mtllib /`) its own lookup crashes.
    let wanted = obj.then(|| materials_file(&main)).flatten();
    let mtl = wanted.as_deref().and_then(|name| files.get(name).ok());
    let without_materials = wanted.is_some() && mtl.is_none();
    let mut options = ufbx::LoadOpts {
        file_format: if obj {
            ufbx::FileFormat::Obj
        } else {
            ufbx::FileFormat::Fbx
        },
        no_format_from_content: true,
        no_format_from_extension: true,
        filename: name.into(),
        // An FBX's outside files are caches, not needed.
        load_external_files: false,
        obj_mtl_data: mtl
            .as_deref()
            .map_or(ufbx::BlobOpt::Unset, ufbx::BlobOpt::Ref),
        ignore_missing_external_files: true,
        ignore_animation: true,
        evaluate_skinning: true,
        generate_missing_normals: true,
        node_depth_limit: 256,
        temp_allocator: memory,
        result_allocator: memory_again,
        obj_split_groups: true,
        ..Default::default()
    };
    // OBJ says nothing about units and axes; `Scene::finish` guesses them.
    if !obj {
        options.target_axes = ufbx::CoordinateAxes::right_handed_y_up();
        options.target_unit_meters = 1.0;
    }
    let loaded = ufbx::load_memory(&main, options).map_err(|e| match e.type_ {
        ufbx::ErrorType::MemoryLimit
        | ufbx::ErrorType::AllocationLimit
        | ufbx::ErrorType::NodeDepthLimit => ImportError::too_big(),
        _ => ImportError::damaged("its content cannot be read"),
    })?;
    drop(main);
    if without_materials {
        scene.miss(
            "W_IMPORT_MATERIALS_MISSING",
            "The materials file (MTL) is not beside the model.",
        );
    }
    if !loaded.anim_stacks.is_empty() && !loaded.anim_curves.is_empty() {
        scene.change("W_IMPORT_ANIMATION", "Animations were left out.");
    }
    if !loaded.skin_deformers.is_empty() {
        scene.change(
            "W_IMPORT_SKELETON",
            "The skeleton was left out; the model keeps its resting shape.",
        );
    }
    if !loaded.blend_deformers.is_empty() {
        scene.change(
            "W_IMPORT_SHAPES",
            "Shape keys (morph targets) were left out.",
        );
    }

    let mut materials: HashMap<u32, (usize, Option<ufbx::Matrix>)> = HashMap::new();
    for node in &loaded.nodes {
        let Some(mesh) = &node.mesh else { continue };
        if mesh.num_triangles > scene.room() {
            return Err(ImportError::too_big());
        }
        let place = if mesh.skinned_is_local {
            matrix(&node.geometry_to_world)
        } else {
            DMat4::IDENTITY
        };
        let turn = cofactor(place);
        let mirrored = place.determinant() < 0.0;
        let positions = &mesh.skinned_position;
        let normals = &mesh.skinned_normal;
        let uvs = &mesh.vertex_uv;
        let colors = &mesh.vertex_color;

        // One surface for each material of this part.
        let mut surfaces: Vec<(u32, Prim, HashMap<[u32; 3], u32>)> = Vec::new();
        let mut triangles = Vec::new();
        for (f, &face) in mesh.faces.iter().enumerate() {
            if face.num_indices < 3 {
                scene.change(
                    "W_IMPORT_LINES",
                    "Points and lines were left out; only surfaces are used.",
                );
                continue;
            }
            let slot = mesh.face_material.get(f).copied().unwrap_or(0);
            let surface = match surfaces.iter().position(|s| s.0 == slot) {
                Some(found) => found,
                None => {
                    let list = if node.materials.is_empty() {
                        &mesh.materials
                    } else {
                        &node.materials
                    };
                    let material = list.get(slot as usize).map(|m| {
                        materials
                            .entry(m.element.element_id)
                            .or_insert_with(|| material(m, files, scene))
                            .0
                    });
                    surfaces.push((
                        slot,
                        Prim {
                            material,
                            ..Prim::default()
                        },
                        HashMap::new(),
                    ));
                    surfaces.len() - 1
                }
            };
            let uv_change = {
                let list = if node.materials.is_empty() {
                    &mesh.materials
                } else {
                    &node.materials
                };
                list.get(slot as usize)
                    .and_then(|m| materials.get(&m.element.element_id))
                    .and_then(|m| m.1)
            };
            let (_, prim, known) = &mut surfaces[surface];
            triangles.resize((face.num_indices as usize - 2) * 3, 0);
            let count = ufbx::triangulate_face(&mut triangles, mesh, face) as usize;
            for triangle in triangles[..count * 3].as_chunks::<3>().0 {
                let mut out = [0u32; 3];
                for (out, &corner) in out.iter_mut().zip(triangle) {
                    let corner = corner as usize;
                    let at = |indices: &[u32]| indices.get(corner).copied().unwrap_or(u32::MAX);
                    let key = [
                        at(&positions.indices),
                        at(&normals.indices),
                        at(&uvs.indices),
                    ];
                    let next = prim.positions.len() as u32;
                    *out = *known.entry(key).or_insert(next);
                    if *out != next {
                        continue;
                    }
                    let point = positions
                        .values
                        .get(key[0] as usize)
                        .copied()
                        .unwrap_or_default();
                    let point = place.transform_point3(DVec3::new(point.x, point.y, point.z));
                    prim.positions.push(point.as_vec3().to_array());
                    if normals.exists {
                        let n = normals
                            .values
                            .get(key[1] as usize)
                            .copied()
                            .unwrap_or_default();
                        let n = (turn * DVec3::new(n.x, n.y, n.z)).normalize_or_zero();
                        prim.normals.push(n.as_vec3().to_array());
                    }
                    if uvs.exists {
                        let mut uv = uvs.values.get(key[2] as usize).copied().unwrap_or_default();
                        if let Some(m) = &uv_change {
                            let moved = matrix(m).transform_point3(DVec3::new(uv.x, uv.y, 0.0));
                            (uv.x, uv.y) = (moved.x, moved.y);
                        }
                        // FBX and OBJ count v from the bottom, glTF from the top.
                        prim.uvs.push([uv.x as f32, 1.0 - uv.y as f32]);
                    }
                    if colors.exists {
                        let c = at(&colors.indices) as usize;
                        if colors
                            .values
                            .get(c)
                            .is_some_and(|c| c.x.min(c.y).min(c.z) < 0.99)
                        {
                            scene.change(
                                "W_IMPORT_VERTEX_COLOURS",
                                "Colours painted onto the points were left out; only materials and pictures count.",
                            );
                        }
                    }
                }
                if mirrored {
                    out.swap(1, 2);
                }
                prim.indices.extend(out);
            }
        }

        let mut name = node.element.name.to_string();
        if name.is_empty() {
            name = mesh.element.name.to_string();
        }
        let mut up = node.parent.as_ref();
        while generic(&name) {
            let Some(parent) = up else { break };
            if !generic(&parent.element.name) {
                name = parent.element.name.to_string();
            }
            up = parent.parent.as_ref();
        }
        let prims = surfaces
            .into_iter()
            .map(|(_, mut prim, _)| {
                if !normals.exists {
                    prim.normals = smooth_normals(&prim.positions, &prim.indices);
                }
                prim
            })
            .filter(|p| !p.indices.is_empty())
            .collect();
        scene.add(name, prims)?;
    }
    Ok(())
}

/// The file of the last `mtllib` line of an OBJ.
fn materials_file(obj: &[u8]) -> Option<String> {
    let mut lines = obj
        .split(|&b| b == b'\n')
        .filter_map(|line| line.trim_ascii().strip_prefix(b"mtllib"));
    let name = lines.rfind(|rest| rest.first().is_some_and(u8::is_ascii_whitespace))?;
    let name = String::from_utf8_lossy(name.trim_ascii()).replace('\\', "/");
    Some(name.trim_start_matches("./").to_owned())
}

fn matrix(m: &ufbx::Matrix) -> DMat4 {
    DMat4::from_cols(
        DVec4::new(m.m00, m.m10, m.m20, 0.0),
        DVec4::new(m.m01, m.m11, m.m21, 0.0),
        DVec4::new(m.m02, m.m12, m.m22, 0.0),
        DVec4::new(m.m03, m.m13, m.m23, 1.0),
    )
}

/// The material, and how its colour picture moves the coordinates.
fn material(
    source: &ufbx::Material,
    files: &mut dyn Files,
    scene: &mut Scene,
) -> (usize, Option<ufbx::Matrix>) {
    let (pbr, old) = (&source.pbr, &source.fbx);
    let number =
        |map: &ufbx::MaterialMap, or: f64| if map.has_value { map.value_vec4.x } else { or } as f32;
    let rgb = |map: &ufbx::MaterialMap, or: f64| {
        let v = map.value_vec4;
        if map.has_value {
            [v.x as f32, v.y as f32, v.z as f32]
        } else {
            [or as f32; 3]
        }
    };
    let color = if pbr.base_color.has_value || pbr.base_color.texture.is_some() {
        &pbr.base_color
    } else {
        &old.diffuse_color
    };
    let color_texture = color.texture.as_deref().filter(|_| color.texture_enabled);
    let uv_change = color_texture
        .filter(|t| t.has_uv_transform)
        .map(|t| t.uv_to_texture);
    let mut picture =
        |t: Option<&ufbx::Texture>, scene: &mut Scene| t.and_then(|t| texture(t, files, scene));
    let color_texture = picture(color_texture, scene);
    let normal = pbr
        .normal_map
        .texture
        .as_deref()
        .or(old.normal_map.texture.as_deref());
    let normal_texture = picture(normal, scene);
    let emissive_texture = picture(pbr.emission_color.texture.as_deref(), scene);

    // Modelling programs keep a grey colour beside a colour picture; the picture counts.
    let [r, g, b] = if color_texture.is_some() {
        [1.0; 3]
    } else {
        rgb(color, 0.8)
    };
    let factor = number(&pbr.base_factor, 1.0);
    let opacity = number(&pbr.opacity, 1.0);
    let see_through = opacity < 0.995 || pbr.opacity.texture.is_some();
    let glow = number(&pbr.emission_factor, 1.0);
    // A glow picture that could not be used leaves no glow: its colour is often white.
    let emissive = if emissive_texture.is_some() {
        [1.0; 3]
    } else if pbr.emission_color.texture.is_some() {
        [0.0; 3]
    } else {
        rgb(&pbr.emission_color, 0.0)
    };
    if pbr.metalness.texture.is_some() || pbr.roughness.texture.is_some() {
        scene.change(
            "W_IMPORT_METAL_PICTURES",
            "Pictures for metal and roughness were left out.",
        );
    }
    scene.materials.push(Material {
        name: source.element.name.to_string(),
        color: [
            r * factor,
            g * factor,
            b * factor,
            if see_through { opacity.max(0.1) } else { 1.0 },
        ],
        metallic: number(&pbr.metalness, 0.0),
        roughness: number(&pbr.roughness, 0.6),
        emissive: emissive.map(|v| v * glow),
        color_texture,
        normal_texture,
        emissive_texture,
        alpha_mode: if see_through { "BLEND" } else { "OPAQUE" },
        double_sided: source.features.double_sided.enabled,
        transmission: number(&pbr.transmission_factor, 0.0),
        ..Material::default()
    });
    (scene.materials.len() - 1, uv_change)
}

/// A picture embedded in the file, or one beside it. The paths stored in such files are often
/// those of the author's PC, so only the file's name counts then.
fn texture(source: &ufbx::Texture, files: &mut dyn Files, scene: &mut Scene) -> Option<usize> {
    let source = source.file_textures.iter().next().map_or(source, |t| &**t);
    let paths: [&str; 3] = [
        &source.relative_filename,
        &source.filename,
        &source.absolute_filename,
    ];
    let paths = paths.map(|p| p.replace('\\', "/"));
    let file = paths
        .iter()
        .filter_map(|p| p.rsplit('/').next())
        .find(|n| !n.is_empty())
        .unwrap_or("");
    let content: &[u8] = &source.content;
    let key = if content.is_empty() && !file.is_empty() {
        format!("file {}", paths.join("|"))
    } else {
        format!("element {}", source.element.element_id)
    };
    let label = if file.is_empty() {
        &*source.element.name
    } else {
        file
    };
    let clamp = |mode| {
        if mode == ufbx::WrapMode::Clamp {
            CLAMP
        } else {
            REPEAT[0]
        }
    };
    let picture = scene.picture(&key, label, || {
        if !content.is_empty() {
            return Ok(content.to_vec());
        }
        let mut why = "it is not beside the model";
        for path in paths.iter().map(|p| p.trim_start_matches("./")) {
            let file = path.rsplit('/').next().unwrap_or(path);
            for name in [path.to_owned(), file.to_owned(), format!("textures/{file}")] {
                if !safe_name(&name) {
                    continue;
                }
                match files.get(&name) {
                    Ok(bytes) => return Ok(bytes),
                    Err(e) => why = e,
                }
            }
        }
        Err(why)
    })?;
    Some(scene.texture(picture, [clamp(source.wrap_u), clamp(source.wrap_v)]))
}
