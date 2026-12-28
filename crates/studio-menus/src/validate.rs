use std::collections::BTreeMap;

use crate::{Action, Diagnostic, Item, ItemKind, ItemValue, Page, Shape};

pub fn check(page: &Page) -> Vec<Diagnostic> {
    let mut errors = Vec::new();
    let base = format!("page {:?}", page.name);
    if page.name.is_empty() {
        error(&mut errors, &base, "the file name must name the page");
    } else {
        text(&mut errors, &format!("{base}.name"), &page.name, 64, false);
    }
    text(&mut errors, &format!("{base}.title"), &page.title, 64, false);
    optional_text(&mut errors, &format!("{base}.subtitle"), page.subtitle.as_deref(), 64);
    optional_text(&mut errors, &format!("{base}.help"), page.help.as_deref(), 256);
    if let Some(columns) = page.columns {
        if !(1..=3).contains(&columns) {
            error(&mut errors, &format!("{base}.columns"), "must be 1, 2 or 3 columns");
        }
    }
    if let Some(background) = &page.background {
        let place = format!("{base}.background");
        if background != "dark" && background != "menu" {
            picture(&mut errors, &place, background);
        }
    }

    text(&mut errors, &format!("{base}.tile.id"), &page.tile.id, 32, false);
    identifier(&mut errors, &format!("{base}.tile.id"), &page.tile.id);
    text(&mut errors, &format!("{base}.tile.title"), &page.tile.title, 32, true);
    optional_text(&mut errors, &format!("{base}.tile.subtitle"), page.tile.subtitle.as_deref(), 40);
    if let Some(picture) = &page.tile.picture {
        self::picture(&mut errors, &format!("{base}.tile.picture"), picture);
    }

    if page.items.len() > 300 {
        error(&mut errors, &format!("{base}.items"), "has more than the 300 items a page can hold");
    }
    let mut ids = BTreeMap::new();
    for (index, item) in page.items.iter().enumerate() {
        let place = format!("{base}.items[{index}]");
        item_check(&mut errors, &place, item, index);
        let id = item.id.clone().unwrap_or_else(|| format!("item{}", index + 1));
        if let Some(previous) = ids.insert(id.clone(), index) {
            error(&mut errors, &format!("{place}.id"), format!("duplicates the id at items[{previous}]"));
        }
    }
    if let Some(focus) = &page.focus {
        let found = page.items.iter().enumerate().any(|(index, item)| {
            item.id.as_deref().unwrap_or_else(|| "") == focus
                || (item.id.is_none() && focus == &format!("item{}", index + 1))
        });
        if !found {
            error(&mut errors, &format!("{base}.focus"), format!("names no item on this page: {focus:?}"));
        }
    }
    errors
}

fn item_check(errors: &mut Vec<Diagnostic>, place: &str, item: &Item, _index: usize) {
    if let Some(id) = &item.id {
        text(errors, &format!("{place}.id"), id, 64, true);
    }
    if let Some(text_value) = &item.text {
        let limit = if item.kind == ItemKind::Label { 1000 } else { 256 };
        text(errors, &format!("{place}.text"), text_value, limit, false);
    }
    optional_text(errors, &format!("{place}.help"), item.help.as_deref(), 256);

    match item.kind {
        ItemKind::Button => {
            if let Some(value) = &item.value {
                if !matches!(value, ItemValue::Text(_)) {
                    error(errors, &format!("{place}.value"), "must be a text for a button");
                }
            }
            if let Some(value) = &item.value {
                if let ItemValue::Text(value) = value {
                    text(errors, &format!("{place}.value"), value, 256, false);
                }
            }
            if let Some(picture) = &item.picture {
                self::picture(errors, &format!("{place}.picture"), picture);
            }
        }
        ItemKind::Toggle => {
            required(errors, place, "on", item.on.is_some());
        }
        ItemKind::Choice => {
            required(errors, place, "options", item.options.is_some());
            required(errors, place, "index", item.index.is_some());
            if let Some(options) = &item.options {
                if options.is_empty() || options.len() > 100 {
                    error(errors, &format!("{place}.options"), "must hold from 1 to 100 choices");
                }
                for (i, option) in options.iter().enumerate() {
                    text(errors, &format!("{place}.options[{i}]"), option, 256, false);
                }
                if let Some(index) = item.index {
                    if index < 0 || index as usize >= options.len() {
                        error(errors, &format!("{place}.index"), "must name one of the choices, starting at 0");
                    }
                }
            }
        }
        ItemKind::Slider => {
            for (name, present) in [
                ("min", item.min.is_some()),
                ("max", item.max.is_some()),
                ("step", item.step.is_some()),
                ("value", item.value.is_some()),
            ] {
                required(errors, place, name, present);
            }
            let min = item.min.map(|v| number(errors, &format!("{place}.min"), v)).unwrap_or(true);
            let max = item.max.map(|v| number(errors, &format!("{place}.max"), v)).unwrap_or(true);
            let step = item.step.map(|v| number(errors, &format!("{place}.step"), v)).unwrap_or(true);
            let value = match &item.value {
                Some(ItemValue::Number(v)) => number(errors, &format!("{place}.value"), *v),
                Some(ItemValue::Text(_)) => {
                    error(errors, &format!("{place}.value"), "must be a number for a slider");
                    false
                }
                None => true,
            };
            if min && max {
                if let (Some(min), Some(max)) = (item.min, item.max) {
                    if min >= max {
                        error(errors, &format!("{place}.max"), "must be above min");
                    }
                }
            }
            if min && max && step {
                if let (Some(min), Some(max), Some(step)) = (item.min, item.max, item.step) {
                    let parts = (max - min) / step;
                    if step <= 0.0 || step > max - min || parts > 10000.0 {
                        error(errors, &format!("{place}.step"), "must divide min to max into 1 to 10000 parts");
                    }
                }
            }
            if min && max && value {
                if let (Some(min), Some(max), Some(ItemValue::Number(value))) = (item.min, item.max, &item.value) {
                    if *value < min || *value > max {
                        error(errors, &format!("{place}.value"), "must be between min and max");
                    }
                }
            }
            optional_text(errors, &format!("{place}.unit"), item.unit.as_deref(), 16);
        }
        ItemKind::Input => {
            required(errors, place, "value", item.value.is_some());
            if let Some(max) = item.max_length {
                if !(1..=64).contains(&max) {
                    error(errors, &format!("{place}.max_length"), "must be from 1 to 64 letters");
                }
            }
            if let Some(ItemValue::Text(value)) = &item.value {
                text(errors, &format!("{place}.value"), value, 256, false);
                let max = item.max_length.unwrap_or(32);
                if value.chars().count() > max.max(0) as usize {
                    error(errors, &format!("{place}.value"), format!("has more than the {max} letters allowed by max_length"));
                }
            } else if item.value.is_some() {
                error(errors, &format!("{place}.value"), "must be a text for an input");
            }
        }
        ItemKind::Label | ItemKind::Heading | ItemKind::Gap => {}
        ItemKind::Picture => {
            if let Some(picture) = &item.picture {
                self::picture(errors, &format!("{place}.picture"), picture);
            }
            if let Some(width) = item.width {
                if !(1..=440).contains(&width) {
                    error(errors, &format!("{place}.width"), "must be from 1 to 440 dots");
                }
            }
            if let Some(height) = item.height {
                if !(1..=200).contains(&height) {
                    error(errors, &format!("{place}.height"), "must be from 1 to 200 dots");
                }
            }
        }
        ItemKind::Progress => {
            required(errors, place, "value", item.value.is_some());
            required(errors, place, "max", item.max.is_some());
            if let Some(max) = item.max {
                if number(errors, &format!("{place}.max"), max) && max <= 0.0 {
                    error(errors, &format!("{place}.max"), "must be above 0");
                }
            }
            match &item.value {
                Some(ItemValue::Number(value)) => {
                    number(errors, &format!("{place}.value"), *value);
                }
                Some(ItemValue::Text(_)) => error(errors, &format!("{place}.value"), "must be a number for a progress bar"),
                None => {}
            }
        }
        ItemKind::Table => {
            required(errors, place, "rows", item.rows.is_some());
            if let Some(head) = &item.head {
                if head.is_empty() || head.len() > 8 {
                    error(errors, &format!("{place}.head"), "must hold from 1 to 8 column names");
                }
                for (i, value) in head.iter().enumerate() {
                    text(errors, &format!("{place}.head[{i}]"), value, 256, false);
                }
            }
            if let Some(rows) = &item.rows {
                if rows.len() > 1000 {
                    error(errors, &format!("{place}.rows"), "has more than the 1000 rows a table can hold");
                }
                for (r, row) in rows.iter().enumerate() {
                    if row.is_empty() || row.len() > 8 {
                        error(errors, &format!("{place}.rows[{r}]"), "must hold from 1 to 8 texts");
                    }
                    for (c, value) in row.iter().enumerate() {
                        text(errors, &format!("{place}.rows[{r}][{c}]"), value, 256, false);
                    }
                }
            }
            if let Some(marked) = item.marked {
                if !(-1..=1000).contains(&marked) {
                    error(errors, &format!("{place}.marked"), "must be from -1 to 1000");
                }
            }
        }
        ItemKind::Cars => {
            required(errors, place, "cars", item.cars.is_some());
            if let Some(cars) = &item.cars {
                if cars.len() > 500 {
                    error(errors, &format!("{place}.cars"), "has more than the 500 cars a list can hold");
                }
                for (i, car) in cars.iter().enumerate() {
                    text(errors, &format!("{place}.cars[{i}]"), car, 256, false);
                }
            }
        }
        ItemKind::Canvas => {
            required(errors, place, "width", item.width.is_some());
            required(errors, place, "height", item.height.is_some());
            required(errors, place, "draw", item.draw.is_some());
            if let Some(width) = item.width {
                if !(1..=440).contains(&width) {
                    error(errors, &format!("{place}.width"), "must be from 1 to 440 dots");
                }
            }
            if let Some(height) = item.height {
                if !(1..=200).contains(&height) {
                    error(errors, &format!("{place}.height"), "must be from 1 to 200 dots");
                }
            }
            if let Some(draw) = &item.draw {
                if draw.len() > 64 {
                    error(errors, &format!("{place}.draw"), "has more than the 64 shapes a canvas can hold");
                }
                for (i, shape) in draw.iter().enumerate() {
                    shape_check(errors, &format!("{place}.draw[{i}]"), shape);
                }
            }
        }
        ItemKind::Seek => {
            required(errors, place, "value", item.value.is_some());
            required(errors, place, "max", item.max.is_some());
            let max = item.max.map(|v| number(errors, &format!("{place}.max"), v)).unwrap_or(true);
            if max && item.max.is_some_and(|v| v <= 0.0) {
                error(errors, &format!("{place}.max"), "must be above 0");
            }
            if let Some(step) = item.step {
                if number(errors, &format!("{place}.step"), step) && step <= 0.0 {
                    error(errors, &format!("{place}.step"), "must be above 0");
                }
            }
            match &item.value {
                Some(ItemValue::Number(value)) => {
                    number(errors, &format!("{place}.value"), *value);
                }
                Some(ItemValue::Text(_)) => error(errors, &format!("{place}.value"), "must be a number for a seek bar"),
                None => {}
            }
            optional_text(errors, &format!("{place}.left"), item.left.as_deref(), 16);
            optional_text(errors, &format!("{place}.right"), item.right.as_deref(), 16);
        }
        ItemKind::Icons => {
            required(errors, place, "buttons", item.buttons.is_some());
            if let Some(buttons) = &item.buttons {
                if buttons.is_empty() || buttons.len() > 8 {
                    error(errors, &format!("{place}.buttons"), "must hold from 1 to 8 picture buttons");
                }
                for (i, button) in buttons.iter().enumerate() {
                    let at = format!("{place}.buttons[{i}]");
                    text(errors, &format!("{at}.id"), &button.id, 64, true);
                    self::picture(errors, &format!("{at}.picture"), &button.picture);
                    optional_text(errors, &format!("{at}.help"), button.help.as_deref(), 256);
                }
            }
        }
    }
    if let Some(action) = &item.action {
        action_check(errors, &format!("{place}.action"), item.kind, action);
    }
}

fn shape_check(errors: &mut Vec<Diagnostic>, place: &str, shape: &Shape) {
    match shape {
        Shape::Text { x, y, text: value, size, colour, .. } => {
            number(errors, &format!("{place}.x"), *x);
            number(errors, &format!("{place}.y"), *y);
            text(errors, &format!("{place}.text"), value, 256, false);
            if let Some(size) = size {
                if !(6..=64).contains(size) {
                    error(errors, &format!("{place}.size"), "must be from 6 to 64 dots");
                }
            }
            if let Some(colour) = colour {
                colour_check(errors, &format!("{place}.colour"), colour);
            }
        }
        Shape::Rect { x, y, width, height, colour } => {
            number(errors, &format!("{place}.x"), *x);
            number(errors, &format!("{place}.y"), *y);
            shape_size(errors, place, *width, *height);
            colour_check(errors, &format!("{place}.colour"), colour);
        }
        Shape::Picture { x, y, width, height, picture: name, opacity } => {
            number(errors, &format!("{place}.x"), *x);
            number(errors, &format!("{place}.y"), *y);
            shape_size(errors, place, *width, *height);
            picture(errors, &format!("{place}.picture"), name);
            if let Some(opacity) = opacity {
                if number(errors, &format!("{place}.opacity"), *opacity) && !(0.0..=1.0).contains(opacity) {
                    error(errors, &format!("{place}.opacity"), "must be from 0 to 1");
                }
            }
        }
    }
}

fn shape_size(errors: &mut Vec<Diagnostic>, place: &str, width: f64, height: f64) {
    if number(errors, &format!("{place}.width"), width) && !(1.0..=480.0).contains(&width) {
        error(errors, &format!("{place}.width"), "must be from 1 to 480 dots");
    }
    if number(errors, &format!("{place}.height"), height) && !(1.0..=480.0).contains(&height) {
        error(errors, &format!("{place}.height"), "must be from 1 to 480 dots");
    }
}

fn action_check(errors: &mut Vec<Diagnostic>, place: &str, kind: ItemKind, action: &Action) {
    if !matches!(kind, ItemKind::Button | ItemKind::Toggle | ItemKind::Choice | ItemKind::Slider | ItemKind::Input | ItemKind::Table | ItemKind::Cars | ItemKind::Seek | ItemKind::Icons) {
        error(errors, place, "this kind of item cannot run an action");
        return;
    }
    match action {
        Action::OpenPage { page } => {
            text(errors, &format!("{place}.page"), page, 64, true);
        }
        Action::Close => {}
        Action::Race { car, course, laps } => {
            text(errors, &format!("{place}.car"), car, usize::MAX, true);
            text(errors, &format!("{place}.course"), course, usize::MAX, true);
            if let Some(laps) = laps {
                if !(1..=99).contains(laps) {
                    error(errors, &format!("{place}.laps"), "must be from 1 to 99 laps");
                }
            }
        }
        Action::Sound { name, volume } => {
            sound_name(errors, &format!("{place}.name"), name);
            if let Some(volume) = volume {
                if number(errors, &format!("{place}.volume"), *volume) && !(0.0..=1.0).contains(volume) {
                    error(errors, &format!("{place}.volume"), "must be from 0 to 1");
                }
            }
        }
        Action::Message { text: message } => {
            text(errors, &format!("{place}.text"), message, 256, true);
        }
        Action::SetSwitch { key, value } => {
            save_key(errors, &format!("{place}.key"), key);
            if value.is_none() && kind != ItemKind::Toggle {
                error(errors, &format!("{place}.value"), "must give true or false unless the item is a switch");
            }
        }
        Action::SetNumber { key, value } => {
            save_key(errors, &format!("{place}.key"), key);
            if value.is_none() && !matches!(kind, ItemKind::Slider | ItemKind::Seek | ItemKind::Choice | ItemKind::Table) {
                error(errors, &format!("{place}.value"), "must give a whole number unless the item supplies one");
            }
        }
    }
}

fn required(errors: &mut Vec<Diagnostic>, place: &str, name: &str, present: bool) {
    if !present {
        error(errors, &format!("{place}.{name}"), "is needed for this kind of item");
    }
}

fn optional_text(errors: &mut Vec<Diagnostic>, place: &str, value: Option<&str>, limit: usize) {
    if let Some(value) = value {
        text(errors, place, value, limit, false);
    }
}

fn text(errors: &mut Vec<Diagnostic>, place: &str, value: &str, limit: usize, nonblank: bool) {
    if value.len() > limit {
        error(errors, place, format!("is {} bytes; the limit is {limit} bytes", value.len()));
    }
    if value.contains('\0') {
        error(errors, place, "cannot contain a zero byte");
    }
    if nonblank && value.trim().is_empty() {
        error(errors, place, "must not be empty");
    }
}

fn number(errors: &mut Vec<Diagnostic>, place: &str, value: f64) -> bool {
    if !value.is_finite() || value.abs() > 1e9 {
        error(errors, place, "must be a finite number no larger than 1000000000 in magnitude");
        false
    } else {
        true
    }
}

fn identifier(errors: &mut Vec<Diagnostic>, place: &str, value: &str) {
    if !valid_identifier(value) {
        error(errors, place, "must match [a-z0-9][a-z0-9_.-]{0,31}");
    }
}

fn picture(errors: &mut Vec<Diagnostic>, place: &str, value: &str) {
    text(errors, place, value, 32, true);
    identifier(errors, place, value);
}

fn valid_identifier(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > 32 {
        return false;
    }
    (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'.' | b'-'))
}

fn colour_check(errors: &mut Vec<Diagnostic>, place: &str, value: &str) {
    let valid = (value.len() == 7 || value.len() == 9)
        && value.starts_with('#')
        && value[1..].bytes().all(|c| c.is_ascii_hexdigit());
    if !valid {
        error(errors, place, "must be #rrggbb or #rrggbbaa");
    }
}

fn save_key(errors: &mut Vec<Diagnostic>, place: &str, value: &str) {
    if value.is_empty() || value.len() > 128 {
        error(errors, place, "must be from 1 to 128 bytes");
    }
    if value.bytes().any(|c| c < 0x20 || c == 0x7f) {
        error(errors, place, "cannot contain control characters");
    }
}

fn sound_name(errors: &mut Vec<Diagnostic>, place: &str, value: &str) {
    const EFFECTS: &[&str] = &["ok", "cancel", "cursor", "start", "return", "coin", "count_s", "count_d"];
    if EFFECTS.contains(&value) {
        return;
    }
    let valid = value
        .strip_prefix("sounds/")
        .is_some_and(|file| {
            !file.is_empty()
                && file.len() <= 100
                && !file.starts_with('.')
                && file.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
                && (file.ends_with(".ogg") || file.ends_with(".wav"))
        });
    if !valid {
        error(errors, place, "must be a game effect or sounds/<name>.ogg or sounds/<name>.wav, with at most 100 bytes in the file name");
    }
}

fn error(errors: &mut Vec<Diagnostic>, place: &str, message: impl Into<String>) {
    errors.push(Diagnostic::new(place, message));
}
