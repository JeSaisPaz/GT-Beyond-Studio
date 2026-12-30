//! The model of a race track, as the Studio's own code and its page read it: what the author's objects are called, each
//! shape once, and where it stands. For the built track also normals, coordinates and pictures. The locked-in helper
//! makes these bytes of a `model.glb`, which may be a stranger's; every number is checked again here.
//!
//! `GTTG`, u32 1, u32 length of the header, the header (JSON, padded to four), then for each mesh its points
//! (3 x f32), normals (3 x f32), coordinates (2 x f32) and triangles (3 x u32), then for each thing placed u32 object,
//! u32 mesh and three rows of 4 x f32, then the pixels of each picture (RGBA8).

use serde::{Deserialize, Serialize};

/// Largest source file and largest `model.glb` of a track; a GLB cannot say more.
pub const MAX_TRACK_FILE: u64 = u32::MAX as u64;
/// Things placed in one track (`gttrack::limits::MAX_PLACED`).
pub(crate) const MAX_PLACED: usize = 65_536;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Geometry {
    /// Names as Blender has them; things of one name are one object.
    pub objects: Vec<String>,
    pub materials: Vec<Paint>,
    pub meshes: Vec<Shape>,
    pub placed: Vec<Placing>,
    pub pictures: Vec<Pixels>,
}

/// A picture of a material: RGBA8, rows from the top.
#[derive(Debug, Clone, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paint {
    pub name: String,
    /// Linear.
    pub colour: [f32; 3],
    pub roughness: f32,
    pub metal: f32,
    /// How much light it gives off, 0 to 1.
    pub glow: f32,
    pub cut_out: bool,
    pub two_sided: bool,
    /// Places in [`Geometry::pictures`]: colour, normal, metal and roughness, glow.
    pub pictures: [Option<u32>; 4],
}

/// Triangles of one material, counter-clockwise seen from outside.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shape {
    pub material: Option<u32>,
    pub points: Vec<[f32; 3]>,
    /// Empty, or one for each point.
    pub normals: Vec<[f32; 3]>,
    /// Empty, or one for each point.
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placing {
    pub object: u32,
    pub mesh: u32,
    /// Three rows: a point p of the mesh lies at `rows * (p, 1)`. It does not mirror.
    pub matrix: [[f32; 4]; 3],
}

impl Placing {
    pub fn apply(&self, p: [f32; 3]) -> [f32; 3] {
        self.matrix
            .map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
    }
}

#[derive(Serialize, Deserialize)]
struct Header {
    objects: Vec<String>,
    materials: Vec<Paint>,
    meshes: Vec<Sizes>,
    placed: usize,
    pictures: Vec<[u32; 2]>,
}

#[derive(Serialize, Deserialize)]
struct Sizes {
    material: Option<u32>,
    points: usize,
    normals: bool,
    uvs: bool,
    triangles: usize,
}

const MAGIC: &[u8; 4] = b"GTTG";
const PLACING: usize = 56;

fn floats<const N: usize>(bytes: &[u8]) -> Vec<[f32; N]> {
    let values = bytes.as_chunks::<4>().0;
    values
        .as_chunks::<N>()
        .0
        .iter()
        .map(|c| c.map(f32::from_le_bytes))
        .collect()
}

impl Geometry {
    pub fn to_bytes(&self) -> Vec<u8> {
        let header = Header {
            objects: self.objects.clone(),
            materials: self.materials.clone(),
            meshes: self
                .meshes
                .iter()
                .map(|m| Sizes {
                    material: m.material,
                    points: m.points.len(),
                    normals: !m.normals.is_empty(),
                    uvs: !m.uvs.is_empty(),
                    triangles: m.triangles.len(),
                })
                .collect(),
            placed: self.placed.len(),
            pictures: self.pictures.iter().map(|p| [p.width, p.height]).collect(),
        };
        let mut text = serde_json::to_vec(&header).unwrap_or_default();
        text.resize(text.len().next_multiple_of(4), b' ');
        let data: usize = self
            .meshes
            .iter()
            .map(|m| {
                4 * (3 * m.points.len()
                    + 3 * m.normals.len()
                    + 2 * m.uvs.len()
                    + 3 * m.triangles.len())
            })
            .sum::<usize>()
            + self.pictures.iter().map(|p| p.rgba.len()).sum::<usize>();
        let mut out = Vec::with_capacity(12 + text.len() + data + PLACING * self.placed.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(text.len() as u32).to_le_bytes());
        out.extend_from_slice(&text);
        for mesh in &self.meshes {
            out.extend(
                mesh.points
                    .iter()
                    .chain(&mesh.normals)
                    .flatten()
                    .flat_map(|v| v.to_le_bytes()),
            );
            out.extend(mesh.uvs.iter().flatten().flat_map(|v| v.to_le_bytes()));
            out.extend(
                mesh.triangles
                    .iter()
                    .flatten()
                    .flat_map(|v| v.to_le_bytes()),
            );
        }
        for placed in &self.placed {
            out.extend_from_slice(&placed.object.to_le_bytes());
            out.extend_from_slice(&placed.mesh.to_le_bytes());
            out.extend(placed.matrix.iter().flatten().flat_map(|v| v.to_le_bytes()));
        }
        for picture in &self.pictures {
            out.extend_from_slice(&picture.rgba);
        }
        out
    }

    /// `None`: not such bytes, or they claim more than they hold.
    pub fn from_bytes(bytes: &[u8]) -> Option<Geometry> {
        let word = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let rest = bytes.strip_prefix(MAGIC)?;
        let (head, rest) = rest.split_first_chunk::<8>()?;
        if word(&head[..4]) != 1 {
            return None;
        }
        let (text, mut rest) = rest.split_at_checked(word(&head[4..]) as usize)?;
        let header: Header = serde_json::from_slice(text).ok()?;
        // Nothing is reserved for what the header claims before the bytes are there.
        let mut take = |count: usize, size: usize| -> Option<&[u8]> {
            let (here, after) = rest.split_at_checked(count.checked_mul(size)?)?;
            rest = after;
            Some(here)
        };
        let mut meshes = Vec::new();
        for sizes in &header.meshes {
            let points = floats::<3>(take(sizes.points, 12)?);
            let normals = floats::<3>(take(if sizes.normals { sizes.points } else { 0 }, 12)?);
            let uvs = floats::<2>(take(if sizes.uvs { sizes.points } else { 0 }, 8)?);
            let triangles: Vec<[u32; 3]> = take(sizes.triangles, 12)?
                .as_chunks::<12>()
                .0
                .iter()
                .map(|t| std::array::from_fn(|a| word(&t[4 * a..])))
                .collect();
            let known = sizes
                .material
                .is_none_or(|m| (m as usize) < header.materials.len());
            let sound = points
                .iter()
                .chain(&normals)
                .flatten()
                .chain(uvs.iter().flatten())
                .all(|v| v.is_finite())
                && triangles
                    .iter()
                    .flatten()
                    .all(|&i| (i as usize) < points.len());
            if !known || !sound {
                return None;
            }
            meshes.push(Shape {
                material: sizes.material,
                points,
                normals,
                uvs,
                triangles,
            });
        }
        let placed: Vec<Placing> = take(header.placed, PLACING)?
            .as_chunks::<PLACING>()
            .0
            .iter()
            .map(|p| Placing {
                object: word(p),
                mesh: word(&p[4..]),
                matrix: std::array::from_fn(|r| {
                    std::array::from_fn(|c| f32::from_bits(word(&p[8 + 16 * r + 4 * c..])))
                }),
            })
            .collect();
        let mut pictures = Vec::new();
        for &[width, height] in &header.pictures {
            let rgba = take((width as usize).checked_mul(height as usize)?, 4)?.to_vec();
            pictures.push(Pixels {
                width,
                height,
                rgba,
            });
        }
        let sound = placed.iter().all(|p| {
            (p.object as usize) < header.objects.len()
                && (p.mesh as usize) < meshes.len()
                && p.matrix.iter().flatten().all(|v| v.is_finite())
        }) && header
            .materials
            .iter()
            .flat_map(|m| m.pictures)
            .flatten()
            .all(|p| (p as usize) < pictures.len());
        sound.then_some(Geometry {
            objects: header.objects,
            materials: header.materials,
            meshes,
            placed,
            pictures,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_as_it_went_and_refuses_what_does_not_add_up() {
        let made = Geometry {
            objects: vec!["road".into()],
            materials: vec![Paint {
                name: "road".into(),
                colour: [0.5; 3],
                pictures: [Some(0), None, None, None],
                ..Paint::default()
            }],
            meshes: vec![Shape {
                material: Some(0),
                points: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
                normals: vec![[0.0, 1.0, 0.0]; 3],
                uvs: vec![[0.5, 0.5]; 3],
                triangles: vec![[0, 1, 2]],
            }],
            placed: vec![Placing {
                object: 0,
                mesh: 0,
                matrix: [
                    [1.0, 0.0, 0.0, 2.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                ],
            }],
            pictures: vec![Pixels {
                width: 1,
                height: 2,
                rgba: vec![7; 8],
            }],
        };
        let bytes = made.to_bytes();
        assert_eq!(Geometry::from_bytes(&bytes), Some(made.clone()));
        assert_eq!(made.placed[0].apply([1.0, 0.0, 0.0]), [3.0, 0.0, 0.0]);
        for cut in [3, 11, 40, bytes.len() - 1] {
            assert_eq!(Geometry::from_bytes(&bytes[..cut]), None, "{cut}");
        }
        let mut wrong = made;
        wrong.meshes[0].triangles[0][2] = 3;
        assert_eq!(Geometry::from_bytes(&wrong.to_bytes()), None);
    }
}
