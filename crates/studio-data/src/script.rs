//! Turns `data/cars.toml` changes and new cars into the statements of the mod's data entry.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::cars_toml::{validate_change, Changes};
use crate::catalogue::Catalogue;
use crate::fields::{drive_index, part_def_by_key, table_fields, ValueKind, PARTS};
use crate::Problem;

/// A new car of the mod: `addCar(id, like, change)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NewCar {
    /// The new car's id (1 to 32 of a-z, 0-9 and _).
    pub id: String,
    pub name: String,
    /// The game's car whose data, model, colours and sounds it takes as its start.
    pub like: String,
    /// Optional brand id (`makerId`); a brand of the game or one added with `addMaker`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drive: Option<String>,
    /// Part table key -> donor car id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub take: BTreeMap<String, String>,
}

/// What the Studio joins into `scripts/data.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Script {
    /// Names to import from `gtts:data`, sorted.
    pub imports: Vec<String>,
    /// Statements to put inside `export function main(): DataResult<nil> { ... }`.
    pub statements: String,
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 15) as usize] as char);
    }
    out
}

fn js_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn valid_new_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn valid_maker_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 24 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn check_field_range(key: &str, value: i64, prefix: &str, out: &mut Vec<Problem>) {
    for meta in crate::fields() {
        if meta.key == key {
            if let (Some(min), Some(max)) = (meta.min, meta.max) {
                if value < min || value > max {
                    let unit = if meta.unit.is_empty() { String::new() } else { format!(" {}", meta.unit) };
                    out.push(
                        Problem::simple(
                            "E_DATA_FIELD",
                            format!("{} must be a whole number from {min} to {max}{unit}.", meta.name),
                        )
                        .at(format!("{prefix}.{key}")),
                    );
                }
            }
        }
    }
}

fn own_row(cat: &Catalogue, car: &str, table: &str, what: &str, prefix: &str, out: &mut Vec<Problem>) -> Option<(String, Vec<u8>)> {
    let Some(row) = cat.part_row(car, table) else {
        out.push(
            Problem::simple("E_DATA_PART", format!("The car '{car}' has no {what} table to change.")).at(prefix),
        );
        return None;
    };
    let Some(name) = row.name else {
        out.push(
            Problem::simple("E_DATA_PART", format!("The car '{car}' has no named {what} row to change."))
                .at(prefix),
        );
        return None;
    };
    Some((name, row.bytes))
}

fn donor_row(cat: &Catalogue, donor: &str, table: &str, what: &str, prefix: &str, out: &mut Vec<Problem>) -> Option<Vec<u8>> {
    let Some(row) = cat.part_row(donor, table) else {
        out.push(
            Problem::simple("E_DATA_PART", format!("The car '{donor}' has no {what} to take over.")).at(prefix),
        );
        return None;
    };
    Some(row.bytes)
}

fn put_u16(bytes: &mut [u8], at: usize, value: u16) -> bool {
    if at + 2 > bytes.len() {
        return false;
    }
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    true
}

/// Applies the known fields that live in `table` to a full row of that table.
fn patch_row(table: &str, bytes: &mut Vec<u8>, weight: Option<u16>, power: Option<u16>, drive: Option<&str>) -> Result<(), Problem> {
    match table {
        "CHASSIS" => {
            if let Some(v) = weight {
                if !put_u16(bytes, 12, v) {
                    return Err(Problem::simple("E_DATA_TABLE", "The chassis row is too short for its weight."));
                }
            }
        }
        "ENGINE" => {
            if let Some(v) = power {
                if !put_u16(bytes, 30, v) {
                    return Err(Problem::simple("E_DATA_TABLE", "The engine row is too short for its power."));
                }
            }
        }
        "DRIVETRAIN" => {
            if let Some(label) = drive {
                let index = drive_index(label)
                    .ok_or_else(|| Problem::simple("E_DATA_FIELD", format!("Drive must be one of {}.", crate::fields::DRIVE_CHOICES.join(", "))))?;
                if bytes.len() < 17 {
                    return Err(Problem::simple("E_DATA_TABLE", "The drivetrain row is too short for its drive."));
                }
                bytes[15] = 1;
                bytes[16] = index;
            }
        }
        _ => {}
    }
    Ok(())
}

struct Emitter {
    imports: Vec<String>,
    statements: String,
    next: usize,
}

impl Emitter {
    fn new() -> Self {
        Emitter { imports: Vec::new(), statements: String::new(), next: 0 }
    }

    fn call(&mut self, callee: &str, arguments: &str) {
        if !self.imports.iter().any(|i| i == callee) {
            self.imports.push(callee.to_string());
        }
        let n = self.next;
        self.next += 1;
        let _ = writeln!(self.statements, "const r{n} = {callee}({arguments});");
        let _ = writeln!(self.statements, "if (!r{n}.ok) {{");
        let _ = writeln!(self.statements, "  return r{n};");
        let _ = writeln!(self.statements, "}}");
    }

    fn finish(mut self) -> Script {
        self.imports.sort();
        Script { imports: self.imports, statements: self.statements }
    }
}

fn fields_object(fields: &[(&str, String)]) -> String {
    let parts: Vec<String> = fields.iter().map(|(k, v)| format!("{k}: {v}")).collect();
    format!("{{ {} }}", parts.join(", "))
}

/// Every field of `table`'s schema, from a whole row of that table.
fn row_fields(table: &str, bytes: &[u8]) -> Result<Vec<(&'static str, String)>, Problem> {
    let fields = table_fields(table)
        .ok_or_else(|| Problem::simple("E_DATA_PART", format!("The table {table} cannot be taken over whole.")))?;
    let mut out = Vec::with_capacity(fields.len());
    for field in fields {
        let size = field.kind.size();
        let end = field
            .offset
            .checked_add(size)
            .ok_or_else(|| Problem::simple("E_DATA_TABLE", format!("The {table} row is too large.")))?;
        let slice = bytes
            .get(field.offset..end)
            .ok_or_else(|| Problem::simple("E_DATA_TABLE", format!("The {table} row is too short for {}.", field.name)))?;
        let value = match field.kind {
            ValueKind::U8 => slice[0].to_string(),
            ValueKind::U16 => u16::from_le_bytes([slice[0], slice[1]]).to_string(),
            ValueKind::U32 => u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]).to_string(),
            ValueKind::Bytes(_) => js_string(&hex(slice)),
        };
        out.push((field.name, value));
    }
    Ok(out)
}

/// Statements for the changes of the game's cars. Problems name the car and field.
fn emit_change(car_id: &str, change: &crate::CarChange, cat: &Catalogue, emitter: &mut Emitter, problems: &mut Vec<Problem>) {
    let prefix = format!("change.{car_id}");
    problems.extend(validate_change(change, &prefix));
    if cat.car(car_id).is_none() {
        problems.push(Problem::simple("E_DATA_CAR", format!("The game has no car called '{car_id}'.")).at(prefix));
        return;
    }
    let before = problems.len();

    // Values of GENERIC_CAR.
    let mut generic = Vec::new();
    if let Some(v) = change.price {
        generic.push(("price", v.to_string()));
    }
    if let Some(v) = change.year {
        generic.push(("year", v.to_string()));
    }
    if !generic.is_empty() {
        emitter.call(
            "specdbUpsert",
            &format!("{}, {}, {}", js_string("GENERIC_CAR"), js_string(car_id), fields_object(&generic)),
        );
    }

    for part in PARTS.iter().filter(|p| p.usable) {
        let take_donor = change.take.get(part.key).map(String::as_str);
        let has_field = match part.table {
            "CHASSIS" => change.weight.is_some(),
            "ENGINE" => change.power.is_some(),
            "DRIVETRAIN" => change.drive.is_some(),
            _ => false,
        };
        let table_key = format!("{prefix}.take.{}", part.key);
        let field_key = match part.table {
            "CHASSIS" => format!("{prefix}.weight"),
            "ENGINE" => format!("{prefix}.power"),
            "DRIVETRAIN" => format!("{prefix}.drive"),
            _ => prefix.clone(),
        };
        if let Some(donor) = take_donor {
            if !cat.cars().iter().any(|c| c.id == donor) {
                problems.push(Problem::simple("E_DATA_CAR", format!("The game has no car called '{donor}'.")).at(table_key));
                continue;
            }
            let Some((own, _)) = own_row(cat, car_id, part.table, part.name, &field_key, problems) else { continue };
            let Some(mut bytes) = donor_row(cat, donor, part.table, part.name, &table_key, problems) else { continue };
            let weight = if part.table == "CHASSIS" { change.weight } else { None };
            let power = if part.table == "ENGINE" { change.power } else { None };
            let drive = if part.table == "DRIVETRAIN" { change.drive.as_deref() } else { None };
            if let Err(p) = patch_row(part.table, &mut bytes, weight, power, drive) {
                problems.push(p.at(field_key));
                continue;
            }
            match row_fields(part.table, &bytes) {
                Ok(fields) => emitter.call(
                    "specdbUpsert",
                    &format!("{}, {}, {}", js_string(part.table), js_string(&own), fields_object(&fields)),
                ),
                Err(p) => problems.push(p.at(field_key)),
            }
        } else if has_field {
            let Some((own, _)) = own_row(cat, car_id, part.table, part.name, &field_key, problems) else { continue };
            let fields: Vec<(&str, String)> = match part.table {
                "CHASSIS" => vec![("mass", change.weight.unwrap().to_string())],
                "ENGINE" => vec![("power_ps", change.power.unwrap().to_string())],
                "DRIVETRAIN" => vec![
                    ("drivetrain_present", "1".to_string()),
                    ("drivetrain_type", drive_index(change.drive.as_deref().unwrap_or("")).unwrap_or(0).to_string()),
                ],
                _ => Vec::new(),
            };
            if fields.is_empty() {
                continue;
            }
            emitter.call(
                "specdbUpsert",
                &format!("{}, {}, {}", js_string(part.table), js_string(&own), fields_object(&fields)),
            );
        }
    }
    if problems.len() != before {
        // Keep what was generated for other cars; this car's statements are still valid calls and
        // the caller sees the problem list.
    }
}

fn emit_new_car(car: &NewCar, cat: &Catalogue, emitter: &mut Emitter, problems: &mut Vec<Problem>) {
    let prefix = format!("new.{}", car.id);
    let before = problems.len();
    if !valid_new_id(&car.id) {
        problems.push(Problem::simple("E_DATA_CAR", "A new car's id is 1 to 32 of a-z, 0-9 and _.").at(prefix.clone()));
        return;
    }
    if cat.car(&car.id).is_some() {
        problems.push(Problem::simple("E_DATA_CAR", format!("The game has a car called '{}'.", car.id)).at(prefix.clone()));
        return;
    }
    if car.name.is_empty() || car.name.len() > 64 || car.name.chars().any(|c| c == '\0' || c.is_control()) {
        problems.push(Problem::simple("E_DATA_FIELD", "The name is 1 to 64 characters and has no control characters.").at(format!("{prefix}.name")));
    }
    if cat.car(&car.like).is_none() {
        problems.push(Problem::simple("E_DATA_CAR", format!("The game has no car called '{}'.", car.like)).at(format!("{prefix}.like")));
    }
    if let Some(maker) = &car.maker {
        if !valid_maker_id(maker) {
            problems.push(Problem::simple("E_DATA_FIELD", "A brand id is 1 to 24 of a-z, 0-9 and _.").at(format!("{prefix}.maker")));
        }
    }
    if let Some(v) = car.price {
        check_field_range("price", i64::from(v), &prefix, problems);
    }
    if let Some(v) = car.year {
        check_field_range("year", i64::from(v), &prefix, problems);
    }
    if let Some(v) = car.power {
        check_field_range("power", i64::from(v), &prefix, problems);
    }
    if let Some(v) = car.weight {
        check_field_range("weight", i64::from(v), &prefix, problems);
    }
    if let Some(v) = &car.drive {
        if drive_index(v).is_none() {
            problems.push(Problem::simple("E_DATA_FIELD", format!("Drive must be one of {}.", crate::fields::DRIVE_CHOICES.join(", "))).at(format!("{prefix}.drive")));
        }
    }
    if cat.car(&car.like).is_some() && cat.car(&car.id).is_none() {
        for key in car.take.keys() {
            if part_def_by_key(key).is_none() {
                problems.push(Problem::simple("E_DATA_PART", format!("There is no tuning part called '{key}'.")).at(format!("{prefix}.take.{key}")));
            }
        }
    }
    if problems.len() > before {
        return;
    }

    let mut tables: Vec<String> = Vec::new();
    for part in PARTS.iter().filter(|p| p.usable) {
        let table_field = match part.table {
            "CHASSIS" => car.weight.is_some(),
            "ENGINE" => car.power.is_some(),
            "DRIVETRAIN" => car.drive.is_some(),
            _ => false,
        };
        let take_donor = car.take.get(part.key).map(String::as_str);
        if let Some(donor) = take_donor {
            let take_key = format!("{prefix}.take.{}", part.key);
            if cat.car(donor).is_none() {
                problems.push(Problem::simple("E_DATA_CAR", format!("The game has no car called '{donor}'.")).at(take_key));
                continue;
            }
            // addCar replaces a row of `like`'s own parts list, so `like` must have this part.
            if cat.part_row(&car.like, part.table).is_none() {
                problems.push(Problem::simple("E_DATA_PART", format!("The car '{}' has no {} to replace.", car.like, part.name)).at(take_key));
                continue;
            }
            let Some(mut bytes) = donor_row(cat, donor, part.table, part.name, &take_key, problems) else { continue };
            let weight = if part.table == "CHASSIS" { car.weight } else { None };
            let power = if part.table == "ENGINE" { car.power } else { None };
            let drive = if part.table == "DRIVETRAIN" { car.drive.as_deref() } else { None };
            if let Err(p) = patch_row(part.table, &mut bytes, weight, power, drive) {
                problems.push(p.at(format!("{prefix}.{}", part.key)));
                continue;
            }
            match row_fields(part.table, &bytes) {
                Ok(fields) => tables.push(format!("{}: {}", part.table, fields_object(&fields))),
                Err(p) => problems.push(p.at(format!("{prefix}.{}", part.key))),
            }
        } else if table_field {
            if cat.part_row(&car.like, part.table).is_none() {
                problems.push(Problem::simple("E_DATA_PART", format!("The car '{}' has no {} to change.", car.like, part.name)).at(format!("{prefix}.{}", part.key)));
                continue;
            }
            let entry = match part.table {
                "CHASSIS" => format!("{}: {{ mass: {} }}", part.table, car.weight.unwrap()),
                "ENGINE" => format!("{}: {{ power_ps: {} }}", part.table, car.power.unwrap()),
                "DRIVETRAIN" => format!(
                    "{}: {{ drivetrain_present: 1, drivetrain_type: {} }}",
                    part.table,
                    drive_index(car.drive.as_deref().unwrap_or("")).unwrap_or(0)
                ),
                _ => continue,
            };
            tables.push(entry);
        }
    }
    if problems.len() > before {
        return;
    }

    let mut props = vec![format!("name: {}", js_string(&car.name))];
    if let Some(maker) = &car.maker {
        props.push(format!("makerId: {}", js_string(maker)));
    }
    if let Some(price) = car.price {
        props.push(format!("price: {price}"));
    }
    if let Some(year) = car.year {
        props.push(format!("year: {year}"));
    }
    if !tables.is_empty() {
        props.push(format!("tables: {{ {} }}", tables.join(", ")));
    }
    emitter.call(
        "addCar",
        &format!("{}, {}, {{ {} }}", js_string(&car.id), js_string(&car.like), props.join(", ")),
    );
}

/// Reads the game tables, checks the changes and new cars, and gives the imports and statements
/// for the mod's data entry.
pub fn script(changes: &Changes, new_cars: &[NewCar], game_data: &Path) -> Result<Script, Vec<Problem>> {
    let cat = Catalogue::load(game_data).map_err(|p| vec![p])?;
    let mut emitter = Emitter::new();
    let mut problems = Vec::new();
    for (car_id, change) in &changes.change {
        emit_change(car_id, change, &cat, &mut emitter, &mut problems);
    }
    for car in new_cars {
        emit_new_car(car, &cat, &mut emitter, &mut problems);
    }
    if problems.is_empty() {
        Ok(emitter.finish())
    } else {
        Err(problems)
    }
}

/// The statements of the data entry for `data/cars.toml` changes only.
pub fn to_script(changes: &Changes, game_data: &Path) -> Result<String, Vec<Problem>> {
    script(changes, &[], game_data).map(|s| s.statements)
}

