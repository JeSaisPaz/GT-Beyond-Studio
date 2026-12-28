//! A whole car put together from the game's files.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::Error;
use crate::bytes::Bytes;
use crate::model::{Cover, Model, Strip, Surface, Vertex, unit};
use crate::picture::{Picture, Source};

/// Far more than the game's largest car needs, for files that lie.
const MAX_DOTS: usize = 32 << 20;
const MAX_COLOURS: usize = 64;
const MAX_MATERIALS: usize = 4096;

/// A car in the Studio's space.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// Names of the colours the car comes in; each material has one look, or one for each colour.
    pub colours: Vec<String>,
    pub pictures: Vec<Picture>,
    pub materials: Vec<Material>,
    pub nodes: Vec<Node>,
    /// Front left, front right, rear left, rear right.
    pub wheels: Vec<Wheel>,
    /// Where the driver's eyes are.
    pub eye: Option<[f32; 3]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub name: String,
    pub kind: MaterialKind,
    pub alpha: Alpha,
    pub double_sided: bool,
    /// Whether the picture goes on beyond its edges, across and down.
    pub repeats: [bool; 2],
    pub rough: f32,
    pub looks: Vec<Look>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub picture: Option<usize>,
    /// Multiplies the picture; as light, not as stored.
    pub colour: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    /// A shining surface of the body.
    Paint,
    Glass,
    Light,
    /// What shines on a wheel.
    Metal,
    /// The tyre.
    Rubber,
    /// Everything that cannot be told.
    Plastic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Alpha {
    Solid,
    Cutout,
    Blend,
}

/// What a part is, in the words of `car.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Body,
    Glass,
    HeadLight,
    TailLight,
    BrakeLight,
    Wheel,
    Interior,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Unique in the scene.
    pub name: String,
    pub part: Part,
    /// 0 is the near model; higher ones are drawn from farther away.
    pub level: usize,
    pub place: [f32; 3],
    pub meshes: Vec<Mesh>,
}

/// Triangles of one material.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub material: usize,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Empty when the material has no picture.
    pub uvs: Vec<[f32; 2]>,
    /// Empty when the points have no colour of their own.
    pub colours: Vec<[u8; 4]>,
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wheel {
    /// `fl`, `fr`, `rl` or `rr`.
    pub name: String,
    pub centre: [f32; 3],
    pub radius: f32,
    pub width: f32,
    /// Names of its nodes.
    pub parts: Vec<String>,
}

/// Where the wheels stand, from the game's tables, in metres.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stance {
    pub wheelbase: f32,
    /// Front and rear.
    pub track: [f32; 2],
}

/// One car from its files of `car/hq` or `car/race` (`body`), `wheel/hq` or `wheel/race`, `car/interior` and
/// `car/info`. An interior is drawn with the pictures of the body in `car/race`, so give that body with it.
/// Where the wheels stand is not in these files: it is measured at the wheel arches.
pub fn read_car(body: &[u8], wheel: &[u8], interior: Option<&[u8]>, info: &[u8]) -> Result<Scene, Error> {
    let mut builder = Builder::default();
    builder.body(body, 0)?;
    // Before the interior, which would be in the way of measuring.
    builder.wheels(wheel, 0, None)?;
    if let Some(interior) = interior {
        builder.interior(interior, body)?;
    }
    builder.finish(info)
}

/// A model with the file its pictures come from; `id` tells the files of a car apart.
#[derive(Clone, Copy)]
struct Dressed<'a> {
    model: Model<'a>,
    skin: Model<'a>,
    id: usize,
}

#[derive(Default)]
pub(crate) struct Builder {
    colours: usize,
    dots: usize,
    files: usize,
    pictures: Vec<Picture>,
    /// The least alpha in each picture.
    clearest: Vec<u8>,
    /// By file, source and what the alpha is used for.
    known_pictures: HashMap<(usize, Source, Cover), usize>,
    materials: Vec<Material>,
    known_materials: BTreeMap<(usize, Surface, Part), usize>,
    nodes: Vec<Node>,
    wheels: Vec<Wheel>,
    /// Boxes around the brake lights, in the game's space.
    lamps: Vec<([f32; 3], [f32; 3])>,
    /// The surface of the wheel in hand that reaches farthest out.
    tyre: Option<Surface>,
}

impl Builder {
    fn open<'a>(&mut self, file: &'a [u8], skin: &'a [u8]) -> Result<Dressed<'a>, Error> {
        let model = Model::new(file)?;
        if model.colours() == 0 || model.colours() > MAX_COLOURS {
            return Err(Error::damaged(format!("{} colours", model.colours())));
        }
        self.files += 1;
        Ok(Dressed { model, skin: Model::new(skin)?, id: self.files })
    }

    /// The body as `level`; the simpler body in the same file, if there is one, as the next.
    pub fn body(&mut self, file: &[u8], level: usize) -> Result<(), Error> {
        let body = self.open(file, file)?;
        self.colours = self.colours.max(body.model.colours());
        // Node 0 is the car, 1 to 4 are its shadows, 5 is the car from afar (`car/race` only).
        for (node, level) in [(0, level), (5, level + 1)] {
            if node >= body.model.nodes() {
                break;
            }
            let strips = body.model.draw(node, &body.skin, false)?;
            let braking = braking(&body, node)?;
            let [side, top, front, rear] = strips
                .iter()
                .flat_map(|s| &s.vertices)
                .fold([0.0f32; 4], |[s, t, f, r], v| {
                    let [x, y, z] = v.position;
                    [s.max(x.abs()), t.max(y), f.max(-z), r.max(z)]
                });
            let mut parts: BTreeMap<Part, Vec<Strip>> = BTreeMap::new();
            for strip in strips {
                let Surface { cover, reflects, .. } = strip.surface;
                let all = |test: &dyn Fn(&Vertex) -> bool| strip.vertices.iter().all(test);
                let part = if changes(&strip, &braking) || self.is_lamp(&strip) {
                    Part::BrakeLight
                } else if reflects && matches!(cover, Cover::Blend | Cover::Blend2) {
                    // Glass below the windows at either end covers a light.
                    if all(&|v| v.position[1] < 0.62 * top && -v.position[2] > 0.55 * front) {
                        Part::HeadLight
                    } else if all(&|v| v.position[1] < 0.72 * top && v.position[2] > 0.7 * rear && v.position[0].abs() > 0.3 * side) {
                        Part::TailLight
                    } else {
                        Part::Glass
                    }
                } else {
                    Part::Body
                };
                parts.entry(part).or_default().push(strip);
            }
            for (part, strips) in parts {
                let name = format!("{}{}", part.name(), far(level));
                self.add(body, name, part, level, [0.0; 3], strips, true)?;
            }
        }
        Ok(())
    }

    /// Notes where the brake lights of `file` are: the body of `car/hq` often does not tell them apart.
    pub fn lamps_of(&mut self, file: &[u8]) -> Result<(), Error> {
        let body = self.open(file, file)?;
        let braking = braking(&body, 0)?;
        let strips = body.model.draw(0, &body.skin, false)?;
        self.lamps = strips.iter().filter(|s| changes(s, &braking)).take(256).map(extent).collect();
        Ok(())
    }

    fn is_lamp(&self, strip: &Strip) -> bool {
        let (low, high) = extent(strip);
        self.lamps.iter().any(|(from, to)| (0..3).all(|i| low[i] > from[i] - 0.02 && high[i] < to[i] + 0.02))
    }

    /// The interior, with the pictures of the body in `car/race`.
    pub fn interior(&mut self, file: &[u8], skin: &[u8]) -> Result<(), Error> {
        let interior = self.open(file, skin)?;
        // Node 0 is the cabin; 3 and 4 are the mirrors, whose picture the game makes while driving.
        let strips = interior.model.draw(0, &interior.skin, false)?;
        self.add(interior, "interior".to_string(), Part::Interior, 0, [0.0; 3], strips, true)
    }

    /// The four wheels as `level`, standing as `stance` says or, without it, where the body has room for them.
    pub fn wheels(&mut self, file: &[u8], level: usize, stance: Option<Stance>) -> Result<(), Error> {
        let wheel = self.open(file, file)?;
        let mut wheels = Vec::new();
        for node in 0..4 {
            let strips = wheel.model.draw(node, &wheel.skin, false)?;
            let points = || strips.iter().flat_map(|s| &s.vertices).map(|v| v.position);
            let radius = points().map(|p| p[1].hypot(p[2])).fold(0.0, f32::max);
            let (low, high) = points().map(|p| p[0]).fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(x), h.max(x)));
            if radius <= 0.0 {
                return Err(Error::damaged("a wheel without triangles"));
            }
            wheels.push((strips, radius, low, high));
        }
        let stance = stance.unwrap_or_else(|| {
            self.measure_stance([wheels[0].1, wheels[2].1], [wheels[0].3 - wheels[0].2, wheels[2].3 - wheels[2].2])
        });
        for (node, (mut strips, radius, low, high)) in wheels.into_iter().enumerate() {
            // The file has the hub's inner face near 0; a wheel turns about its middle.
            for vertex in strips.iter_mut().flat_map(|s| &mut s.vertices) {
                vertex.position[0] -= (low + high) / 2.0;
            }
            let reach = |s: &Strip| s.vertices.iter().map(|v| v.position[1].hypot(v.position[2])).fold(0.0, f32::max);
            self.tyre = strips.iter().max_by(|a, b| reach(a).total_cmp(&reach(b))).map(|s| s.surface);
            let name = ["fl", "fr", "rl", "rr"][node];
            let (left, front) = (node % 2 == 0, node < 2);
            let centre = [
                stance.track[usize::from(!front)] / 2.0 * if left { 1.0 } else { -1.0 },
                radius,
                stance.wheelbase / 2.0 * if front { 1.0 } else { -1.0 },
            ];
            let part = format!("wheel_{name}{}", far(level));
            // The game turns the right wheels half round.
            self.add(wheel, part.clone(), Part::Wheel, level, centre, strips, left)?;
            if level == 0 {
                self.wheels.push(Wheel { name: name.to_string(), centre, radius, width: high - low, parts: vec![part] });
            }
        }
        Ok(())
    }

    /// The middle of the axles is at 0 in every body, so one number places all wheels along the car: the one
    /// that leaves the most room between them and the sides of the body. Front values first.
    fn measure_stance(&self, radius: [f32; 2], width: [f32; 2]) -> Stance {
        let points = || self.nodes.iter().filter(|n| n.level == 0).flat_map(|n| &n.meshes).flat_map(|m| &m.positions);
        let half = points().map(|p| p[0].abs()).fold(0.0, f32::max);
        let ends = points().fold([0.0f32; 2], |[f, r], p| [f.max(p[2]), r.max(-p[2])]);
        let sides: Vec<_> = points().filter(|p| p[0].abs() > 0.8 * half && p[1] < 1.0).collect();
        // Distance of the nearest point of the sides from the front (0) or the rear (1) wheel's middle.
        let away = |p: &[f32; 3], end: usize, at: f32| (p[1] - radius[end]).hypot(if end == 0 { p[2] - at } else { p[2] + at });
        let room = |end: usize, at: f32| sides.iter().map(|p| away(p, end, at)).fold(f32::MAX, f32::min);
        // The game's wheelbases are 0.50 to 0.73 of the length.
        let length = (ends[0] + ends[1]).min(50.0);
        let (mut at, mut best) = (0.29 * length, 0.0);
        let mut try_at = 0.25 * length;
        while try_at < 0.365 * length {
            let room = (room(0, try_at) / radius[0]).min(room(1, try_at) / radius[1]);
            if room > best {
                (at, best) = (try_at, room);
            }
            try_at += 0.005;
        }
        let track = [0, 1].map(|end| {
            let near = room(end, at) + 0.05;
            let lip = sides.iter().filter(|p| away(p, end, at) < near).map(|p| p[0].abs()).fold(0.0, f32::max);
            // The game's own tables put the tyre's outer face 16 mm inside the arch, on average.
            (2.0 * lip - width[end] - 0.033).max(half)
        });
        Stance { wheelbase: 2.0 * at, track }
    }

    /// `info`: the car's file of `car/info`.
    pub fn finish(self, info: &[u8]) -> Result<Scene, Error> {
        Ok(Scene {
            eye: eye(info)?,
            colours: (1..=self.colours).map(|n| format!("Colour {n}")).collect(),
            pictures: self.pictures,
            materials: self.materials,
            nodes: self.nodes,
            wheels: self.wheels,
        })
    }

    /// `turned`: the game's cars drive towards -Z, ours towards +Z.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        from: Dressed,
        name: String,
        part: Part,
        level: usize,
        place: [f32; 3],
        strips: Vec<Strip>,
        turned: bool,
    ) -> Result<(), Error> {
        let mut meshes: BTreeMap<usize, Welded> = BTreeMap::new();
        for strip in strips {
            let material = match self.known_materials.get(&(from.id, strip.surface, part)) {
                Some(&material) => material,
                None => self.material(from, strip.surface, part)?,
            };
            meshes.entry(material).or_default().strip(&strip.vertices, turned);
        }
        let meshes = meshes.into_iter().map(|(material, welded)| welded.mesh(material)).filter(|m| !m.triangles.is_empty()).collect();
        self.nodes.push(Node { name, part, level, place, meshes });
        Ok(())
    }

    fn material(&mut self, from: Dressed, surface: Surface, part: Part) -> Result<usize, Error> {
        if self.materials.len() >= MAX_MATERIALS {
            return Err(Error::damaged("too many materials"));
        }
        let mut looks = Vec::with_capacity(self.colours);
        let mut power = 1.0;
        for colour in 0..self.colours {
            let shine = surface.material.map(|m| from.model.shine(m, colour)).transpose()?;
            power = shine.map_or(power, |s| s.power);
            let picture = surface.picture.map(|p| self.picture(from, p, colour, surface.cover)).transpose()?;
            looks.push(Look { picture, colour: shine.map_or([1.0; 3], |s| s.diffuse.map(light)) });
        }
        if looks.iter().all(|look| *look == looks[0]) {
            looks.truncate(1);
        }
        let clearest = looks.iter().filter_map(|l| l.picture).map(|p| self.clearest[p]).min().unwrap_or(255);
        let alpha = match surface.cover {
            Cover::Solid => Alpha::Solid,
            Cover::Cutout if clearest == 0 => Alpha::Cutout,
            Cover::Cutout => Alpha::Solid,
            _ if clearest < 255 => Alpha::Blend,
            _ => Alpha::Solid,
        };
        let kind = match part {
            Part::Glass => MaterialKind::Glass,
            Part::HeadLight | Part::TailLight | Part::BrakeLight => MaterialKind::Light,
            Part::Body if surface.reflects => MaterialKind::Paint,
            Part::Wheel if self.tyre == Some(surface) => MaterialKind::Rubber,
            Part::Wheel if surface.reflects => MaterialKind::Metal,
            _ => MaterialKind::Plastic,
        };
        let index = self.materials.len();
        self.materials.push(Material {
            name: format!("{} {}", kind.name(), index + 1),
            kind,
            alpha,
            double_sided: surface.double_sided,
            repeats: surface.picture.map_or(Ok([false; 2]), |p| from.skin.repeats(usize::from(p)))?,
            rough: match kind {
                MaterialKind::Rubber => 0.9,
                _ if surface.reflects => 0.2,
                _ => (2.0 / (power + 2.0)).sqrt(),
            },
            looks,
        });
        self.known_materials.insert((from.id, surface, part), index);
        Ok(index)
    }

    fn picture(&mut self, from: Dressed, index: u16, colour: usize, cover: Cover) -> Result<usize, Error> {
        let source = from.skin.source(index, colour)?;
        if let Some(&known) = self.known_pictures.get(&(from.id, source, cover)) {
            return Ok(known);
        }
        let mut picture = from.skin.picture(source)?;
        self.dots += picture.rgba.len() / 4;
        if self.dots > MAX_DOTS {
            return Err(Error::damaged("too many pictures"));
        }
        for dot in picture.rgba.chunks_exact_mut(4) {
            match cover {
                Cover::Solid => dot[3] = 255,
                Cover::Cutout => dot[3] = if dot[3] == 0 { 0 } else { 255 },
                Cover::Blend => {}
                Cover::Blend2 => dot[3] = dot[3].saturating_mul(2),
                // Light that is added: bright dots cover, dark ones do not.
                Cover::Add => {
                    let most = dot[..3].iter().copied().max().unwrap_or(0).max(1);
                    for part in &mut dot[..3] {
                        *part = (u16::from(*part) * 255 / u16::from(most)) as u8;
                    }
                    dot[3] = (u16::from(most) * u16::from(dot[3].saturating_mul(2)) / 255) as u8;
                }
            }
        }
        self.clearest.push(picture.rgba.chunks_exact(4).map(|dot| dot[3]).min().unwrap_or(255));
        self.pictures.push(picture);
        self.known_pictures.insert((from.id, source, cover), self.pictures.len() - 1);
        Ok(self.pictures.len() - 1)
    }
}

/// The driver's eyes: camera 26 of the car. The file has the way from there to the car's origin.
fn eye(info: &[u8]) -> Result<Option<[f32; 3]>, Error> {
    const DRIVER: usize = 26;
    let b = Bytes(info);
    if !info.starts_with(b"CAR4") {
        return Err(Error::damaged("the file about the car is another one"));
    }
    let main = b.at(0x10)?;
    let (cameras, at) = (b.at(main + 0x40)?, b.at(main + 0x44)?);
    if cameras <= DRIVER {
        return Ok(None);
    }
    let [x, y, z] = b.floats(at + DRIVER * 0x20)?;
    Ok(Some([x, -y, z]).filter(|p| p.iter().all(|v| v.abs() < 50.0) && p[1] > 0.0))
}

/// Ending of a node's name in the simpler models.
fn far(level: usize) -> String {
    if level == 0 { String::new() } else { format!("_far{level}") }
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Part::Body => "body",
            Part::Glass => "glass",
            Part::HeadLight => "head_light",
            Part::TailLight => "tail_light",
            Part::BrakeLight => "brake_light",
            Part::Wheel => "wheel",
            Part::Interior => "interior",
        }
    }
}

impl MaterialKind {
    fn name(self) -> &'static str {
        match self {
            MaterialKind::Paint => "Paint",
            MaterialKind::Glass => "Glass",
            MaterialKind::Light => "Light",
            MaterialKind::Metal => "Metal",
            MaterialKind::Rubber => "Rubber",
            MaterialKind::Plastic => "Plain",
        }
    }
}

/// A stored colour (sRGB) as light.
pub(crate) fn light(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Every point the car has while braking, with its picture and material.
type Braking = HashSet<([u32; 3], Option<u16>, Option<u16>)>;

fn braking(body: &Dressed, node: usize) -> Result<Braking, Error> {
    let strips = body.model.draw(node, &body.skin, true)?;
    Ok(strips.iter().flat_map(|s| s.vertices.iter().map(|v| (bits(v), s.surface.picture, s.surface.material))).collect())
}

/// Whether a strip looks different while braking: then it is a brake light.
fn changes(strip: &Strip, braking: &Braking) -> bool {
    strip.vertices.iter().all(|v| !braking.contains(&(bits(v), strip.surface.picture, strip.surface.material)))
}

/// The least and the greatest coordinates.
fn extent(strip: &Strip) -> ([f32; 3], [f32; 3]) {
    strip.vertices.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(low, high), v| {
        ([0, 1, 2].map(|i| v.position[i].min(low[i])), [0, 1, 2].map(|i| v.position[i].max(high[i])))
    })
}

fn bits(vertex: &Vertex) -> [u32; 3] {
    vertex.position.map(f32::to_bits)
}

/// Joins strips into triangles over shared points.
#[derive(Default)]
struct Welded {
    known: HashMap<[u32; 9], u32>,
    points: Vec<Vertex>,
    triangles: Vec<[u32; 3]>,
}

impl Welded {
    fn strip(&mut self, strip: &[Vertex], turned: bool) {
        let turn = |p: [f32; 3]| if turned { [-p[0], p[1], -p[2]] } else { p };
        let indexes: Vec<u32> = strip
            .iter()
            .map(|v| {
                let v = Vertex { position: turn(v.position), normal: v.normal.map(turn), ..*v };
                let ([x, y, z], [i, j, k], [s, t]) = (v.position, v.normal.unwrap_or_default(), v.uv.unwrap_or_default());
                let key = [x, y, z, i, j, k, s, t].map(f32::to_bits);
                let colour = v.colour.map_or(0, u32::from_le_bytes);
                let key = std::array::from_fn(|n| *key.get(n).unwrap_or(&colour));
                *self.known.entry(key).or_insert_with(|| {
                    self.points.push(v);
                    self.points.len() as u32 - 1
                })
            })
            .collect();
        for (i, corner) in indexes.windows(3).enumerate() {
            let [a, b, c] = [corner[0], corner[1], corner[2]];
            if a != b && b != c && a != c {
                self.triangles.push(if i % 2 == 0 { [a, b, c] } else { [b, a, c] });
            }
        }
    }

    fn mesh(self, material: usize) -> Mesh {
        let points = &self.points;
        let mut normals = vec![[0.0f32; 3]; points.len()];
        // Surfaces that the game draws without light have no normals: take them from the triangles.
        for t in &self.triangles {
            let [a, b, c] = t.map(|i| points[i as usize].position);
            let (u, v) = ([0, 1, 2].map(|i| b[i] - a[i]), [0, 1, 2].map(|i| c[i] - a[i]));
            for &corner in t {
                for (i, part) in normals[corner as usize].iter_mut().enumerate() {
                    *part += u[(i + 1) % 3] * v[(i + 2) % 3] - u[(i + 2) % 3] * v[(i + 1) % 3];
                }
            }
        }
        Mesh {
            material,
            positions: points.iter().map(|p| p.position).collect(),
            normals: points.iter().zip(normals).map(|(p, own)| p.normal.unwrap_or_else(|| unit(own))).collect(),
            uvs: points.iter().filter_map(|p| p.uv).collect(),
            colours: points.iter().filter_map(|p| p.colour).collect(),
            triangles: self.triangles,
        }
    }
}
