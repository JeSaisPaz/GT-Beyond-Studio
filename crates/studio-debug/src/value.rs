use std::collections::HashSet;

use gtts_vm::{Object, Value, Vm};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value as JsonValue};

use crate::DebugError;

pub const MAX_DEPTH: usize = 4;
pub const MAX_ITEMS: usize = 32;
pub const MAX_VALUES: usize = 512;
pub const MAX_STRING_CHARS: usize = 1024;
const MAX_JSON_DEPTH: usize = 8;
const MAX_JSON_ITEMS: usize = 64;
pub(crate) const MAX_JSON_VALUES: usize = 4096;
const MAX_JSON_STRING_CHARS: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NamedValue {
    pub name: String,
    pub value: ValueSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MapEntry {
    pub key: ValueSnapshot,
    pub value: ValueSnapshot,
}

/// A bounded script value. Object identity is retained so cycles are explicit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ValueSnapshot {
    Scalar {
        kind: String,
        value: JsonValue,
        truncated: bool,
    },
    Object {
        id: usize,
        kind: String,
        name: Option<String>,
        fields: Vec<NamedValue>,
        items: Vec<ValueSnapshot>,
        entries: Vec<MapEntry>,
        truncated: bool,
    },
    Cycle {
        id: usize,
    },
    Limit {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ValueRef {
    Frame(usize),
    Object(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ValuesSnapshot {
    pub values: Vec<NamedValue>,
    pub items: Vec<ValueSnapshot>,
    pub entries: Vec<MapEntry>,
    pub truncated: bool,
}

pub(crate) struct Inspector<'a> {
    vm: &'a Vm,
    visiting: HashSet<usize>,
    remaining: usize,
    max_depth: usize,
}

impl<'a> Inspector<'a> {
    pub(crate) fn new(vm: &'a Vm) -> Self {
        Self::with_depth(vm, MAX_DEPTH)
    }

    pub(crate) fn with_depth(vm: &'a Vm, max_depth: usize) -> Self {
        Self { vm, visiting: HashSet::new(), remaining: MAX_VALUES, max_depth }
    }

    pub(crate) fn value(&mut self, value: &Value, depth: usize) -> ValueSnapshot {
        if self.remaining == 0 {
            return ValueSnapshot::Limit { reason: "size".to_string() };
        }
        self.remaining -= 1;
        match value {
            Value::Nil => scalar("nil", JsonValue::Null),
            Value::Void { source, line } => {
                let (source, truncated) = text_prefix(source);
                ValueSnapshot::Scalar {
                    kind: "void".to_string(),
                    value: serde_json::json!({"source": source, "line": line}),
                    truncated,
                }
            }
            Value::Bool(value) => scalar("bool", JsonValue::Bool(*value)),
            Value::Int(value) => scalar("int", JsonValue::from(*value)),
            Value::UInt(value) => scalar("uint", JsonValue::from(*value)),
            Value::Long(value) => scalar("long", JsonValue::from(*value)),
            Value::ULong(value) => scalar("ulong", JsonValue::from(*value)),
            Value::Float(value) => float_scalar("float", *value as f64, value),
            Value::Double(value) => float_scalar("double", *value, value),
            Value::String(value) => string_scalar("string", value),
            Value::Symbol(value) => string_scalar("symbol", value),
            Value::Exception(value) => string_scalar("exception", value),
            Value::Object(id) => self.object(*id, depth),
        }
    }

    fn object(&mut self, id: usize, depth: usize) -> ValueSnapshot {
        if !self.visiting.insert(id) {
            return ValueSnapshot::Cycle { id };
        }
        if depth >= self.max_depth {
            self.visiting.remove(&id);
            return ValueSnapshot::Limit { reason: "depth".to_string() };
        }
        let vm = self.vm;
        let object = match vm.store.get(id) {
            Ok(object) => object,
            Err(_) => {
                self.visiting.remove(&id);
                return scalar("dead", JsonValue::from(id));
            }
        };
        let kind = vm.store.kind_name(id).to_string();
        let mut name = None;
        let mut fields: &[(String, Value)] = &[];
        let mut items: &[Value] = &[];
        let entries: &[(Value, Value)] = &[];
        let mut truncated = false;
        match object {
            Object::Array(values) | Object::Iterator { items: values, .. } => {
                truncated = values.len() > MAX_ITEMS;
                items = values;
            }
            Object::Map(values) => {
                truncated = values.len() > MAX_ITEMS;
                let mut named = Vec::new();
                let mut mapped = Vec::new();
                for (key, value) in values.iter().take(MAX_ITEMS) {
                    match key {
                        Value::String(key) | Value::Symbol(key) => {
                            let (key, key_truncated) = text_prefix(key);
                            truncated |= key_truncated;
                            named.push(NamedValue { name: key, value: self.value(value, depth + 1) });
                        }
                        _ => mapped.push(MapEntry {
                            key: self.value(key, depth + 1),
                            value: self.value(value, depth + 1),
                        }),
                    }
                }
                self.visiting.remove(&id);
                return ValueSnapshot::Object {
                    id,
                    kind,
                    name: None,
                    fields: named,
                    items: Vec::new(),
                    entries: mapped,
                    truncated,
                };
            }
            Object::Scope(scope) => {
                name = Some(scope.name.as_str());
                truncated = scope.members.len() > MAX_ITEMS;
                fields = &scope.members;
            }
            Object::Instance(instance) => {
                name = instance.class_name.as_deref();
                truncated = instance.fields.len() > MAX_ITEMS;
                fields = &instance.fields;
            }
            Object::Function(function) => name = function.name.as_deref(),
            Object::BoundNative { name: native, .. }
            | Object::Native { name: native, .. }
            | Object::Builtin { name: native, .. } => name = Some(native.as_str()),
            Object::ElementPair { target, key } => {
                let items = vec![self.value(target, depth + 1), self.value(key, depth + 1)];
                self.visiting.remove(&id);
                return ValueSnapshot::Object {
                    id,
                    kind,
                    name: None,
                    fields: Vec::new(),
                    items,
                    entries: Vec::new(),
                    truncated: false,
                };
            }
            Object::Weak(weak) => {
                let items = vec![self.value(&Value::Object(weak.target), depth + 1)];
                self.visiting.remove(&id);
                return ValueSnapshot::Object {
                    id,
                    kind,
                    name: None,
                    fields: Vec::new(),
                    items,
                    entries: Vec::new(),
                    truncated: false,
                };
            }
            Object::BoundMethod { .. } => {}
        }

        let (name, name_truncated) = match name {
            Some(name) => {
                let (name, truncated) = text_prefix(name);
                (Some(name), truncated)
            }
            None => (None, false),
        };
        truncated |= name_truncated;
        let (fields, fields_truncated) = self.named_values(fields, depth + 1);
        truncated |= fields_truncated;
        let items = self.value_list(items, depth + 1);
        let entries = self.entry_list(entries, depth + 1);
        self.visiting.remove(&id);
        ValueSnapshot::Object { id, kind, name, fields, items, entries, truncated }
    }

    fn named_values(&mut self, values: &[(String, Value)], depth: usize) -> (Vec<NamedValue>, bool) {
        let mut truncated = values.len() > MAX_ITEMS;
        let values = values
            .iter()
            .take(MAX_ITEMS)
            .map(|(name, value)| {
                let (name, name_truncated) = text_prefix(name);
                truncated |= name_truncated;
                NamedValue { name, value: self.value(value, depth) }
            })
            .collect();
        (values, truncated)
    }

    fn value_list(&mut self, values: &[Value], depth: usize) -> Vec<ValueSnapshot> {
        values.iter().take(MAX_ITEMS).map(|value| self.value(value, depth)).collect()
    }

    fn entry_list(&mut self, values: &[(Value, Value)], depth: usize) -> Vec<MapEntry> {
        values
            .iter()
            .take(MAX_ITEMS)
            .map(|(key, value)| MapEntry {
                key: self.value(key, depth),
                value: self.value(value, depth),
            })
            .collect()
    }
}

fn scalar(kind: &str, value: JsonValue) -> ValueSnapshot {
    ValueSnapshot::Scalar { kind: kind.to_string(), value, truncated: false }
}

fn float_scalar(kind: &str, value: f64, original: &dyn ToString) -> ValueSnapshot {
    match Number::from_f64(value) {
        Some(number) => scalar(kind, JsonValue::Number(number)),
        None => scalar(kind, JsonValue::String(original.to_string())),
    }
}

fn string_scalar(kind: &str, value: &str) -> ValueSnapshot {
    let (value, truncated) = text_prefix(value);
    ValueSnapshot::Scalar {
        kind: kind.to_string(),
        value: JsonValue::String(value),
        truncated,
    }
}

pub(crate) fn text_prefix(value: &str) -> (String, bool) {
    let mut chars = value.chars();
    let prefix: String = chars.by_ref().take(MAX_STRING_CHARS).collect();
    let truncated = chars.next().is_some();
    (prefix, truncated)
}

pub(crate) fn from_json(
    vm: &mut Vm,
    value: &JsonValue,
    depth: usize,
    remaining: &mut usize,
) -> Result<Value, DebugError> {
    if depth >= MAX_JSON_DEPTH {
        return Err(DebugError::new("VALUE_LIMIT", "Event fields are nested too deeply"));
    }
    if *remaining == 0 {
        return Err(DebugError::new("VALUE_LIMIT", "Event fields contain too many values"));
    }
    *remaining -= 1;
    match value {
        JsonValue::Null => Ok(Value::Nil),
        JsonValue::Bool(value) => Ok(Value::Bool(*value)),
        JsonValue::Number(value) => {
            if let Some(value) = value.as_i64() {
                if let Ok(value) = i32::try_from(value) {
                    Ok(Value::Int(value))
                } else {
                    Ok(Value::Long(value))
                }
            } else if let Some(value) = value.as_u64() {
                Ok(Value::ULong(value))
            } else if let Some(value) = value.as_f64().filter(|value| value.is_finite()) {
                Ok(Value::Double(value))
            } else {
                Err(DebugError::new("BAD_EVENT_FIELD", "Event numbers must be finite"))
            }
        }
        JsonValue::String(value) => {
            if value.chars().count() > MAX_JSON_STRING_CHARS {
                Err(DebugError::new("BAD_EVENT_FIELD", "An event string is too long"))
            } else {
                Ok(Value::String(value.clone()))
            }
        }
        JsonValue::Array(values) => {
            if values.len() > MAX_JSON_ITEMS {
                return Err(DebugError::new("VALUE_LIMIT", "An event array has too many items"));
            }
            let mut converted = Vec::with_capacity(values.len());
            for value in values {
                converted.push(from_json(vm, value, depth + 1, remaining)?);
            }
            Ok(Value::Object(vm.store.new_array(converted)?))
        }
        JsonValue::Object(values) => {
            if values.len() > MAX_JSON_ITEMS {
                return Err(DebugError::new("VALUE_LIMIT", "An event object has too many fields"));
            }
            let mut converted = Vec::with_capacity(values.len());
            for (name, value) in values {
                converted.push((name.clone(), from_json(vm, value, depth + 1, remaining)?));
            }
            Ok(Value::Object(vm.store.new_instance(None, None, converted)?))
        }
    }
}
