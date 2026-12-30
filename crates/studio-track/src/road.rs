//! The author's model as the road the game drives on: ground by the names, walls, start and finish, pit lane and lamps,
//! with what is wrong and where.

use serde::Serialize;
use studio_import::Geometry;
use trackmake::check::{self, Kind};
use trackmake::course;
use trackmake::join;
use trackmake::road::{Course, Cross, Gate, Point, Road, Triangle, Wall};

use crate::{Means, Settings};

/// A thing of the model.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Object {
    pub name: String,
    pub means: Means,
    /// The author said it; else the name does.
    pub said: bool,
    pub triangles: usize,
}

/// One thing wrong, with its place.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Fault {
    /// `hole`, `gap`, `run_off`, ...: the page words it in the author's language.
    pub kind: String,
    /// What the fault's kind measures.
    pub size: f32,
    /// Without it the track cannot be built.
    pub stops: bool,
    pub place: Option<Point>,
    /// In English, for the command line and the AI connection.
    pub text: String,
}

/// What the road is, as far as it can be made of the model.
pub struct Model {
    pub objects: Vec<Object>,
    /// Ground joined as the maker joins it.
    pub road: Road,
    pub walls: Vec<Wall>,
    pub start: Option<Gate>,
    pub finish: Option<Gate>,
    pub course: Option<Course>,
    /// The middle of the pit lane, in the order of driving.
    pub pit: Vec<Point>,
    /// Places of the model's `lamp_*` things.
    pub lamps: Vec<Point>,
    pub faults: Vec<Fault>,
}

fn fault(
    kind: &str,
    stops: bool,
    size: f32,
    place: Option<Point>,
    text: impl Into<String>,
) -> Fault {
    Fault {
        kind: kind.into(),
        size,
        stops,
        place,
        text: text.into(),
    }
}

/// The sentence of a fault of `trackmake::check`, in English.
fn sentence(kind: Kind, size: f32) -> (&'static str, String) {
    match kind {
        Kind::Hole => (
            "hole",
            format!("Ground is missing inside the road: {size:.1} square metres."),
        ),
        Kind::Gap => (
            "gap",
            format!("Two pieces of the road do not meet: {size:.2} m between them."),
        ),
        Kind::Step => (
            "step",
            format!("Two pieces meet at different heights: {size:.2} m."),
        ),
        Kind::UpsideDown => (
            "upside_down",
            format!("A face is turned downwards ({size:.1} square metres). Turn its normal up."),
        ),
        Kind::NoArea => ("no_area", "A face without area.".into()),
        Kind::TooManyTriangles => (
            "too_many_triangles",
            format!("The road has too many triangles or too much ground ({size:.0})."),
        ),
        Kind::TooManyPoints => (
            "too_many_points",
            format!("The road has too many corners ({size:.0})."),
        ),
        Kind::TooManyWalls => ("too_many_walls", format!("Too many walls ({size:.0}).")),
        Kind::Steep => (
            "steep",
            format!("The ground is too steep: {size:.0} degrees."),
        ),
        Kind::WallGap => ("wall_gap", format!("A gap of {size:.1} m in a wall.")),
        Kind::WallCrossing => ("wall_crossing", format!("Two walls cross by {size:.1} m.")),
        Kind::NoWall => (
            "no_wall",
            format!("Ground without a wall within {size:.0} m."),
        ),
        Kind::Length => (
            "length",
            format!("The track is {size:.0} m long; 500 m to 30 km are allowed."),
        ),
        Kind::Bend => (
            "bend",
            format!("A bend is {size:.1} m tighter than the 8 m radius the opponents can take."),
        ),
        Kind::Narrow => (
            "narrow",
            format!("The road is {size:.1} m narrower than 5 m."),
        ),
        Kind::MissingRoad => (
            "missing_road",
            format!("The road is {size:.1} m narrower than 3 m."),
        ),
        Kind::Climb => ("climb", format!("A climb of {size:.0} %.")),
        Kind::TwoPlaces => (
            "two_places",
            format!("Two stretches of road are {size:.1} m too close to tell apart."),
        ),
        Kind::Jump => ("jump", format!("The way of the road jumps {size:.0} m.")),
        Kind::StartOffRoad => (
            "start_off_road",
            "The start line is not on the road.".into(),
        ),
    }
}

impl Fault {
    fn of(found: check::Fault) -> Fault {
        let (kind, text) = sentence(found.kind, found.size);
        fault(kind, found.stops, found.size, Some(found.place), text)
    }
}

/// The way round, or from `start` to `finish`, with the lines as it takes them. A strip across the road does not say
/// which way it is driven: on a circuit the author does (`turned`); from A to B only one way leads from line to line,
/// and each line is tried both ways.
fn way(
    ground: &Road,
    walls: &[Wall],
    start: Gate,
    finish: Option<Gate>,
) -> Result<(Course, Gate, Option<Gate>), trackmake::road::Fault> {
    let other = |g: Gate| Gate {
        left: g.right,
        right: g.left,
    };
    let Some(finish) = finish else {
        return course::find(ground, walls, start, None).map(|c| (c, start, None));
    };
    let mut why: Option<trackmake::road::Fault> = None;
    for (start, finish) in [
        (start, finish),
        (start, other(finish)),
        (other(start), finish),
        (other(start), other(finish)),
    ] {
        match course::find(ground, walls, start, Some(finish)) {
            Ok(found) => return Ok((found, start, Some(finish))),
            // A line taken the wrong way only says that nothing leads there: what else is wrong says more.
            Err(e) => {
                if why
                    .as_ref()
                    .is_none_or(|w| w.code == "no_way_to_finish" && e.code != "no_way_to_finish")
                {
                    why = Some(e);
                }
            }
        }
    }
    Err(why.expect("four were tried"))
}

/// Why no way was found, under the name the maker gives the sentence.
fn course_fault(e: trackmake::road::Fault) -> Fault {
    let kind = if e.code.is_empty() { "course" } else { e.code };
    // The one sentence of the maker with a number of this track: its length.
    let size = e.text.split_whitespace().find_map(|w| w.parse().ok());
    fault(kind, true, size.unwrap_or(0.0), e.at, e.text)
}

/// The two ends of a strip laid across the road: the ends of its longest way, seen from above.
fn across(points: &[Point]) -> Option<Gate> {
    let n = points.len() as f32;
    if points.len() < 2 {
        return None;
    }
    let middle: [f32; 3] = std::array::from_fn(|a| points.iter().map(|p| p[a]).sum::<f32>() / n);
    let (mut xx, mut xz, mut zz) = (0.0f32, 0.0, 0.0);
    for p in points {
        let (x, z) = (p[0] - middle[0], p[2] - middle[2]);
        (xx, xz, zz) = (xx + x * x, xz + x * z, zz + z * z);
    }
    let angle = 0.5 * (2.0 * xz).atan2(xx - zz);
    let way = [angle.cos(), angle.sin()];
    let (low, high) = points.iter().fold((0.0f32, 0.0f32), |(low, high), p| {
        let along = (p[0] - middle[0]) * way[0] + (p[2] - middle[2]) * way[1];
        (low.min(along), high.max(along))
    });
    let end = |t: f32| [middle[0] + way[0] * t, middle[1], middle[2] + way[1] * t];
    (high - low > 0.5).then(|| Gate {
        left: end(low),
        right: end(high),
    })
}

fn flat2(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)
}

/// The middle of the pit lane: its points, taken by the places along the course beside them.
fn pit_lane(course: &Course, points: &[Point]) -> Vec<Point> {
    let n = course.across.len();
    if n == 0 || points.is_empty() {
        return Vec::new();
    }
    let mut sums = vec![([0.0f32; 3], 0.0f32); n];
    for &p in points {
        let near = (0..n).min_by(|&a, &b| {
            flat2(course.across[a].middle, p).total_cmp(&flat2(course.across[b].middle, p))
        });
        let (sum, count) = &mut sums[near.unwrap_or(0)];
        *sum = std::array::from_fn(|a| sum[a] + p[a]);
        *count += 1.0;
    }
    let mut taken: Vec<usize> = (0..n).filter(|&i| sums[i].1 > 0.0).collect();
    // On a ring a lane beside the start line goes over the end of the list: it begins behind the widest jump.
    if !course.open && taken.len() > 1 {
        let gap = |i: usize| (taken[(i + 1) % taken.len()] + n - taken[i]) % n;
        let widest = (0..taken.len()).max_by_key(|&i| gap(i)).unwrap_or(0);
        let first = (widest + 1) % taken.len();
        taken.rotate_left(first);
    }
    let mut lane: Vec<Point> = taken
        .iter()
        .map(|&i| sums[i].0.map(|v| v / sums[i].1))
        .collect();
    if lane.len() > gttrack::limits::MAX_PIT_POINTS as usize || lane.len() < 2 {
        lane.clear();
    }
    lane
}

/// Walls along both edges of the road, `beside` metres out, for a model without any.
fn drawn_walls(course: &Course, beside: f32) -> Vec<Wall> {
    let out = |from: Point, edge: Point| {
        let (x, z) = (edge[0] - from[0], edge[2] - from[2]);
        let long = x.hypot(z).max(1e-3);
        [
            edge[0] + x / long * beside,
            edge[1],
            edge[2] + z / long * beside,
        ]
    };
    let side = |pick: fn(&Cross) -> Point| Wall {
        points: course
            .across
            .iter()
            .map(|c| out(c.middle, pick(c)))
            .collect(),
        closed: !course.open,
    };
    vec![side(|c| c.left), side(|c| c.right)]
}

/// The road of `geometry` as the author's `settings` mean it.
pub fn road(geometry: &Geometry, settings: &Settings) -> Model {
    let mut objects: Vec<Object> = geometry
        .objects
        .iter()
        .map(|name| {
            let said = settings.objects.get(name);
            Object {
                name: name.clone(),
                means: said.copied().unwrap_or_else(|| Means::of_name(name)),
                said: said.is_some(),
                triangles: 0,
            }
        })
        .collect();
    let mut faults = Vec::new();
    let mut ground = Road::default();
    let (mut walls, mut start, mut finish, mut pit) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut lamps = Vec::new();
    // Far more than the game takes: the check says so, and nothing is grown without end.
    let most = 4 * gttrack::limits::MAX_ROAD as usize;
    for placed in &geometry.placed {
        let mesh = &geometry.meshes[placed.mesh as usize];
        let object = &mut objects[placed.object as usize];
        object.triangles += mesh.triangles.len();
        let points = || mesh.points.iter().map(|&p| placed.apply(p));
        let corners = |t: &[u32; 3]| t.map(|c| placed.apply(mesh.points[c as usize]));
        match object.means {
            Means::Wall if walls.len() + mesh.triangles.len() <= most => {
                walls.extend(mesh.triangles.iter().map(corners))
            }
            Means::Start if start.len() < most => start.extend(points()),
            Means::Finish if finish.len() < most => finish.extend(points()),
            Means::Lamp => {
                let n = mesh.points.len().max(1) as f32;
                let sum = points().fold([0.0f32; 3], |s, p| std::array::from_fn(|a| s[a] + p[a]));
                if lamps.len() <= gttrack::limits::MAX_LAMPS as usize {
                    lamps.push(sum.map(|v| v / n));
                }
            }
            means => {
                if let Some(surface) = means.surface()
                    && ground.triangles.len() + mesh.triangles.len() <= most
                {
                    let first = ground.points.len() as u32;
                    ground.points.extend(points());
                    ground
                        .triangles
                        .extend(mesh.triangles.iter().map(|t| Triangle {
                            corners: t.map(|c| first + c),
                            surface,
                        }));
                    if means == Means::Pit {
                        pit.extend(points());
                    }
                }
            }
        }
    }
    // The check looks at the author's faces as they are: joining turns a face that looks down.
    let authored = ground;
    let ground = join::mesh(&authored);
    let mut walls = join::walls(&walls);
    let gate = |strip: &[Point], turned: bool| {
        across(strip).map(|g| {
            if turned {
                Gate {
                    left: g.right,
                    right: g.left,
                }
            } else {
                g
            }
        })
    };
    let start = gate(&start, settings.turned);
    let finish = if settings.open {
        gate(&finish, settings.turned)
    } else {
        None
    };
    let mut course = None;
    // As the way takes them.
    let mut lines = (start, finish);
    let paved = ground.triangles.iter().any(|t| t.surface.is_road());
    if !paved {
        faults.push(fault("no_road", true, 0.0, None, "The model has no road. Name it `road` (or `road_dirt`, `road_snow`) in Blender, or say which object it is."));
    } else {
        faults.extend(check::ground(&authored, &walls).into_iter().map(Fault::of));
        if start.is_none() {
            faults.push(fault("no_start", true, 0.0, None, "There is no start line. Lay a flat strip across road and pit lane and name it `start`."));
        }
        if settings.open && finish.is_none() {
            faults.push(fault(
                "no_finish",
                true,
                0.0,
                None,
                "A track from A to B needs a finish line: a strip across the road named `finish`.",
            ));
        }
    }
    if let Some(start) = start
        && paved
        && (finish.is_some() || !settings.open)
    {
        let found = way(&ground, &walls, start, finish);
        if let Ok((_, way_start, way_finish)) = &found {
            (lines.0, lines.1) = (Some(*way_start), *way_finish);
        }
        let start = lines.0.unwrap_or(start);
        faults.extend(check::start(&ground, start.left, start.right).map(Fault::of));
        match found {
            Ok((found, ..)) => {
                faults.extend(check::course(&found).into_iter().map(Fault::of));
                if walls.is_empty() {
                    walls = drawn_walls(&found, settings.walls.clamp(0.0, 30.0));
                    faults.retain(|f| f.kind != "no_wall");
                }
                course = Some(found);
            }
            Err(e) => faults.push(course_fault(e)),
        }
    }
    faults.sort_by_key(|f| !f.stops);
    let pit = course.as_ref().map_or_else(Vec::new, |c| pit_lane(c, &pit));
    Model {
        objects,
        road: ground,
        walls,
        start: lines.0,
        finish: lines.1,
        course,
        pit,
        lamps,
        faults,
    }
}
