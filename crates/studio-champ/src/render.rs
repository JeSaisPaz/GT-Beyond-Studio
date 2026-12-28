use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use crate::{ChampionshipData, Problem, located};

#[derive(Clone, Copy)]
enum Schema {
    Root,
    Entry,
    Rounds,
    Round,
    Opponents,
    Opponent,
    Prizes,
    Prize,
    Values,
}

impl Schema {
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Root => &["id", "name", "description", "picture", "drivers", "entry_fee", "repeat", "points", "entry", "rounds", "prizes"],
            Self::Entry => &["cars", "makers", "max_power_ps"],
            Self::Round => &["course", "reverse", "laps", "player_car", "opponents"],
            Self::Opponent => &["car", "skill", "colour"],
            Self::Prize => &["credits", "car"],
            _ => &[],
        }
    }

    fn child(self, key: &str) -> Self {
        match (self, key) {
            (Self::Root, "entry") => Self::Entry,
            (Self::Root, "rounds") => Self::Rounds,
            (Self::Root, "prizes") => Self::Prizes,
            (Self::Round, "opponents") => Self::Opponents,
            _ => Self::Values,
        }
    }

    fn element(self) -> Self {
        match self {
            Self::Rounds => Self::Round,
            Self::Opponents => Self::Opponent,
            Self::Prizes => Self::Prize,
            _ => Self::Values,
        }
    }

    fn is_default_value(self, key: &str, value: &Value) -> bool {
        match (self, key) {
            (Self::Root, "drivers" | "prizes") | (Self::Round, "opponents") => {
                matches!(value, Value::Array(array) if array.is_empty())
            }
            (Self::Root, "entry") => matches!(value, Value::InlineTable(table) if table.is_empty()),
            (Self::Root, "repeat") => value.as_str() == Some("once"),
            (Self::Round, "reverse") => value.as_bool() == Some(false),
            _ => false,
        }
    }

    fn is_default(self, key: &str, item: &Item) -> bool {
        if let Item::Value(value) = item {
            return self.is_default_value(key, value);
        }
        match (self, key) {
            (Self::Root, "drivers" | "prizes" | "entry") | (Self::Round, "opponents") => empty(item),
            _ => false,
        }
    }
}

fn empty(item: &Item) -> bool {
    match item {
        Item::Table(table) => table.is_empty(),
        Item::ArrayOfTables(tables) => tables.is_empty(),
        Item::Value(Value::Array(array)) => array.is_empty(),
        Item::Value(Value::InlineTable(table)) => table.is_empty(),
        _ => false,
    }
}

fn blank_value(value: &Value) -> Value {
    match value {
        Value::Array(_) => Value::Array(Array::new()),
        Value::InlineTable(_) => Value::InlineTable(InlineTable::new()),
        _ => value.clone(),
    }
}

fn blank_item(item: &Item) -> Item {
    match item {
        Item::Table(_) => Item::Table(Table::new()),
        Item::ArrayOfTables(_) => Item::ArrayOfTables(ArrayOfTables::new()),
        Item::Value(value) => Item::Value(blank_value(value)),
        Item::None => Item::None,
    }
}

fn merge_table(old: &mut Table, new: &Table, schema: Schema) {
    let old_keys = old.iter().map(|(key, _)| key.to_string()).collect::<Vec<_>>();
    for key in old_keys {
        if schema.fields().contains(&key.as_str()) && new.get(&key).is_none() {
            old.remove(&key);
        }
    }
    for (key, new_item) in new.iter() {
        let exists = old.get(key).is_some();
        if !exists && schema.is_default(key, new_item) {
            continue;
        }
        if let Some(old_item) = old.get_mut(key) {
            merge_item(old_item, new_item, schema.child(key));
        } else {
            let mut item = blank_item(new_item);
            merge_item(&mut item, new_item, schema.child(key));
            old.insert(key, item);
        }
    }
}

fn merge_inline(old: &mut InlineTable, new: &InlineTable, schema: Schema) {
    let old_keys = old.iter().map(|(key, _)| key.to_string()).collect::<Vec<_>>();
    for key in old_keys {
        if schema.fields().contains(&key.as_str()) && new.get(&key).is_none() {
            old.remove(&key);
        }
    }
    for (key, new_value) in new.iter() {
        let exists = old.get(key).is_some();
        if !exists && schema.is_default_value(key, new_value) {
            continue;
        }
        if let Some(old_value) = old.get_mut(key) {
            merge_value(old_value, new_value, schema.child(key));
        } else {
            let mut value = blank_value(new_value);
            merge_value(&mut value, new_value, schema.child(key));
            old.insert(key, value);
        }
    }
}

fn array_to_tables(array: &Array) -> ArrayOfTables {
    array.iter().filter_map(|value| Item::Value(value.clone()).into_table().ok()).collect()
}

fn replace_item(old: &mut Item, new: &Item) {
    let decor = match old {
        Item::Table(table) => Some(table.decor().clone()),
        Item::Value(value) => Some(value.decor().clone()),
        Item::ArrayOfTables(_) | Item::None => None,
    };
    *old = new.clone();
    match (decor, old) {
        (Some(decor), Item::Table(table)) => *table.decor_mut() = decor,
        (Some(decor), Item::Value(value)) => *value.decor_mut() = decor,
        _ => {}
    }
}

fn merge_item(old: &mut Item, new: &Item, schema: Schema) {
    if matches!(old, Item::Value(_)) {
        if let Item::Table(table) = new {
            let converted = Item::Value(Value::InlineTable(table.clone().into_inline_table()));
            merge_item(old, &converted, schema);
            return;
        }
    }
    if matches!(old, Item::Table(_)) {
        if let Item::Value(Value::InlineTable(table)) = new {
            let converted = Item::Table(table.clone().into_table());
            merge_item(old, &converted, schema);
            return;
        }
    }
    if let (Item::Value(Value::Array(array)), Item::ArrayOfTables(tables)) = (&mut *old, new) {
        let converted = tables.clone().into_array();
        merge_array(array, &converted, schema);
        return;
    }
    if let (Item::ArrayOfTables(_), Item::Value(Value::Array(array))) = (&mut *old, new) {
        let converted = Item::ArrayOfTables(array_to_tables(array));
        merge_item(old, &converted, schema);
        return;
    }
    match (old, new) {
        (Item::Table(old), Item::Table(new)) => merge_table(old, new, schema),
        (Item::ArrayOfTables(old), Item::ArrayOfTables(new)) => merge_tables(old, new, schema),
        (Item::Value(old), Item::Value(new)) => merge_value(old, new, schema),
        (old, new) => replace_item(old, new),
    }
}

fn merge_tables(old: &mut ArrayOfTables, new: &ArrayOfTables, schema: Schema) {
    while old.len() > new.len() {
        old.remove(old.len() - 1);
    }
    for (index, new_table) in new.iter().enumerate() {
        if let Some(old_table) = old.get_mut(index) {
            merge_table(old_table, new_table, schema.element());
        } else {
            let mut table = Table::new();
            merge_table(&mut table, new_table, schema.element());
            old.push(table);
        }
    }
}

fn same_scalar(old: &Value, new: &Value) -> bool {
    match (old, new) {
        (Value::String(old), Value::String(new)) => old.value() == new.value(),
        (Value::Integer(old), Value::Integer(new)) => old.value() == new.value(),
        (Value::Float(old), Value::Float(new)) => old.value() == new.value(),
        (Value::Boolean(old), Value::Boolean(new)) => old.value() == new.value(),
        (Value::Datetime(old), Value::Datetime(new)) => old.value() == new.value(),
        _ => false,
    }
}

fn replace_value(old: &mut Value, new: &Value) {
    let decor = old.decor().clone();
    *old = new.clone();
    *old.decor_mut() = decor;
}

fn merge_value(old: &mut Value, new: &Value, schema: Schema) {
    match (old, new) {
        (Value::InlineTable(old), Value::InlineTable(new)) => merge_inline(old, new, schema),
        (Value::Array(old), Value::Array(new)) => merge_array(old, new, schema),
        (old, new) if same_scalar(old, new) => {}
        (old, new) => replace_value(old, new),
    }
}

fn merge_array(old: &mut Array, new: &Array, schema: Schema) {
    while old.len() > new.len() {
        old.remove(old.len() - 1);
    }
    for (index, new_value) in new.iter().enumerate() {
        if let Some(old_value) = old.get_mut(index) {
            merge_value(old_value, new_value, schema.element());
        } else {
            let mut value = blank_value(new_value);
            merge_value(&mut value, new_value, schema.element());
            old.push_formatted(value);
        }
    }
}

/// Render typed data into old text, retaining existing key order, comment decor and unknown keys.
pub fn try_render(old_text: &str, data: &ChampionshipData) -> Result<String, Vec<Problem>> {
    let mut old = if old_text.is_empty() {
        DocumentMut::new()
    } else {
        old_text.parse::<DocumentMut>().map_err(|error| {
            vec![located("E_CHAMP_TOML", error.message(), data.file.as_deref(), old_text, error.span(), None)]
        })?
    };
    let mut new = toml_edit::ser::to_document(data).map_err(|error| {
        vec![Problem::new("E_CHAMP_SCHEMA", format!("cannot render the championship: {error}"))]
    })?;
    new.as_table_mut().remove("id");
    merge_table(old.as_table_mut(), new.as_table(), Schema::Root);
    Ok(old.to_string())
}

/// Text-form counterpart of `try_render`. Invalid old text is returned unchanged, never replaced.
pub fn render(old_text: &str, data: &ChampionshipData) -> String {
    try_render(old_text, data).unwrap_or_else(|_| old_text.to_string())
}
