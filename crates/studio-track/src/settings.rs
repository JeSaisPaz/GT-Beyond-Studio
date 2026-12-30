//! What the author says about a track beside his model: `tracks/<id>/track.toml`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use trackmake::names::Meaning;
use trackmake::road::Surface;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// In English.
    pub name: String,
    /// Two capital letters, or nothing.
    pub country: String,
    pub ground: Ground,
    /// From A to B, not round.
    pub open: bool,
    /// Also driven backwards (a circuit only).
    pub reverse: bool,
    /// Driven the other way than first taken.
    pub turned: bool,
    /// Where the model has no wall: one is drawn so many metres beside the road.
    pub walls: f32,
    /// SHA-256 of `model.glb` as imported; the model stays outside the undo history.
    pub model: String,
    pub names: BTreeMap<String, String>,
    /// What the author says an object of the model is.
    pub objects: BTreeMap<String, Means>,
    /// Points that hold the racing line, forward.
    pub fixed: Vec<Fixed>,
    /// Without any they are set along the track.
    pub cameras: Vec<Camera>,
    /// Beside those of the model (`lamp_*`).
    pub lamps: Vec<Lamp>,
    /// Without any: a day.
    pub times: Vec<Time>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            name: String::new(),
            country: String::new(),
            ground: Ground::Tarmac,
            open: false,
            reverse: false,
            turned: false,
            walls: 3.0,
            model: String::new(),
            names: BTreeMap::new(),
            objects: BTreeMap::new(),
            fixed: Vec::new(),
            cameras: Vec::new(),
            lamps: Vec::new(),
            times: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Ground {
    Tarmac,
    Dirt,
    Snow,
}

/// What a thing of the model is.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Means {
    Road,
    RoadDirt,
    RoadSnow,
    Kerb,
    Grass,
    Gravel,
    Wall,
    Start,
    Finish,
    Pit,
    Lamp,
    Scenery,
}

impl Means {
    /// What the name says, by `trackmake`'s names.
    pub fn of_name(name: &str) -> Means {
        match trackmake::names::meaning(name) {
            Meaning::Ground { snow: true, .. } => Means::RoadSnow,
            Meaning::Ground { surface, .. } => match surface {
                Surface::Tarmac => Means::Road,
                Surface::Kerb => Means::Kerb,
                Surface::Grass => Means::Grass,
                Surface::Gravel => Means::Gravel,
                Surface::Dirt => Means::RoadDirt,
            },
            Meaning::Wall => Means::Wall,
            Meaning::Start => Means::Start,
            Meaning::Finish => Means::Finish,
            Meaning::Pit => Means::Pit,
            Meaning::Lamp => Means::Lamp,
            Meaning::Scenery => Means::Scenery,
        }
    }

    /// The ground a wheel stands on, if it is ground.
    pub fn surface(self) -> Option<Surface> {
        match self {
            Means::Road | Means::Pit => Some(Surface::Tarmac),
            Means::RoadDirt | Means::RoadSnow => Some(Surface::Dirt),
            Means::Kerb => Some(Surface::Kerb),
            Means::Grass => Some(Surface::Grass),
            Means::Gravel => Some(Surface::Gravel),
            _ => None,
        }
    }
}

/// `at` in metres from the start line, `side` 0 the left edge and 1 the right.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Fixed {
    pub at: f32,
    pub side: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub at: [f32; 3],
    /// Without one it follows the car.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<[f32; 3]>,
    /// Degrees across the picture.
    pub fov: f32,
    pub from: f32,
    pub to: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Lamp {
    pub at: [f32; 3],
    /// sRGB, 0 to 1.
    pub colour: [f32; 3],
    pub strength: f32,
    pub reach: f32,
}

impl Default for Lamp {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            colour: [1.0, 0.92, 0.8],
            strength: 600.0,
            reach: 30.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Time {
    /// In English.
    pub name: String,
    pub names: BTreeMap<String, String>,
    /// A picture of the sky all round, twice as wide as high, in the track's folder; without one a plain sky.
    pub sky: String,
    /// Of a plain sky.
    pub night: bool,
    /// Degrees the sky is turned.
    pub turn: f32,
    pub exposure: f32,
    pub lamps: bool,
}

impl Default for Time {
    fn default() -> Self {
        Self {
            name: "Day".into(),
            names: BTreeMap::new(),
            sky: String::new(),
            night: false,
            turn: 0.0,
            exposure: 1.0,
            lamps: false,
        }
    }
}
