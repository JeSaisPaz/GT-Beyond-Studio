use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::{check, Action, Align, Diagnostic, Item, ItemKind, ItemValue, Page, Shape};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ScriptParts {
    /// Module name to the value names imported from it, so callers can merge imports without duplicates.
    pub imports: BTreeMap<String, BTreeSet<String>>,
    /// Top-level page functions, ready to concatenate with other generated declarations.
    pub declarations: String,
    /// Statements for inside one main(), already indented by two spaces.
    pub main_body: String,
}

/// All modules used by generated pages are standard GTTS modules and need no mod.toml permission.
pub fn permissions(_pages: &[Page]) -> Vec<String> {
    Vec::new()
}

/// The menu tile ids this crate registers, for the mod-wide combined check.
pub fn tiles(pages: &[Page]) -> Vec<String> {
    pages.iter().map(|page| page.tile.id.clone()).collect()
}

pub fn parts(pages: &[Page]) -> Result<ScriptParts, Vec<Diagnostic>> {
    let mut errors = Vec::new();
    for page in pages {
        errors.extend(check(page));
    }
    errors.extend(cross_check(pages));
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(generate(pages))
}

/// One complete `scripts/studio/menus.ts`. Use `parts` or `try_to_script` when invalid pages must be reported.
pub fn to_script(pages: &[Page]) -> String {
    render_script(generate(pages))
}

pub fn try_to_script(pages: &[Page]) -> Result<String, Vec<Diagnostic>> {
    Ok(render_script(parts(pages)?))
}

fn generate(pages: &[Page]) -> ScriptParts {
    let mut imports = BTreeMap::new();
    let mut declarations = String::new();
    let mut main_body = String::new();
    if !pages.is_empty() {
        import(&mut imports, "gtts:devtools", "log");
        import(&mut imports, "gtts:events", "on");
        import(&mut imports, "gtts:ui", "openPage");
        import(&mut imports, "gtts:ui", "registerMenuTile");
    }
    for page in pages {
        declarations.push_str(&page_function(page, &mut imports));
        declarations.push('\n');
        tile_registration(&mut main_body, page);
    }
    if !pages.is_empty() {
        main_body.push_str("  on(\"tile_press\", (event) => {\n");
        for page in pages {
            writeln!(main_body, "    if (event.tileId == {}) {{", ts_string(&page.tile.id)).unwrap();
            writeln!(main_body, "      {}();", function_name(&page.name)).unwrap();
            main_body.push_str("    }\n");
        }
        main_body.push_str("  });\n");
    }
    ScriptParts { imports, declarations, main_body }
}

fn render_script(parts: ScriptParts) -> String {
    let mut out = String::new();
    for (module, names) in &parts.imports {
        let names = names.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
        writeln!(out, "import {{ {names} }} from {};", ts_string(module)).unwrap();
    }
    if !parts.declarations.is_empty() {
        out.push('\n');
        out.push_str(&parts.declarations);
    }
    out.push_str("\nexport function main(): void {\n");
    out.push_str(&parts.main_body);
    out.push_str("}\n");
    out
}

fn cross_check(pages: &[Page]) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let mut names = BTreeMap::new();
    let mut tiles = BTreeMap::new();
    for (index, page) in pages.iter().enumerate() {
        let base = format!("page {:?}", page.name);
        if let Some(previous) = names.insert(&page.name, index) {
            errors.push(Diagnostic::new(base.clone(), format!("duplicates the page at index {previous}")));
        }
        if let Some(previous) = tiles.insert(&page.tile.id, index) {
            errors.push(Diagnostic::new(format!("{base}.tile.id"), format!("duplicates the tile at index {previous}")));
        }
        for (item_index, item) in page.items.iter().enumerate() {
            if let Some(Action::OpenPage { page: target }) = &item.action {
                if !pages.iter().any(|candidate| candidate.name == *target) {
                    errors.push(Diagnostic::new(
                        format!("{base}.items[{item_index}].action.page"),
                        format!("names no loaded page: {target:?}"),
                    ));
                }
            }
        }
    }
    if pages.len() > 8 {
        errors.push(Diagnostic::new("pages", format!("these pages register {} menu tiles; a mod can have at most 8", pages.len())));
    }
    errors.extend(open_cycles(pages));
    errors
}

fn open_cycles(pages: &[Page]) -> Vec<Diagnostic> {
    let indices: BTreeMap<&str, usize> = pages
        .iter()
        .enumerate()
        .map(|(index, page)| (page.name.as_str(), index))
        .collect();
    let mut edges: Vec<Vec<(usize, String)>> = vec![Vec::new(); pages.len()];
    for (index, page) in pages.iter().enumerate() {
        for (item_index, item) in page.items.iter().enumerate() {
            if let Some(Action::OpenPage { page: target }) = &item.action {
                if let Some(target) = indices.get(target.as_str()) {
                    edges[index].push((
                        *target,
                        format!("page {:?}.items[{item_index}].action.page", page.name),
                    ));
                }
            }
        }
    }

    let mut errors = Vec::new();
    let mut colour = vec![0u8; pages.len()];
    for start in 0..pages.len() {
        if colour[start] != 0 {
            continue;
        }
        colour[start] = 1;
        let mut stack = vec![(start, 0usize)];
        while let Some((node, next)) = stack.last().copied() {
            if next == edges[node].len() {
                colour[node] = 2;
                stack.pop();
                continue;
            }
            let (target, place) = &edges[node][next];
            if let Some(last) = stack.last_mut() {
                last.1 += 1;
            }
            match colour[*target] {
                0 => {
                    colour[*target] = 1;
                    stack.push((*target, 0));
                }
                1 => errors.push(Diagnostic::new(
                    place.clone(),
                    "this open_page cycle can stack more than the 8 pages the game allows",
                )),
                _ => {}
            }
        }
    }
    errors
}

fn page_function(page: &Page, imports: &mut BTreeMap<String, BTreeSet<String>>) -> String {
    let mut out = String::new();
    writeln!(out, "function {}(): void {{", function_name(&page.name)).unwrap();
    out.push_str("  openPage({\n");
    field(&mut out, 4, "title", &ts_string(&page.title));
    optional_field(&mut out, 4, "subtitle", page.subtitle.as_deref().map(ts_string));
    if let Some(background) = &page.background {
        field(&mut out, 4, "background", &ts_string(background));
    }
    if let Some(columns) = page.columns {
        field(&mut out, 4, "columns", &columns.to_string());
    }
    optional_field(&mut out, 4, "focus", page.focus.as_deref().map(ts_string));
    optional_field(&mut out, 4, "help", page.help.as_deref().map(ts_string));
    out.push_str("    items: [\n");
    for item in &page.items {
        item_code(&mut out, item, imports);
    }
    out.push_str("    ],\n");
    out.push_str("  });\n");
    out.push_str("}\n");
    out
}

fn item_code(out: &mut String, item: &Item, imports: &mut BTreeMap<String, BTreeSet<String>>) {
    out.push_str("      {\n");
    field(out, 8, "kind", &ts_string(kind_name(item.kind)));
    optional_field(out, 8, "id", item.id.as_deref().map(ts_string));
    if matches!(item.kind, ItemKind::Button | ItemKind::Toggle | ItemKind::Choice | ItemKind::Slider | ItemKind::Input | ItemKind::Label | ItemKind::Heading | ItemKind::Progress | ItemKind::Table | ItemKind::Cars) {
        optional_field(out, 8, "text", item.text.as_deref().map(ts_string));
    }
    if matches!(item.kind, ItemKind::Button | ItemKind::Toggle | ItemKind::Choice | ItemKind::Slider | ItemKind::Input | ItemKind::Table | ItemKind::Cars | ItemKind::Seek | ItemKind::Icons) {
        optional_field(out, 8, "help", item.help.as_deref().map(ts_string));
        if item.disabled {
            field(out, 8, "disabled", "true");
        }
    }
    if item.hidden {
        field(out, 8, "hidden", "true");
    }

    match item.kind {
        ItemKind::Button => {
            if let Some(ItemValue::Text(value)) = &item.value {
                field(out, 8, "value", &ts_string(value));
            }
            optional_field(out, 8, "picture", item.picture.as_deref().map(ts_string));
        }
        ItemKind::Toggle => {
            if let Some(on) = item.on {
                field(out, 8, "on", if on { "true" } else { "false" });
            }
        }
        ItemKind::Choice => {
            if let Some(options) = &item.options {
                field(out, 8, "options", &string_array(options));
            }
            if let Some(index) = item.index {
                field(out, 8, "index", &index.to_string());
            }
        }
        ItemKind::Slider => {
            number_field(out, 8, "min", item.min);
            number_field(out, 8, "max", item.max);
            number_field(out, 8, "step", item.step);
            if let Some(ItemValue::Number(value)) = &item.value {
                field(out, 8, "value", &float(*value));
            }
            optional_field(out, 8, "unit", item.unit.as_deref().map(ts_string));
        }
        ItemKind::Input => {
            if let Some(ItemValue::Text(value)) = &item.value {
                field(out, 8, "value", &ts_string(value));
            }
            if let Some(max) = item.max_length {
                field(out, 8, "maxLength", &max.to_string());
            }
        }
        ItemKind::Label | ItemKind::Heading | ItemKind::Gap => {}
        ItemKind::Picture => {
            optional_field(out, 8, "picture", item.picture.as_deref().map(ts_string));
            integer_field(out, 8, "width", item.width);
            integer_field(out, 8, "height", item.height);
        }
        ItemKind::Progress => {
            if let Some(ItemValue::Number(value)) = &item.value {
                field(out, 8, "value", &float(*value));
            }
            number_field(out, 8, "max", item.max);
        }
        ItemKind::Table => {
            if let Some(head) = &item.head {
                field(out, 8, "head", &string_array(head));
            }
            if let Some(rows) = &item.rows {
                out.push_str("        rows: [\n");
                for row in rows {
                    writeln!(out, "          {},", string_array(row)).unwrap();
                }
                out.push_str("        ],\n");
            }
            if let Some(marked) = item.marked {
                field(out, 8, "marked", &marked.to_string());
            }
        }
        ItemKind::Cars => {
            if let Some(cars) = &item.cars {
                field(out, 8, "cars", &string_array(cars));
            }
        }
        ItemKind::Canvas => {
            integer_field(out, 8, "width", item.width);
            integer_field(out, 8, "height", item.height);
            if let Some(draw) = &item.draw {
                out.push_str("        draw: [\n");
                for shape in draw {
                    writeln!(out, "          {},", shape_code(shape)).unwrap();
                }
                out.push_str("        ],\n");
            }
        }
        ItemKind::Seek => {
            if let Some(ItemValue::Number(value)) = &item.value {
                field(out, 8, "value", &float(*value));
            }
            number_field(out, 8, "max", item.max);
            number_field(out, 8, "step", item.step);
            optional_field(out, 8, "left", item.left.as_deref().map(ts_string));
            optional_field(out, 8, "right", item.right.as_deref().map(ts_string));
        }
        ItemKind::Icons => {
            if let Some(buttons) = &item.buttons {
                out.push_str("        buttons: [\n");
                for button in buttons {
                    let mut code = format!("{{ id: {}, picture: {}", ts_string(&button.id), ts_string(&button.picture));
                    if let Some(help) = &button.help {
                        write!(code, ", help: {}", ts_string(help)).unwrap();
                    }
                    code.push_str(" }");
                    writeln!(out, "          {code},").unwrap();
                }
                out.push_str("        ],\n");
            }
            if item.large {
                field(out, 8, "large", "true");
            }
        }
    }

    let handler = match item.kind {
        ItemKind::Button | ItemKind::Table | ItemKind::Cars | ItemKind::Icons => Some("onPress"),
        ItemKind::Toggle | ItemKind::Choice | ItemKind::Slider | ItemKind::Input | ItemKind::Seek => Some("onChange"),
        _ => None,
    };
    if let Some(handler) = handler {
        if item.action.is_none() && item.kind == ItemKind::Table {
            // A table without onPress deliberately has rows that cannot be chosen.
        } else if let Some(action) = &item.action {
            if action_uses_event(action) {
                writeln!(out, "        {handler}: (event) => {{").unwrap();
            } else {
                writeln!(out, "        {handler}: () => {{").unwrap();
            }
            action_code(out, 10, item.kind, action, imports);
            out.push_str("        },\n");
        } else {
            writeln!(out, "        {handler}: () => {{}},").unwrap();
        }
    }
    out.push_str("      },\n");
}

fn action_code(out: &mut String, indent: usize, kind: ItemKind, action: &Action, imports: &mut BTreeMap<String, BTreeSet<String>>) {
    match action {
        Action::OpenPage { page } => statement(out, indent, &format!("{}();", function_name(page))),
        Action::Close => {
            import(imports, "gtts:ui", "closePage");
            statement(out, indent, "closePage();");
        }
        Action::Race { car, course, laps } => {
            import(imports, "gtts:gameplay", "launchRace");
            indent_to(out, indent);
            out.push_str("launchRace({\n");
            field(out, indent + 2, "courseId", &ts_string(course));
            field(out, indent + 2, "laps", &laps.unwrap_or(1).to_string());
            field(out, indent + 2, "opponents", "[]");
            field(out, indent + 2, "playerCarId", &ts_string(car));
            indent_to(out, indent);
            out.push_str("});\n");
        }
        Action::Sound { name, volume } => {
            import(imports, "gtts:sound", "playSound");
            let call = match volume {
                Some(volume) => format!("playSound({}, {});", ts_string(name), float(*volume)),
                None => format!("playSound({});", ts_string(name)),
            };
            statement(out, indent, &call);
        }
        Action::Message { text } => {
            import(imports, "gtts:ui", "notify");
            statement(out, indent, &format!("notify({});", ts_string(text)));
        }
        Action::SetSwitch { key, value } => {
            import(imports, "gtts:save", "setInt");
            let value = match value {
                Some(value) => if *value { "1".to_string() } else { "0".to_string() },
                None => "event.on ? 1 : 0".to_string(),
            };
            statement(out, indent, &format!("setInt({}, {value});", ts_string(key)));
        }
        Action::SetNumber { key, value } => {
            import(imports, "gtts:save", "setInt");
            let value = match value {
                Some(value) => value.to_string(),
                None => match kind {
                    ItemKind::Slider | ItemKind::Seek => "event.value.toInt()".to_string(),
                    ItemKind::Choice => "event.index".to_string(),
                    ItemKind::Table => "event.row".to_string(),
                    _ => "event.value.toInt()".to_string(),
                },
            };
            statement(out, indent, &format!("setInt({}, {value});", ts_string(key)));
        }
    }
}

fn action_uses_event(action: &Action) -> bool {
    matches!(action, Action::SetSwitch { value: None, .. } | Action::SetNumber { value: None, .. })
}

fn tile_registration(out: &mut String, page: &Page) {
    out.push_str("  {\n");
    out.push_str("    const registered = registerMenuTile({\n");
    field(out, 6, "id", &ts_string(&page.tile.id));
    field(out, 6, "title", &ts_string(&page.tile.title));
    optional_field(out, 6, "subtitle", page.tile.subtitle.as_deref().map(ts_string));
    optional_field(out, 6, "picture", page.tile.picture.as_deref().map(ts_string));
    out.push_str("    });\n");
    out.push_str("    if (!registered.ok) {\n");
    out.push_str("      log(\"studio-menus: \" + registered.message);\n");
    out.push_str("    }\n");
    out.push_str("  }\n");
}

fn shape_code(shape: &Shape) -> String {
    match shape {
        Shape::Text { x, y, text, size, colour, align } => {
            let mut code = format!("{{ shape: \"text\", x: {}, y: {}, text: {}", float(*x), float(*y), ts_string(text));
            if let Some(size) = size {
                write!(code, ", size: {size}").unwrap();
            }
            if let Some(colour) = colour {
                write!(code, ", colour: {}", ts_string(colour)).unwrap();
            }
            if let Some(align) = align {
                let align = match align {
                    Align::Left => "left",
                    Align::Centre => "centre",
                    Align::Right => "right",
                };
                write!(code, ", align: {}", ts_string(align)).unwrap();
            }
            code.push_str(" }");
            code
        }
        Shape::Rect { x, y, width, height, colour } => format!(
            "{{ shape: \"rect\", x: {}, y: {}, width: {}, height: {}, colour: {} }}",
            float(*x),
            float(*y),
            float(*width),
            float(*height),
            ts_string(colour)
        ),
        Shape::Picture { x, y, width, height, picture, opacity } => {
            let mut code = format!(
                "{{ shape: \"picture\", x: {}, y: {}, width: {}, height: {}, picture: {}",
                float(*x),
                float(*y),
                float(*width),
                float(*height),
                ts_string(picture)
            );
            if let Some(opacity) = opacity {
                write!(code, ", opacity: {}", float(*opacity)).unwrap();
            }
            code.push_str(" }");
            code
        }
    }
}

fn import(imports: &mut BTreeMap<String, BTreeSet<String>>, module: &str, name: &str) {
    imports.entry(module.to_string()).or_default().insert(name.to_string());
}

fn optional_field(out: &mut String, indent: usize, name: &str, value: Option<String>) {
    if let Some(value) = value {
        field(out, indent, name, &value);
    }
}

fn number_field(out: &mut String, indent: usize, name: &str, value: Option<f64>) {
    if let Some(value) = value {
        field(out, indent, name, &float(value));
    }
}

fn integer_field(out: &mut String, indent: usize, name: &str, value: Option<i32>) {
    if let Some(value) = value {
        field(out, indent, name, &value.to_string());
    }
}

fn field(out: &mut String, indent: usize, name: &str, value: &str) {
    indent_to(out, indent);
    writeln!(out, "{name}: {value},").unwrap();
}

fn statement(out: &mut String, indent: usize, code: &str) {
    indent_to(out, indent);
    writeln!(out, "{code}").unwrap();
}

fn indent_to(out: &mut String, indent: usize) {
    for _ in 0..indent {
        out.push(' ');
    }
}

fn string_array(values: &[String]) -> String {
    let values = values.iter().map(|value| ts_string(value)).collect::<Vec<_>>().join(", ");
    format!("[{values}]")
}

fn float(value: f64) -> String {
    format!("{value:?}")
}

fn ts_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if c <= '\u{1f}' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn function_name(page: &str) -> String {
    let clean: String = page
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .take(32)
        .collect();
    let clean = if clean.is_empty() { "page" } else { &clean };
    let mut hash = 0xcbf29ce484222325u64;
    for byte in page.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("show_{clean}_{hash:016x}")
}

fn kind_name(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Button => "button",
        ItemKind::Toggle => "toggle",
        ItemKind::Choice => "choice",
        ItemKind::Slider => "slider",
        ItemKind::Input => "input",
        ItemKind::Label => "label",
        ItemKind::Heading => "heading",
        ItemKind::Gap => "gap",
        ItemKind::Picture => "picture",
        ItemKind::Progress => "progress",
        ItemKind::Table => "table",
        ItemKind::Cars => "cars",
        ItemKind::Canvas => "canvas",
        ItemKind::Seek => "seek",
        ItemKind::Icons => "icons",
    }
}
