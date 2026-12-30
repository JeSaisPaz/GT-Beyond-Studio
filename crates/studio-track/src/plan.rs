//! What is set along the course: the racing line, the grid and the cameras of replays.

use serde::Serialize;
use trackmake::line::{self, Grip, LinePoint};
use trackmake::road::{Course, Cross, Point};

use crate::{Camera, Fixed};

/// The racing line, its braking places and the cameras, ready to be shown.
#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    /// (metre, x, y, z, speed in m/s).
    pub line: Vec<[f32; 5]>,
    /// Where braking begins.
    pub brake: Vec<Point>,
}

impl Plan {
    pub fn new(course: &Course, fixed: &[Fixed]) -> (Plan, Vec<LinePoint>) {
        let fixed: Vec<line::Fixed> = fixed
            .iter()
            .map(|f| line::Fixed {
                at: f.at,
                side: f.side,
            })
            .collect();
        let solved = line::solve(course, &fixed, &Grip::default());
        // Where the speed starts to fall by more than 2 m/s before it rises again.
        let n = solved.len();
        let mut brake = Vec::new();
        let mut i = 1;
        while i < n {
            if solved[i].speed < solved[i - 1].speed - 0.05 {
                let from = i - 1;
                while i + 1 < n && solved[i + 1].speed <= solved[i].speed {
                    i += 1;
                }
                if solved[from].speed - solved[i].speed > 2.0 {
                    brake.push(solved[from].place);
                }
            }
            i += 1;
        }
        let line = solved
            .iter()
            .map(|p| [p.at, p.place[0], p.place[1], p.place[2], p.speed])
            .collect();
        (Plan { line, brake }, solved)
    }
}

/// The place along the course nearest before `at` metres: of a ring it goes round.
fn cross_at(course: &Course, at: f32) -> usize {
    let at = if course.open {
        at
    } else {
        at.rem_euclid(course.length)
    };
    course
        .across
        .partition_point(|c| c.at <= at)
        .saturating_sub(1)
}

fn ahead(course: &Course, i: usize) -> [f32; 3] {
    let n = course.across.len();
    let next = if course.open {
        (i + 1).min(n - 1)
    } else {
        (i + 1) % n
    };
    let last = if next == i { i.saturating_sub(1) } else { i };
    let (a, b) = (course.across[last].middle, course.across[next].middle);
    let way = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let long = way.iter().map(|v| v * v).sum::<f32>().sqrt();
    if long < 1e-6 {
        [0.0, 0.0, 1.0]
    } else {
        way.map(|v| v / long)
    }
}

/// Four places behind the start line, one behind the other, left and right of the middle in turn.
pub fn grid(course: &Course) -> [(Point, [f32; 3]); 4] {
    std::array::from_fn(|k| {
        let i = cross_at(course, -6.0 - 8.0 * k as f32);
        let Cross {
            left,
            middle,
            right,
            ..
        } = course.across[i];
        let side = if k % 2 == 0 { left } else { right };
        (
            std::array::from_fn(|a| middle[a] + (side[a] - middle[a]) * 0.45),
            ahead(course, i),
        )
    })
}

/// A camera every 150 m or so, 6 m high beside the road on the outside of the bend, each for its own stretch.
pub fn cameras(course: &Course, line: &[LinePoint]) -> Vec<Camera> {
    if course.across.len() < 2 {
        return Vec::new();
    }
    // Of an open road the cameras cover the run-up and the run-off too.
    let first = course.across.first().map_or(0.0, |c| c.at);
    let last = if course.open {
        course.across.last().map_or(course.length, |c| c.at)
    } else {
        course.length
    };
    let count = ((last - first) / 150.0).round().clamp(3.0, 200.0) as usize;
    let each = (last - first) / count as f32;
    (0..count)
        .map(|k| {
            let from = first + each * k as f32;
            let i = cross_at(course, from + each * 0.6);
            let here = course.across[i];
            let right = line.get(i).is_some_and(|p| p.radius > 0.0);
            let edge = if right { here.right } else { here.left };
            let (x, z) = (edge[0] - here.middle[0], edge[2] - here.middle[2]);
            let long = x.hypot(z).max(1e-3);
            let at = [
                edge[0] + x / long * 8.0,
                edge[1] + 6.0,
                edge[2] + z / long * 8.0,
            ];
            let to = if k + 1 == count {
                if course.open { last } else { 0.0 }
            } else {
                from + each
            };
            Camera {
                at,
                target: None,
                fov: 40.0,
                from,
                to,
            }
        })
        .collect()
}
