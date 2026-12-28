use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::check::{check_all, expanded_cars};
use crate::{ChampionshipData, Lists, Problem, Repeat};

/// Additional pieces for callers that deliberately join areas themselves.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScriptParts {
    pub imports: BTreeMap<String, BTreeSet<String>>,
    pub declarations: String,
    /// Statements for inside `main()`, already indented by two spaces.
    pub main_body: String,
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
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            character if character <= '\u{1f}' => {
                let _ = write!(out, "\\u{:04x}", character as u32);
            }
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

fn function_name(index: usize, id: &str) -> String {
    let mut name = format!("champ_{index}_");
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() {
            name.push(byte as char);
        } else {
            name.push('_');
        }
    }
    name
}

fn strings(values: &[String]) -> String {
    values.iter().map(|value| quote(value)).collect::<Vec<_>>().join(", ")
}

fn declaration(data: &ChampionshipData, index: usize, lists: &Lists) -> String {
    let name = function_name(index, &data.id);
    let id = quote(&data.id);
    let mut out = format!("function {name}(): void {{\n");
    out.push_str("  // Leaving a round early retries it; coming back resumes the saved table.\n");
    out.push_str("  // Giving up loses its points and fee. Repeat controls another run after the final round.\n");
    out.push_str("  defineChampionship({\n");
    let _ = writeln!(out, "    id: {id},");
    let _ = writeln!(out, "    name: {},", quote(&data.name));
    out.push_str("    rounds: [\n");
    for round in &data.rounds {
        let course = if round.reverse { format!("r_{}", round.course) } else { round.course.clone() };
        out.push_str("      {\n");
        let _ = writeln!(out, "        courseId: {},", quote(&course));
        let _ = writeln!(out, "        laps: {},", round.laps);
        if let Some(car) = &round.player_car {
            let _ = writeln!(out, "        playerCarId: {},", quote(car));
        }
        out.push_str("        opponents: [\n");
        for opponent in &round.opponents {
            let _ = write!(out, "          {{ carId: {}, aiSkill: {}", quote(&opponent.car), opponent.skill);
            if let Some(colour) = opponent.colour {
                let _ = write!(out, ", colour: {colour}");
            }
            out.push_str(" },\n");
        }
        out.push_str("        ],\n      },\n");
    }
    out.push_str("    ],\n");
    let points = data.points.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
    let _ = writeln!(out, "    points: [{points}],");
    out.push_str("    prizes: [\n");
    for prize in &data.prizes {
        let mut fields = Vec::new();
        if let Some(credits) = prize.credits {
            fields.push(format!("credits: {credits}"));
        }
        if let Some(car) = &prize.car {
            fields.push(format!("carId: {}", quote(car)));
        }
        let _ = writeln!(out, "      {{ {} }},", fields.join(", "));
    }
    out.push_str("    ],\n");
    if !data.drivers.is_empty() {
        let _ = writeln!(out, "    drivers: [{}],", strings(&data.drivers));
    }
    if let Some(fee) = data.entry_fee {
        let _ = writeln!(out, "    entryFee: {fee},");
    }
    let selected = lists.cars.map(|cars| expanded_cars(data, cars));
    let has_cars = selected.as_ref().is_some_and(|cars| !cars.is_empty());
    if has_cars || data.entry.max_power_ps.is_some() {
        out.push_str("    allowed: {\n");
        if let Some(cars) = selected.filter(|cars| !cars.is_empty()) {
            let _ = writeln!(out, "      cars: [{}],", strings(&cars));
        }
        if let Some(power) = data.entry.max_power_ps {
            let _ = writeln!(out, "      maxPowerPs: {power},");
        }
        out.push_str("    },\n");
    }
    let repeat = match data.repeat {
        Repeat::Once => "once",
        Repeat::Always => "always",
    };
    let _ = writeln!(out, "    repeat: \"{repeat}\",");
    out.push_str("  });\n");
    if index < 8 {
        out.push_str("  const registered = registerMenuTile({\n");
        let _ = writeln!(out, "    id: {id},");
        let _ = writeln!(out, "    title: {},", quote(&data.name));
        if let Some(description) = &data.description {
            let _ = writeln!(out, "    subtitle: {},", quote(description));
        }
        if let Some(picture) = &data.picture {
            let _ = writeln!(out, "    picture: {},", quote(picture));
        }
        out.push_str("  });\n");
        out.push_str("  if (!registered.ok) {\n");
        out.push_str("    log(\"studio-champ: \" + registered.message);\n");
        out.push_str("  }\n");
        out.push_str("  on(\"tile_press\", (press) => {\n");
        let _ = writeln!(out, "    if (press.tileId == {id}) {{");
        let _ = writeln!(out, "      openChampionship({id});");
        out.push_str("    }\n  });\n");
    }
    out.push_str("}\n");
    out
}

fn generate(championships: &[ChampionshipData], lists: &Lists) -> ScriptParts {
    let mut result = ScriptParts::default();
    if championships.is_empty() {
        return result;
    }
    result.imports.insert("gtts:career".into(), BTreeSet::from(["defineChampionship".into(), "openChampionship".into()]));
    result.imports.insert("gtts:devtools".into(), BTreeSet::from(["log".into()]));
    result.imports.insert("gtts:events".into(), BTreeSet::from(["on".into()]));
    result.imports.insert("gtts:ui".into(), BTreeSet::from(["registerMenuTile".into()]));
    for (index, data) in championships.iter().enumerate() {
        if index > 0 {
            result.declarations.push('\n');
        }
        result.declarations.push_str(&declaration(data, index, lists));
        let _ = writeln!(result.main_body, "  {}();", function_name(index, &data.id));
    }
    result
}

/// Validated shareable pieces. Most Studio callers want the one-file `to_script` instead.
pub fn parts(championships: &[ChampionshipData], lists: &Lists) -> Result<ScriptParts, Vec<Problem>> {
    let errors = check_all(championships, lists);
    if errors.is_empty() {
        Ok(generate(championships, lists))
    } else {
        Err(errors)
    }
}

fn complete_file(parts: &ScriptParts) -> String {
    let mut out = String::new();
    for (module, names) in &parts.imports {
        let names = names.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
        let _ = writeln!(out, "import {{ {names} }} from \"{module}\";");
    }
    if !parts.imports.is_empty() {
        out.push('\n');
    }
    out.push_str(&parts.declarations);
    if !parts.declarations.is_empty() {
        out.push('\n');
    }
    out.push_str("export function main(): void {\n");
    out.push_str(&parts.main_body);
    out.push_str("}\n");
    out
}

/// Validated one-file generation for callers that do not check separately.
pub fn try_to_script(championships: &[ChampionshipData], lists: &Lists) -> Result<String, Vec<Problem>> {
    parts(championships, lists).map(|parts| complete_file(&parts))
}

/// One complete `scripts/studio/championships.ts`, with its own exported `main()`.
/// Call `check_all` first; this function only formats data that has already been checked.
pub fn to_script(championships: &[ChampionshipData], lists: &Lists) -> String {
    complete_file(&generate(championships, lists))
}

/// `gtts:career`, `gtts:events` and `gtts:ui` all declare an empty permission list.
pub fn permissions(_championships: &[ChampionshipData]) -> Vec<String> {
    Vec::new()
}

/// Only the first eight championships register tiles; all sixteen are defined and can be opened by id.
pub fn tiles(championships: &[ChampionshipData]) -> Vec<String> {
    championships.iter().take(8).map(|data| data.id.clone()).collect()
}
