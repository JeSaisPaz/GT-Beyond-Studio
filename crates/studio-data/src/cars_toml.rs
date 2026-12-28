//! `data/cars.toml`: the changes of the game's own cars.
//!
//! Only what is changed is written. The text forms keep comments and order (toml_edit).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use toml_edit::{Document, DocumentMut, Item, Table, Value};

use crate::fields::{drive_index, fields, part_def_by_key};
use crate::catalogue::GameCar;
use crate::Problem;

/// The whole file: changes by the game's car id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Changes {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub change: BTreeMap<String, CarChange>,
}

/// The changes of one car of the game. Absent means kept as the game has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CarChange {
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
    /// Part table key -> donor car id: parts taken over whole from another car.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub take: BTreeMap<String, String>,
}

fn field(key: &str) -> Option<crate::Field> {
    fields().into_iter().find(|f| f.key == key)
}

fn line_col(text: &str, offset: usize) -> (u32, u32) {
    let before = text.get(..offset.min(text.len())).unwrap_or("");
    let line = before.bytes().filter(|&b| b == b'\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, column)
}

fn span_problem(code: &str, message: impl Into<String>, text: &str, span: Option<std::ops::Range<usize>>) -> Problem {
    let mut p = Problem::simple(code, message);
    if let Some(span) = span {
        let (line, column) = line_col(text, span.start);
        p.line = Some(line);
        p.column = Some(column);
    }
    p
}

fn check_number(field: &crate::Field, n: i64) -> Result<(), String> {
    let (Some(min), Some(max)) = (field.min, field.max) else {
        return Err(format!("{} must be a text.", field.name));
    };
    if n < min || n > max {
        let unit = if field.unit.is_empty() { String::new() } else { format!(" {}", field.unit) };
        return Err(format!("{} must be a whole number from {min} to {max}{unit}.", field.name));
    }
    Ok(())
}

fn int_field(key: &str, value: &Value) -> Result<i64, String> {
    let field = field(key).ok_or_else(|| format!("there is no setting called {key}"))?;
    let n = value
        .as_integer()
        .ok_or_else(|| format!("{} must be a whole number.", field.name))?;
    check_number(&field, n)?;
    Ok(n)
}

/// Validates the values of a change that do not need the catalogue.
pub(crate) fn validate_change(change: &CarChange, prefix: &str) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut numeric = |key: &str, value: i64| {
        let field = field(key).expect("known field");
        if let Err(message) = check_number(&field, value) {
            out.push(Problem::simple("E_DATA_FIELD", message).at(format!("{prefix}.{key}")));
        }
    };
    if let Some(v) = change.price {
        numeric("price", i64::from(v));
    }
    if let Some(v) = change.year {
        numeric("year", i64::from(v));
    }
    if let Some(v) = change.power {
        numeric("power", i64::from(v));
    }
    if let Some(v) = change.weight {
        numeric("weight", i64::from(v));
    }
    if let Some(v) = &change.drive {
        if drive_index(v).is_none() {
            out.push(
                Problem::simple(
                    "E_DATA_FIELD",
                    format!("Drive must be one of {}.", crate::fields::DRIVE_CHOICES.join(", ")),
                )
                .at(format!("{prefix}.drive")),
            );
        }
    }
    for part in change.take.keys() {
        if part_def_by_key(part).is_none() {
            out.push(
                Problem::simple(
                    "E_DATA_PART",
                    format!("There is no tuning part called '{part}'."),
                )
                .at(format!("{prefix}.take.{part}")),
            );
        }
    }
    out
}

fn value_for(change: &CarChange, key: &str) -> Option<Value> {
    match key {
        "price" => change.price.map(|v| Value::from(i64::from(v))),
        "year" => change.year.map(|v| Value::from(i64::from(v))),
        "power" => change.power.map(|v| Value::from(i64::from(v))),
        "weight" => change.weight.map(|v| Value::from(i64::from(v))),
        "drive" => change.drive.as_ref().map(|v| Value::from(v.as_str())),
        _ => None,
    }
}

fn take_items(item: &Item) -> Option<Vec<(String, Value)>> {
    if let Some(table) = item.as_table() {
        return Some(table.iter().filter_map(|(k, v)| Some((k.to_string(), v.as_value()?.clone()))).collect());
    }
    if let Some(inline) = item.as_value().and_then(|v| v.as_inline_table()) {
        return Some(inline.iter().map(|(k, v)| (k.to_string(), v.clone())).collect());
    }
    None
}

/// Reads `data/cars.toml`. Unknown keys, wrong types and values outside their range are refused.
pub fn parse(text: &str) -> Result<Changes, Vec<Problem>> {
    let doc: Document<&str> = match Document::parse(text) {
        Ok(d) => d,
        Err(e) => {
            let p = span_problem("E_DATA_PARSE", format!("The file cannot be read: {}.", e.message()), text, e.span());
            return Err(vec![p]);
        }
    };
    let mut problems = Vec::new();
    let mut changes = Changes::default();
    for (root_key, item) in doc.as_table().iter() {
        if root_key != "change" {
            let key_span = doc.as_table().key(root_key).and_then(|k| k.span());
            let mut p = span_problem(
                "E_DATA_ROOT",
                format!("data/cars.toml has no table called '{root_key}'."),
                text,
                key_span.or_else(|| item.span()),
            );
            p.key = Some(root_key.to_string());
            problems.push(p);
            continue;
        }
        let Some(change_table) = item.as_table() else {
            let mut p = span_problem("E_DATA_SHAPE", "[change] must be a table of cars.", text, item.span());
            p.key = Some("change".to_string());
            problems.push(p);
            continue;
        };
        for (car_id, car_item) in change_table.iter() {
            let prefix = format!("change.{car_id}");
            let car_span = change_table.key(car_id).and_then(|k| k.span());
            let Some(car_table) = car_item.as_table() else {
                let mut p = span_problem("E_DATA_SHAPE", format!("{car_id} must be a table of settings."), text, car_span.clone().or_else(|| car_item.span()));
                p.key = Some(prefix);
                problems.push(p);
                continue;
            };
            let mut change = CarChange::default();
            for (key, value) in car_table.iter() {
                let key_path = format!("{prefix}.{key}");
                let key_span = car_table.key(key).and_then(|k| k.span());
                let value_span = key_span.or_else(|| value.span());
                if key == "take" {
                    let Some(items) = take_items(value) else {
                        let mut p = span_problem("E_DATA_SHAPE", "take must be a table of part = car.", text, value_span);
                        p.key = Some(key_path);
                        problems.push(p);
                        continue;
                    };
                    for (part, donor) in items {
                        let part_path = format!("{key_path}.{part}");
                        let take_span = value.as_table().and_then(|t| t.key(&part)).and_then(|k| k.span()).or_else(|| donor.span());
                        if part_def_by_key(&part).is_none() {
                            let mut p = span_problem("E_DATA_PART", format!("There is no tuning part called '{part}'."), text, take_span);
                            p.key = Some(part_path);
                            problems.push(p);
                            continue;
                        }
                        match donor.as_str() {
                            Some(s) if !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.' || b == b':') => {
                                change.take.insert(part, s.to_string());
                            }
                            _ => {
                                let mut p = span_problem("E_DATA_FIELD", format!("The part '{part}' must name a car of the game."), text, take_span);
                                p.key = Some(part_path);
                                problems.push(p);
                            }
                        }
                    }
                    continue;
                }
                let Some(meta) = field(key) else {
                    let mut p = span_problem("E_DATA_FIELD", format!("There is no setting called '{key}'."), text, value_span);
                    p.key = Some(key_path);
                    problems.push(p);
                    continue;
                };
                if meta.is_choice() {
                    match value.as_str() {
                        Some(s) if meta.choices.iter().any(|c| c == s) => {
                            change.drive = Some(s.to_string());
                        }
                        _ => {
                            let mut p = span_problem(
                                "E_DATA_FIELD",
                                format!("{} must be one of {}.", meta.name, meta.choices.join(", ")),
                                text,
                                value_span,
                            );
                            p.key = Some(key_path);
                            problems.push(p);
                        }
                    }
                    continue;
                }
                let parsed = value
                    .as_value()
                    .ok_or_else(|| format!("{} must be a whole number.", meta.name))
                    .and_then(|v| int_field(key, v));
                match parsed {
                    Ok(n) => {
                        let ok = match key {
                            "price" => u32::try_from(n).ok().map(|v| change.price = Some(v)).is_some(),
                            "year" => i16::try_from(n).ok().map(|v| change.year = Some(v)).is_some(),
                            "power" => u16::try_from(n).ok().map(|v| change.power = Some(v)).is_some(),
                            "weight" => u16::try_from(n).ok().map(|v| change.weight = Some(v)).is_some(),
                            _ => false,
                        };
                        if !ok {
                            let mut p = span_problem("E_DATA_FIELD", format!("{} is out of range.", meta.name), text, value_span);
                            p.key = Some(key_path);
                            problems.push(p);
                        }
                    }
                    Err(message) => {
                        let mut p = span_problem("E_DATA_FIELD", message, text, value_span);
                        p.key = Some(key_path);
                        problems.push(p);
                    }
                }
            }
            if !change.take.is_empty()
                || change.price.is_some()
                || change.year.is_some()
                || change.power.is_some()
                || change.weight.is_some()
                || change.drive.is_some()
            {
                changes.change.insert(car_id.to_string(), change);
            }
        }
    }
    if problems.is_empty() {
        Ok(changes)
    } else {
        Err(problems)
    }
}

fn set_value(table: &mut Table, key: &str, value: Value) {
    if let Some(Item::Value(old)) = table.get_mut(key) {
        let decor = old.decor().clone();
        let mut new = value;
        *new.decor_mut() = decor;
        *old = new;
    } else {
        table.insert(key, Item::Value(value));
    }
}

/// Writes `data/cars.toml`, keeping comments and the order of what stays.
pub fn render(old_text: &str, changes: &Changes) -> String {
    let mut doc = old_text.parse::<DocumentMut>().unwrap_or_default();
    if changes.change.is_empty() {
        doc.as_table_mut().remove("change");
        return doc.to_string();
    }
    if !matches!(doc.as_table().get("change"), Some(Item::Table(_))) {
        let mut table = Table::new();
        table.set_implicit(true);
        doc.as_table_mut().insert("change", Item::Table(table));
    }
    {
        let change_table = doc
            .as_table_mut()
            .get_mut("change")
            .and_then(Item::as_table_mut)
            .expect("change is a table");
        let existing: Vec<String> = change_table.iter().map(|(k, _)| k.to_string()).collect();
        for key in existing {
            if !changes.change.contains_key(&key) {
                change_table.remove(&key);
            }
        }
        for (car_id, change) in &changes.change {
            if !matches!(change_table.get(car_id), Some(Item::Table(_))) {
                change_table.insert(car_id, Item::Table(Table::new()));
            }
            let car_table = change_table
                .get_mut(car_id)
                .and_then(Item::as_table_mut)
                .expect("car is a table");
            let existing: Vec<String> = car_table.iter().map(|(k, _)| k.to_string()).collect();
            for key in existing {
                if key != "take" && value_for(change, &key).is_none() {
                    car_table.remove(&key);
                }
            }
            let mut any_scalar = false;
            for meta in fields() {
                if let Some(value) = value_for(change, &meta.key) {
                    set_value(car_table, &meta.key, value);
                    any_scalar = true;
                }
            }
            if change.take.is_empty() {
                car_table.remove("take");
            } else {
                if !matches!(car_table.get("take"), Some(Item::Table(_))) {
                    car_table.insert("take", Item::Table(Table::new()));
                }
                let take_table = car_table
                    .get_mut("take")
                    .and_then(Item::as_table_mut)
                    .expect("take is a table");
                let existing: Vec<String> = take_table.iter().map(|(k, _)| k.to_string()).collect();
                for key in existing {
                    if !change.take.contains_key(&key) {
                        take_table.remove(&key);
                    }
                }
                for (part, donor) in &change.take {
                    set_value(take_table, part, Value::from(donor.as_str()));
                }
            }
            let has_take = !change.take.is_empty();
            car_table.set_implicit(!any_scalar && has_take);
            if !any_scalar && !has_take {
                change_table.remove(car_id);
            }
        }
        if change_table.is_empty() {
            doc.as_table_mut().remove("change");
        }
    }
    doc.to_string()
}

/// Checks a file's changes against the game's cars.
pub fn check(changes: &Changes, cars: &[GameCar]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (car_id, change) in &changes.change {
        let prefix = format!("change.{car_id}");
        if !cars.iter().any(|c| c.id == *car_id) {
            problems.push(
                Problem::simple("E_DATA_CAR", format!("The game has no car called '{car_id}'.")).at(prefix.clone()),
            );
            continue;
        }
        problems.extend(validate_change(change, &prefix));
        for (part, donor) in &change.take {
            let key = format!("{prefix}.take.{part}");
            if !cars.iter().any(|c| c.id == *donor) {
                problems.push(
                    Problem::simple("E_DATA_CAR", format!("The game has no car called '{donor}'.")).at(key),
                );
            }
        }
    }
    problems
}
