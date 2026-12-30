//! glTF 2.0 and GLB. Every index, count and offset of the file is checked before it is used.

use std::borrow::Cow;
use std::collections::HashMap;

use base64::Engine;
use glam::{DMat3, DMat4, DQuat, DVec3, DVec4};
use serde::Deserialize;

use crate::scene::{Files, MAX_PARTS, Material, Prim, REPEAT, Scene, smooth_normals};
use crate::{ImportError, MAX_TRIANGLES, MAX_VERTICES, safe_name};

const MAX_JSON: usize = 64 << 20;
const MAX_NODES: usize = 100_000;
const MAX_PRIMITIVES: usize = 100_000;
const MAX_BUFFERS: usize = 64;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Doc {
    extensions_required: Vec<String>,
    scene: Option<usize>,
    scenes: Vec<SceneDef>,
    nodes: Vec<Node>,
    meshes: Vec<Mesh>,
    accessors: Vec<Accessor>,
    buffer_views: Vec<View>,
    buffers: Vec<Buffer>,
    materials: Vec<MaterialDef>,
    textures: Vec<TextureDef>,
    images: Vec<Image>,
    samplers: Vec<Sampler>,
    skins: Vec<Skin>,
    animations: Vec<serde::de::IgnoredAny>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SceneDef {
    nodes: Vec<usize>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Node {
    name: String,
    children: Vec<usize>,
    mesh: Option<usize>,
    skin: Option<usize>,
    matrix: Option<[f64; 16]>,
    translation: Option<[f64; 3]>,
    rotation: Option<[f64; 4]>,
    scale: Option<[f64; 3]>,
    extensions: NodeExtensions,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct NodeExtensions {
    #[serde(rename = "EXT_mesh_gpu_instancing")]
    instancing: Option<Instancing>,
}

#[derive(Deserialize)]
struct Instancing {
    attributes: HashMap<String, usize>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Mesh {
    name: String,
    primitives: Vec<Primitive>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Primitive {
    attributes: HashMap<String, usize>,
    indices: Option<usize>,
    material: Option<usize>,
    mode: Option<u32>,
    targets: Vec<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
    #[serde(default)]
    normalized: bool,
    count: usize,
    #[serde(rename = "type")]
    kind: String,
    sparse: Option<Sparse>,
}

#[derive(Deserialize)]
struct Sparse {
    count: usize,
    indices: SparseIndices,
    values: SparseValues,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SparseIndices {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SparseValues {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct View {
    buffer: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Buffer {
    uri: Option<String>,
    byte_length: usize,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct MaterialDef {
    name: String,
    pbr_metallic_roughness: Pbr,
    normal_texture: Option<TextureInfo>,
    occlusion_texture: Option<TextureInfo>,
    emissive_texture: Option<TextureInfo>,
    emissive_factor: Option<[f32; 3]>,
    alpha_mode: String,
    alpha_cutoff: Option<f32>,
    double_sided: bool,
    extensions: MaterialExtensions,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Pbr {
    base_color_factor: Option<[f32; 4]>,
    base_color_texture: Option<TextureInfo>,
    metallic_factor: Option<f32>,
    roughness_factor: Option<f32>,
    metallic_roughness_texture: Option<TextureInfo>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MaterialExtensions {
    #[serde(rename = "KHR_materials_pbrSpecularGlossiness")]
    specular_glossiness: Option<SpecularGlossiness>,
    #[serde(rename = "KHR_materials_transmission")]
    transmission: Option<Transmission>,
    #[serde(rename = "KHR_materials_clearcoat")]
    clearcoat: Option<Clearcoat>,
    #[serde(rename = "KHR_materials_ior")]
    ior: Option<Ior>,
    #[serde(rename = "KHR_materials_emissive_strength")]
    emissive_strength: Option<EmissiveStrength>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpecularGlossiness {
    diffuse_factor: Option<[f32; 4]>,
    diffuse_texture: Option<TextureInfo>,
    glossiness_factor: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Transmission {
    #[serde(default)]
    transmission_factor: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Clearcoat {
    #[serde(default)]
    clearcoat_factor: f32,
    #[serde(default)]
    clearcoat_roughness_factor: f32,
}

#[derive(Deserialize)]
struct Ior {
    ior: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmissiveStrength {
    emissive_strength: Option<f32>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
struct TextureInfo {
    index: usize,
    tex_coord: u32,
    scale: Option<f32>,
    extensions: InfoExtensions,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct InfoExtensions {
    #[serde(rename = "KHR_texture_transform")]
    transform: Option<UvTransform>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", default)]
struct UvTransform {
    offset: Option<[f32; 2]>,
    rotation: f32,
    scale: Option<[f32; 2]>,
    tex_coord: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TextureDef {
    source: Option<usize>,
    sampler: Option<usize>,
    extensions: SourceExtensions,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SourceExtensions {
    #[serde(rename = "EXT_texture_webp")]
    webp: Option<OtherSource>,
    #[serde(rename = "KHR_texture_basisu")]
    basisu: Option<OtherSource>,
}

#[derive(Deserialize)]
struct OtherSource {
    source: usize,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Image {
    name: String,
    uri: Option<String>,
    buffer_view: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Sampler {
    #[serde(rename = "wrapS")]
    wrap_s: Option<u32>,
    #[serde(rename = "wrapT")]
    wrap_t: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Skin {
    inverse_bind_matrices: Option<usize>,
    joints: Vec<usize>,
}

fn damaged(what: &str) -> ImportError {
    ImportError::damaged(what)
}

fn get<'a, T>(list: &'a [T], index: usize, what: &str) -> Result<&'a T, ImportError> {
    list.get(index)
        .ok_or_else(|| damaged(&format!("it refers to {what} that does not exist")))
}

/// JSON and binary chunk of a GLB.
fn split(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>), ImportError> {
    if !bytes.starts_with(b"glTF") {
        return Ok((bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes), None));
    }
    let word = |at: usize| {
        let bytes = bytes
            .get(at..at + 4)
            .ok_or_else(|| damaged("it ends too early"))?;
        Ok::<_, ImportError>(u32::from_le_bytes(bytes.try_into().expect("four bytes")) as usize)
    };
    if word(4)? != 2 {
        return Err(ImportError::new(
            "E_IMPORT_TYPE",
            "This GLB is of an old version. Save it again as glTF 2.0.",
        ));
    }
    let chunk = |at: usize, kind: usize| {
        let length = word(at)?;
        if word(at + 4)? != kind {
            return Err(damaged("its parts are in the wrong order"));
        }
        bytes
            .get(at + 8..)
            .and_then(|rest| rest.get(..length))
            .ok_or_else(|| damaged("it ends too early"))
    };
    let json = chunk(12, 0x4E4F_534A)?;
    let next = 20 + json.len();
    let bin = if next < bytes.len() {
        Some(chunk(next, 0x004E_4942)?)
    } else {
        None
    };
    Ok((json, bin))
}

/// The bytes behind a `uri`: embedded, or a file below the model's folder. Never a web address.
fn load_uri(uri: &str, files: &mut dyn Files) -> Result<Vec<u8>, &'static str> {
    if let Some(data) = uri.strip_prefix("data:") {
        let (kind, text) = data.split_once(',').ok_or("its embedded data is damaged")?;
        if !kind.ends_with(";base64") {
            return Err("its embedded data is damaged");
        }
        return base64::engine::general_purpose::STANDARD
            .decode(text)
            .map_err(|_| "its embedded data is damaged");
    }
    let outside = "it points to a web address or to a place outside the model's folder";
    // Before decoding: a scheme such as `http:` or a drive letter.
    if uri.contains(':') {
        return Err(outside);
    }
    let decoded = percent_decode(uri).ok_or(outside)?.replace('\\', "/");
    let mut name = decoded.as_str();
    while let Some(rest) = name.strip_prefix("./") {
        name = rest;
    }
    if !safe_name(name) {
        return Err(outside);
    }
    files.get(name)
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

/// The values of one accessor: `count` elements of `width` numbers, checked to lie in `bytes`.
struct Data<'a> {
    bytes: Cow<'a, [u8]>,
    stride: usize,
    component: u32,
    normalized: bool,
    count: usize,
    width: usize,
}

/// Numbers in one element of an accessor; 0 for an unknown kind.
fn width_of(kind: &str) -> usize {
    match kind {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" | "MAT2" => 4,
        "MAT3" => 9,
        "MAT4" => 16,
        _ => 0,
    }
}

fn component_size(component: u32) -> Result<usize, ImportError> {
    match component {
        5120 | 5121 => Ok(1),
        5122 | 5123 => Ok(2),
        5125 | 5126 => Ok(4),
        _ => Err(damaged("it uses an unknown kind of number")),
    }
}

impl Data<'_> {
    /// `i < count` and `c < width`.
    fn raw(&self, i: usize, c: usize) -> (f64, f64) {
        let size = component_size(self.component).expect("checked when made");
        let at = i * self.stride + c * size;
        let b = &self.bytes[at..at + size];
        match self.component {
            5120 => (f64::from(b[0] as i8), 127.0),
            5121 => (f64::from(b[0]), 255.0),
            5122 => (f64::from(i16::from_le_bytes([b[0], b[1]])), 32767.0),
            5123 => (f64::from(u16::from_le_bytes([b[0], b[1]])), 65535.0),
            5125 => (
                f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                4_294_967_295.0,
            ),
            _ => (f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])), 1.0),
        }
    }

    fn value(&self, i: usize, c: usize) -> f64 {
        let (value, one) = self.raw(i, c);
        if self.normalized && self.component != 5126 {
            (value / one).max(-1.0)
        } else {
            value
        }
    }

    fn values<const N: usize>(&self, i: usize) -> [f64; N] {
        std::array::from_fn(|c| self.value(i, c))
    }

    /// A whole number such as an index.
    fn index(&self, i: usize, c: usize) -> Result<u32, ImportError> {
        if !matches!(self.component, 5121 | 5123 | 5125) {
            return Err(damaged("an index is not a whole number"));
        }
        Ok(self.raw(i, c).0 as u32)
    }
}

struct Reader<'a> {
    doc: &'a Doc,
    buffers: Vec<Cow<'a, [u8]>>,
    /// The world transform of every node.
    world: Vec<DMat4>,
    materials: HashMap<usize, Surface>,
    primitives: usize,
}

/// A material as it went into the scene, and which of the file's coordinates go with it.
#[derive(Clone)]
struct Surface {
    index: usize,
    uv_set: u32,
    uv_transform: Option<Move>,
}

/// How a picture is moved over the coordinates (`KHR_texture_transform`).
#[derive(Clone, Copy, PartialEq)]
struct Move {
    offset: [f32; 2],
    rotation: f32,
    scale: [f32; 2],
}

impl Move {
    const NONE: Move = Move {
        offset: [0.0; 2],
        rotation: 0.0,
        scale: [1.0; 2],
    };

    fn of(info: &TextureInfo) -> Move {
        let Some(t) = &info.extensions.transform else {
            return Move::NONE;
        };
        let finite = |v: &[f32]| v.iter().all(|x| x.is_finite());
        Move {
            offset: t.offset.filter(|v| finite(v)).unwrap_or(Move::NONE.offset),
            rotation: if t.rotation.is_finite() {
                t.rotation
            } else {
                0.0
            },
            scale: t.scale.filter(|v| finite(v)).unwrap_or(Move::NONE.scale),
        }
    }

    fn apply(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        let ([sx, sy], [x, y], (sin, cos)) = (self.scale, self.offset, self.rotation.sin_cos());
        [
            cos * sx * u + sin * sy * v + x,
            -sin * sx * u + cos * sy * v + y,
        ]
    }
}

impl<'a> Reader<'a> {
    fn view(&self, index: usize) -> Result<(&[u8], Option<usize>), ImportError> {
        let view = get(&self.doc.buffer_views, index, "a data block")?;
        let buffer = get(&self.buffers, view.buffer, "a buffer")?;
        let bytes = view
            .byte_offset
            .checked_add(view.byte_length)
            .and_then(|end| buffer.get(view.byte_offset..end))
            .ok_or_else(|| damaged("a data block is longer than its buffer"))?;
        Ok((bytes, view.byte_stride))
    }

    /// `count` elements of `size` bytes, `stride` apart, from `offset` of a data block.
    fn slice(
        &self,
        view: usize,
        offset: usize,
        count: usize,
        size: usize,
        stride: usize,
    ) -> Result<&[u8], ImportError> {
        let (bytes, _) = self.view(view)?;
        let length = match count.checked_sub(1) {
            None => Some(0),
            Some(last) => last.checked_mul(stride).and_then(|n| n.checked_add(size)),
        };
        length
            .and_then(|n| offset.checked_add(n))
            .and_then(|end| bytes.get(offset..end))
            .ok_or_else(|| damaged("a list is longer than its data"))
    }

    /// The accessor `index`, of `width` numbers each and at most `most` long.
    fn data(&self, index: usize, width: usize, most: usize) -> Result<Data<'_>, ImportError> {
        let accessor = get(&self.doc.accessors, index, "a list of numbers")?;
        let found = width_of(&accessor.kind);
        // Colours may be three or four wide.
        if found != width && !(width == 0 && matches!(found, 3 | 4)) {
            return Err(damaged("a list of numbers has the wrong shape"));
        }
        let count = accessor.count;
        if count > most {
            return Err(ImportError::too_big());
        }
        let size = component_size(accessor.component_type)? * found;
        let (mut bytes, mut stride) = match accessor.buffer_view {
            Some(view) => {
                let stride = self.view(view)?.1.unwrap_or(size);
                if stride < size || stride > 252.max(size) {
                    return Err(damaged("a data block has an impossible step"));
                }
                (
                    Cow::Borrowed(self.slice(view, accessor.byte_offset, count, size, stride)?),
                    stride,
                )
            }
            // All zeros; `count` is bounded above.
            None => (Cow::Owned(vec![0; count * size]), size),
        };
        if let Some(sparse) = &accessor.sparse {
            if sparse.count > count {
                return Err(damaged("a list of changes is longer than its list"));
            }
            let mut full = vec![0; count * size];
            for i in 0..count {
                full[i * size..][..size].copy_from_slice(&bytes[i * stride..][..size]);
            }
            let step = component_size(sparse.indices.component_type)?;
            let at = self.slice(
                sparse.indices.buffer_view,
                sparse.indices.byte_offset,
                sparse.count,
                step,
                step,
            )?;
            let at = Data {
                bytes: Cow::Borrowed(at),
                stride: step,
                component: sparse.indices.component_type,
                normalized: false,
                count: sparse.count,
                width: 1,
            };
            let values = self.slice(
                sparse.values.buffer_view,
                sparse.values.byte_offset,
                sparse.count,
                size,
                size,
            )?;
            for k in 0..at.count {
                let i = at.index(k, 0)? as usize;
                if i >= count {
                    return Err(damaged("a change points outside its list"));
                }
                full[i * size..][..size].copy_from_slice(&values[k * size..][..size]);
            }
            (bytes, stride) = (Cow::Owned(full), size);
        }
        Ok(Data {
            bytes,
            stride,
            component: accessor.component_type,
            normalized: accessor.normalized,
            count,
            width: found,
        })
    }

    /// An attribute of a primitive that must be as long as its positions.
    fn attribute(
        &self,
        primitive: &Primitive,
        name: &str,
        width: usize,
        count: usize,
    ) -> Result<Option<Data<'_>>, ImportError> {
        let Some(&index) = primitive.attributes.get(name) else {
            return Ok(None);
        };
        let data = self.data(index, width, count)?;
        if data.count != count {
            return Err(damaged(
                "the lists of a surface do not have the same length",
            ));
        }
        Ok(Some(data))
    }

    /// The picture `source`, read once; `None` when it is left out.
    fn picture(
        &self,
        source: usize,
        files: &mut dyn Files,
        scene: &mut Scene,
    ) -> Result<Option<usize>, ImportError> {
        if scene.no_pictures {
            return Ok(None);
        }
        let image = get(&self.doc.images, source, "a picture")?;
        let file = image
            .uri
            .as_deref()
            .filter(|u| !u.starts_with("data:"))
            .and_then(|u| u.rsplit('/').next());
        let label = file
            .map(str::to_owned)
            .or_else(|| (!image.name.is_empty()).then(|| image.name.clone()))
            .unwrap_or_else(|| format!("picture {}", source + 1));
        Ok(scene.picture(&source.to_string(), &label, || {
            match (image.buffer_view, &image.uri) {
                (Some(view), _) => self
                    .view(view)
                    .map(|(b, _)| b.to_vec())
                    .map_err(|_| "its data is damaged"),
                (None, Some(uri)) => load_uri(uri, files),
                (None, None) => Err("it has no data"),
            }
        }))
    }

    fn texture(
        &self,
        info: &TextureInfo,
        files: &mut dyn Files,
        scene: &mut Scene,
    ) -> Result<Option<usize>, ImportError> {
        let texture = get(&self.doc.textures, info.index, "a texture")?;
        let other = texture
            .extensions
            .webp
            .as_ref()
            .or(texture.extensions.basisu.as_ref());
        let Some(source) = texture.source.or(other.map(|o| o.source)) else {
            return Ok(None);
        };
        let picture = self.picture(source, files, scene)?;
        let sampler = match texture.sampler {
            Some(i) => Some(get(&self.doc.samplers, i, "a sampler")?),
            None => None,
        };
        let wrap = |mode: Option<u32>| {
            mode.filter(|m| matches!(m, 10497 | 33071 | 33648))
                .unwrap_or(REPEAT[0])
        };
        let wrap = sampler.map_or(REPEAT, |s| [wrap(s.wrap_s), wrap(s.wrap_t)]);
        Ok(picture.map(|p| scene.texture(p, wrap)))
    }

    fn material(
        &mut self,
        index: usize,
        files: &mut dyn Files,
        scene: &mut Scene,
    ) -> Result<Surface, ImportError> {
        if let Some(surface) = self.materials.get(&index) {
            return Ok(surface.clone());
        }
        let doc = self.doc;
        let def = get(&doc.materials, index, "a material")?;
        let pbr = &def.pbr_metallic_roughness;
        let extensions = &def.extensions;
        let mut material = Material {
            name: def.name.clone(),
            color: pbr.base_color_factor.unwrap_or([1.0; 4]),
            metallic: pbr.metallic_factor.unwrap_or(1.0),
            roughness: pbr.roughness_factor.unwrap_or(1.0),
            emissive: def.emissive_factor.unwrap_or([0.0; 3]),
            alpha_mode: match def.alpha_mode.as_str() {
                "MASK" => "MASK",
                "BLEND" => "BLEND",
                _ => "OPAQUE",
            },
            alpha_cutoff: def.alpha_cutoff.unwrap_or(0.5),
            double_sided: def.double_sided,
            transmission: extensions
                .transmission
                .as_ref()
                .map_or(0.0, |t| t.transmission_factor),
            ior: extensions.ior.as_ref().and_then(|i| i.ior),
            ..Material::default()
        };
        if let Some(coat) = &extensions.clearcoat {
            material.clearcoat = coat.clearcoat_factor;
            material.clearcoat_roughness = coat.clearcoat_roughness_factor;
        }
        if let Some(strength) = extensions
            .emissive_strength
            .as_ref()
            .and_then(|s| s.emissive_strength)
        {
            material.emissive = material.emissive.map(|v| v * strength);
        }
        let mut color_info = &pbr.base_color_texture;
        if let Some(old) = &extensions.specular_glossiness {
            material.color = old.diffuse_factor.unwrap_or([1.0; 4]);
            material.metallic = 0.0;
            material.roughness = 1.0 - old.glossiness_factor.unwrap_or(1.0);
            color_info = &old.diffuse_texture;
            scene.change(
                "W_IMPORT_OLD_MATERIALS",
                "Materials in an old glTF form were converted.",
            );
        }

        // One set of coordinates per surface: that of the pictures that are seen. Occlusion (often
        // baked shadows on a second set) does not decide it.
        let infos = [
            color_info,
            &pbr.metallic_roughness_texture,
            &def.normal_texture,
            &def.occlusion_texture,
            &def.emissive_texture,
        ];
        let set = |i: &TextureInfo| {
            i.extensions
                .transform
                .as_ref()
                .and_then(|t| t.tex_coord)
                .unwrap_or(i.tex_coord)
        };
        let uv_set = [0, 1, 2, 4]
            .into_iter()
            .find_map(|slot| infos[slot].as_ref())
            .map_or(0, set);
        let mut textures = [None; 5];
        let mut moves = [None; 5];
        for (slot, info) in infos.into_iter().enumerate() {
            let Some(info) = info else { continue };
            if set(info) != uv_set {
                scene.change(
                    "W_IMPORT_SECOND_COORDINATES",
                    "Some pictures that use a second layout (such as baked shadows) were left out.",
                );
                continue;
            }
            textures[slot] = self.texture(info, files, scene)?;
            moves[slot] = textures[slot].map(|_| Move::of(info));
        }
        // Pictures moved all alike are moved in the coordinates; else each keeps its own movement.
        let first = moves.iter().flatten().next().copied().unwrap_or(Move::NONE);
        let alike = moves.iter().flatten().all(|m| *m == first);
        let uv_transform = (alike && first != Move::NONE).then_some(first);
        if !alike {
            material.transforms = moves.map(|m| {
                let m = m.filter(|m| *m != Move::NONE)?;
                Some(serde_json::json!({"offset": m.offset, "rotation": m.rotation, "scale": m.scale}))
            });
        }
        [
            material.color_texture,
            material.metal_rough_texture,
            material.normal_texture,
            material.occlusion_texture,
            material.emissive_texture,
        ] = textures;
        // Without its picture a glow colour (often white) would light up the whole surface.
        if def.emissive_texture.is_some() && material.emissive_texture.is_none() {
            material.emissive = [0.0; 3];
        }
        material.normal_scale = def
            .normal_texture
            .as_ref()
            .and_then(|i| i.scale)
            .unwrap_or(1.0);
        scene.materials.push(material);
        let surface = Surface {
            index: scene.materials.len() - 1,
            uv_set,
            uv_transform,
        };
        self.materials.insert(index, surface.clone());
        Ok(surface)
    }

    /// The surfaces of a mesh, placed by `place` or bent by the `joints` of its skeleton.
    fn mesh(
        &mut self,
        mesh: &'a Mesh,
        place: DMat4,
        joints: &[DMat4],
        files: &mut dyn Files,
        scene: &mut Scene,
    ) -> Result<Vec<Prim>, ImportError> {
        let mut prims = Vec::new();
        let mut used = 0;
        for primitive in &mesh.primitives {
            self.primitives += 1;
            if self.primitives > MAX_PRIMITIVES {
                return Err(ImportError::too_big());
            }
            let mode = primitive.mode.unwrap_or(4);
            if !(4..=6).contains(&mode) {
                scene.change(
                    "W_IMPORT_LINES",
                    "Points and lines were left out; only surfaces are used.",
                );
                continue;
            }
            let Some(&position) = primitive.attributes.get("POSITION") else {
                continue;
            };
            let surface = match primitive.material {
                Some(i) => Some(self.material(i, files, scene)?),
                None => None,
            };
            if !primitive.targets.is_empty() {
                scene.change(
                    "W_IMPORT_SHAPES",
                    "Shape keys (morph targets) were left out.",
                );
            }
            let positions = self.data(position, 3, MAX_VERTICES)?;
            let count = positions.count;
            let room = scene.room() - used;
            let most = room * 3 + 2;
            let indices = match primitive.indices {
                Some(i) => Some(self.data(i, 1, most)?),
                None => None,
            };
            let length = indices.as_ref().map_or(count, |d| d.count);
            let triangles = if mode == 4 {
                length / 3
            } else {
                length.saturating_sub(2)
            };
            if triangles > room {
                return Err(ImportError::too_big());
            }
            used += triangles;

            let normals = self.attribute(primitive, "NORMAL", 3, count)?;
            let uvs = match &surface {
                Some(s) => {
                    self.attribute(primitive, &format!("TEXCOORD_{}", s.uv_set), 2, count)?
                }
                None => self.attribute(primitive, "TEXCOORD_0", 2, count)?,
            };
            let colors = self.attribute(primitive, "COLOR_0", 0, count)?;
            let skin = if joints.is_empty() {
                None
            } else {
                let bones = self.attribute(primitive, "JOINTS_0", 4, count)?;
                let weights = self.attribute(primitive, "WEIGHTS_0", 4, count)?;
                bones.zip(weights)
            };
            let transform = surface.as_ref().and_then(|s| s.uv_transform.as_ref());

            let mut prim = Prim {
                material: surface.as_ref().map(|s| s.index),
                ..Prim::default()
            };
            let mut remap: HashMap<u32, u32> = HashMap::new();
            let mut mirrored = place.determinant() < 0.0;
            if skin.is_some() {
                mirrored = false;
            }
            for t in 0..triangles {
                let corners = match mode {
                    4 => [3 * t, 3 * t + 1, 3 * t + 2],
                    5 => [t, t + 1 + t % 2, t + 2 - t % 2],
                    _ => [t + 1, t + 2, 0],
                };
                let mut triangle = [0u32; 3];
                for (out, corner) in triangle.iter_mut().zip(corners) {
                    let vertex = match &indices {
                        Some(d) => d.index(corner, 0)?,
                        None => corner as u32,
                    };
                    let v = vertex as usize;
                    if v >= count {
                        return Err(damaged("a triangle points to a point that does not exist"));
                    }
                    let next = prim.positions.len() as u32;
                    let new = *remap.entry(vertex).or_insert(next);
                    *out = new;
                    if new != next {
                        continue;
                    }
                    let mut place = place;
                    if let Some((bones, weights)) = &skin {
                        let weights: [f64; 4] = weights.values(v);
                        let total: f64 = weights.iter().sum();
                        if total > 0.0 {
                            let mut blend = DMat4::ZERO;
                            for (c, weight) in weights.into_iter().enumerate() {
                                let bone = get(joints, bones.index(v, c)? as usize, "a bone")?;
                                blend += *bone * (weight / total);
                            }
                            place = blend;
                        }
                    }
                    let point = place.transform_point3(DVec3::from(positions.values::<3>(v)));
                    prim.positions.push(point.as_vec3().to_array());
                    if let Some(normals) = &normals {
                        let normal = cofactor(place) * DVec3::from(normals.values::<3>(v));
                        prim.normals
                            .push(normal.normalize_or_zero().as_vec3().to_array());
                    }
                    if let Some(uvs) = &uvs {
                        let uv = uvs.values::<2>(v).map(|x| x as f32);
                        prim.uvs.push(transform.map_or(uv, |t| t.apply(uv)));
                    }
                    if let Some(colors) = &colors
                        && (0..3.min(colors.width)).any(|c| colors.value(v, c) < 0.99)
                    {
                        scene.change(
                            "W_IMPORT_VERTEX_COLOURS",
                            "Colours painted onto the points were left out; only materials and pictures count.",
                        );
                    }
                }
                if mirrored {
                    triangle.swap(1, 2);
                }
                prim.indices.extend(triangle);
            }
            if prim.indices.is_empty() {
                continue;
            }
            if normals.is_none() {
                prim.normals = smooth_normals(&prim.positions, &prim.indices);
            }
            prims.push(prim);
        }
        Ok(prims)
    }
}

/// Turns normals as `m` turns surfaces, also when it stretches or mirrors.
pub(crate) fn cofactor(m: DMat4) -> DMat3 {
    let [a, b, c] = [m.x_axis, m.y_axis, m.z_axis].map(DVec4::truncate);
    let cofactor = DMat3::from_cols(b.cross(c), c.cross(a), a.cross(b));
    if a.dot(b.cross(c)) < 0.0 {
        cofactor * -1.0
    } else {
        cofactor
    }
}

fn local(node: &Node) -> DMat4 {
    match node.matrix {
        Some(matrix) => DMat4::from_cols_array(&matrix),
        None => trs(
            node.translation.unwrap_or([0.0; 3]),
            node.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
            node.scale.unwrap_or([1.0; 3]),
        ),
    }
}

fn trs(translation: [f64; 3], rotation: [f64; 4], scale: [f64; 3]) -> DMat4 {
    let rotation = DQuat::from_array(rotation);
    let length = rotation.length();
    let rotation = if length > 1e-6 {
        rotation * length.recip()
    } else {
        DQuat::IDENTITY
    };
    DMat4::from_scale_rotation_translation(scale.into(), rotation, translation.into())
}

/// Names that exporters give when the author gave none.
pub(crate) fn generic(name: &str) -> bool {
    let stem = name
        .trim_end_matches(|c: char| c.is_ascii_digit() || "_. -".contains(c))
        .to_ascii_lowercase();
    matches!(
        stem.as_str(),
        "" | "object"
            | "mesh"
            | "node"
            | "primitive"
            | "group"
            | "root"
            | "rootnode"
            | "scene"
            | "sketchfab_model"
            | "gltf_scenerootnode"
    )
}

/// A model has no files beside it when it is only checked.
struct NoFiles;

impl Files for NoFiles {
    fn get(&mut self, _: &str) -> Result<Vec<u8>, &'static str> {
        Err("the model must hold all its files itself")
    }
}

/// A GLB that another program saved: all of it must be sound and inside it, since the Studio's own
/// tools will read it as it is.
pub(crate) fn check(bytes: &[u8], scene: &mut Scene) -> Result<(), ImportError> {
    if !bytes.starts_with(b"glTF") {
        return Err(ImportError::new(
            "E_IMPORT_TYPE",
            "This file is not a GLB model.",
        ));
    }
    scene.only_checked = true;
    read(bytes, &mut NoFiles, scene)
}

/// A GLB that holds all its files, without the checking of what no surface uses.
pub(crate) fn read_alone(bytes: &[u8], scene: &mut Scene) -> Result<(), ImportError> {
    read(bytes, &mut NoFiles, scene)
}

/// A scene that is only checked: every part of the file, also those no surface uses, and no file
/// outside it.
pub(crate) fn read(
    bytes: &[u8],
    files: &mut dyn Files,
    scene: &mut Scene,
) -> Result<(), ImportError> {
    let whole = scene.only_checked;
    let (json, bin) = split(bytes)?;
    if json.len() > MAX_JSON {
        return Err(ImportError::too_big());
    }
    let doc: Doc =
        serde_json::from_slice(json).map_err(|_| damaged("its description cannot be read"))?;
    let compressed = [
        "KHR_draco_mesh_compression",
        "EXT_meshopt_compression",
        "KHR_meshopt_compression",
    ];
    if doc
        .extensions_required
        .iter()
        .any(|e| compressed.contains(&e.as_str()))
    {
        return Err(ImportError::new(
            "E_IMPORT_COMPRESSED",
            "The model is compressed (Draco or meshopt). Save it again without compression.",
        ));
    }
    if doc.nodes.len() > MAX_NODES || doc.buffers.len() > MAX_BUFFERS {
        return Err(ImportError::too_big());
    }
    let outside =
        doc.buffers.iter().any(|b| b.uri.is_some()) || doc.images.iter().any(|i| i.uri.is_some());
    if whole && (outside || doc.buffers.len() > 1) {
        return Err(damaged("it does not hold all its files itself"));
    }

    let mut buffers = Vec::with_capacity(doc.buffers.len());
    for (i, buffer) in doc.buffers.iter().enumerate() {
        let data = match &buffer.uri {
            None => Cow::Borrowed(
                bin.filter(|_| i == 0)
                    .ok_or_else(|| damaged("a buffer has no data"))?,
            ),
            Some(uri) => Cow::Owned(load_uri(uri, files).map_err(|why| {
                let name = if uri.starts_with("data:") {
                    "inside it"
                } else {
                    uri.as_str()
                };
                ImportError::new(
                    "E_IMPORT_MISSING",
                    format!(
                        "The model needs the data \"{}\", but {why}.",
                        name.chars().take(80).collect::<String>()
                    ),
                )
            })?),
        };
        if data.len() < buffer.byte_length {
            return Err(damaged("a buffer is shorter than it says"));
        }
        buffers.push(data);
    }

    // The nodes are a forest: one parent each, no rings.
    let count = doc.nodes.len();
    let mut parent = vec![None; count];
    for (i, node) in doc.nodes.iter().enumerate() {
        for &child in &node.children {
            if child >= count || parent[child].replace(i).is_some() {
                return Err(damaged("its parts are not arranged as a tree"));
            }
        }
    }
    let mut world = vec![DMat4::IDENTITY; count];
    let mut order: Vec<usize> = (0..count).filter(|&i| parent[i].is_none()).collect();
    let roots = order.clone();
    let mut next = 0;
    while let Some(&i) = order.get(next) {
        next += 1;
        world[i] = parent[i].map_or(DMat4::IDENTITY, |p: usize| world[p]) * local(&doc.nodes[i]);
        order.extend(&doc.nodes[i].children);
    }
    if order.len() != count {
        return Err(damaged("its parts are arranged in a ring"));
    }

    // Those of the shown scene, in the file's order.
    let roots = match doc.scenes.get(doc.scene.unwrap_or(0)) {
        Some(scene) => scene.nodes.clone(),
        None => roots,
    };
    let mut shown = vec![false; count];
    let mut stack: Vec<usize> = roots.into_iter().rev().collect();
    let mut visit = Vec::new();
    while let Some(i) = stack.pop() {
        let node = get(&doc.nodes, i, "a part")?;
        if !std::mem::replace(&mut shown[i], true) {
            visit.push(i);
            stack.extend(node.children.iter().rev());
        }
    }

    let mut reader = Reader {
        doc: &doc,
        buffers,
        world,
        materials: HashMap::new(),
        primitives: 0,
    };
    // Of a track: the part that holds a mesh, as it is and mirrored.
    let mut shapes: HashMap<(usize, bool), Option<usize>> = HashMap::new();
    for i in visit {
        let node = &doc.nodes[i];
        let Some(mesh_index) = node.mesh else {
            continue;
        };
        let mesh = get(&doc.meshes, mesh_index, "a mesh")?;

        let mut name = if node.name.is_empty() {
            mesh.name.clone()
        } else {
            node.name.clone()
        };
        let mut up = parent[i];
        while generic(&name) {
            let Some(p) = up else { break };
            if !generic(&doc.nodes[p].name) {
                name.clone_from(&doc.nodes[p].name);
            }
            up = parent[p];
        }

        let mut joints = Vec::new();
        if let Some(skin) = node.skin.filter(|_| scene.track.is_none()) {
            let skin = get(&doc.skins, skin, "a skeleton")?;
            if skin.joints.len() > MAX_NODES {
                return Err(ImportError::too_big());
            }
            let inverse = match skin.inverse_bind_matrices {
                Some(a) => Some(reader.data(a, 16, MAX_NODES)?),
                None => None,
            };
            for (j, &joint) in skin.joints.iter().enumerate() {
                let inverse = match &inverse {
                    Some(d) if j < d.count => DMat4::from_cols_array(&d.values(j)),
                    Some(_) => return Err(damaged("a skeleton is incomplete")),
                    None => DMat4::IDENTITY,
                };
                joints.push(*get(&reader.world, joint, "a bone")? * inverse);
            }
            scene.change(
                "W_IMPORT_SKELETON",
                "The skeleton was left out; the model keeps its resting shape.",
            );
        }

        let mut places = vec![reader.world[i]];
        if let Some(instancing) = &node.extensions.instancing {
            let list = |name: &str, width| match instancing.attributes.get(name) {
                Some(&a) => reader.data(a, width, MAX_PARTS).map(Some),
                None => Ok(None),
            };
            let (moves, turns, sizes) = (
                list("TRANSLATION", 3)?,
                list("ROTATION", 4)?,
                list("SCALE", 3)?,
            );
            let copies = [&moves, &turns, &sizes]
                .into_iter()
                .flatten()
                .map(|d| d.count)
                .min()
                .unwrap_or(0);
            places = (0..copies)
                .map(|k| {
                    reader.world[i]
                        * trs(
                            moves.as_ref().map_or([0.0; 3], |d| d.values(k)),
                            turns.as_ref().map_or([0.0, 0.0, 0.0, 1.0], |d| d.values(k)),
                            sizes.as_ref().map_or([1.0; 3], |d| d.values(k)),
                        )
                })
                .collect();
        }
        if scene.track.is_some() {
            // Each shape once; where it stands, many times. A mirrored thing gets a mirrored shape of its own, so that
            // no placing mirrors.
            for place in places {
                let size = place.determinant();
                if !size.is_finite() || size == 0.0 || !place.is_finite() {
                    continue;
                }
                let mirrored = size < 0.0;
                let mirror =
                    DMat4::from_scale(DVec3::new(if mirrored { -1.0 } else { 1.0 }, 1.0, 1.0));
                let part = match shapes.get(&(mesh_index, mirrored)) {
                    Some(&part) => part,
                    None => {
                        let prims = reader.mesh(mesh, mirror, &[], files, scene)?;
                        let part = (!prims.is_empty()).then_some(scene.parts.len());
                        scene.add(mesh.name.clone(), prims)?;
                        shapes.insert((mesh_index, mirrored), part);
                        part
                    }
                };
                if let Some(part) = part {
                    scene.place(name.clone(), part, place * mirror)?;
                }
            }
            continue;
        }
        for place in places {
            let prims = reader.mesh(mesh, place, &joints, files, scene)?;
            scene.add(name.clone(), prims)?;
        }
    }
    if whole {
        for i in 0..doc.buffer_views.len() {
            reader.view(i)?;
        }
        for (i, accessor) in doc.accessors.iter().enumerate() {
            // An unknown kind has no width: `data` refuses it.
            reader.data(i, width_of(&accessor.kind).max(1), 3 * MAX_TRIANGLES)?;
        }
        for i in 0..doc.images.len() {
            reader.picture(i, files, scene)?;
        }
        if let Some(why) = scene.first_missing() {
            return Err(ImportError::new("E_IMPORT_DAMAGED", why));
        }
    }
    if !doc.animations.is_empty() {
        scene.change("W_IMPORT_ANIMATION", "Animations were left out.");
    }
    Ok(())
}
