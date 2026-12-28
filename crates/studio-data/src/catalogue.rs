//! The catalogue of the game's cars, read from the player's own installed game.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fields::{drive_label, PARTS};
use crate::table::{count_rows, parse_dbt, parse_idi, parse_sdb, rt2_category, Idi, Table};
use crate::Problem;

const SPECDB_DIR: &str = "GT_PSP_JP2817";
const CHASSIS: &str = "CHASSIS";
const ENGINE: &str = "ENGINE";
const DRIVETRAIN: &str = "DRIVETRAIN";
const DEFAULT_PARTS: &str = "DEFAULT_PARTS";

/// A car of the game, as the catalogue shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCar {
    pub id: String,
    pub name: String,
    /// The maker as the game shows it ("Honda").
    pub maker: String,
    /// The maker's label in the game's tables ("honda").
    pub maker_id: String,
    pub year: i16,
    pub price: u32,
    /// Engine power in PS.
    pub power: u16,
    /// Chassis mass in kg.
    pub weight: u16,
    /// FF, FR, MR, RR or 4WD; empty when the table gives none.
    pub drive: String,
    /// How many colours it is sold in; 0 when the table is not there.
    pub colours: usize,
    /// Between the front and the rear wheels, in millimetres; 0 when the table gives none.
    pub wheelbase: u16,
    /// Between the left and the right wheel, front and rear, in millimetres.
    pub track: [u16; 2],
}

/// One row of a part table of a car, kept whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartRow {
    pub key: u32,
    pub name: Option<String>,
    pub bytes: Vec<u8>,
}

/// How the catalogue sorts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Id,
    Name,
    Maker,
    Year,
    Price,
    Power,
    Weight,
    Drive,
}

#[derive(Debug, Clone)]
struct Loaded {
    rows: BTreeMap<u32, Vec<u8>>,
    idi: Option<Idi>,
}

impl Loaded {
    fn row(&self, key: u32) -> Option<&[u8]> {
        self.rows.get(&key).map(Vec::as_slice)
    }

    fn name(&self, key: u32) -> Option<&str> {
        self.idi.as_ref()?.by_key.get(&key).map(String::as_str)
    }

    fn by_name(&self, name: &str) -> Option<u32> {
        self.idi.as_ref()?.by_name.get(name).copied()
    }
}

/// The loaded catalogue and the raw tables the script generator needs.
#[derive(Debug, Clone)]
pub struct Catalogue {
    /// Sorted by id.
    pub cars: Vec<GameCar>,
    tables: BTreeMap<String, Loaded>,
    links: BTreeMap<String, BTreeMap<&'static str, u32>>,
}

fn problem(message: impl Into<String>) -> Problem {
    Problem::simple("E_DATA_GAME", message)
}

fn locate(game_data: &Path) -> Option<(PathBuf, PathBuf)> {
    let is_specdb = |dir: &Path| dir.join("GENERIC_CAR.dbt").is_file() && dir.join("GENERIC_CAR.idi").is_file();
    if is_specdb(game_data) {
        let vol = game_data.parent().and_then(Path::parent).unwrap_or(game_data);
        return Some((game_data.to_path_buf(), vol.to_path_buf()));
    }
    for prefix in ["", "vol", "extracted/vol", "game/extracted/vol"] {
        let vol = if prefix.is_empty() { game_data.to_path_buf() } else { game_data.join(prefix) };
        let dir = vol.join("specdb").join(SPECDB_DIR);
        if is_specdb(&dir) {
            return Some((dir, vol));
        }
    }
    None
}

fn read_optional(dir: &Path, file: &str) -> Result<Option<Vec<u8>>, Problem> {
    let path = dir.join(file);
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Problem::simple("E_DATA_IO", format!("cannot read {}: {e}", path.display()))),
    }
}

fn load_dbt(dir: &Path, name: &str) -> Result<Option<Table>, Problem> {
    let Some(bytes) = read_optional(dir, &format!("{name}.dbt"))? else { return Ok(None) };
    parse_dbt(&bytes)
        .map(Some)
        .map_err(|e| Problem::simple("E_DATA_TABLE", format!("{name}.dbt cannot be read: {e}")))
}

fn load_idi(dir: &Path, name: &str) -> Result<Option<Idi>, Problem> {
    let Some(bytes) = read_optional(dir, &format!("{name}.idi"))? else { return Ok(None) };
    parse_idi(&bytes)
        .map(Some)
        .map_err(|e| Problem::simple("E_DATA_TABLE", format!("{name}.idi cannot be read: {e}")))
}

fn load_table(dir: &Path, name: &str) -> Result<Option<Loaded>, Problem> {
    let Some(table) = load_dbt(dir, name)? else { return Ok(None) };
    let idi = load_idi(dir, name)?;
    Ok(Some(Loaded { rows: table.rows, idi }))
}

fn u16_le(row: &[u8], at: usize) -> Option<u16> {
    row.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn i16_le(row: &[u8], at: usize) -> Option<i16> {
    row.get(at..at + 2).map(|b| i16::from_le_bytes([b[0], b[1]]))
}

fn u32_le(row: &[u8], at: usize) -> Option<u32> {
    row.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn names_from(specdb: &Path) -> Result<BTreeMap<String, String>, Problem> {
    let Some(dbt) = load_dbt(specdb, "CAR_NAME_british")? else { return Ok(BTreeMap::new()) };
    let Some(idi) = load_idi(specdb, "CAR_NAME_british")? else { return Ok(BTreeMap::new()) };
    let Some(sdb_bytes) = read_optional(specdb, "british_StrDB.sdb")? else { return Ok(BTreeMap::new()) };
    let strings = parse_sdb(&sdb_bytes)
        .map_err(|e| Problem::simple("E_DATA_TABLE", format!("british_StrDB.sdb cannot be read: {e}")))?;
    let mut out = BTreeMap::new();
    for (label, key) in &idi.by_name {
        let Some(row) = dbt.rows.get(key) else { continue };
        let Some(text) = u32_le(row, 0) else { continue };
        if let Some(name) = strings.get(text as usize) {
            if !name.is_empty() {
                out.insert(label.clone(), name.clone());
            }
        }
    }
    Ok(out)
}

fn tuner_names(vol: &Path) -> BTreeMap<String, String> {
    let path = vol.join("projects/gt5m/arcade/GB/rtext.rt2");
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| rt2_category(&bytes, "TunerName").ok())
        .map(|m| m.into_iter().map(|(k, v)| (k, v.trim().to_string())).collect())
        .unwrap_or_default()
}

impl Catalogue {
    /// Reads the game's tables from the installed game's files.
    ///
    /// `game_data` may be the folder that holds `specdb/`, the extracted `vol` folder, the
    /// launcher's `extracted` folder, or GT Beyond's data folder (`game/extracted/vol` below it).
    pub fn load(game_data: &Path) -> Result<Catalogue, Problem> {
        let (specdb, vol) = locate(game_data).ok_or_else(|| {
            problem(format!(
                "the game's tables are not at {}: expected specdb/GT_PSP_JP2817/GENERIC_CAR.dbt",
                game_data.display()
            ))
        })?;
        let cars_dbt = load_dbt(&specdb, "GENERIC_CAR")?.ok_or_else(|| problem("GENERIC_CAR.dbt is missing"))?;
        let cars_idi = load_idi(&specdb, "GENERIC_CAR")?.ok_or_else(|| problem("GENERIC_CAR.idi is missing"))?;
        let names = names_from(&specdb)?;
        let tuners = load_idi(&specdb, "TUNER")?;
        let makers = load_idi(&specdb, "MAKER")?;
        let maker_names = tuner_names(&vol);
        let defaults = load_dbt(&specdb, DEFAULT_PARTS)?;
        let colours = read_optional(&specdb, "VARIATION.dbt")?.map(|bytes| count_rows(&bytes)).transpose();
        let colours = colours.map_err(|e| Problem::simple("E_DATA_TABLE", format!("VARIATION.dbt cannot be read: {e}")))?.unwrap_or_default();

        let mut tables: BTreeMap<String, Loaded> = BTreeMap::new();
        let mut load = |name: &str| -> Result<(), Problem> {
            if tables.contains_key(name) {
                return Ok(());
            }
            if let Some(t) = load_table(&specdb, name)? {
                tables.insert(name.to_string(), t);
            }
            Ok(())
        };
        load(DEFAULT_PARTS)?;
        load(CHASSIS)?;
        load(ENGINE)?;
        load(DRIVETRAIN)?;
        for part in PARTS {
            load(part.table)?;
        }

        let mut cars = Vec::new();
        let mut links = BTreeMap::new();
        for (label, &key) in &cars_idi.by_name {
            let Some(row) = cars_dbt.rows.get(&key) else { continue };
            let mut maker_label = String::new();
            let tuner_id = row.get(20).map(|&b| i8::from_le_bytes([b]) as i32);
            let maker_id_byte = row.get(19).map(|&b| i8::from_le_bytes([b]) as i32);
            if let Some(id) = tuner_id.filter(|&v| v >= 0) {
                if let Some(label) = tuners.as_ref().and_then(|t| t.by_key.get(&(id as u32))) {
                    maker_label = label.clone();
                }
            }
            if maker_label.is_empty() {
                if let Some(id) = maker_id_byte.filter(|&v| v >= 0) {
                    if let Some(label) = makers.as_ref().and_then(|t| t.by_key.get(&(id as u32))) {
                        maker_label = label.clone();
                    }
                }
            }
            let maker = maker_names.get(&maker_label).cloned().unwrap_or_else(|| maker_label.clone());
            let price = u32_le(row, 8).unwrap_or(0);
            let year = i16_le(row, 12).unwrap_or(0);

            // The default parts row names the chassis, engine, drivetrain and every part table.
            let mut car_links: BTreeMap<&'static str, u32> = BTreeMap::new();
            let parts_key = u32_le(row, 0).unwrap_or(0);
            if let Some(defaults) = defaults.as_ref().and_then(|d| d.rows.get(&parts_key)) {
                for part in PARTS {
                    if let Some(code) = u32_le(defaults, part.offset) {
                        if code != u32::MAX {
                            car_links.insert(part.table, code);
                        }
                    }
                }
            }
            let row_for = |table: &str, name: &'static str| -> Option<Vec<u8>> {
                let key = *car_links.get(name)?;
                tables.get(table)?.rows.get(&key).cloned()
            };
            let power = row_for(ENGINE, ENGINE).and_then(|r| u16_le(&r, 30)).unwrap_or(0);
            let weight = row_for(CHASSIS, CHASSIS).and_then(|r| u16_le(&r, 12)).unwrap_or(0);
            let wheelbase = row_for(CHASSIS, CHASSIS).and_then(|r| u16_le(&r, 4)).unwrap_or(0);
            let body = row_for("RACINGMODIFY", "RACINGMODIFY").unwrap_or_default();
            let track = [2, 4].map(|at| u16_le(&body, at).unwrap_or(0));
            let drive = row_for(DRIVETRAIN, DRIVETRAIN)
                .filter(|r| r.len() > 16 && r[15] == 1)
                .and_then(|r| drive_label(r[16]).map(str::to_string))
                .unwrap_or_default();

            links.insert(label.clone(), car_links);
            cars.push(GameCar {
                id: label.clone(),
                name: names.get(label).cloned().unwrap_or_else(|| label.clone()),
                maker,
                maker_id: maker_label,
                year,
                price,
                power,
                weight,
                drive,
                colours: colours.get(&key).copied().unwrap_or(0),
                wheelbase,
                track,
            });
        }
        cars.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Catalogue { cars, tables, links })
    }

    pub fn cars(&self) -> &[GameCar] {
        &self.cars
    }

    pub fn car(&self, id: &str) -> Option<&GameCar> {
        self.cars.iter().find(|c| c.id == id)
    }

    /// Cars whose id, name or maker contains `query`, ignoring case, in the given order.
    pub fn search(&self, query: &str, sort: SortKey) -> Vec<&GameCar> {
        let needle = query.trim().to_lowercase();
        let mut found: Vec<&GameCar> = self
            .cars
            .iter()
            .filter(|c| {
                needle.is_empty()
                    || c.id.to_lowercase().contains(&needle)
                    || c.name.to_lowercase().contains(&needle)
                    || c.maker.to_lowercase().contains(&needle)
            })
            .collect();
        Self::sort_cars(&mut found, sort);
        found
    }

    pub fn sorted(&self, sort: SortKey) -> Vec<&GameCar> {
        self.search("", sort)
    }

    fn sort_cars(cars: &mut [&GameCar], sort: SortKey) {
        let key = |c: &&GameCar| -> String {
            match sort {
                SortKey::Id => c.id.to_lowercase(),
                SortKey::Name => format!("{}\u{0}{}", c.name.to_lowercase(), c.id),
                SortKey::Maker => format!("{}\u{0}{}", c.maker.to_lowercase(), c.name.to_lowercase()),
                SortKey::Year => format!("{:06}", c.year as i64 + 100_000),
                SortKey::Price => format!("{:012}", c.price),
                SortKey::Power => format!("{:06}", c.power),
                SortKey::Weight => format!("{:06}", c.weight),
                SortKey::Drive => format!("{}\u{0}{}", c.drive, c.name.to_lowercase()),
            }
        };
        cars.sort_by_cached_key(|c| (key(c), c.id.clone()));
    }

    /// The row of `table` that belongs to `car`, kept whole.
    pub fn part_row(&self, car: &str, table: &str) -> Option<PartRow> {
        let key = *self.links.get(car)?.get(table)?;
        let loaded = self.tables.get(table)?;
        let bytes = loaded.row(key)?.to_vec();
        Some(PartRow { key, name: loaded.name(key).map(str::to_string), bytes })
    }

    /// The name of a row in a table, or its key as a decimal text when the table has no index.
    pub fn row_name(&self, table: &str, key: u32) -> Option<String> {
        let loaded = self.tables.get(table)?;
        loaded.name(key).map(str::to_string)
    }

    /// Finds a row by its name in a table.
    pub fn row_by_name(&self, table: &str, name: &str) -> Option<u32> {
        self.tables.get(table)?.by_name(name)
    }
}
