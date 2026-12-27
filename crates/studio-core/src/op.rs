//! The `Op` enum and the one apply path (spec: `docs/obsidian/30 - Operations.md`).

use std::path::Path;

use gtmod::json::{Diagnostic, E_USAGE};
use serde::{Deserialize, Serialize};

use crate::journal;
use crate::{car, Response, EXIT_FAILED, EXIT_OK, EXIT_USAGE};

/// Every change to a project. Typed arguments, serde-tagged JSON, unknown fields rejected.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Create `cars/<id>/car.toml` with identity and defaulted driving data (design §6.4).
    AddCar { id: u32, name: String, brand: String },
    /// Set one `[data]` field of `cars/<car>/car.toml`; clears the field's default mark.
    SetCarData { car: u32, field: CarField, value: f64 },
    /// Apply the last journal reverse patch (`.studio/undo.jsonl`).
    Undo,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CarField {
    Price,
    Power,
    Weight,
}

impl CarField {
    pub fn as_str(&self) -> &'static str {
        match self {
            CarField::Price => "price",
            CarField::Power => "power",
            CarField::Weight => "weight",
        }
    }
}

#[derive(Debug)]
pub struct OpSuccess {
    pub op: String,
    pub files: Vec<String>,
}

impl Op {
    pub fn name(&self) -> &'static str {
        match self {
            Op::AddCar { .. } => "add_car",
            Op::SetCarData { .. } => "set_car_data",
            Op::Undo => "undo",
        }
    }
}

/// The one function that mutates a project. Window, CLI and MCP all call this.
pub fn apply(project: &Path, op: &Op) -> Result<OpSuccess, Diagnostic> {
    match op {
        Op::AddCar { id, name, brand } => car::add_car(project, *id, name, brand),
        Op::SetCarData { car, field, value } => car::set_car_data(project, *car, *field, *value),
        Op::Undo => journal::undo_last(project),
    }
}

/// Parse an operation from JSON, rejecting unknown ops and unknown fields (usage errors, exit 2).
pub fn parse_op(json: &str) -> Result<Op, String> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("invalid JSON: {e}"))?;
    let obj = value.as_object().ok_or_else(|| "operation must be a JSON object".to_string())?;
    let known: &[&str] = match obj.get("op").and_then(|v| v.as_str()) {
        Some("add_car") => &["op", "id", "name", "brand"],
        Some("set_car_data") => &["op", "car", "field", "value"],
        Some("undo") => &["op"],
        Some(other) => return Err(format!("unknown op: {other}")),
        None => return Err("missing \"op\" field".to_string()),
    };
    for key in obj.keys() {
        if !known.contains(&key.as_str()) {
            return Err(format!("unknown field: {key}"));
        }
    }
    serde_json::from_value(value).map_err(|e| format!("invalid arguments: {e}"))
}

/// CLI entry for `gtstudio op '<json>'` and `gtstudio undo`: parse, apply, shape response + exit code.
pub fn run_op(project: &Path, json: &str, command: &str) -> (String, i32) {
    let op = match parse_op(json) {
        Ok(op) => op,
        Err(e) => {
            return (
                crate::to_json(&Response {
                    ok: false,
                    command: command.to_string(),
                    op: None,
                    files: Vec::new(),
                    diagnostics: vec![Diagnostic::simple(E_USAGE, e)],
                }),
                EXIT_USAGE,
            )
        }
    };
    match apply(project, &op) {
        Ok(success) => (
            crate::to_json(&Response {
                ok: true,
                command: command.to_string(),
                op: Some(success.op),
                files: success.files,
                diagnostics: Vec::new(),
            }),
            EXIT_OK,
        ),
        Err(d) => (
            crate::to_json(&Response {
                ok: false,
                command: command.to_string(),
                op: Some(op.name().to_string()),
                files: Vec::new(),
                diagnostics: vec![d],
            }),
            EXIT_FAILED,
        ),
    }
}
