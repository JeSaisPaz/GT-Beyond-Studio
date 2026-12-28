use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use crate::{DebugError, DebugEvent, Session, StepMode, MAX_STEP_LIMIT};

const MAX_LINE_BYTES: usize = 1024 * 1024;
const CALL_TIME: Duration = Duration::from_secs(5);
const DEFAULT_STEP_LIMIT: u64 = 1_000_000;

/// One JSON command in, one JSON response out, with a trailing newline.
///
/// Commands: `open {path, step_limit?}`, `break {file, line}`, `clear {id}`,
/// `breakpoints`, `run {limit?}`, `pause`, `step {mode, limit?}`, `state`, and
/// `fire {event, fields}`. `mode` is `over`, `into` or `out`.
pub struct JsonLines {
    session: Option<Session>,
    step_limit: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
struct Response {
    ok: bool,
    command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<DebugError>,
}

impl Response {
    fn ok(command: &str, result: Value) -> Self {
        Self { ok: true, command: command.to_string(), result: Some(result), error: None }
    }

    fn error(command: &str, error: DebugError) -> Self {
        Self { ok: false, command: command.to_string(), result: None, error: Some(error) }
    }
}

impl Default for JsonLines {
    fn default() -> Self {
        Self { session: None, step_limit: DEFAULT_STEP_LIMIT }
    }
}

impl JsonLines {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    pub fn events(&self) -> Vec<DebugEvent> {
        self.session.as_ref().map(Session::events).unwrap_or_default()
    }

    pub fn handle_line(&mut self, line: &str) -> String {
        let response = if line.len() > MAX_LINE_BYTES {
            Response::error("unknown", DebugError::new("LINE_TOO_LARGE", "A JSON command must be at most 1 MiB"))
        } else {
            match serde_json::from_str(line) {
                Ok(command) => self.execute(command),
                Err(error) => Response::error("unknown", DebugError::new("BAD_JSON", format!("Cannot read JSON command: {error}"))),
            }
        };
        let mut output = serde_json::to_string(&response)
            .unwrap_or_else(|_| "{\"ok\":false,\"command\":\"unknown\",\"error\":{\"code\":\"JSON_ERROR\",\"message\":\"Cannot write JSON response\"}}".to_string());
        output.push('\n');
        output
    }

    fn execute(&mut self, value: Value) -> Response {
        let command = value.get("cmd").or_else(|| value.get("command")).and_then(Value::as_str).unwrap_or("unknown").to_string();
        let result = self.execute_command(&command, &value);
        match result {
            Ok(result) => Response::ok(&command, result),
            Err(error) => Response::error(&command, error),
        }
    }

    fn execute_command(&mut self, command: &str, value: &Value) -> Result<Value, DebugError> {
        match command {
            "open" => {
                let path = string_arg(value, "path")?;
                let session = Session::open(path, None, CALL_TIME)?;
                if let Some(limit) = optional_u64(value, "step_limit")? {
                    validate_step_limit(limit)?;
                    self.step_limit = limit;
                }
                let state = session.state(CALL_TIME)?;
                self.session = Some(session);
                Ok(json!({"state": state}))
            }
            "break" => {
                let file = string_arg(value, "file")?;
                let line = required_u64(value, "line")?;
                let line = u32::try_from(line).map_err(|_| DebugError::new("BAD_LINE", "The breakpoint line is too large"))?;
                let session = self.require_session()?;
                let breakpoint = session.set_breakpoint(file, line, CALL_TIME)?;
                Ok(json!({"breakpoint": breakpoint, "state": session.state(CALL_TIME)?}))
            }
            "clear" => {
                let id = required_u64(value, "id")?;
                let id = u32::try_from(id).map_err(|_| DebugError::new("BAD_BREAKPOINT", "The breakpoint id is too large"))?;
                let session = self.require_session()?;
                let cleared = session.clear_breakpoint(id, CALL_TIME)?;
                Ok(json!({"cleared": cleared, "state": session.state(CALL_TIME)?}))
            }
            "breakpoints" => {
                let session = self.require_session()?;
                Ok(json!({"breakpoints": session.breakpoints(CALL_TIME)?, "state": session.state(CALL_TIME)?}))
            }
            "run" => {
                let limit = optional_u64(value, "limit")?.unwrap_or(self.step_limit);
                validate_step_limit(limit)?;
                let session = self.require_session()?;
                let state = session.run(limit, CALL_TIME)?;
                Ok(json!({"state": state}))
            }
            "pause" => {
                let session = self.require_session()?;
                session.pause();
                Ok(json!({"state": session.state(CALL_TIME)?}))
            }
            "step" => {
                let mode = match value.get("mode").and_then(Value::as_str).unwrap_or("into") {
                    "over" => StepMode::Over,
                    "into" => StepMode::Into,
                    "out" => StepMode::Out,
                    _ => return Err(DebugError::new("BAD_STEP", "Step mode must be over, into or out")),
                };
                let limit = optional_u64(value, "limit")?.unwrap_or(self.step_limit);
                validate_step_limit(limit)?;
                let session = self.require_session()?;
                let state = match mode {
                    StepMode::Over => session.step_over(limit, CALL_TIME)?,
                    StepMode::Into => session.step_in(limit, CALL_TIME)?,
                    StepMode::Out => session.step_out(limit, CALL_TIME)?,
                };
                Ok(json!({"state": state}))
            }
            "state" => {
                let session = self.require_session()?;
                Ok(json!({"state": session.state(CALL_TIME)?}))
            }
            "fire" => {
                let event = string_arg(value, "event")?;
                let fields = value.get("fields").cloned().unwrap_or_else(|| json!({}));
                let session = self.require_session()?;
                let outcome = session.fire(event, fields, self.step_limit, CALL_TIME)?;
                Ok(serde_json::to_value(outcome)?)
            }
            _ => Err(DebugError::new("BAD_COMMAND", format!("Unknown debug command: {command}"))),
        }
    }

    fn require_session(&self) -> Result<&Session, DebugError> {
        self.session.as_ref().ok_or_else(|| DebugError::new("NO_SESSION", "Open a built module first"))
    }
}

fn validate_step_limit(limit: u64) -> Result<(), DebugError> {
    if limit == 0 || limit > MAX_STEP_LIMIT {
        Err(DebugError::new("BAD_STEP_LIMIT", format!("The step limit must be between 1 and {MAX_STEP_LIMIT}")))
    } else {
        Ok(())
    }
}

fn string_arg<'a>(value: &'a Value, name: &str) -> Result<&'a str, DebugError> {
    value.get(name).and_then(Value::as_str).filter(|value| !value.is_empty()).ok_or_else(|| {
        DebugError::new("BAD_ARGUMENT", format!("{name} must be a non-empty string"))
    })
}

fn required_u64(value: &Value, name: &str) -> Result<u64, DebugError> {
    value.get(name).and_then(Value::as_u64).ok_or_else(|| {
        DebugError::new("BAD_ARGUMENT", format!("{name} must be a non-negative integer"))
    })
}

fn optional_u64(value: &Value, name: &str) -> Result<Option<u64>, DebugError> {
    match value.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => required_u64(value, name).map(Some),
    }
}

impl From<serde_json::Error> for DebugError {
    fn from(error: serde_json::Error) -> Self {
        Self::new("JSON_ERROR", error.to_string())
    }
}
