//! The model between the readers and the GLB that comes out: parts with their transforms applied,
//! materials and pictures. [`Scene::finish`] puts it into the Studio's space and writes it.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use glam::{DMat4, Vec3};
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use serde_json::{Map, Value, json};

use crate::track::{Geometry, MAX_PLACED, Paint, Pixels, Placing, Shape};
use crate::{
    ImportError, MAX_ALL_FILES, MAX_TRACK_FILE, MAX_TRIANGLES, MAX_VERTICES, Note, PartInfo,
    PictureInfo, Report,
};

/// Larger pictures are made smaller.
const MAX_PICTURE_SIDE: u32 = 4096;
const MAX_PICTURES: usize = 256;
/// A model that is only checked keeps no pictures; a PSP car has one for each look of each colour.
const MAX_CHECKED_PICTURES: usize = 8192;
pub(crate) const MAX_PARTS: usize = 20_000;
const OTHER_PICTURE: &str = "only PNG, JPEG and TGA pictures can be used";

/// The files beside the model. `Err` says why one is not given, to end a sentence.
pub(crate) trait Files {
    fn get(&mut self, name: &str) -> Result<Vec<u8>, &'static str>;
}

/// Triangles of one material. `uvs` is empty or as long as `positions`.
#[derive(Default)]
pub(crate) struct Prim {
    pub material: Option<usize>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

pub(crate) struct Part {
    pub name: String,
    pub prims: Vec<Prim>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Texture {
    pub picture: usize,
    /// glTF wrap modes for u and v.
    pub wrap: [u32; 2],
}

pub(crate) const REPEAT: [u32; 2] = [10497, 10497];

pub(crate) struct Material {
    pub name: String,
    pub color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub color_texture: Option<usize>,
    pub metal_rough_texture: Option<usize>,
    pub normal_texture: Option<usize>,
    pub normal_scale: f32,
    pub occlusion_texture: Option<usize>,
    pub emissive_texture: Option<usize>,
    /// `KHR_texture_transform` of the five pictures above, in that order, when they are moved
    /// differently and so cannot be moved in the coordinates.
    pub transforms: [Option<Value>; 5],
    /// "OPAQUE", "MASK" or "BLEND".
    pub alpha_mode: &'static str,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub transmission: f32,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub ior: Option<f32>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: String::new(),
            color: [1.0; 4],
            metallic: 0.0,
            roughness: 0.8,
            emissive: [0.0; 3],
            color_texture: None,
            metal_rough_texture: None,
            normal_texture: None,
            normal_scale: 1.0,
            occlusion_texture: None,
            emissive_texture: None,
            transforms: Default::default(),
            alpha_mode: "OPAQUE",
            alpha_cutoff: 0.5,
            double_sided: false,
            transmission: 0.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            ior: None,
        }
    }
}

struct Picture {
    name: String,
    png: Vec<u8>,
    width: u32,
    height: u32,
}

#[derive(Default)]
pub(crate) struct Scene {
    /// The model is only checked: pictures are read, not kept.
    pub only_checked: bool,
    /// Pictures are not looked at.
    pub no_pictures: bool,
    /// Set for a race track: where each thing stands (name, part, matrix). The parts are then in their own space.
    pub track: Option<Vec<(String, usize, DMat4)>>,
    pub parts: Vec<Part>,
    pub materials: Vec<Material>,
    textures: Vec<Texture>,
    pictures: Vec<Picture>,
    /// Pictures already tried, so that a shared one is read once.
    tried: HashMap<String, Option<usize>>,
    changes: Vec<Note>,
    missing: Vec<Note>,
    triangles: usize,
    vertices: usize,
}

fn empty() -> ImportError {
    ImportError::new(
        "E_IMPORT_EMPTY",
        "The file has no surfaces (triangles) that could be imported.",
    )
}

fn note(list: &mut Vec<Note>, code: &str, message: String) {
    let note = Note {
        code: code.into(),
        message,
    };
    if list.len() < 100 && !list.contains(&note) {
        list.push(note);
    }
}

impl Scene {
    pub(crate) fn change(&mut self, code: &str, message: impl Into<String>) {
        note(&mut self.changes, code, message.into());
    }

    pub(crate) fn miss(&mut self, code: &str, message: impl Into<String>) {
        note(&mut self.missing, code, message.into());
    }

    /// Triangles still allowed.
    pub(crate) fn room(&self) -> usize {
        MAX_TRIANGLES - self.triangles
    }

    /// Add one part; refuses the model when it grows beyond all reason.
    pub(crate) fn add(&mut self, name: String, prims: Vec<Prim>) -> Result<(), ImportError> {
        for prim in &prims {
            self.triangles += prim.indices.len() / 3;
            self.vertices += prim.positions.len();
        }
        if self.triangles > MAX_TRIANGLES
            || self.vertices > MAX_VERTICES
            || self.parts.len() >= MAX_PARTS
        {
            return Err(ImportError::too_big());
        }
        if prims.iter().any(|p| {
            p.positions
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 1e7)
        }) {
            return Err(ImportError::damaged(
                "some points are not numbers or are absurdly far away",
            ));
        }
        if !prims.is_empty() {
            self.parts.push(Part { name, prims });
        }
        Ok(())
    }

    /// Stands `part` somewhere in a track.
    pub(crate) fn place(
        &mut self,
        name: String,
        part: usize,
        matrix: DMat4,
    ) -> Result<(), ImportError> {
        let placed = self.track.get_or_insert_default();
        if placed.len() >= MAX_PLACED {
            return Err(ImportError::too_big());
        }
        if matrix.to_cols_array().iter().any(|v| v.abs() > 1e7) {
            return Err(ImportError::damaged(
                "some things are absurdly large or far away",
            ));
        }
        placed.push((name, part, matrix));
        Ok(())
    }

    /// A race track as it is: no turning, no moving, the names of its things.
    pub(crate) fn finish_track(mut self) -> Result<(Report, Vec<u8>), ImportError> {
        if self.triangles == 0 {
            return Err(empty());
        }
        let mut used = HashSet::new();
        for (i, part) in self.parts.iter_mut().enumerate() {
            part.name = unique(&mut used, &clean(&part.name, &format!("shape {}", i + 1)));
        }
        used.clear();
        for (i, material) in self.materials.iter_mut().enumerate() {
            material.name = unique(
                &mut used,
                &clean(&material.name, &format!("material {}", i + 1)),
            );
        }
        for (name, ..) in self.track.iter_mut().flatten() {
            *name = clean(name, "thing");
        }
        let (min, max) = self.placed_bounds();
        let glb = self.glb()?;
        Ok((self.report(max - min), glb))
    }

    /// The box of a track: of the corners of every placed shape's box.
    fn placed_bounds(&self) -> (Vec3, Vec3) {
        let boxes: Vec<(Vec3, Vec3)> = self
            .parts
            .iter()
            .map(|part| {
                let points = part.prims.iter().flat_map(|p| &p.positions);
                points.fold((Vec3::MAX, Vec3::MIN), |(min, max), &p| {
                    (min.min(p.into()), max.max(p.into()))
                })
            })
            .collect();
        let mut all = (Vec3::MAX, Vec3::MIN);
        for (_, part, matrix) in self.track.iter().flatten() {
            let (min, max) = boxes[*part];
            for corner in 0..8 {
                let pick = |bit: usize, a: f32, b: f32| if corner >> bit & 1 == 0 { a } else { b };
                let p = glam::Vec3::new(
                    pick(0, min.x, max.x),
                    pick(1, min.y, max.y),
                    pick(2, min.z, max.z),
                );
                let p = matrix.as_mat4().transform_point3(p);
                all = (all.0.min(p), all.1.max(p));
            }
        }
        all
    }

    /// What a track's model holds; `scenery`: with all that the built track needs.
    pub(crate) fn geometry(mut self, scenery: bool) -> Result<Geometry, ImportError> {
        if self.triangles == 0 {
            return Err(empty());
        }
        let mut geometry = Geometry::default();
        if scenery {
            for picture in std::mem::take(&mut self.pictures) {
                let image = image::load_from_memory_with_format(&picture.png, ImageFormat::Png)
                    .map_err(|_| ImportError::damaged("a picture of the model cannot be read"))?
                    .into_rgba8();
                let (width, height) = image.dimensions();
                geometry.pictures.push(Pixels {
                    width,
                    height,
                    rgba: image.into_raw(),
                });
            }
        }
        let picture = |t: Option<usize>| {
            let t = self.textures.get(t?)?;
            (t.picture < geometry.pictures.len()).then_some(t.picture as u32)
        };
        let materials: Vec<Paint> = self
            .materials
            .iter()
            .map(|m| Paint {
                name: m.name.clone(),
                colour: [m.color[0], m.color[1], m.color[2]],
                roughness: m.roughness,
                metal: m.metallic,
                glow: m.emissive.into_iter().fold(0.0, f32::max),
                cut_out: m.alpha_mode != "OPAQUE",
                two_sided: m.double_sided,
                pictures: [
                    m.color_texture,
                    m.normal_texture,
                    m.metal_rough_texture,
                    m.emissive_texture,
                ]
                .map(picture),
            })
            .collect();
        geometry.materials = materials;
        // The shapes of a part are one for each material.
        let mut shapes = Vec::with_capacity(self.parts.len());
        for part in self.parts {
            let first = geometry.meshes.len();
            for prim in part.prims {
                geometry.meshes.push(Shape {
                    material: prim.material.map(|m| m as u32),
                    points: prim.positions,
                    normals: if scenery { prim.normals } else { Vec::new() },
                    uvs: if scenery { prim.uvs } else { Vec::new() },
                    triangles: prim.indices.as_chunks::<3>().0.to_vec(),
                });
            }
            shapes.push(first..geometry.meshes.len());
        }
        let mut objects: HashMap<String, u32> = HashMap::new();
        for (name, part, matrix) in self.track.unwrap_or_default() {
            let next = geometry.objects.len() as u32;
            let object = *objects.entry(name.clone()).or_insert(next);
            if object == next {
                geometry.objects.push(name);
            }
            let columns = matrix.as_mat4().to_cols_array_2d();
            let rows = std::array::from_fn(|r| std::array::from_fn(|c| columns[c][r]));
            for mesh in shapes[part].clone() {
                if geometry.placed.len() >= MAX_PLACED {
                    return Err(ImportError::too_big());
                }
                geometry.placed.push(Placing {
                    object,
                    mesh: mesh as u32,
                    matrix: rows,
                });
            }
        }
        Ok(geometry)
    }

    /// The picture known as `key`; `load` gives its bytes the first time. `None`: left out, and
    /// the report says why.
    pub(crate) fn picture(
        &mut self,
        key: &str,
        label: &str,
        load: impl FnOnce() -> Result<Vec<u8>, &'static str>,
    ) -> Option<usize> {
        if let Some(&known) = self.tried.get(key) {
            return known;
        }
        let label = clean(label, "picture");
        let kind = label
            .rsplit_once('.')
            .map_or(String::new(), |(_, e)| e.to_ascii_lowercase());
        let other = [
            "svg", "webp", "dds", "ktx", "ktx2", "bmp", "gif", "tif", "tiff", "psd", "exr", "hdr",
        ];
        let bytes = if other.contains(&kind.as_str()) {
            Err(OTHER_PICTURE)
        } else {
            load()
        };
        let added = bytes.and_then(|bytes| {
            let most = if self.only_checked {
                MAX_CHECKED_PICTURES
            } else {
                MAX_PICTURES
            };
            if self.pictures.len() >= most {
                return Err("the model has too many pictures");
            }
            let image = decode(&bytes, &label)?;
            drop(bytes);
            if self.only_checked {
                let name = label.clone();
                self.pictures.push(Picture {
                    name,
                    png: Vec::new(),
                    width: image.width(),
                    height: image.height(),
                });
                return Ok(self.pictures.len() - 1);
            }
            let large = image.width() > MAX_PICTURE_SIDE || image.height() > MAX_PICTURE_SIDE;
            let image = if large {
                self.change(
                    "W_IMPORT_PICTURE_SMALLER",
                    format!("Pictures larger than {MAX_PICTURE_SIDE} pixels were made smaller."),
                );
                image.resize(
                    MAX_PICTURE_SIDE,
                    MAX_PICTURE_SIDE,
                    image::imageops::FilterType::Triangle,
                )
            } else {
                image
            };
            let image = if image.color().has_alpha() {
                DynamicImage::ImageRgba8(image.into_rgba8())
            } else {
                DynamicImage::ImageRgb8(image.into_rgb8())
            };
            let mut png = Vec::new();
            image
                .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
                .map_err(|_| "it could not be converted")?;
            let name = label.clone();
            self.pictures.push(Picture {
                name,
                png,
                width: image.width(),
                height: image.height(),
            });
            Ok(self.pictures.len() - 1)
        });
        let added = added
            .map_err(|why| {
                self.miss(
                    "W_IMPORT_PICTURE_MISSING",
                    format!("Picture \"{label}\" was left out: {why}."),
                )
            })
            .ok();
        self.tried.insert(key.to_owned(), added);
        added
    }

    pub(crate) fn texture(&mut self, picture: usize, wrap: [u32; 2]) -> usize {
        let texture = Texture { picture, wrap };
        if let Some(found) = self.textures.iter().position(|t| *t == texture) {
            return found;
        }
        self.textures.push(texture);
        self.textures.len() - 1
    }

    /// Into the Studio's space (metres, +Y up, +Z along the car, origin on the ground in the
    /// middle) and out as GLB. `no_units`: the format says neither units nor which way is up.
    pub(crate) fn finish(mut self, no_units: bool) -> Result<(Report, Vec<u8>), ImportError> {
        if self.triangles == 0 {
            return Err(empty());
        }
        let (min, max) = self.bounds();
        let mut size = max - min;

        let lying = no_units && size.z < size.y * 0.9 && size.z < size.x;
        if lying {
            size = Vec3::new(size.x, size.z, size.y);
            self.change(
                "W_IMPORT_UPRIGHT",
                "The model was lying on its side and was stood upright.",
            );
        }
        let crosswise = size.x > size.z * 1.3;
        if crosswise {
            size = Vec3::new(size.z, size.y, size.x);
            self.change(
                "W_IMPORT_TURNED",
                "The model was turned so that its length runs front to back. If the car points backwards, turn it \
                 around.",
            );
        }
        let mut scale = 1.0;
        let length = size.x.max(size.z);
        if no_units && !(1.5..=12.0).contains(&length) {
            // Centimetres, inches, millimetres, feet: what modelling programs are usually set to.
            let units = [
                (0.01, "centimetres"),
                (0.0254, "inches"),
                (0.001, "millimetres"),
                (0.3048, "feet"),
            ];
            if let Some((factor, unit)) = units
                .into_iter()
                .find(|(f, _)| (2.0..=8.0).contains(&(length * f)))
            {
                scale = factor;
                self.change(
                    "W_IMPORT_UNITS",
                    format!("The file gives no units; the model was read as {unit}."),
                );
            }
        }
        size *= scale;
        let length = size.x.max(size.z);
        if !(2.0..=8.0).contains(&length) {
            self.change(
                "W_IMPORT_SIZE",
                format!(
                    "The model is {length:.2} m long, which is unusual for a car. Check its size."
                ),
            );
        }

        let turn = |mut v: [f32; 3]| {
            if lying {
                v = [v[0], v[2], -v[1]];
            }
            if crosswise {
                v = [v[2], v[1], -v[0]];
            }
            v
        };
        for prim in self.parts.iter_mut().flat_map(|p| &mut p.prims) {
            for position in &mut prim.positions {
                *position = turn(*position).map(|v| v * scale);
            }
            for normal in &mut prim.normals {
                let n = Vec3::from(turn(*normal));
                *normal = n.try_normalize().unwrap_or(Vec3::Y).into();
            }
            for uv in &mut prim.uvs {
                *uv = uv.map(|v| {
                    if v.is_finite() {
                        v.clamp(-10_000.0, 10_000.0)
                    } else {
                        0.0
                    }
                });
            }
        }
        let (min, max) = self.bounds();
        let offset = Vec3::new(-(min.x + max.x) / 2.0, -min.y, -(min.z + max.z) / 2.0);
        if offset.abs().max_element() > 0.001 {
            for prim in self.parts.iter_mut().flat_map(|p| &mut p.prims) {
                for position in &mut prim.positions {
                    *position = (Vec3::from(*position) + offset).into();
                }
            }
            self.change(
                "W_IMPORT_PLACED",
                "The model was put on the ground, in the middle.",
            );
        }
        if self.triangles > 500_000 {
            // shortcut: a fixed warning level, set it from the measurements of design 3.6.
            self.change(
                "W_IMPORT_DETAILED",
                format!(
                    "The model has {} triangles. The game may run slowly; make it simpler.",
                    self.triangles
                ),
            );
        }

        let mut used = HashSet::new();
        for (i, part) in self.parts.iter_mut().enumerate() {
            part.name = unique(&mut used, &clean(&part.name, &format!("part {}", i + 1)));
        }
        used.clear();
        for (i, material) in self.materials.iter_mut().enumerate() {
            material.name = unique(
                &mut used,
                &clean(&material.name, &format!("material {}", i + 1)),
            );
        }

        let glb = self.glb()?;
        Ok((self.report(size), glb))
    }

    /// The report of a model that was only checked and stays as it is.
    pub(crate) fn checked(mut self) -> Result<Report, ImportError> {
        if self.triangles == 0 {
            return Err(empty());
        }
        let (min, max) = self.bounds();
        // Nothing was changed: a note of the reader about something left out does not apply.
        self.changes.retain(|n| n.code == "W_IMPORT_UNLOCKED");
        Ok(self.report(max - min))
    }

    /// Why the first file or picture could not be used.
    pub(crate) fn first_missing(&self) -> Option<&str> {
        self.missing.first().map(|n| n.message.as_str())
    }

    fn report(self, size: Vec3) -> Report {
        Report {
            triangles: self.triangles,
            vertices: self.vertices,
            parts: self
                .parts
                .iter()
                .map(|p| PartInfo {
                    name: p.name.clone(),
                    triangles: p.prims.iter().map(|p| p.indices.len() / 3).sum(),
                })
                .collect(),
            materials: self.materials.iter().map(|m| m.name.clone()).collect(),
            pictures: self
                .pictures
                .iter()
                .map(|p| PictureInfo {
                    name: p.name.clone(),
                    width: p.width,
                    height: p.height,
                })
                .collect(),
            size: size.into(),
            changes: self.changes,
            missing: self.missing,
        }
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let points = self
            .parts
            .iter()
            .flat_map(|p| &p.prims)
            .flat_map(|p| &p.positions);
        points.fold((Vec3::MAX, Vec3::MIN), |(min, max), &p| {
            (min.min(p.into()), max.max(p.into()))
        })
    }

    fn glb(&self) -> Result<Vec<u8>, ImportError> {
        let mut bin: Vec<u8> = Vec::new();
        let mut views = Vec::new();
        let mut accessors = Vec::new();
        fn view(
            bin: &mut Vec<u8>,
            views: &mut Vec<Value>,
            bytes: &[u8],
            target: Option<u32>,
        ) -> usize {
            bin.resize(bin.len().next_multiple_of(4), 0);
            let mut view = json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()});
            if let Some(target) = target {
                view["target"] = json!(target);
            }
            bin.extend_from_slice(bytes);
            views.push(view);
            views.len() - 1
        }
        let mut accessor = |bytes: Vec<u8>,
                            component: u32,
                            count: usize,
                            kind: &str,
                            target: u32| {
            let view = view(&mut bin, &mut views, &bytes, Some(target));
            accessors.push(json!({"bufferView": view, "componentType": component, "count": count, "type": kind}));
            accessors.len() - 1
        };
        fn floats<const N: usize>(values: &[[f32; N]]) -> Vec<u8> {
            values
                .iter()
                .flatten()
                .flat_map(|v| v.to_le_bytes())
                .collect()
        }

        let mut meshes = Vec::new();
        let mut bounds = Vec::new();
        for part in &self.parts {
            let mut primitives = Vec::new();
            for prim in &part.prims {
                let count = prim.positions.len();
                let position = accessor(floats(&prim.positions), 5126, count, "VEC3", 34962);
                let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
                for &p in &prim.positions {
                    min = min.min(p.into());
                    max = max.max(p.into());
                }
                bounds.push((position, min.to_array(), max.to_array()));
                let mut attributes = Map::new();
                attributes.insert("POSITION".into(), position.into());
                attributes.insert(
                    "NORMAL".into(),
                    accessor(floats(&prim.normals), 5126, count, "VEC3", 34962).into(),
                );
                if !prim.uvs.is_empty() {
                    attributes.insert(
                        "TEXCOORD_0".into(),
                        accessor(floats(&prim.uvs), 5126, count, "VEC2", 34962).into(),
                    );
                }
                let indices: Vec<u8> = prim.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
                let indices = accessor(indices, 5125, prim.indices.len(), "SCALAR", 34963);
                let mut primitive = json!({"attributes": attributes, "indices": indices});
                if let Some(material) = prim.material {
                    primitive["material"] = json!(material);
                }
                primitives.push(primitive);
            }
            meshes.push(json!({"name": part.name, "primitives": primitives}));
        }
        for (accessor, min, max) in bounds {
            accessors[accessor]["min"] = json!(min);
            accessors[accessor]["max"] = json!(max);
        }

        let images: Vec<Value> = self
            .pictures
            .iter()
            .map(|p| json!({"bufferView": view(&mut bin, &mut views, &p.png, None), "mimeType": "image/png", "name": p.name}))
            .collect();
        bin.resize(bin.len().next_multiple_of(4), 0);

        let mut extensions = HashSet::new();
        let materials: Vec<Value> = self
            .materials
            .iter()
            .map(|m| material_json(m, &mut extensions))
            .collect();
        let nodes: Vec<Value> = match &self.track {
            Some(placed) => placed
                .iter()
                .map(|(name, part, matrix)| json!({"name": name, "mesh": part, "matrix": matrix.to_cols_array()}))
                .collect(),
            None => self
                .parts
                .iter()
                .enumerate()
                .map(|(i, p)| json!({"name": p.name, "mesh": i}))
                .collect(),
        };
        let mut root = json!({
            "asset": {"version": "2.0", "generator": "GT Beyond Studio"},
            "scene": 0,
            "scenes": [{"nodes": (0..nodes.len()).collect::<Vec<_>>()}],
            "nodes": nodes,
            "meshes": meshes,
            "accessors": accessors,
            "bufferViews": views,
            "buffers": [{"byteLength": bin.len()}],
        });
        if !materials.is_empty() {
            root["materials"] = materials.into();
        }
        if !self.textures.is_empty() {
            let samplers: Vec<Value> = self
                .textures
                .iter()
                .map(|t| json!({"wrapS": t.wrap[0], "wrapT": t.wrap[1]}))
                .collect();
            let textures: Vec<Value> = self
                .textures
                .iter()
                .enumerate()
                .map(|(i, t)| json!({"source": t.picture, "sampler": i}))
                .collect();
            root["samplers"] = samplers.into();
            root["textures"] = textures.into();
        }
        if !images.is_empty() {
            root["images"] = images.into();
        }
        if !extensions.is_empty() {
            let mut extensions: Vec<&str> = extensions.into_iter().collect();
            extensions.sort_unstable();
            root["extensionsUsed"] = json!(extensions);
        }

        let mut text = root.to_string().into_bytes();
        text.resize(text.len().next_multiple_of(4), b' ');
        let total = 12 + 8 + text.len() + 8 + bin.len();
        let most = if self.track.is_some() {
            MAX_TRACK_FILE
        } else {
            MAX_ALL_FILES
        };
        if total as u64 > most {
            return Err(ImportError::too_big());
        }
        let mut glb = Vec::with_capacity(total);
        for word in [0x4654_6C67, 2, total as u32, text.len() as u32, 0x4E4F_534A] {
            glb.extend_from_slice(&u32::to_le_bytes(word));
        }
        glb.extend_from_slice(&text);
        for word in [bin.len() as u32, 0x004E_4942] {
            glb.extend_from_slice(&u32::to_le_bytes(word));
        }
        glb.extend_from_slice(&bin);
        Ok(glb)
    }
}

fn material_json(m: &Material, used: &mut HashSet<&'static str>) -> Value {
    let unit = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let mut reference = |texture: usize, slot: usize| {
        let mut reference = json!({"index": texture});
        if let Some(transform) = &m.transforms[slot] {
            used.insert("KHR_texture_transform");
            reference["extensions"] = json!({"KHR_texture_transform": transform});
        }
        reference
    };
    let mut pbr = json!({
        "baseColorFactor": m.color.map(unit),
        "metallicFactor": unit(m.metallic),
        "roughnessFactor": unit(m.roughness),
    });
    if let Some(t) = m.color_texture {
        pbr["baseColorTexture"] = reference(t, 0);
    }
    if let Some(t) = m.metal_rough_texture {
        pbr["metallicRoughnessTexture"] = reference(t, 1);
    }
    let mut out = json!({
        "name": m.name,
        "pbrMetallicRoughness": pbr,
        "emissiveFactor": m.emissive.map(unit),
        "doubleSided": m.double_sided,
    });
    if let Some(t) = m.normal_texture {
        out["normalTexture"] = reference(t, 2);
        out["normalTexture"]["scale"] = json!(if m.normal_scale.is_finite() {
            m.normal_scale
        } else {
            1.0
        });
    }
    if let Some(t) = m.occlusion_texture {
        out["occlusionTexture"] = reference(t, 3);
    }
    if let Some(t) = m.emissive_texture {
        out["emissiveTexture"] = reference(t, 4);
    }
    if m.alpha_mode != "OPAQUE" {
        out["alphaMode"] = json!(m.alpha_mode);
    }
    if m.alpha_mode == "MASK" {
        out["alphaCutoff"] = json!(unit(m.alpha_cutoff));
    }
    let mut extensions = Map::new();
    if m.transmission > 0.0 {
        extensions.insert(
            "KHR_materials_transmission".into(),
            json!({"transmissionFactor": unit(m.transmission)}),
        );
    }
    if m.clearcoat > 0.0 {
        extensions.insert(
            "KHR_materials_clearcoat".into(),
            json!({"clearcoatFactor": unit(m.clearcoat), "clearcoatRoughnessFactor": unit(m.clearcoat_roughness)}),
        );
    }
    if let Some(ior) = m.ior.filter(|v| v.is_finite() && *v >= 1.0) {
        extensions.insert("KHR_materials_ior".into(), json!({"ior": ior}));
    }
    if !extensions.is_empty() {
        for name in [
            "KHR_materials_transmission",
            "KHR_materials_clearcoat",
            "KHR_materials_ior",
        ] {
            if extensions.contains_key(name) {
                used.insert(name);
            }
        }
        out["extensions"] = extensions.into();
    }
    out
}

fn decode(bytes: &[u8], name: &str) -> Result<DynamicImage, &'static str> {
    let format = if bytes.starts_with(b"\x89PNG") {
        ImageFormat::Png
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        ImageFormat::Jpeg
    } else if name.to_ascii_lowercase().ends_with(".tga") {
        ImageFormat::Tga
    } else {
        return Err(OTHER_PICTURE);
    };
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|_| "it is damaged or far too large")
}

/// A name from a stranger's file: no control characters, short enough for the car file.
fn clean(name: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in name.chars().filter(|c| !c.is_control()) {
        if out.len() + c.len_utf8() > 56 {
            break;
        }
        out.push(c);
    }
    let out = out.trim();
    if out.is_empty() {
        fallback.to_owned()
    } else {
        out.to_owned()
    }
}

/// `name`, or `name 2`, `name 3`... so that each is used once.
fn unique(used: &mut HashSet<String>, name: &str) -> String {
    let mut out = name.to_owned();
    let mut n = 1;
    while !used.insert(out.clone()) {
        n += 1;
        out = format!("{name} {n}");
    }
    out
}

/// Normals for a surface that came without: each point gets the mean of its triangles.
pub(crate) fn smooth_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut normals = vec![Vec3::ZERO; positions.len()];
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(positions[triangle[i] as usize]));
        let normal = (b - a).cross(c - a);
        for &i in triangle {
            normals[i as usize] += normal;
        }
    }
    normals
        .into_iter()
        .map(|n| n.try_normalize().unwrap_or(Vec3::Y).into())
        .collect()
}
