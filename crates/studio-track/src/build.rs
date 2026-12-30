//! The track file of the project: the road as checked, the racing lines, the scenery in up to three versions with its
//! pictures as the graphics card takes them, lamps, times of day and the map. Written by `gttrack`, which refuses what
//! is above its limits with a sentence; [`Cost`] says what is above the advised ones.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::Arc;

use gttrack::limits::*;
use gttrack::{
    Camera, Facts, Fixed, Gate, Image, Lamp, Level, Line, LinePoint, Material, Mesh, Model, Names,
    Picture, PictureFormat, Placed, Pose, Source, Start, Summary, TimeOfDay, Track, Vertex,
};
use serde::Serialize;
use studio_import::{Geometry, Paint, Shape};
use trackmake::road::Course;

use crate::{Fault, Ground, Plan, Settings, cameras, grid};

/// A sky picture, RGBA8 sRGB.
pub struct Sky {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// What a track takes, beside what the game allows.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Cost {
    /// Of the model, each shape once.
    pub triangles: u64,
    /// Pictures on the graphics card, with their smaller sizes.
    pub card_bytes: u64,
    pub lamps: u64,
    /// Known once built.
    pub file_bytes: u64,
    pub lamps_at_once: u64,
}

impl Cost {
    /// (name, value, advised, allowed), for the page and for warnings.
    pub fn table(&self) -> [(&'static str, u64, u64, u64); 5] {
        [
            (
                "triangles",
                self.triangles,
                ADVISED_TRIANGLES,
                MAX_TRIANGLES,
            ),
            (
                "card_bytes",
                self.card_bytes,
                ADVISED_CARD_BYTES,
                MAX_CARD_BYTES,
            ),
            ("lamps", self.lamps, ADVISED_LAMPS, MAX_LAMPS),
            (
                "file_bytes",
                self.file_bytes,
                ADVISED_FILE_BYTES,
                MAX_FILE_BYTES,
            ),
            (
                "lamps_at_once",
                self.lamps_at_once,
                ADVISED_LAMPS_AT_ONCE as u64,
                MAX_LAMPS_AT_ONCE as u64,
            ),
        ]
    }

    /// Above what is allowed stops; above what is advised warns.
    pub fn judge(&self) -> Vec<Fault> {
        let what = |name: &str| match name {
            "triangles" => "triangles",
            "card_bytes" => "bytes of pictures on the graphics card",
            "lamps" => "lamps",
            "file_bytes" => "bytes of track file",
            _ => "lamps reaching one place",
        };
        self.table()
            .into_iter()
            .filter(|&(_, value, advised, _)| value > advised)
            .map(|(name, value, advised, allowed)| {
                let stops = value > allowed;
                let text = if stops {
                    format!("{value} {}: at most {allowed} are allowed.", what(name))
                } else {
                    format!(
                        "{value} {}: the game may run slowly above {advised}.",
                        what(name)
                    )
                };
                Fault {
                    kind: format!("cost_{name}"),
                    size: value as f32,
                    stops,
                    place: None,
                    text,
                }
            })
            .collect()
    }
}

/// What the model and settings take, without building.
pub fn cost(geometry: &Geometry, settings: &Settings, model_lamps: usize) -> Cost {
    let triangles = geometry
        .meshes
        .iter()
        .map(|m| m.triangles.len() as u64)
        .sum();
    let pictures: u64 = geometry
        .pictures
        .iter()
        .map(|p| 4 * p.rgba.len().div_ceil(4) as u64 / 3)
        .sum();
    Cost {
        triangles,
        card_bytes: pictures,
        lamps: (settings.lamps.len() + model_lamps) as u64,
        ..Cost::default()
    }
}

/// The large things of a track, one after the other in one file.
struct Assets {
    path: Arc<Path>,
    file: BufWriter<File>,
    at: u64,
}

impl Assets {
    fn add(&mut self, bytes: &[u8]) -> std::io::Result<Source> {
        self.file.write_all(bytes)?;
        let offset = self.at;
        self.at += bytes.len() as u64;
        Ok(Source {
            file: self.path.clone(),
            offset,
            len: bytes.len() as u64,
        })
    }
}

fn light(srgb: u8) -> f32 {
    let x = f32::from(srgb) / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// `VK_FORMAT_E5B9G9R9_UFLOAT_PACK32`.
fn shared_exponent(colour: [f32; 3]) -> u32 {
    let colour = colour.map(|v| v.clamp(0.0, 65408.0));
    let most = colour.into_iter().fold(0.0f32, f32::max);
    let mut exponent = (most.max(1e-20).log2().floor() as i32 + 1).clamp(-15, 16);
    if (most * 2f32.powi(9 - exponent)).round() >= 512.0 {
        exponent += 1;
    }
    let [r, g, b] = colour.map(|v| (v * 2f32.powi(9 - exponent)).round().min(511.0) as u32);
    r | g << 9 | b << 18 | ((exponent + 15) as u32) << 27
}

/// The sky of a time without a picture: a gradient from the horizon up and down.
fn plain_sky(night: bool) -> Sky {
    let (above, horizon, ground): ([u8; 3], [u8; 3], [u8; 3]) = if night {
        ([6, 9, 22], [22, 28, 48], [8, 8, 8])
    } else {
        ([92, 140, 220], [200, 216, 235], [90, 88, 80])
    };
    let (width, height) = (64u32, 32u32);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let up = 1.0 - 2.0 * (y as f32 + 0.5) / height as f32;
        let (to, t) = if up > 0.0 {
            (above, up)
        } else {
            (ground, (-up * 4.0).min(1.0))
        };
        let pixel: [u8; 3] = std::array::from_fn(|a| {
            (f32::from(horizon[a]) * (1.0 - t) + f32::from(to[a]) * t) as u8
        });
        for _ in 0..width {
            rgba.extend([pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    Sky {
        width,
        height,
        rgba,
    }
}

/// Twice as wide as high and at most 4096 x 2048, as the file takes skies; linear light.
pub fn sky_of(sky: &Sky) -> (u32, u32, Vec<u8>) {
    let height = sky.height.clamp(4, MAX_SKY_HEIGHT);
    let width = 2 * height;
    let mut out = Vec::with_capacity(4 * (width * height) as usize);
    let lit: [f32; 256] = std::array::from_fn(|v| light(v as u8));
    // The dots of the picture that one of the sky's covers.
    let covered = |at: u32, of: u32, from: u32| {
        let low = (u64::from(at) * u64::from(from) / u64::from(of)) as usize;
        let high = (u64::from(at + 1) * u64::from(from) / u64::from(of)) as usize;
        low..high.max(low + 1)
    };
    for y in 0..height {
        for x in 0..width {
            // Their mean in linear light: a star or a lamp of a large picture does not fall through.
            let (mut sum, mut n) = ([0.0f32; 3], 0.0);
            for from_y in covered(y, height, sky.height) {
                for from_x in covered(x, width, sky.width) {
                    let p = &sky.rgba[4 * (from_y * sky.width as usize + from_x)..][..3];
                    sum = std::array::from_fn(|c| sum[c] + lit[p[c] as usize]);
                    n += 1.0;
                }
            }
            out.extend(shared_exponent(sum.map(|v| v / n)).to_le_bytes());
        }
    }
    (width, height, out)
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: [f32; 3]) -> Option<[f32; 3]> {
    let long = a.iter().map(|v| v * v).sum::<f32>().sqrt();
    (long > 1e-20 && long.is_finite()).then(|| a.map(|v| v / long))
}

/// The corners as the file has them. The tangent runs along u, made upright to the normal.
fn vertices(
    points: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    triangles: &[[u32; 3]],
) -> Vec<u8> {
    let n = points.len();
    let mut along = vec![[0.0f32; 3]; n];
    let mut down = vec![[0.0f32; 3]; n];
    if uvs.len() == n {
        for t in triangles {
            let [a, b, c] = t.map(|i| i as usize);
            let edge =
                |to: usize| -> [f32; 3] { std::array::from_fn(|k| points[to][k] - points[a][k]) };
            let (e1, e2) = (edge(b), edge(c));
            let (du1, dv1) = (uvs[b][0] - uvs[a][0], uvs[b][1] - uvs[a][1]);
            let (du2, dv2) = (uvs[c][0] - uvs[a][0], uvs[c][1] - uvs[a][1]);
            let d = du1 * dv2 - du2 * dv1;
            if d.abs() < 1e-12 {
                continue;
            }
            let t_: [f32; 3] = std::array::from_fn(|k| (e1[k] * dv2 - e2[k] * dv1) / d);
            let b_: [f32; 3] = std::array::from_fn(|k| (e2[k] * du1 - e1[k] * du2) / d);
            for i in [a, b, c] {
                along[i] = std::array::from_fn(|k| along[i][k] + t_[k]);
                down[i] = std::array::from_fn(|k| down[i][k] + b_[k]);
            }
        }
    }
    let mut out = Vec::with_capacity(n * Vertex::SIZE);
    for i in 0..n {
        let normal = normals
            .get(i)
            .and_then(|&v| unit(v))
            .unwrap_or([0.0, 1.0, 0.0]);
        let dot: f32 = (0..3).map(|k| normal[k] * along[i][k]).sum();
        let tangent =
            unit(std::array::from_fn(|k| along[i][k] - normal[k] * dot)).unwrap_or_else(|| {
                let other = if normal[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 0.0, 1.0]
                };
                unit(cross(normal, other)).unwrap_or([1.0, 0.0, 0.0])
            });
        // v grows downwards in the picture, so "up" is against it.
        let up = cross(normal, tangent);
        let w: f32 = if (0..3).map(|k| up[k] * down[i][k]).sum::<f32>() > 0.0 {
            -1.0
        } else {
            1.0
        };
        let vertex = Vertex {
            position: points[i],
            normal: [
                (normal[0] * 32767.0) as i16,
                (normal[1] * 32767.0) as i16,
                (normal[2] * 32767.0) as i16,
                0,
            ],
            tangent: [
                (tangent[0] * 127.0) as i8,
                (tangent[1] * 127.0) as i8,
                (tangent[2] * 127.0) as i8,
                (w * 127.0) as i8,
            ],
            uv: uvs.get(i).copied().unwrap_or_default(),
            colour: [255; 4],
        };
        out.extend_from_slice(&vertex.bytes());
    }
    out
}

/// Longest side of a shape's box; a shape larger than this has no simpler versions, as its distance says little.
const SMALL_THING: f32 = 40.0;
/// Fewer triangles are not worth a second version.
const WORTH_SIMPLER: usize = 200;

fn mesh(
    assets: &mut Assets,
    shape_material: u32,
    points: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    triangles: &[[u32; 3]],
) -> std::io::Result<Mesh> {
    let vertices = assets.add(&vertices(points, normals, uvs, triangles))?;
    let indices: Vec<u8> = triangles
        .iter()
        .flatten()
        .flat_map(|i| i.to_le_bytes())
        .collect();
    Ok(Mesh {
        material: shape_material,
        vertices,
        indices: assets.add(&indices)?,
    })
}

/// One shape as a model of up to three versions, made with the simplifier the cars use.
fn model(assets: &mut Assets, shape: &Shape, material: u32) -> std::io::Result<Model> {
    let full = mesh(
        assets,
        material,
        &shape.points,
        &shape.normals,
        &shape.uvs,
        &shape.triangles,
    )?;
    let size = (0..3)
        .map(|a| {
            let (low, high) = shape
                .points
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[a]), h.max(p[a])));
            high - low
        })
        .fold(0.0, f32::max);
    let mut levels = vec![Level {
        far: 1e9,
        meshes: vec![full],
    }];
    if size <= SMALL_THING && shape.triangles.len() >= WORTH_SIMPLER {
        let part = carmesh::Part {
            positions: shape.points.clone(),
            normals: shape.normals.clone(),
            uvs: shape.uvs.clone(),
            triangles: shape
                .triangles
                .iter()
                .map(|&v| carmesh::Triangle { v, material: None })
                .collect(),
            ..carmesh::Part::default()
        };
        let whole = carmesh::Model {
            parts: vec![part],
            materials: Vec::new(),
            glb: carmesh::GlbKeep::default(),
        };
        let mut far = 40.0 + 6.0 * size;
        let mut had = shape.triangles.len();
        for share in [2, 4] {
            let simpler = carmesh::simplify_model(&whole, shape.triangles.len() / share);
            let Some(part) = simpler.parts.first() else {
                break;
            };
            let count = part.triangles.len();
            if count == 0 || count * 4 > had * 3 {
                break;
            }
            had = count;
            let triangles: Vec<[u32; 3]> = part.triangles.iter().map(|t| t.v).collect();
            let made = mesh(
                assets,
                material,
                &part.positions,
                &part.normals,
                &part.uvs,
                &triangles,
            )?;
            levels.last_mut().expect("one at least").far = far;
            levels.push(Level {
                far: 1e9,
                meshes: vec![made],
            });
            far *= 3.0;
        }
    }
    Ok(Model { levels })
}

/// A material's pictures go in once for each way they are read.
fn pictures(
    assets: &mut Assets,
    geometry: &Geometry,
    made: &mut Vec<Picture>,
    known: &mut HashMap<(u32, u8), u32>,
    paint: &Paint,
) -> Result<[Option<u32>; 4], Fault> {
    let mut out = [None; 4];
    for (slot, source) in paint.pictures.into_iter().enumerate() {
        let Some(source) = source else { continue };
        // Colour and glow are read alike.
        let kind = if slot == 3 { 0 } else { slot as u8 };
        if let Some(&at) = known.get(&(source, kind)) {
            out[slot] = Some(at);
            continue;
        }
        let p = &geometry.pictures[source as usize];
        let blocks = match kind {
            0 => gtcar::Picture::colour(p.width, p.height, &p.rgba),
            1 => gtcar::Picture::normals(p.width, p.height, &p.rgba),
            _ => gtcar::Picture::surface(p.width, p.height, &p.rgba),
        }
        .map_err(|e| broken("build_picture", e.0))?;
        let format = if kind == 0 {
            PictureFormat::Colour
        } else {
            PictureFormat::Pair
        };
        let data = assets.add(&blocks.blocks).map_err(io)?;
        let at = made.len() as u32;
        made.push(Picture {
            format,
            width: p.width,
            height: p.height,
            data,
        });
        known.insert((source, kind), at);
        out[slot] = Some(at);
    }
    Ok(out)
}

/// `kind` names the sentence for the page; `text` says the rest.
fn broken(kind: &str, text: impl Into<String>) -> Fault {
    Fault {
        kind: kind.into(),
        size: 0.0,
        stops: true,
        place: None,
        text: text.into(),
    }
}

fn io(e: std::io::Error) -> Fault {
    broken(
        "build_io",
        format!("The track file could not be written: {e}"),
    )
}

/// What was built.
pub struct Built {
    pub summary: Summary,
    pub cost: Cost,
}

fn names(en: &str, others: &BTreeMap<String, String>) -> Names {
    let mut names = others.clone();
    names.retain(|_, name| !name.is_empty());
    names.insert("en".into(), en.to_string());
    names
}

/// What the builder is given.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    /// With normals, coordinates and pictures.
    pub geometry: &'a Geometry,
    pub model: &'a crate::Model,
    pub settings: &'a Settings,
    /// One for each time of the settings that has a picture.
    pub skies: &'a [Option<Sky>],
    /// Photo and logo of the menu, when the author chose them; at most 1024 pixels a side.
    pub menu: &'a [Sky],
}

/// Writes `out`, which is only there when all went well. `work` is a folder of its own for what is written on the way.
pub fn build(sources: &Sources, work: &Path, out: &Path) -> Result<Built, Vec<Fault>> {
    let Sources {
        geometry,
        model: road,
        settings,
        ..
    } = *sources;
    let stopping: Vec<Fault> = road.faults.iter().filter(|f| f.stops).cloned().collect();
    if !stopping.is_empty() {
        return Err(stopping);
    }
    let (Some(course), Some(start)) = (&road.course, road.start) else {
        return Err(vec![broken(
            "build_road",
            "The road of this track is not complete yet.",
        )]);
    };
    let mut cost = cost(geometry, settings, road.lamps.len());
    let above: Vec<Fault> = cost.judge().into_iter().filter(|f| f.stops).collect();
    if !above.is_empty() {
        return Err(above);
    }
    std::fs::create_dir_all(work).map_err(|e| vec![io(e)])?;
    let path = work.join("assets");
    let part = work.join("track.part");
    let done = write(sources, course, start, &path, &part).and_then(|summary| {
        if let Some(folder) = out.parent() {
            std::fs::create_dir_all(folder).map_err(io)?;
        }
        std::fs::rename(&part, out).map_err(io)?;
        Ok(summary)
    });
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&part);
    let summary = done.map_err(|f| vec![f])?;
    cost.file_bytes = summary.bytes;
    cost.card_bytes = summary.card_bytes;
    cost.lamps_at_once = summary.lamps_at_once as u64;
    Ok(Built { summary, cost })
}

fn pose((at, ahead): (gttrack::Point, [f32; 3])) -> Pose {
    Pose { at, ahead }
}

/// A racing line as the file has it, with the author's points in order and each once.
fn line(course: &Course, fixed: &[crate::Fixed]) -> Line {
    let (_, solved) = Plan::new(course, fixed);
    let (low, high) = bounds(course);
    let mut held: Vec<Fixed> = fixed
        .iter()
        .filter(|f| (low..=high).contains(&f.at) && f.side.is_finite())
        .map(|f| Fixed {
            at: f.at,
            side: f.side.clamp(0.0, 1.0),
        })
        .collect();
    held.sort_by(|a, b| a.at.total_cmp(&b.at));
    held.dedup_by(|b, a| b.at <= a.at);
    let solved = solved
        .iter()
        .map(|p| LinePoint {
            at: p.at,
            place: p.place,
            radius: p.radius,
            speed: p.speed,
        })
        .collect();
    Line {
        fixed: held,
        solved,
    }
}

/// The metres a camera or a held point may name.
fn bounds(course: &Course) -> (f32, f32) {
    if course.open {
        (
            course.across.first().map_or(0.0, |c| c.at),
            course.across.last().map_or(course.length, |c| c.at),
        )
    } else {
        (0.0, course.length)
    }
}

fn write(
    sources: &Sources,
    course: &Course,
    start: trackmake::road::Gate,
    path: &Path,
    part: &Path,
) -> Result<Summary, Fault> {
    let Sources {
        geometry,
        model: road,
        settings,
        skies,
        menu,
    } = *sources;
    let mut assets = Assets {
        path: path.into(),
        file: BufWriter::new(File::create(path).map_err(io)?),
        at: 0,
    };

    let mut made_pictures = Vec::new();
    let mut known = HashMap::new();
    let mut materials = Vec::with_capacity(geometry.materials.len() + 1);
    let plain = Paint {
        colour: [0.5; 3],
        roughness: 0.8,
        ..Paint::default()
    };
    let unpainted = geometry.meshes.iter().any(|m| m.material.is_none());
    for paint in geometry.materials.iter().chain(unpainted.then_some(&plain)) {
        let [colour, normal, surface, glow] =
            pictures(&mut assets, geometry, &mut made_pictures, &mut known, paint)?;
        materials.push(Material {
            tint: paint.colour.map(|v| v.clamp(0.0, 4.0)),
            // A surface picture is multiplied; glTF's factor is 1 then.
            roughness: paint.roughness.clamp(0.0, 2.0),
            metal: paint.metal.clamp(0.0, 1.0),
            bump: 1.0,
            glow: paint.glow.clamp(0.0, 1.0) * 4.0,
            specular: 0.04,
            cut_out: paint.cut_out,
            two_sided: paint.two_sided,
            leaf: false,
            glow_by_colour: false,
            colour_picture: colour,
            normal_picture: normal,
            surface_picture: surface,
            glow_picture: glow,
        });
    }

    let mut models = Vec::new();
    let mut of_shape: HashMap<u32, u32> = HashMap::new();
    let mut placed = Vec::with_capacity(geometry.placed.len());
    for p in &geometry.placed {
        let shape = &geometry.meshes[p.mesh as usize];
        if shape.triangles.is_empty() {
            continue;
        }
        let at = match of_shape.get(&p.mesh) {
            Some(&at) => at,
            None => {
                let at = models.len() as u32;
                let material = shape.material.unwrap_or(materials.len() as u32 - 1);
                models.push(model(&mut assets, shape, material).map_err(io)?);
                of_shape.insert(p.mesh, at);
                at
            }
        };
        placed.push(Placed {
            model: at,
            matrix: p.matrix,
            tint: [1.0; 3],
        });
    }

    let mut lamps: Vec<Lamp> = Vec::new();
    let of_model = road.lamps.iter().map(|&at| crate::Lamp {
        at,
        ..crate::Lamp::default()
    });
    for lamp in settings.lamps.iter().copied().chain(of_model) {
        let colour = lamp
            .colour
            .map(|v| light((v.clamp(0.0, 1.0) * 255.0).round() as u8));
        lamps.push(Lamp {
            at: lamp.at,
            direction: [0.0, -1.0, 0.0],
            colour,
            strength: lamp.strength.clamp(1.0, 1e6),
            cone: [0.5, 0.05],
            reach: lamp.reach.clamp(1.0, 500.0),
        });
    }

    let own = if settings.times.is_empty() {
        vec![crate::Time::default()]
    } else {
        settings.times.clone()
    };
    let mut times = Vec::with_capacity(own.len());
    for (i, time) in own.iter().enumerate() {
        let plain;
        let sky = match skies.get(i).and_then(Option::as_ref) {
            Some(sky) => sky,
            None => {
                plain = plain_sky(time.night);
                &plain
            }
        };
        let (width, height, data) = sky_of(sky);
        times.push(TimeOfDay {
            names: names(&time.name, &time.names),
            sky: Image {
                width,
                height,
                data: assets.add(&data).map_err(io)?,
            },
            turn: time.turn.to_radians().rem_euclid(std::f32::consts::TAU),
            exposure: time.exposure.clamp(0.001, 1000.0),
            lamps_on: time.lamps,
        });
    }

    const MAP: usize = 512;
    let map = trackmake::map::draw(course, MAP, MAP);
    let map = Image {
        width: MAP as u32,
        height: MAP as u32,
        data: assets.add(&map).map_err(io)?,
    };
    let mut shown = Vec::new();
    for picture in menu.iter().take(4) {
        shown.push(Image {
            width: picture.width,
            height: picture.height,
            data: assets.add(&picture.rgba).map_err(io)?,
        });
    }

    let mut lines = vec![line(course, &settings.fixed)];
    let reverse = settings.reverse && !course.open;
    if reverse {
        let back = trackmake::Input {
            course: course.clone(),
            ..trackmake::Input::default()
        }
        .reversed();
        lines.push(line(&back.course, &[]));
    }
    let (low, high) = bounds(course);
    let set = if settings.cameras.is_empty() {
        cameras(course, &Plan::new(course, &settings.fixed).1)
    } else {
        settings.cameras.clone()
    };
    let cameras = set
        .into_iter()
        .map(|c| Camera {
            at: c.at,
            target: c.target,
            fov: c.fov.clamp(1.0, 150.0),
            from: c.from.clamp(low, high),
            to: c.to.clamp(low, high),
        })
        .collect();

    let gate = |g: trackmake::road::Gate| Gate {
        left: g.left,
        right: g.right,
    };
    let track = Track {
        facts: Facts {
            names: names(&settings.name, &settings.names),
            country: settings.country.clone(),
            ground: match settings.ground {
                Ground::Tarmac => gttrack::Ground::Tarmac,
                Ground::Dirt => gttrack::Ground::Dirt,
                Ground::Snow => gttrack::Ground::Snow,
            },
            reverse,
        },
        road: road.road.clone(),
        walls: road.walls.clone(),
        start: Start {
            line: gate(start),
            finish: road.finish.map(gate),
            grid: grid(course).map(pose),
            pit: road.pit.clone(),
        },
        course: course.clone(),
        lines,
        cameras,
        models,
        placed,
        materials,
        pictures: made_pictures,
        lamps,
        times,
        map,
        menu: shown,
    };
    assets.file.flush().map_err(io)?;
    let mut out = BufWriter::new(File::create(part).map_err(io)?);
    let summary =
        gttrack::write(&track, &mut out).map_err(|e| broken("build_write", e.to_string()))?;
    out.flush().map_err(io)?;
    Ok(summary)
}
