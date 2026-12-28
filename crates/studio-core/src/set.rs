//! One value of a TOML file, changed without touching the author's comments, order and spacing.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, Value};

use crate::{Problem, Result, E_TOML, E_VALUE};

/// A step on the way to a value: a name, or a place in a list (from 0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Key {
    Place(usize),
    Name(String),
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Key::Place(place) => write!(f, "{place}"),
            Key::Name(name) => f.write_str(name),
        }
    }
}

pub fn dotted(key: &[Key]) -> String {
    key.iter().map(Key::to_string).collect::<Vec<_>>().join(".")
}

pub fn parse(file: &str, text: &str) -> Result<DocumentMut> {
    text.parse::<DocumentMut>().map_err(|e| toml_problem(file, text, e.message(), e.span()))
}

/// A problem with the line and column of `span`.
pub fn toml_problem(file: &str, text: &str, message: &str, span: Option<std::ops::Range<usize>>) -> Problem {
    let mut problem = Problem::new(E_TOML, message.trim().replace('\n', " ")).at(file);
    if let Some(before) = span.and_then(|s| text.get(..s.start)) {
        problem.line = Some(before.matches('\n').count() as u32 + 1);
        problem.column = Some(before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1);
    }
    problem
}

/// `text` with `key` set to `value`; `null` takes it out. Tables on the way are made; a list grows by one when the place
/// is its length.
pub fn set(file: &str, text: &str, key: &[Key], value: &Json) -> Result<String> {
    let mut doc = parse(file, text)?;
    let wrong = |why: &str| Problem::new(E_VALUE, format!("{} cannot be set: {why}.", dotted(key))).at(file).key(dotted(key));
    let (last, way) = key.split_last().ok_or_else(|| wrong("no name is given"))?;
    let mut here = At::Table(doc.as_table_mut());
    for step in way {
        // Nothing to take out where there is nothing.
        if value.is_null() && !here.has(step) {
            return Ok(text.to_string());
        }
        here = here.enter(step).ok_or_else(|| wrong(&format!("{step} is not a table or list here")))?;
    }
    here.put(last, value).map_err(|why| wrong(&why))?;
    Ok(doc.to_string())
}

enum At<'a> {
    Table(&'a mut Table),
    Inline(&'a mut InlineTable),
    List(&'a mut Array),
    Tables(&'a mut ArrayOfTables),
}

impl<'a> At<'a> {
    fn of(item: &'a mut Item) -> Option<At<'a>> {
        match item {
            Item::Table(t) => Some(At::Table(t)),
            Item::ArrayOfTables(t) => Some(At::Tables(t)),
            Item::Value(v) => At::of_value(v),
            Item::None => None,
        }
    }

    fn of_value(value: &'a mut Value) -> Option<At<'a>> {
        match value {
            Value::InlineTable(t) => Some(At::Inline(t)),
            Value::Array(a) => Some(At::List(a)),
            _ => None,
        }
    }

    fn has(&self, step: &Key) -> bool {
        match (self, step) {
            (At::Table(t), Key::Name(name)) => t.contains_key(name),
            (At::Inline(t), Key::Name(name)) => t.contains_key(name),
            (At::List(a), Key::Place(n)) => *n < a.len(),
            (At::Tables(a), Key::Place(n)) => *n < a.len(),
            _ => false,
        }
    }

    fn enter(self, step: &Key) -> Option<At<'a>> {
        match (self, step) {
            (At::Table(t), Key::Name(name)) => {
                At::of(t.entry(name).or_insert_with(|| {
                    let mut made = Table::new();
                    made.set_implicit(true);
                    Item::Table(made)
                }))
            }
            (At::Inline(t), Key::Name(name)) => {
                At::of_value(t.entry(name).or_insert_with(|| Value::InlineTable(InlineTable::new())))
            }
            (At::List(a), Key::Place(n)) => At::of_value(a.get_mut(*n)?),
            (At::Tables(a), Key::Place(n)) => a.get_mut(*n).map(At::Table),
            _ => None,
        }
    }

    fn put(self, last: &Key, value: &Json) -> std::result::Result<(), String> {
        match (self, last) {
            (At::Table(t), Key::Name(name)) => {
                if value.is_null() {
                    t.remove(name);
                } else {
                    let mut item = item_of(value)?;
                    // What is there keeps its name with the comments before it, and a value the comment behind it.
                    match t.get_mut(name) {
                        Some(old) => {
                            if let (Item::Value(old), Item::Value(new)) = (&*old, &mut item) {
                                *new.decor_mut() = old.decor().clone();
                            }
                            *old = item;
                        }
                        None => drop(t.insert(name, item)),
                    }
                }
            }
            (At::Inline(t), Key::Name(name)) => {
                if value.is_null() {
                    t.remove(name);
                } else {
                    let value = value_of(value)?;
                    match t.get_mut(name) {
                        Some(old) => *old = value,
                        None => drop(t.insert(name, value)),
                    }
                }
            }
            (At::List(a), Key::Place(n)) if *n < a.len() => {
                if value.is_null() {
                    a.remove(*n);
                } else {
                    a.replace(*n, value_of(value)?);
                }
            }
            (At::List(a), Key::Place(n)) if *n == a.len() && !value.is_null() => a.push(value_of(value)?),
            (At::Tables(a), Key::Place(n)) if *n < a.len() && value.is_null() => {
                a.remove(*n);
            }
            (At::Tables(a), Key::Place(n)) if *n <= a.len() => {
                let table = table_of(value.as_object().ok_or("an entry of this list is a table")?)?;
                match a.get_mut(*n) {
                    Some(old) => *old = table,
                    None => a.push(table),
                }
            }
            (_, Key::Place(n)) => return Err(format!("the list has no place {n}")),
            (_, Key::Name(name)) => return Err(format!("{name} is asked of a list")),
        }
        Ok(())
    }
}

fn table_of(fields: &serde_json::Map<String, Json>) -> std::result::Result<Table, String> {
    let mut table = Table::new();
    for (name, value) in fields.iter().filter(|(_, v)| !v.is_null()) {
        TableLike::insert(&mut table, name, item_of(value)?);
    }
    Ok(table)
}

fn item_of(value: &Json) -> std::result::Result<Item, String> {
    match value {
        Json::Object(fields) => Ok(Item::Table(table_of(fields)?)),
        Json::Array(all) if !all.is_empty() && all.iter().all(Json::is_object) => {
            let mut tables = ArrayOfTables::new();
            for one in all.iter().filter_map(Json::as_object) {
                tables.push(table_of(one)?);
            }
            Ok(Item::ArrayOfTables(tables))
        }
        other => Ok(Item::Value(value_of(other)?)),
    }
}

fn value_of(value: &Json) -> std::result::Result<Value, String> {
    Ok(match value {
        Json::Null => return Err("a list cannot hold nothing".into()),
        Json::Bool(b) => Value::from(*b),
        Json::Number(n) => match n.as_i64() {
            Some(whole) => Value::from(whole),
            None => Value::from(n.as_f64().filter(|f| f.is_finite()).ok_or("the number is too large")?),
        },
        Json::String(s) => Value::from(s.as_str()),
        Json::Array(all) => Value::Array(all.iter().map(value_of).collect::<std::result::Result<Array, _>>()?),
        Json::Object(fields) => {
            let mut table = InlineTable::new();
            for (name, value) in fields.iter().filter(|(_, v)| !v.is_null()) {
                table.insert(name, value_of(value)?);
            }
            Value::InlineTable(table)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TEXT: &str = "# mine\nname = \"A\" # keep\n\n[fit]\nturn = [0, 0, 0]\n\n[[colours]]\nname = \"Red\" # first\n";

    fn name(s: &str) -> Key {
        Key::Name(s.into())
    }

    #[test]
    fn only_the_value_changes() {
        let text = set("x", TEXT, &[name("name")], &json!("B \"q\"")).unwrap();
        assert_eq!(text, TEXT.replace("\"A\"", "'B \"q\"'"));
        let text = set("x", TEXT, &[name("fit"), name("turn"), Key::Place(1)], &json!(-90)).unwrap();
        assert!(text.contains("-90") && text.contains("# mine") && text.contains("# first"), "{text}");
    }

    #[test]
    fn tables_and_lists_grow_and_shrink() {
        let text = set("x", TEXT, &[name("wheels"), name("fl")], &json!({ "radius": 0.3, "parts": ["a"] })).unwrap();
        assert!(text.contains("[wheels.fl]") && !text.contains("[wheels]\n"), "{text}");
        let text = set("x", &text, &[name("colours"), Key::Place(1)], &json!({ "name": "Blue" })).unwrap();
        assert_eq!(text.matches("[[colours]]").count(), 2, "{text}");
        let text = set("x", &text, &[name("colours"), Key::Place(0)], &Json::Null).unwrap();
        assert!(!text.contains("Red") && text.contains("Blue"), "{text}");
        // Nothing to take out is not an error and changes nothing.
        assert_eq!(set("x", TEXT, &[name("wheels"), name("fl")], &Json::Null).unwrap(), TEXT);
    }

    #[test]
    fn what_cannot_be_set_is_said() {
        for (key, value) in [
            (vec![], json!(1)),
            (vec![name("name"), name("x")], json!(1)),
            (vec![name("colours"), Key::Place(5)], json!({})),
            (vec![name("colours"), Key::Place(0)], json!(3)),
            (vec![name("fit"), name("turn"), name("x")], json!(3)),
        ] {
            assert!(set("x", TEXT, &key, &value).is_err(), "{key:?}");
        }
        let problem = set("x", "a = 1\nb = = 2\n", &[name("a")], &json!(2)).unwrap_err();
        assert_eq!((problem.code.as_str(), problem.line), (E_TOML, Some(2)));
    }
}
