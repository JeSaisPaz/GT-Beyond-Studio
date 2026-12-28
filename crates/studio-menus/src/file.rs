use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item as TomlItem, Table, Value};

use crate::{check, Diagnostic, Page, Problem};

pub const MAX_PAGE_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug)]
pub struct PageFile {
    path: PathBuf,
    document: DocumentMut,
    pub page: Page,
}

impl PageFile {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn document(&self) -> &DocumentMut {
        &self.document
    }
}

pub fn parse(name: &str, text: &str) -> Result<Page, Vec<Problem>> {
    if text.len() as u64 > MAX_PAGE_FILE_BYTES {
        return Err(vec![parse_problem("E_MENU_SIZE", "the page file is larger than 4 MiB", text, None)]);
    }
    let document = text
        .parse::<DocumentMut>()
        .map_err(|e| vec![parse_problem("E_MENU_PARSE", &format!("cannot parse the TOML: {e}"), text, e.span())])?;
    let mut page: Page = toml_edit::de::from_document(document)
        .map_err(|e| vec![parse_problem("E_MENU_PARSE", &format!("cannot read the page fields: {e}"), text, e.span())])?;
    page.name = name.to_string();
    Ok(page)
}

pub fn render(old_text: &str, page: &Page) -> String {
    let fresh = fresh_document(page, "page").expect("Page contains only TOML-supported values");
    let mut document = old_text.parse::<DocumentMut>().unwrap_or_else(|_| DocumentMut::new());
    merge_table(document.as_table_mut(), fresh.as_table());
    document.to_string()
}

fn parse_problem(code: &str, message: &str, text: &str, span: Option<std::ops::Range<usize>>) -> Problem {
    let offset = span.as_ref().map(|span| span.start).unwrap_or(0).min(text.len());
    let mut line = 1usize;
    let mut column = 1usize;
    for (index, byte) in text.bytes().enumerate() {
        if index == offset {
            break;
        }
        if byte == b'\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    Problem {
        code: code.into(),
        message: message.into(),
        file: None,
        line: span.as_ref().map(|_| line),
        column: span.as_ref().map(|_| column),
        key: None,
        severity: None,
    }
}

pub fn load(path: impl AsRef<Path>) -> Result<PageFile, Diagnostic> {
    let path = path.as_ref();
    let place = path.display().to_string();
    let file = File::open(path).map_err(|e| Diagnostic::new(&place, format!("cannot open the page: {e}")))?;
    let mut bytes = Vec::new();
    file.take(MAX_PAGE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Diagnostic::new(&place, format!("cannot read the page: {e}")))?;
    if bytes.len() as u64 > MAX_PAGE_FILE_BYTES {
        return Err(Diagnostic::new(&place, "the page file is larger than 4 MiB"));
    }
    let text = String::from_utf8(bytes).map_err(|_| Diagnostic::new(&place, "the page is not UTF-8 text"))?;
    let document = text
        .parse::<DocumentMut>()
        .map_err(|e| Diagnostic::new(&place, format!("cannot parse the TOML: {e}")))?;
    let mut page: Page = toml_edit::de::from_document(document.clone())
        .map_err(|e| Diagnostic::new(&place, format!("cannot read the page fields: {e}")))?;
    page.name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(PageFile { path: path.to_path_buf(), document, page })
}

pub fn save(file: &mut PageFile) -> Result<(), Diagnostic> {
    let errors = check(&file.page);
    if let Some(error) = errors.into_iter().next() {
        return Err(error);
    }
    let place = file.path.display().to_string();
    let fresh = fresh_document(&file.page, &place)?;
    merge_table(file.document.as_table_mut(), fresh.as_table());
    let temporary = file.path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temporary, file.document.to_string().as_bytes())
        .map_err(|e| Diagnostic::new(&place, format!("cannot write the page: {e}")))?;
    std::fs::rename(&temporary, &file.path).map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        Diagnostic::new(&place, format!("cannot replace the page: {e}"))
    })?;
    Ok(())
}

fn fresh_document(page: &Page, place: &str) -> Result<DocumentMut, Diagnostic> {
    let mut document = toml_edit::ser::to_string_pretty(page)
        .map_err(|e| Diagnostic::new(place, format!("cannot write the page fields: {e}")))?
        .parse::<DocumentMut>()
        .map_err(|e| Diagnostic::new(place, format!("cannot format the page fields: {e}")))?;
    document.as_table_mut().remove("name");
    Ok(document)
}

fn merge_table(old: &mut Table, new: &Table) {
    let new_keys: Vec<String> = new.iter().map(|(key, _)| key.to_string()).collect();
    let old_keys: Vec<String> = old.iter().map(|(key, _)| key.to_string()).collect();
    for key in old_keys {
        if !new_keys.contains(&key) {
            old.remove(&key);
        }
    }
    for key in new_keys {
        let new_item = &new[&key];
        if let Some(old_item) = old.get_mut(&key) {
            merge_item(old_item, new_item);
        } else if !default_false_item(&key, new_item) {
            old.insert(&key, new_item.clone());
        }
    }
}

fn array_to_tables(array: &Array) -> ArrayOfTables {
    array.iter().filter_map(|value| TomlItem::Value(value.clone()).into_table().ok()).collect()
}

fn replace_item(old: &mut TomlItem, new: &TomlItem) {
    let decor = match old {
        TomlItem::Table(table) => Some(table.decor().clone()),
        TomlItem::Value(value) => Some(value.decor().clone()),
        TomlItem::ArrayOfTables(_) | TomlItem::None => None,
    };
    *old = new.clone();
    match (decor, old) {
        (Some(decor), TomlItem::Table(table)) => *table.decor_mut() = decor,
        (Some(decor), TomlItem::Value(value)) => *value.decor_mut() = decor,
        _ => {}
    }
}

fn merge_item(old: &mut TomlItem, new: &TomlItem) {
    if matches!(old, TomlItem::Value(_)) {
        if let TomlItem::Table(table) = new {
            let converted = TomlItem::Value(Value::InlineTable(table.clone().into_inline_table()));
            merge_item(old, &converted);
            return;
        }
    }
    if matches!(old, TomlItem::Table(_)) {
        if let TomlItem::Value(Value::InlineTable(table)) = new {
            let converted = TomlItem::Table(table.clone().into_table());
            merge_item(old, &converted);
            return;
        }
    }
    if let (TomlItem::Value(Value::Array(array)), TomlItem::ArrayOfTables(tables)) = (&mut *old, new) {
        let converted = tables.clone().into_array();
        merge_array(array, &converted);
        return;
    }
    if let (TomlItem::ArrayOfTables(_), TomlItem::Value(Value::Array(array))) = (&mut *old, new) {
        let converted = TomlItem::ArrayOfTables(array_to_tables(array));
        merge_item(old, &converted);
        return;
    }
    match (old, new) {
        (TomlItem::Table(old), TomlItem::Table(new)) => merge_table(old, new),
        (TomlItem::ArrayOfTables(old), TomlItem::ArrayOfTables(new)) => merge_tables(old, new),
        (TomlItem::Value(old), TomlItem::Value(new)) => merge_value(old, new),
        (old, new) => replace_item(old, new),
    }
}

fn merge_tables(old: &mut ArrayOfTables, new: &ArrayOfTables) {
    let common = old.len().min(new.len());
    for i in 0..common {
        if let (Some(old), Some(new)) = (old.get_mut(i), new.get(i)) {
            merge_table(old, new);
        }
    }
    while old.len() > new.len() {
        old.remove(old.len() - 1);
    }
    for table in new.iter().skip(common) {
        old.push(table.clone());
    }
}

fn merge_value(old: &mut Value, new: &Value) {
    match (old, new) {
        (Value::Array(old), Value::Array(new)) => merge_array(old, new),
        (Value::InlineTable(old), Value::InlineTable(new)) => merge_inline(old, new),
        (old, new) => {
            let decor = old.decor().clone();
            *old = new.clone();
            *old.decor_mut() = decor;
        }
    }
}

fn merge_array(old: &mut Array, new: &Array) {
    let common = old.len().min(new.len());
    for i in 0..common {
        if let (Some(old), Some(new)) = (old.get_mut(i), new.get(i)) {
            merge_value(old, new);
        }
    }
    while old.len() > new.len() {
        old.remove(old.len() - 1);
    }
    for value in new.iter().skip(common) {
        old.push(value.clone());
    }
}

fn default_false_item(key: &str, item: &TomlItem) -> bool {
    match item {
        TomlItem::Value(value) => default_false_value(key, value),
        _ => false,
    }
}

fn default_false_value(key: &str, value: &Value) -> bool {
    matches!(key, "disabled" | "hidden" | "large")
        && matches!(value, Value::Boolean(value) if !value.value())
}

fn merge_inline(old: &mut InlineTable, new: &InlineTable) {
    let new_keys: Vec<String> = new.iter().map(|(key, _)| key.to_string()).collect();
    let old_keys: Vec<String> = old.iter().map(|(key, _)| key.to_string()).collect();
    for key in old_keys {
        if !new_keys.contains(&key) {
            old.remove(&key);
        }
    }
    for key in new_keys {
        let new_value = &new[&key];
        if let Some(old_value) = old.get_mut(&key) {
            merge_value(old_value, new_value);
        } else if !default_false_value(&key, new_value) {
            old.insert(&key, new_value.clone());
        }
    }
}
