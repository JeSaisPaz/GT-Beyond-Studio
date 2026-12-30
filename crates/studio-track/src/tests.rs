//! A ring of 754 m made here: road, grass, walls, a start strip.

use std::f64::consts::TAU;

use gttrack::{Job, Reader};
use studio_import::{Geometry, Paint, Pixels, Placing, Shape};

use crate::{Cost, Means, Settings, Sources, build, road};

const R: f64 = 120.0;
const SEGMENTS: usize = 96;

fn at(r: f64, i: usize, y: f32) -> [f32; 3] {
    let angle = TAU * i as f64 / SEGMENTS as f64;
    [
        (r * libm::cos(angle)) as f32,
        y,
        (r * libm::sin(angle)) as f32,
    ]
}

fn add(g: &mut Geometry, name: &str, points: Vec<[f32; 3]>, triangles: Vec<[u32; 3]>) {
    let n = points.len();
    let object = g.objects.len() as u32;
    g.objects.push(name.into());
    g.placed.push(Placing {
        object,
        mesh: g.meshes.len() as u32,
        matrix: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
    });
    g.meshes.push(Shape {
        material: Some(0),
        normals: vec![[0.0, 1.0, 0.0]; n],
        uvs: points.iter().map(|p| [p[0] / 8.0, p[2] / 8.0]).collect(),
        points,
        triangles,
    });
}

/// A flat band between the radii `inner` and `outer`, facing up.
fn band(g: &mut Geometry, name: &str, inner: f64, outer: f64) {
    let points = (0..SEGMENTS)
        .flat_map(|i| [at(inner, i, 0.0), at(outer, i, 0.0)])
        .collect();
    let triangles = (0..SEGMENTS as u32)
        .flat_map(|i| {
            let (a, b) = (2 * i, 2 * ((i + 1) % SEGMENTS as u32));
            [[a, b, a + 1], [a + 1, b, b + 1]]
        })
        .collect();
    add(g, name, points, triangles);
}

fn wall(g: &mut Geometry, name: &str, r: f64) {
    let points = (0..SEGMENTS)
        .flat_map(|i| [at(r, i, 0.0), at(r, i, 1.0)])
        .collect();
    let triangles = (0..SEGMENTS as u32)
        .flat_map(|i| {
            let (a, b) = (2 * i, 2 * ((i + 1) % SEGMENTS as u32));
            [[a, b, a + 1], [a + 1, b, b + 1]]
        })
        .collect();
    add(g, name, points, triangles);
}

fn ring() -> Geometry {
    let mut g = Geometry {
        materials: vec![Paint {
            name: "tar".into(),
            colour: [0.5; 3],
            roughness: 0.8,
            pictures: [Some(0), None, None, None],
            ..Paint::default()
        }],
        pictures: vec![Pixels {
            width: 8,
            height: 8,
            rgba: vec![128; 256],
        }],
        ..Geometry::default()
    };
    band(&mut g, "grass_inner", R - 10.0, R - 5.0);
    band(&mut g, "road", R - 5.0, R + 5.0);
    band(&mut g, "grass", R + 5.0, R + 10.0);
    wall(&mut g, "wall_in", R - 10.0);
    wall(&mut g, "wall_out", R + 10.0);
    // Across road and grass at angle 0.
    add(
        &mut g,
        "start",
        vec![
            [110.0, 0.02, 0.0],
            [130.0, 0.02, 0.0],
            [110.0, 0.02, 2.0],
            [130.0, 0.02, 2.0],
        ],
        vec![[0, 2, 1], [1, 2, 3]],
    );
    g
}

fn settings() -> Settings {
    Settings {
        name: "Test Ring".into(),
        reverse: true,
        ..Settings::default()
    }
}

fn kinds(g: &Geometry) -> Vec<(String, bool, Option<[f32; 3]>)> {
    road(g, &settings())
        .faults
        .into_iter()
        .map(|f| (f.kind, f.stops, f.place))
        .collect()
}

#[test]
fn each_name_gives_its_surface_and_the_author_has_the_last_word() {
    use Means::*;
    for (name, means) in [
        ("road", Road),
        ("road_dirt.001", RoadDirt),
        ("road_snow", RoadSnow),
        ("Kerb-left", Kerb),
        ("grass", Grass),
        ("gravel_2", Gravel),
        ("wall", Wall),
        ("start", Start),
        ("finish_line", Finish),
        ("pit", Pit),
        ("lamp_01", Lamp),
        ("roadsign", Scenery),
        ("finishing_tower", Scenery),
    ] {
        assert_eq!(Means::of_name(name), means, "{name}");
    }
    let mut settings = settings();
    settings.objects.insert("road".into(), Scenery);
    let model = road(&ring(), &settings);
    assert_eq!(model.faults[0].kind, "no_road");
    assert!(
        model.faults[0].text.contains("`road`"),
        "the author is told what to name it"
    );
}

#[test]
fn a_sound_ring_has_a_course_and_nothing_that_stops_it() {
    let model = road(&ring(), &settings());
    assert!(model.faults.iter().all(|f| !f.stops), "{:?}", model.faults);
    let course = model.course.expect("a course");
    assert!(
        (course.length - (TAU * R) as f32).abs() < 15.0,
        "{}",
        course.length
    );
}

#[test]
fn what_is_wrong_is_named_with_its_place() {
    // A hole: two triangles of the road's middle missing, at about a quarter of the way.
    let mut g = ring();
    g.meshes[1].triangles.drain(48..50);
    let found = kinds(&g);
    let hole = found
        .iter()
        .find(|f| f.0 == "hole" || f.0 == "gap")
        .expect("a hole");
    let [x, _, z] = hole.2.expect("a place");
    assert!(x.abs() < 25.0 && (z - R as f32).abs() < 12.0, "{x} {z}");

    let mut g = ring();
    g.meshes[1].triangles[10].swap(1, 2);
    assert!(
        kinds(&g)
            .iter()
            .any(|f| f.0 == "upside_down" && f.2.is_some())
    );

    let mut g = ring();
    // One stretch of the inner wall, 7 m.
    g.meshes[3].triangles.drain(40..42);
    assert!(
        kinds(&g).iter().any(|f| f.0 == "wall_gap" && f.2.is_some()),
        "{:?}",
        kinds(&g)
    );

    // Walls make no difference here; a ring tighter than 8 m is a bend the opponents cannot take.
    let mut g = Geometry {
        materials: ring().materials,
        ..Geometry::default()
    };
    // A long thin ring: two straights joined by half circles of 7 m.
    let mut points = Vec::new();
    let steps = 24;
    for i in 0..=steps {
        let a = -TAU / 4.0 + TAU / 2.0 * f64::from(i) / f64::from(steps);
        points.extend([2.0, 12.0].map(|r| {
            [
                (300.0 + r * libm::cos(a)) as f32,
                0.0,
                (r * libm::sin(a)) as f32,
            ]
        }));
    }
    for i in 0..=steps {
        let a = TAU / 4.0 + TAU / 2.0 * f64::from(i) / f64::from(steps);
        points.extend(
            [2.0, 12.0].map(|r| [(r * libm::cos(a)) as f32, 0.0, (r * libm::sin(a)) as f32]),
        );
    }
    let n = points.len() as u32 / 2;
    let triangles = (0..n)
        .flat_map(|i| {
            let (a, b) = (2 * i, 2 * ((i + 1) % n));
            [[a, b, a + 1], [a + 1, b, b + 1]]
        })
        .collect();
    add(&mut g, "road", points, triangles);
    add(
        &mut g,
        "start",
        vec![
            [150.0, 0.02, -13.0],
            [150.0, 0.02, -1.0],
            [152.0, 0.02, -13.0],
            [152.0, 0.02, -1.0],
        ],
        vec![[0, 1, 2], [1, 3, 2]],
    );
    assert!(
        kinds(&g).iter().any(|f| f.0 == "bend" && f.2.is_some()),
        "{:?}",
        kinds(&g)
    );
}

/// A road that turns half round between its lines: the two strips lie so that their own directions disagree.
#[test]
fn from_a_to_b_the_lines_are_taken_as_the_road_leads() {
    let mut g = Geometry {
        materials: ring().materials,
        ..Geometry::default()
    };
    // 270 degrees of a ring of radius 300 m: 1,414 m.
    let steps = 270u32;
    let points: Vec<[f32; 3]> = (0..=steps)
        .flat_map(|i| {
            let a = f64::from(i).to_radians();
            [295.0, 305.0].map(|r| [(r * libm::cos(a)) as f32, 0.0, (r * libm::sin(a)) as f32])
        })
        .collect();
    let triangles = (0..steps)
        .flat_map(|i| {
            let a = 2 * i;
            [[a, a + 2, a + 1], [a + 1, a + 2, a + 3]]
        })
        .collect();
    add(&mut g, "road", points, triangles);
    for (name, degrees) in [("start", 20.0f64), ("finish", 160.0)] {
        let a = degrees.to_radians();
        let at = |r: f64, along: f64| {
            let b = a + along / 300.0;
            [(r * libm::cos(b)) as f32, 0.02, (r * libm::sin(b)) as f32]
        };
        add(
            &mut g,
            name,
            vec![
                at(293.0, 0.0),
                at(307.0, 0.0),
                at(293.0, 2.0),
                at(307.0, 2.0),
            ],
            vec![[0, 2, 1], [1, 2, 3]],
        );
    }
    for turned in [false, true] {
        let settings = Settings {
            open: true,
            turned,
            ..settings()
        };
        let model = road(&g, &settings);
        let course = model.course.unwrap_or_else(|| panic!("{:?}", model.faults));
        assert!(course.open);
        let want = 300.0 * 140f32.to_radians();
        assert!((course.length - want).abs() < 10.0, "{}", course.length);
    }
}

#[test]
fn a_built_track_is_the_same_twice_and_passes_the_reader() {
    let geometry = ring();
    let settings = settings();
    let model = road(&geometry, &settings);
    let sources = Sources {
        geometry: &geometry,
        model: &model,
        settings: &settings,
        skies: &[],
        menu: &[],
    };
    let dir = std::env::temp_dir().join(format!("studio-track-{}", std::process::id()));
    let (a, b) = (dir.join("a.gttrack"), dir.join("b.gttrack"));
    build(&sources, &dir.join("work"), &a).unwrap_or_else(|f| panic!("{f:?}"));
    build(&sources, &dir.join("work"), &b).unwrap_or_else(|f| panic!("{f:?}"));
    assert!(
        std::fs::read(&a).unwrap() == std::fs::read(&b).unwrap(),
        "two builds differ"
    );
    let reader = Reader::open(&a).unwrap();
    reader.check(&Job::default()).unwrap();
    let track = reader.track();
    assert_eq!(track.lines.len(), 2, "forward and backwards");
    assert!(track.cameras.len() >= 3 && !track.models.is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn above_what_is_advised_warns_and_above_what_is_allowed_stops() {
    let fine = Cost {
        triangles: 2_000_000,
        lamps: 120,
        ..Cost::default()
    };
    assert!(fine.judge().is_empty());
    let many = Cost {
        triangles: 2_000_001,
        lamps: 513,
        ..Cost::default()
    };
    let judged = many.judge();
    assert_eq!(
        judged
            .iter()
            .map(|f| (f.kind.as_str(), f.stops))
            .collect::<Vec<_>>(),
        [("cost_triangles", false), ("cost_lamps", true)]
    );
    assert!(judged[1].text.contains("512"));
}
