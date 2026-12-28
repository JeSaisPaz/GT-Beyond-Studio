//! Script editing support for GT Beyond Studio.
//!
//! Files are relative to the project and use `/`. Edit offsets count UTF-8 bytes. Line/column
//! input and diagnostic columns use one-based UTF-16 code units. The client never applies edits.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
const MAX_REQUEST_BYTES: usize = 6 * MAX_FILE_BYTES + 64 * 1024;

const GTTS_DECLARATIONS: &str = include_str!("../../../tools/lang/gtts.d.ts");
const GTTS_LIB: &str = include_str!("../../../tools/lang/gtts-lib.d.ts");
const TSCONFIG: &str = r#"{
  "compilerOptions": {
    "noEmit": true,
    "noLib": true,
    "strict": true,
    "skipLibCheck": true,
    "target": "ES2020",
    "module": "ESNext",
    "moduleResolution": "Node10",
    "allowImportingTsExtensions": true,
    "types": []
  },
  "include": ["scripts/**/*.ts", "types/**/*.d.ts"]
}
"#;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Span {
    pub file: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TextEdit {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    pub kind: String,
    pub sort_text: Option<String>,
    pub insert_text: Option<String>,
    pub source: Option<String>,
    pub replacement: Option<Span>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Completions {
    pub is_incomplete: bool,
    pub items: Vec<Completion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Hover {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub kind: Option<String>,
    pub text: String,
    pub documentation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SignatureParameter {
    pub name: String,
    pub documentation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Signature {
    pub prefix: String,
    pub parameters: Vec<SignatureParameter>,
    pub suffix: String,
    pub documentation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SignatureHelp {
    pub active_signature: Option<usize>,
    pub active_parameter: Option<usize>,
    pub items: Vec<Signature>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Problem {
    pub code: String,
    pub message: String,
    pub file: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub severity: Option<Severity>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Position {
    Offset(usize),
    LineColumn { line: usize, column: usize },
}

impl From<usize> for Position {
    fn from(offset: usize) -> Self { Self::Offset(offset) }
}

impl From<(usize, usize)> for Position {
    fn from((line, column): (usize, usize)) -> Self { Self::LineColumn { line, column } }
}

#[derive(Debug)]
pub enum LanguageError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Timeout,
    Disconnected,
    Remote { code: String, message: String },
    Message(String),
}

impl fmt::Display for LanguageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "language service I/O: {error}"),
            Self::Json(error) => write!(f, "language service JSON: {error}"),
            Self::Timeout => f.write_str("the language service took too long to answer"),
            Self::Disconnected => f.write_str("the language service stopped"),
            Self::Remote { code, message } => write!(f, "{code}: {message}"),
            Self::Message(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for LanguageError {}

impl From<std::io::Error> for LanguageError {
    fn from(error: std::io::Error) -> Self { Self::Io(error) }
}

impl From<serde_json::Error> for LanguageError {
    fn from(error: serde_json::Error) -> Self { Self::Json(error) }
}

/// Tool paths supplied by the caller. `None` finds that tool beside Studio or on PATH.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LanguagePaths {
    pub node: Option<PathBuf>,
    pub server: Option<PathBuf>,
    pub compiler: Option<PathBuf>,
    pub declarations: Option<PathBuf>,
}

#[derive(Debug, Clone)]
struct ResolvedPaths {
    node: PathBuf,
    server: PathBuf,
    compiler: PathBuf,
    declarations: PathBuf,
}

fn installed_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() { roots.push(parent.to_path_buf()); }
    }
    // Development only: a released program holds no folder of the PC it was built on.
    #[cfg(debug_assertions)]
    roots.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    roots
}

fn installed_file(roots: &[PathBuf], relative: &str) -> Option<PathBuf> {
    roots.iter().map(|root| root.join(relative)).find(|path| path.is_file())
}

fn installed_dir(roots: &[PathBuf], relative: &str) -> Option<PathBuf> {
    roots.iter().map(|root| root.join(relative)).find(|path| path.is_dir())
}

impl LanguagePaths {
    fn resolve(self) -> Result<ResolvedPaths, LanguageError> {
        let roots = installed_roots();
        let server = self.server.or_else(|| installed_file(&roots, "tools/lang/server.mjs"))
            .ok_or_else(|| LanguageError::Message("cannot find the language server; pass its path".into()))?;
        let compiler = self.compiler.or_else(|| installed_dir(&roots, "tools/gtts"))
            .ok_or_else(|| LanguageError::Message("cannot find the GTTS compiler; pass its folder".into()))?;
        let declarations = self.declarations.or_else(|| installed_dir(&roots, "tools/lang"))
            .ok_or_else(|| LanguageError::Message("cannot find the GTTS declarations; pass their folder".into()))?;
        let bundled_node = if cfg!(windows) { "node.exe" } else { "node" };
        let node = self.node.or_else(|| installed_file(&roots, bundled_node)).unwrap_or_else(|| PathBuf::from("node"));
        Ok(ResolvedPaths { node, server, compiler, declarations })
    }
}

enum ReaderEvent {
    Response(Value),
    Invalid(String),
}

/// A JSON-lines client. Requests are exclusive; a late answer is discarded by its id.
pub struct LanguageClient {
    project: PathBuf,
    paths: ResolvedPaths,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    responses: Option<Receiver<ReaderEvent>>,
    next_id: u64,
    documents: BTreeMap<String, String>,
}

fn check_file(file: &str) -> Result<(), LanguageError> {
    let invalid = file.is_empty() || file.starts_with('/') || file.contains('\\')
        || file.as_bytes().get(1) == Some(&b':')
        || file.split('/').any(|part| part.is_empty() || part == "." || part == "..");
    if invalid {
        return Err(LanguageError::Message(format!("invalid project-relative script path: {file}")));
    }
    Ok(())
}

fn position_params(position: Position) -> Value {
    match position {
        Position::Offset(offset) => json!({"offset": offset}),
        Position::LineColumn { line, column } => json!({"line": line, "column": column}),
    }
}

#[derive(Deserialize)]
struct Locations {
    locations: Vec<Span>,
}

#[derive(Deserialize)]
struct Edits {
    edits: Vec<TextEdit>,
}

#[derive(Deserialize)]
struct ErrorResults {
    diagnostics: Vec<Problem>,
    warnings: Vec<Problem>,
}

impl LanguageClient {
    pub fn start(paths: LanguagePaths, project: &Path) -> Result<Self, LanguageError> {
        let mut client = Self {
            project: project.canonicalize()?,
            paths: paths.resolve()?,
            child: None,
            stdin: None,
            responses: None,
            next_id: 1,
            documents: BTreeMap::new(),
        };
        client.restart(Instant::now() + Duration::from_secs(10))?;
        Ok(client)
    }

    pub fn pid(&self) -> u32 { self.child.as_ref().map_or(0, Child::id) }

    /// Replace an editor buffer without writing it to the project.
    pub fn update(&mut self, file: &str, text: &str, time_limit: Duration) -> Result<(), LanguageError> {
        self.update_before(file, text, Instant::now() + time_limit)
    }

    pub fn complete(&mut self, file: &str, text: &str, position: impl Into<Position>, time_limit: Duration) -> Result<Completions, LanguageError> {
        Ok(serde_json::from_value(self.query_with_text("completion", file, text, position.into(), time_limit)?)?)
    }

    pub fn hover(&mut self, file: &str, text: &str, position: impl Into<Position>, time_limit: Duration) -> Result<Option<Hover>, LanguageError> {
        Ok(serde_json::from_value(self.query_with_text("hover", file, text, position.into(), time_limit)?)?)
    }

    pub fn signature(&mut self, file: &str, text: &str, position: impl Into<Position>, time_limit: Duration) -> Result<SignatureHelp, LanguageError> {
        Ok(serde_json::from_value(self.query_with_text("signatureHelp", file, text, position.into(), time_limit)?)?)
    }

    pub fn definition(&mut self, file: &str, text: &str, position: impl Into<Position>, time_limit: Duration) -> Result<Vec<Span>, LanguageError> {
        let result: Locations = serde_json::from_value(self.query_with_text("definition", file, text, position.into(), time_limit)?)?;
        Ok(result.locations)
    }

    pub fn rename(&mut self, file: &str, text: &str, position: impl Into<Position>, new_name: &str, time_limit: Duration) -> Result<Vec<TextEdit>, LanguageError> {
        let deadline = Instant::now() + time_limit;
        self.update_before(file, text, deadline)?;
        let mut params = position_params(position.into());
        params["file"] = json!(file);
        params["new_name"] = json!(new_name);
        let result: Edits = serde_json::from_value(self.request_before("rename", params, deadline)?)?;
        Ok(result.edits)
    }

    pub fn errors(&mut self, file: &str, text: &str, time_limit: Duration) -> Result<Vec<Problem>, LanguageError> {
        let deadline = Instant::now() + time_limit;
        self.update_before(file, text, deadline)?;
        let result: ErrorResults = serde_json::from_value(self.request_before("diagnostics", json!({"file": file}), deadline)?)?;
        Ok(result.diagnostics.into_iter().chain(result.warnings).collect())
    }

    /// Low-level request for diagnostics and tools not covered by the typed methods.
    pub fn request(&mut self, method: &str, params: Value, time_limit: Duration) -> Result<Value, LanguageError> {
        self.request_before(method, params, Instant::now() + time_limit)
    }

    fn query_with_text(&mut self, method: &str, file: &str, text: &str, position: Position, time_limit: Duration) -> Result<Value, LanguageError> {
        let deadline = Instant::now() + time_limit;
        self.update_before(file, text, deadline)?;
        let mut params = position_params(position);
        params["file"] = json!(file);
        self.request_before(method, params, deadline)
    }

    fn update_before(&mut self, file: &str, text: &str, deadline: Instant) -> Result<(), LanguageError> {
        check_file(file)?;
        if text.len() > MAX_FILE_BYTES {
            return Err(LanguageError::Remote { code: "FILE_TOO_LARGE".into(), message: "unsaved text is larger than 4 MiB".into() });
        }
        self.request_before("update", json!({"file": file, "text": text}), deadline)?;
        self.documents.insert(file.to_string(), text.to_string());
        Ok(())
    }

    fn remaining(deadline: Instant) -> Result<Duration, LanguageError> {
        deadline.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()).ok_or(LanguageError::Timeout)
    }

    fn request_before(&mut self, method: &str, params: Value, deadline: Instant) -> Result<Value, LanguageError> {
        self.ensure_running(deadline)?;
        let result = self.round_trip(method, params.clone(), deadline);
        match result {
            Err(LanguageError::Disconnected) => {
                self.restart(deadline)?;
                self.round_trip(method, params, deadline)
            }
            Err(LanguageError::Io(error)) if error.kind() == std::io::ErrorKind::BrokenPipe => {
                self.restart(deadline)?;
                self.round_trip(method, params, deadline)
            }
            Err(LanguageError::Timeout) => {
                self.stop();
                Err(LanguageError::Timeout)
            }
            other => other,
        }
    }

    fn ensure_running(&mut self, deadline: Instant) -> Result<(), LanguageError> {
        let stopped = match self.child.as_mut() {
            Some(child) => child.try_wait()?.is_some(),
            None => true,
        };
        if stopped { self.restart(deadline)?; }
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.stdin = None;
        self.responses = None;
    }

    fn restart(&mut self, deadline: Instant) -> Result<(), LanguageError> {
        self.stop();
        let mut child = Command::new(&self.paths.node)
            .arg(&self.paths.server)
            .arg("--project").arg(&self.project)
            .arg("--compiler").arg(&self.paths.compiler)
            .arg("--declarations").arg(&self.paths.declarations)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        self.stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or_else(|| LanguageError::Message("language service stdout is unavailable".into()))?;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(line) => match serde_json::from_str::<Value>(&line) {
                        Ok(value) => if sender.send(ReaderEvent::Response(value)).is_err() { return; },
                        Err(error) => if sender.send(ReaderEvent::Invalid(error.to_string())).is_err() { return; },
                    },
                    Err(error) => {
                        let _ = sender.send(ReaderEvent::Invalid(error.to_string()));
                        return;
                    }
                }
            }
        });
        self.child = Some(child);
        self.responses = Some(receiver);
        let documents = self.documents.clone();
        for (file, text) in documents {
            match self.round_trip("update", json!({"file": file, "text": text}), deadline) {
                Ok(_) => {}
                Err(LanguageError::Remote { .. }) => { self.documents.remove(&file); }
                Err(error) => {
                    self.stop();
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    fn round_trip(&mut self, method: &str, params: Value, deadline: Instant) -> Result<Value, LanguageError> {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({"id": id, "method": method, "params": params});
        let mut encoded = serde_json::to_vec(&request)?;
        if encoded.len() > MAX_REQUEST_BYTES {
            return Err(LanguageError::Message(format!("request is larger than {MAX_REQUEST_BYTES} bytes")));
        }
        encoded.push(b'\n');
        {
            let stdin = self.stdin.as_mut().ok_or(LanguageError::Disconnected)?;
            stdin.write_all(&encoded)?;
            stdin.flush()?;
        }
        loop {
            let event = self.responses.as_ref().ok_or(LanguageError::Disconnected)?
                .recv_timeout(Self::remaining(deadline)?);
            match event {
                Ok(ReaderEvent::Response(value)) => {
                    if value["id"] != id {
                        if value["id"].is_null() {
                            return Err(LanguageError::Remote {
                                code: value["error"]["code"].as_str().unwrap_or("LANGUAGE_ERROR").to_string(),
                                message: value["error"]["message"].as_str().unwrap_or("language service returned no request id").to_string(),
                            });
                        }
                        continue;
                    }
                    if value["ok"] == true { return Ok(value["result"].clone()); }
                    return Err(LanguageError::Remote {
                        code: value["error"]["code"].as_str().unwrap_or("LANGUAGE_ERROR").to_string(),
                        message: value["error"]["message"].as_str().unwrap_or("language request failed").to_string(),
                    });
                }
                Ok(ReaderEvent::Invalid(error)) => return Err(LanguageError::Message(format!("invalid language service response: {error}"))),
                Err(RecvTimeoutError::Timeout) => return Err(LanguageError::Timeout),
                Err(RecvTimeoutError::Disconnected) => return Err(LanguageError::Disconnected),
            }
        }
    }
}

impl Drop for LanguageClient {
    fn drop(&mut self) { self.stop(); }
}

fn check_project_components(project: &Path, path: &Path) -> Result<(), LanguageError> {
    let relative = path.strip_prefix(project)
        .map_err(|_| LanguageError::Message("editor file leaves the project".into()))?;
    let mut current = project.to_path_buf();
    for component in relative.components() {
        current.push(component.as_os_str());
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(LanguageError::Message(format!("symbolic link is not followed: {}", current.display())));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn read_regular_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, LanguageError> {
    let before = std::fs::symlink_metadata(path)?;
    if before.file_type().is_symlink() || !before.is_file() {
        return Err(LanguageError::Message(format!("not a regular file: {}", path.display())));
    }
    if before.len() > limit as u64 {
        return Err(LanguageError::Message(format!("file is larger than {limit} bytes: {}", path.display())));
    }
    let file = std::fs::File::open(path)?;
    let opened = file.metadata()?;
    if !opened.is_file() || opened.len() > limit as u64 {
        return Err(LanguageError::Message(format!("file changed or is too large: {}", path.display())));
    }
    let mut bytes = Vec::with_capacity(before.len() as usize + 1);
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(LanguageError::Message(format!("file is larger than {limit} bytes: {}", path.display())));
    }
    Ok(bytes)
}

/// Return the tsconfig and pinned declarations as edits for the core to apply with undo.
/// Existing identical files need no edit; different files are never overwritten.
pub fn prepare_editor_files(project: &Path) -> Result<Vec<TextEdit>, LanguageError> {
    let project = project.canonicalize()?;
    let files = [
        ("tsconfig.json", TSCONFIG),
        ("types/gtts.d.ts", GTTS_DECLARATIONS),
        ("types/gtts-lib.d.ts", GTTS_LIB),
    ];
    let mut edits = Vec::new();
    for (file, text) in files {
        let path = project.join(file);
        check_project_components(&project, &path)?;
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || !metadata.is_file() {
                    return Err(LanguageError::Message(format!("not a regular file: {}", path.display())));
                }
                if metadata.len() != text.len() as u64 {
                    return Err(LanguageError::Message(format!("refusing to overwrite edited {}", path.display())));
                }
                if read_regular_bounded(&path, text.len())? == text.as_bytes() { continue; }
                return Err(LanguageError::Message(format!("refusing to overwrite edited {}", path.display())));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        edits.push(TextEdit { file: file.to_string(), start: 0, end: 0, text: text.to_string() });
    }
    Ok(edits)
}
