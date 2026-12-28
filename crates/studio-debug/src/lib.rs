//! Headless debugging for built GTTS modules, without the game.
//!
//! [`Session`] is the API. [`JsonLines`] exposes the same operations as one
//! JSON command and one JSON response per line for command-line and AI clients.

mod host;
mod json;
mod proxy;
mod session;
mod value;

pub use host::UiCall;
pub use json::JsonLines;
pub use proxy::Session;
pub use session::{
    BreakpointInfo, DebugEvent, FireOutcome, Location, Reason, SourceFileMap, SourceMap, StackFrame,
    StateSnapshot, Status, StepMode, MAX_STEP_LIMIT,
};
pub use value::{MapEntry, NamedValue, ValueRef, ValuesSnapshot, ValueSnapshot};

use std::fmt;

/// A stable, plain-English debugger failure.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DebugError {
    pub code: String,
    pub message: String,
}

impl DebugError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}

impl fmt::Display for DebugError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for DebugError {}

impl From<gtts_vm::VmError> for DebugError {
    fn from(error: gtts_vm::VmError) -> Self {
        Self::new(error.code(), error.message())
    }
}
