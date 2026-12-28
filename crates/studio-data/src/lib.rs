//! `studio-data` — the Data area of GT Beyond Studio.
//!
//! - [`catalogue`] reads the game's own cars from the player's installed game: id, name, maker,
//!   year, price, power, weight and drive, with search and sort.
//! - [`fields`] and [`part_tables`] say what is known about the tables and which tuning parts can
//!   be taken over whole from another car, and how that is written as `gtts:data` calls.
//! - [`parse`], [`render`] and [`check`] read, keep comments and check a project's
//!   `data/cars.toml` (only the changes of the game's cars).
//! - [`to_script`] and [`script`] turn those changes and new cars into the statements of the mod's
//!   data script, which `gtmod build` turns into table patches.

mod cars_toml;
mod catalogue;
mod fields;
mod script;
mod table;

use serde::{Deserialize, Serialize};

pub use cars_toml::{check, parse, render, CarChange, Changes};
pub use catalogue::{Catalogue, GameCar, PartRow, SortKey};
pub use fields::{fields, part_tables, Field, Part, DRIVE_CHOICES, DRIVES};
pub use script::{script, to_script, NewCar, Script};

/// A problem with a project file or a change, in the shape the Studio shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// A stable code, such as `E_DATA_CAR`.
    pub code: String,
    /// One plain English sentence for people.
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// `warning`, or absent for an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
}

impl Problem {
    pub fn simple(code: &str, message: impl Into<String>) -> Self {
        Problem {
            code: code.to_string(),
            message: message.into(),
            file: None,
            line: None,
            column: None,
            key: None,
            severity: None,
        }
    }

    pub fn at(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn with_file(mut self, file: impl Into<String>) -> Self {
        self.file = Some(file.into());
        self
    }
}

/// The game's own cars, read from the installed game's tables.
///
/// Returns no cars when the files cannot be read; [`Catalogue::load`] gives the reason.
pub fn catalogue(game_data: &std::path::Path) -> Vec<GameCar> {
    Catalogue::load(game_data).map(|c| c.cars).unwrap_or_default()
}

/// The game's car nearest in weight, power and drive to the values asked for.
///
/// Weight and power count by their relative difference; a different drive adds a full step.
pub fn nearest<'a>(cars: &'a [GameCar], weight: u16, power: u16, drive: &str) -> Option<&'a GameCar> {
    let w0 = f64::from(weight).max(1.0);
    let p0 = f64::from(power).max(1.0);
    let mut best: Option<(f64, &GameCar)> = None;
    for car in cars {
        let mut score = ((f64::from(car.weight) - w0) / w0).abs() + ((f64::from(car.power) - p0) / p0).abs();
        if !drive.is_empty() && car.drive != drive {
            score += 1.0;
        }
        if best.is_none_or(|(s, _)| score < s) {
            best = Some((score, car));
        }
    }
    best.map(|(_, car)| car)
}

/// The part tables that still come from the `like` car: every part not in `take`.
pub fn kept_parts(take: &std::collections::BTreeMap<String, String>) -> Vec<Part> {
    part_tables().into_iter().filter(|p| !take.contains_key(&p.key)).collect()
}
