//! The letters the game's own fonts have: a text with others shows gaps in the game.

use std::collections::HashSet;
use std::sync::LazyLock;

use serde_json::Value;
use studio_core::Problem;

/// How many of the missing letters a warning names.
const MOST_NAMED: usize = 20;

/// GT Beyond's `runtime/fonts`, written by `tools/game_letters.py`.
static LETTERS: LazyLock<HashSet<u32>> = LazyLock::new(|| {
    let code = |hex| u32::from_str_radix(hex, 16).expect("written by tools/game_letters.py");
    include_str!("game_letters.txt")
        .split_whitespace()
        .flat_map(|range| {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            code(first)..=code(last)
        })
        .collect()
});

/// Warnings for the texts of a project's file that the game writes with its own fonts, the mod's name and author among
/// them (the game's page Mods). Its description and page show only in the launcher and the Workshop, which have fonts of
/// their own; model, part and picture names are never shown.
pub fn check(file: &str, text: &str) -> Vec<Problem> {
    // The fields that hold such texts; none named: every text of the file.
    let fields: &[&str] = match file.split('/').collect::<Vec<_>>()[..] {
        ["menus", name] if name.ends_with(".toml") => {
            &["title", "subtitle", "help", "text", "unit", "value", "options", "head", "rows", "left", "right"]
        }
        ["championships", name] if name.ends_with(".toml") => &["name", "description", "drivers"],
        ["cars", _, "car.toml"] => &["name"],
        ["brands", name] if name.ends_with(".toml") => &["name"],
        ["mod.toml"] => &["name", "author"],
        _ if gtcore::texts::stem(file).is_some_and(|language| gtcore::texts::LANGUAGES.contains(&language)) => &[],
        _ => return Vec::new(),
    };
    // A file that cannot be read is said to be wrong by others.
    let read: Option<Value> = match file.ends_with(".json") {
        true => serde_json::from_str(text).ok(),
        false => toml_edit::de::from_str(text).ok(),
    };
    let mut found = Vec::new();
    if let Some(read) = read {
        walk(&read, "", "", &mut |key, field, text| {
            if !fields.is_empty() && !fields.contains(&field) {
                return;
            }
            let mut missing = Vec::new();
            for letter in text.chars().filter(|c| !c.is_control() && !LETTERS.contains(&u32::from(*c))) {
                if missing.len() < MOST_NAMED && !missing.contains(&letter) {
                    missing.push(letter);
                }
            }
            if !missing.is_empty() {
                let missing = missing.into_iter().map(named).collect::<Vec<_>>().join(" ");
                let message = format!("{key} in {file} has characters the game's own font cannot show: {missing}");
                found.push(Problem::new("W_LETTERS", message).at(file).key(key).warning());
            }
        });
    }
    found
}

/// The letter itself, or its code point when there is nothing to see of it: a space, a joiner, a variation selector.
fn named(letter: char) -> String {
    let unseen = letter.is_whitespace()
        || matches!(letter, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{e0000}'..='\u{e01ef}');
    if unseen { format!("U+{:04X}", u32::from(letter)) } else { letter.to_string() }
}

/// Every text below `value`, with its dotted key and the name of the field that holds it.
fn walk(value: &Value, key: &str, field: &str, visit: &mut dyn FnMut(&str, &str, &str)) {
    let below = |name: &str| if key.is_empty() { name.to_string() } else { format!("{key}.{name}") };
    match value {
        Value::String(text) => visit(key, field, text),
        Value::Array(list) => list.iter().enumerate().for_each(|(at, v)| walk(v, &below(&at.to_string()), field, visit)),
        Value::Object(map) => map.iter().for_each(|(name, v)| walk(v, &below(name), name, visit)),
        _ => {}
    }
}
