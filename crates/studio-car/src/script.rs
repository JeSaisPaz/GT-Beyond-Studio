use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::{Map, Value as Json};
use studio_core::car::{BrandFile, CarFile, Colour};
use studio_data::{Catalogue, Script};

use crate::Problem;

fn car_problem(code: &str, message: impl Into<String>, key: impl Into<String>) -> Problem {
    Problem::new(code, message).at("car.toml").key(key)
}

#[derive(Debug, Default)]
pub struct ScriptOptions<'a> {
    /// The game's cars and their parts; without them names cannot be checked and no part taken over.
    pub catalogue: Option<&'a Catalogue>,
    /// Emit `model` and `engine`, and allow `setCarModel`: `gtts:data` has them from 1.3 on.
    pub api_1_3: bool,
}

/// The data script's part for all cars of a mod. `with_model` names the cars whose `.gtcar` is in the mod.
pub fn script(
    cars: &[(String, CarFile)],
    brands: &BTreeMap<String, BrandFile>,
    with_model: &BTreeSet<String>,
    options: &ScriptOptions,
) -> Result<Script, Vec<Problem>> {
    let catalogue = options.catalogue;
    let mut emitter = Emitter::default();
    let mut problems = Vec::new();
    // A car names its brand, so the brands come first; a dealer gets all its cars in one call.
    for maker in cars.iter().filter_map(|(_, car)| car.car.maker.as_ref()).collect::<BTreeSet<_>>() {
        if let Some(brand) = brands.get(maker) {
            let (name, country, logo) = (quote(&brand.name), quote(&brand.country), quote(&brand.logo));
            emitter.call("addMaker", &format!("{}, {{ name: {name}, country: {country}, logo: {logo} }}", quote(maker)));
        }
    }
    let mut dealers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, car) in cars {
        let added = add_car(&mut emitter, id, car, with_model.contains(id), catalogue, options);
        if let Err(found) = added {
            problems.extend(found.into_iter().map(|problem| problem.at(&format!("cars/{id}/car.toml"))));
        } else if !car.car.replaces {
            let like = || catalogue?.car(&car.car.like).map(|like| like.maker_id.clone());
            if let Some(maker) = car.car.maker.clone().or_else(like) {
                dealers.entry(maker).or_default().push(quote(id));
            }
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    for (maker, cars) in dealers {
        let every_days = brands.get(&maker).map_or(2, |brand| brand.every_days);
        let change = format!("{}, {{ cars: [{}], everyDays: {every_days} }}", quote(&maker), cars.join(", "));
        emitter.call("addToDealer", &change);
    }
    Ok(emitter.finish())
}

/// The picture that lists of cars show for a colour, beside the `.gtcar`.
pub fn list_picture(id: &str, colour: usize) -> String {
    format!("{id}.{colour}.png")
}

fn add_car(
    emitter: &mut Emitter,
    id: &str,
    car: &CarFile,
    has_model: bool,
    catalogue: Option<&Catalogue>,
    options: &ScriptOptions,
) -> Result<(), Vec<Problem>> {
    if let Some(catalogue) = catalogue {
        if catalogue.car(&car.car.like).is_none() {
            return Err(vec![car_problem("E_CAR_CAR", format!("The game has no car '{}'.", car.car.like), "car.like")]);
        }
        if !car.car.replaces && catalogue.car(id).is_some() {
            return Err(vec![car_problem("E_CAR_CAR", format!("The game already has a car '{id}'."), "id")]);
        }
    }
    let mut fields = Vec::new();
    if options.api_1_3 {
        if has_model {
            fields.push(format!("model: {}", quote(&format!("cars/{id}.gtcar"))));
            if !car.car.replaces {
                // The game wants as many colours as the model has.
                let colour = |(n, colour): (usize, &Colour)| {
                    let (name, dot, picture) = (quote(&colour.name), quote(&colour.colour[..7]), quote(&format!("cars/{}", list_picture(id, n))));
                    format!("{{ name: {name}, colour: {dot}, picture: {picture} }}")
                };
                fields.push(format!("colours: [{}]", car.colours.iter().enumerate().map(colour).collect::<Vec<_>>().join(", ")));
            }
        }
        if let Some(engine) = &car.engine {
            fields.push(format!("engine: {}", json(&Json::Object(engine.clone()))?));
        }
    }
    if car.car.replaces {
        let why = if !options.api_1_3 {
            Some(("E_CAR_API", "Replacing a game car's model needs GT Beyond 0.4.0 or newer."))
        } else if !has_model {
            Some(("E_CAR_NO_MODEL", "A car that replaces one of the game needs a model."))
        } else {
            None
        };
        if let Some((code, message)) = why {
            return Err(vec![car_problem(code, message, "car.replaces")]);
        }
        // A save keeps the number of a colour, also when the mod is gone again.
        let wanted = catalogue.and_then(|catalogue| catalogue.car(&car.car.like)).map_or(0, |like| like.colours);
        if wanted > 0 && wanted != car.colours.len() {
            let text = format!("'{}' is sold in {wanted} colours in the game, so its new model needs {wanted} colours too; it has {}.", car.car.like, car.colours.len());
            return Err(vec![car_problem("E_CAR_COLOURS", text, "colours")]);
        }
        emitter.call("setCarModel", &format!("{}, {{ {} }}", quote(&car.car.like), fields.join(", ")));
        return Ok(());
    }
    fields.push(format!("name: {}", quote(&car.car.name)));
    if let Some(maker) = &car.car.maker {
        fields.push(format!("makerId: {}", quote(maker)));
    }
    if let Some(price) = car.car.price {
        fields.push(format!("price: {price}"));
    }
    if let Some(year) = car.car.year {
        fields.push(format!("year: {year}"));
    }
    let tables = make_tables(car, catalogue)?;
    if !tables.is_empty() {
        let tables = tables.into_iter().map(|(table, fields)| (table, Json::Object(fields))).collect();
        fields.push(format!("tables: {}", json(&Json::Object(tables))?));
    }
    emitter.call("addCar", &format!("{}, {}, {{ {} }}", quote(id), quote(&car.car.like), fields.join(", ")));
    Ok(())
}

fn make_tables(car: &CarFile, catalogue: Option<&Catalogue>) -> Result<BTreeMap<String, Map<String, Json>>, Vec<Problem>> {
    let mut tables: BTreeMap<String, Map<String, Json>> = BTreeMap::new();
    let Some(data) = &car.data else { return Ok(tables) };
    if let Some(weight) = data.weight {
        tables.entry("CHASSIS".into()).or_default().insert("mass".into(), Json::from(weight));
    }
    if let Some(power) = data.power {
        tables.entry("ENGINE".into()).or_default().insert("power_ps".into(), Json::from(power));
    }
    if let Some(drive) = &data.drive {
        let index = drive_index(drive)?;
        let fields = tables.entry("DRIVETRAIN".into()).or_default();
        fields.insert("drivetrain_present".into(), Json::from(1));
        fields.insert("drivetrain_type".into(), Json::from(index));
    }
    if !data.take.is_empty() {
        let catalogue = catalogue.ok_or_else(|| {
            vec![car_problem("E_CAR_CATALOGUE", "Taking a part from another car needs the installed game; choose its folder in the settings.", "data.take")]
        })?;
        let definitions = studio_data::part_tables();
        for (key, donor) in &data.take {
            let definition = definitions.iter().find(|part| &part.key == key).ok_or_else(|| {
                vec![car_problem("E_CAR_PART", format!("There is no tuning part called '{key}'."), format!("data.take.{key}"))]
            })?;
            if catalogue.car(donor).is_none() {
                return Err(vec![car_problem(
                    "E_CAR_CAR",
                    format!("The game has no donor car '{donor}'."),
                    format!("data.take.{key}"),
                )]);
            }
            if catalogue.part_row(&car.car.like, &definition.table).is_none() {
                return Err(vec![car_problem(
                    "E_CAR_PART",
                    format!("The car '{}' has no {} to replace.", car.car.like, definition.name),
                    format!("data.take.{key}"),
                )]);
            }
            let row = catalogue.part_row(donor, &definition.table).ok_or_else(|| {
                vec![car_problem(
                    "E_CAR_PART",
                    format!("The donor car '{donor}' has no {}.", definition.name),
                    format!("data.take.{key}"),
                )]
            })?;
            let mut bytes = row.bytes;
            match definition.table.as_str() {
                "CHASSIS" => {
                    if let Some(weight) = data.weight {
                        put_u16(&mut bytes, 12, weight, &definition.table)?;
                    }
                }
                "ENGINE" => {
                    if let Some(power) = data.power {
                        put_u16(&mut bytes, 30, power, &definition.table)?;
                    }
                }
                "DRIVETRAIN" => {
                    if let Some(drive) = &data.drive {
                        if bytes.len() < 17 {
                            return Err(vec![car_problem("E_CAR_TABLE", "The drivetrain row is too short.", format!("data.take.{key}"))]);
                        }
                        bytes[15] = 1;
                        bytes[16] = drive_index(drive)?;
                    }
                }
                _ => {}
            }
            tables.entry(definition.table.clone()).or_default().insert("f_00".into(), Json::String(hex(&bytes)));
        }
    }
    for (table, fields) in &data.tables {
        tables.entry(table.clone()).or_default().extend(fields.clone());
    }
    Ok(tables)
}

#[derive(Default)]
struct Emitter {
    imports: BTreeSet<String>,
    statements: String,
    next: usize,
}

impl Emitter {
    fn call(&mut self, callee: &str, arguments: &str) {
        self.imports.insert(callee.into());
        let result = format!("studio_car_{}", self.next);
        self.next += 1;
        let _ = writeln!(self.statements, "const {result} = {callee}({arguments});");
        let _ = writeln!(self.statements, "if (!{result}.ok) {{");
        let _ = writeln!(self.statements, "  return {result};");
        let _ = writeln!(self.statements, "}}");
    }

    fn finish(self) -> Script {
        Script { imports: self.imports.into_iter().collect(), statements: self.statements }
    }
}

fn drive_index(drive: &str) -> Result<u8, Vec<Problem>> {
    studio_data::DRIVES
        .iter()
        .position(|candidate| *candidate == drive)
        .map(|index| index as u8)
        .ok_or_else(|| vec![car_problem("E_CAR_FIELD", format!("Drive must be one of {}.", studio_data::DRIVES.join(", ")), "data.drive")])
}

fn put_u16(bytes: &mut [u8], at: usize, value: u16, table: &str) -> Result<(), Vec<Problem>> {
    let target = bytes.get_mut(at..at + 2)
        .ok_or_else(|| vec![car_problem("E_CAR_TABLE", format!("The {table} row is too short."), "data.take")])?;
    target.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 15) as usize] as char);
    }
    out
}

fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character if character <= '\u{1f}' => {
                let _ = write!(out, "\\u{:04x}", character as u32);
            }
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

fn json(value: &Json) -> Result<String, Vec<Problem>> {
    serde_json::to_string(value).map_err(|error| vec![car_problem("E_CAR_SCRIPT", format!("A data value cannot be written: {error}"), "data")])
}
