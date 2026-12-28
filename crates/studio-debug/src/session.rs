use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::Path;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use gtts_vm::{
    Code, ControlEntry, FrameDef, ModuleId, ObjId, Object, Opcode, Operands, Thread, ThreadId,
    ThreadState, Value, Vm,
    ScopeKind,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::host::DebugHost;
use crate::value::{
    Inspector, MAX_JSON_VALUES, NamedValue, ValueRef, ValuesSnapshot, ValueSnapshot, from_json,
    text_prefix,
};
use crate::{DebugError, UiCall};

const MAX_MODULE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_STEP_LIMIT: u64 = 100_000_000;
const MAX_VARIABLES: usize = 64;
const MAX_EVENTS: usize = 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ready,
    Running,
    Paused,
    Done,
    StepLimit,
    TimeLimit,
    Error,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    None,
    Breakpoint,
    Step,
    Pause,
    StepLimit,
    TimeLimit,
    Done,
    Error,
    Yield,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StepMode {
    Over,
    Into,
    Out,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct Location {
    pub function: String,
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct StackFrame {
    pub function: String,
    pub file: String,
    pub line: u32,
    pub locals: Vec<NamedValue>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct StateSnapshot {
    pub status: Status,
    pub reason: Reason,
    pub breakpoint: Option<u32>,
    pub location: Option<Location>,
    pub call_stack: Vec<StackFrame>,
    pub module_variables: Vec<NamedValue>,
    pub module_variables_truncated: bool,
    pub logs: Vec<String>,
    pub ui_calls: Vec<UiCall>,
    pub output_truncated: bool,
    pub instructions: u64,
    pub error: Option<DebugError>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub struct BreakpointInfo {
    pub id: u32,
    pub file: String,
    pub line: u32,
    pub module_file: String,
    pub module_line: u32,
    pub requested_line: u32,
    pub moved: bool,
    pub truncated: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct FireOutcome {
    pub handlers: usize,
    pub state: StateSnapshot,
}

/// One source file's mapping to the file and lines stored in the built module.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceFileMap {
    pub module_file: String,
    pub lines: BTreeMap<u32, u32>,
}

/// Optional source-to-module mapping supplied by the caller. `None` uses the ADC's own map.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceMap {
    pub files: BTreeMap<String, SourceFileMap>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DebugEvent {
    Stopped {
        status: Status,
        reason: Reason,
        location: Option<Location>,
        breakpoint: Option<u32>,
    },
    Log {
        text: String,
    },
    Finished {
        instructions: u64,
    },
    Error {
        error: DebugError,
    },
}

struct Suspended {
    thread: ThreadId,
    status: Status,
    reason: Reason,
    breakpoint: Option<u32>,
    skip_current: bool,
}

struct StepStart {
    frame: usize,
    depth: u32,
    file: String,
    line: u32,
}

#[derive(Clone, Copy)]
enum DriveMode {
    Run,
    Step(StepMode),
}

pub(crate) struct DebugSession {
    vm: Vm,
    host: DebugHost,
    module: ModuleId,
    root_thread: ThreadId,
    root_finished: bool,
    main_started: bool,
    script_scope: Option<ObjId>,
    source_map: Option<SourceMap>,
    queue: VecDeque<ThreadId>,
    current: Option<ThreadId>,
    status: Status,
    reason: Reason,
    breakpoint: Option<u32>,
    error: Option<DebugError>,
    infos: HashMap<u32, BreakpointInfo>,
    skip_current: bool,
    pause: Arc<AtomicBool>,
    in_event: bool,
    event_queue: VecDeque<ThreadId>,
    suspended: Option<Suspended>,
    events: VecDeque<DebugEvent>,
    finished_emitted: bool,
}

impl DebugSession {
    /// Load a built `.adc` module without executing it.
    pub(crate) fn load_with_source_map(
        bytes: &[u8],
        source_map: Option<SourceMap>,
        pause: Arc<AtomicBool>,
    ) -> Result<Self, DebugError> {
        let mut vm = Vm::new();
        let module = vm.decode_and_load(bytes)?;
        let root = vm.module(module)?.root.clone();
        let mut namespaces = BTreeSet::new();
        native_namespaces(&root, &mut namespaces);
        for name in namespaces {
            vm.store.new_scope(ScopeKind::Module, name, None)?;
        }
        let root_thread = vm.create_root_thread(module)?;
        let host = DebugHost::new(pause.clone());
        let mut queue = VecDeque::new();
        queue.push_back(root_thread);
        Ok(Self {
            vm,
            host,
            module,
            root_thread,
            root_finished: false,
            main_started: false,
            script_scope: None,
            source_map,
            queue,
            current: None,
            status: Status::Ready,
            reason: Reason::None,
            breakpoint: None,
            error: None,
            infos: HashMap::new(),
            skip_current: false,
            pause,
            in_event: false,
            event_queue: VecDeque::new(),
            suspended: None,
            events: VecDeque::new(),
            finished_emitted: false,
        })
    }

    /// Set a breakpoint, moving forward to the first line that has code.
    pub fn set_breakpoint(&mut self, file: &str, requested_line: u32) -> Result<BreakpointInfo, DebugError> {
        if requested_line == 0 {
            return Err(DebugError::new("BAD_LINE", "A breakpoint line starts at 1"));
        }
        let (source_line, module_file, module_line) = if let Some(source_map) = &self.source_map {
            let mapping = source_map.files.get(file).ok_or_else(|| {
                DebugError::new("UNKNOWN_FILE", format!("{file} is not in the source map"))
            })?;
            let Some((&source_line, &module_line)) = mapping.lines.range(requested_line..).next() else {
                return Err(DebugError::new(
                    "NO_CODE_ON_LINE",
                    format!("{file}:{requested_line} and the lines after it have no mapped code"),
                ));
            };
            (source_line, mapping.module_file.clone(), module_line)
        } else {
            let root = self.vm.module(self.module)?.root.clone();
            let mut lines = BTreeSet::new();
            let mut file_found = false;
            source_lines(&root, file, &mut lines, &mut file_found);
            if !file_found {
                return Err(DebugError::new("UNKNOWN_FILE", format!("{file} is not in the built module")));
            }
            let Some(&line) = lines.range(requested_line..).next() else {
                return Err(DebugError::new(
                    "NO_CODE_ON_LINE",
                    format!("{file}:{requested_line} and the lines after it have no code"),
                ));
            };
            (line, file.to_string(), line)
        };
        let id = self.vm.set_breakpoint(self.module, &module_file, module_line)?;
        let info = breakpoint_info(id, file, source_line, requested_line, &module_file, module_line);
        self.infos.insert(id, info.clone());
        Ok(info)
    }

    pub fn clear_breakpoint(&mut self, id: u32) -> bool {
        let cleared = self.vm.clear_breakpoint(id);
        if cleared {
            self.infos.remove(&id);
        }
        cleared
    }

    pub fn breakpoints(&self) -> Vec<BreakpointInfo> {
        self.vm
            .breakpoints()
            .iter()
            .filter_map(|breakpoint| self.infos.get(&breakpoint.id).cloned())
            .collect()
    }

    pub fn run_bounded(&mut self, limit: u64, time_limit: Duration) -> Result<StateSnapshot, DebugError> {
        self.drive(DriveMode::Run, limit, time_limit)
    }

    pub fn step_bounded(
        &mut self,
        mode: StepMode,
        limit: u64,
        time_limit: Duration,
    ) -> Result<StateSnapshot, DebugError> {
        self.drive(DriveMode::Step(mode), limit, time_limit)
    }

    /// Fire an event and run a snapshot of its handlers. A handler can hit a
    /// breakpoint; finishing it returns to the previously paused script.
    pub fn fire_event(
        &mut self,
        event: &str,
        fields: JsonValue,
        limit: u64,
        time_limit: Duration,
    ) -> Result<FireOutcome, DebugError> {
        if event.is_empty() || event.len() > 64 {
            return Err(DebugError::new("BAD_EVENT", "An event name must contain 1 to 64 bytes"));
        }
        if self.in_event || self.suspended.is_some() {
            return Err(DebugError::new("NESTED_EVENT", "Finish the current event before firing another"));
        }
        let fields = if fields.is_null() { serde_json::json!({}) } else { fields };
        if !fields.is_object() {
            return Err(DebugError::new("BAD_EVENT_FIELDS", "Event fields must be a JSON object"));
        }
        let mut remaining = MAX_JSON_VALUES;
        let payload = from_json(&mut self.vm, &fields, 0, &mut remaining)?;
        let Value::Object(payload_id) = payload else {
            return Err(DebugError::new("BAD_EVENT_FIELDS", "Event fields must be a JSON object"));
        };
        self.vm.store.set_attr(payload_id, "kind", Value::String(event.to_string()))?;
        let payload = Value::Object(payload_id);
        let subscribers = self.host.event_subscribers(event);
        let handlers = subscribers.len();
        if handlers == 0 {
            return Ok(FireOutcome { handlers, state: self.state() });
        }
        let mut threads = Vec::with_capacity(handlers);
        for subscription in subscribers {
            threads.push(self.spawn_callable(subscription.callback, &[payload.clone()])?);
        }
        if let Some(thread) = self.current.take() {
            self.suspended = Some(Suspended {
                thread,
                status: self.status,
                reason: self.reason,
                breakpoint: self.breakpoint,
                skip_current: self.skip_current,
            });
        }
        self.in_event = true;
        self.event_queue = threads.into();
        self.status = Status::Ready;
        self.reason = Reason::None;
        self.breakpoint = None;
        self.skip_current = false;
        match self.drive(DriveMode::Run, limit, time_limit) {
            Ok(state) if matches!(state.status, Status::StepLimit | Status::TimeLimit) => {
                let code = if state.status == Status::StepLimit { "EVENT_STEP_LIMIT" } else { "EVENT_TIME_LIMIT" };
                let error = DebugError::new(
                    code,
                    "The event handler reached its limit; the event was stopped and the previous script was restored",
                );
                self.finish_event();
                self.error = Some(error.clone());
                Err(error)
            }
            Ok(state) => Ok(FireOutcome { handlers, state }),
            Err(error) => {
                self.finish_event();
                self.error = Some(error.clone());
                Err(error)
            }
        }
    }

    pub fn state(&self) -> StateSnapshot {
        let mut inspector = Inspector::new(&self.vm);
        let mut call_stack = Vec::new();
        let mut location = None;
        if let Some(id) = self.current {
            if let Ok(thread) = self.vm.thread(id) {
                location = self.thread_location(thread);
                call_stack = self.call_stack(thread, &mut inspector);
            }
        }
        let (module_variables, module_variables_truncated) = self.module_variables(&mut inspector);
        StateSnapshot {
            status: self.status,
            reason: self.reason,
            breakpoint: self.breakpoint,
            location,
            call_stack,
            module_variables,
            module_variables_truncated,
            logs: self.host.logs.iter().cloned().collect(),
            ui_calls: self.host.ui_calls.iter().cloned().collect(),
            output_truncated: self.host.output_truncated,
            instructions: self.vm.instructions_executed,
            error: self.error.clone(),
        }
    }

    pub fn values(&self, target: ValueRef, depth: usize) -> Result<ValuesSnapshot, DebugError> {
        if depth > 16 {
            return Err(DebugError::new("BAD_DEPTH", "Value depth must be at most 16"));
        }
        let mut inspector = Inspector::with_depth(&self.vm, depth);
        match target {
            ValueRef::Frame(index) => {
                let id = self.current.ok_or_else(|| DebugError::new("BAD_FRAME", "The script is not paused"))?;
                let thread = self.vm.thread(id)?;
                let mut frames = Vec::new();
                for entry in &thread.control {
                    if let ControlEntry::Frame(saved) = entry {
                        if let Some(code) = &saved.code {
                            frames.push((code, &saved.stack));
                        }
                    }
                }
                if let Some(code) = &thread.code {
                    frames.push((code, &thread.stack));
                }
                let (code, stack) = frames.get(index).ok_or_else(|| {
                    DebugError::new("BAD_FRAME", format!("There is no stack frame {index}"))
                })?;
                let (values, truncated) = self.locals(code, stack, &mut inspector);
                Ok(ValuesSnapshot { values, items: Vec::new(), entries: Vec::new(), truncated })
            }
            ValueRef::Object(id) => match inspector.value(&Value::Object(id), 0) {
                ValueSnapshot::Object { fields, items, entries, truncated, .. } => {
                    Ok(ValuesSnapshot { values: fields, items, entries, truncated })
                }
                _ => Err(DebugError::new("BAD_OBJECT", format!("Object {id} is not alive"))),
            },
        }
    }

    pub fn events(&mut self) -> Vec<DebugEvent> {
        std::mem::take(&mut self.events).into_iter().collect()
    }

    fn collect_log_events(&mut self) {
        for event in std::mem::take(&mut self.host.events) {
            self.push_event(event);
        }
    }

    fn push_event(&mut self, event: DebugEvent) {
        if self.events.len() >= MAX_EVENTS {
            self.host.output_truncated = true;
            return;
        }
        self.events.push_back(event);
    }

    fn drive(
        &mut self,
        mode: DriveMode,
        limit: u64,
        time_limit: Duration,
    ) -> Result<StateSnapshot, DebugError> {
        let result = self.drive_inner(mode, limit, time_limit);
        self.collect_log_events();
        match &result {
            Ok(state) => match state.status {
                Status::Done if !self.finished_emitted => {
                    self.finished_emitted = true;
                    self.push_event(DebugEvent::Finished { instructions: state.instructions });
                }
                Status::Paused | Status::StepLimit | Status::TimeLimit => {
                    self.push_event(DebugEvent::Stopped {
                        status: state.status,
                        reason: state.reason,
                        location: state.location.clone(),
                        breakpoint: state.breakpoint,
                    });
                }
                _ => {}
            },
            Err(error) => self.push_event(DebugEvent::Error { error: error.clone() }),
        }
        result
    }

    fn drive_inner(
        &mut self,
        mode: DriveMode,
        limit: u64,
        time_limit: Duration,
    ) -> Result<StateSnapshot, DebugError> {
        let started = Instant::now();
        if limit == 0 || limit > MAX_STEP_LIMIT {
            return Err(DebugError::new(
                "BAD_STEP_LIMIT",
                format!("The step limit must be between 1 and {MAX_STEP_LIMIT}"),
            ));
        }
        if self.status == Status::Error {
            return Err(self.error.clone().unwrap_or_else(|| DebugError::new("THREAD_ERROR", "The script failed")));
        }
        if self.status == Status::Done && !self.in_event {
            return Ok(self.state());
        }
        if self.status == Status::Paused && self.reason == Reason::Pause {
            self.pause.store(false, Ordering::SeqCst);
        }
        if self.pause.swap(false, Ordering::SeqCst) {
            self.status = Status::Paused;
            self.reason = Reason::Pause;
            return Ok(self.state());
        }
        self.status = Status::Running;
        self.finished_emitted = false;
        self.reason = Reason::None;
        if !self.skip_current {
            self.breakpoint = None;
        }
        self.error = None;
        let starting_instructions = self.vm.instructions_executed;
        let mut step_start = None;

        loop {
            if started.elapsed() >= time_limit {
                self.status = Status::TimeLimit;
                self.reason = Reason::TimeLimit;
                return Ok(self.state());
            }
            if self.pause.swap(false, Ordering::SeqCst) {
                self.status = Status::Paused;
                self.reason = Reason::Pause;
                return Ok(self.state());
            }
            if self.vm.instructions_executed.saturating_sub(starting_instructions) >= limit {
                self.status = Status::StepLimit;
                self.reason = Reason::StepLimit;
                return Ok(self.state());
            }
            if self.current.is_none() {
                self.activate_next()?;
                if self.status != Status::Running {
                    return Ok(self.state());
                }
                continue;
            }
            let Some(id) = self.current else { continue };
            if matches!(self.vm.thread(id)?.state, ThreadState::Yielded | ThreadState::Breakpoint) {
                self.vm.resume_thread(id)?;
            }
            if matches!(self.vm.thread(id)?.state, ThreadState::Done | ThreadState::Returned) {
                self.finish_thread(id);
                continue;
            }

            let thread = self.vm.thread(id)?;
            if step_start.is_none() {
                if let (Some(location), Some((frame, _))) = (self.thread_location(thread), frame_key(thread)) {
                    step_start = Some(StepStart {
                        frame,
                        depth: thread.call_depth,
                        file: location.file,
                        line: location.line,
                    });
                }
            }
            let resuming_breakpoint = if self.skip_current {
                self.host.skip_breakpoint = self.breakpoint;
                self.skip_current = false;
                self.breakpoint
            } else {
                None
            };
            let result = self.vm.step_thread(id, 1, &mut self.host);
            self.host.skip_breakpoint = None;
            if resuming_breakpoint.is_some() {
                self.breakpoint = None;
            }
            if let Err(error) = result {
                let error = DebugError::from(error);
                self.status = Status::Error;
                self.reason = Reason::Error;
                self.error = Some(error.clone());
                return Err(error);
            }
            if let Some(breakpoint) = self.host.breakpoint_hit.take() {
                self.pause.store(false, Ordering::SeqCst);
                self.status = Status::Paused;
                self.reason = Reason::Breakpoint;
                self.breakpoint = Some(breakpoint);
                self.skip_current = true;
                return Ok(self.state());
            }

            let thread = self.vm.thread(id)?;
            if matches!(thread.state, ThreadState::Done | ThreadState::Returned) {
                self.finish_thread(id);
                continue;
            }
            if thread.state == ThreadState::Error {
                let error = thread.error.clone().map(DebugError::from)
                    .unwrap_or_else(|| DebugError::new("THREAD_ERROR", "The script failed"));
                self.status = Status::Error;
                self.reason = Reason::Error;
                self.error = Some(error.clone());
                return Err(error);
            }
            if thread.state == ThreadState::Yielded {
                self.status = Status::Paused;
                self.reason = Reason::Yield;
                return Ok(self.state());
            }
            if let DriveMode::Step(step) = mode {
                if let Some(start) = &step_start {
                    let location = self.thread_location(thread);
                    if location.as_ref().is_some_and(|location| step_finished(step, start, thread, location)) {
                        self.status = Status::Paused;
                        self.reason = Reason::Step;
                        return Ok(self.state());
                    }
                }
            }
        }
    }

    fn activate_next(&mut self) -> Result<(), DebugError> {
        if self.in_event {
            if let Some(id) = self.event_queue.pop_front() {
                self.current = Some(id);
                self.skip_current = false;
                return Ok(());
            }
            self.finish_event();
            return Ok(());
        }
        if let Some(id) = self.queue.pop_front() {
            self.current = Some(id);
            self.skip_current = false;
            return Ok(());
        }
        if self.root_finished && !self.main_started {
            self.main_started = true;
            let mut visited = HashSet::new();
            if let Some((main, scope)) = find_export(&self.vm, self.vm.root_scope, "main", &mut visited, 0) {
                self.script_scope = Some(scope);
                let id = self.spawn_callable(main, &[])?;
                self.current = Some(id);
                self.skip_current = false;
                return Ok(());
            }
        }
        self.current = None;
        self.status = Status::Done;
        self.reason = Reason::Done;
        Ok(())
    }

    fn finish_thread(&mut self, id: ThreadId) {
        if id == self.root_thread {
            self.root_finished = true;
        }
        self.current = None;
        self.breakpoint = None;
        self.skip_current = false;
    }

    fn finish_event(&mut self) {
        self.in_event = false;
        self.event_queue.clear();
        if let Some(suspended) = self.suspended.take() {
            self.current = Some(suspended.thread);
            self.status = suspended.status;
            self.reason = suspended.reason;
            self.breakpoint = suspended.breakpoint;
            self.skip_current = suspended.skip_current;
        } else {
            self.current = None;
            self.status = Status::Done;
            self.reason = Reason::Done;
            self.breakpoint = None;
        }
    }

    fn spawn_callable(&mut self, callback: Value, args: &[Value]) -> Result<ThreadId, DebugError> {
        let Value::Object(id) = callback else {
            return Err(DebugError::new("NOT_CALLABLE", "The event handler is not a function"));
        };
        let object = self.vm.store.get(id)?;
        let (code, receiver) = match object {
            Object::Function(function) => {
                let receiver = if function.is_method { Some(Value::Nil) } else { None };
                (function.code.clone(), receiver)
            }
            Object::BoundMethod { receiver, function } => {
                let Object::Function(function) = self.vm.store.get(*function)? else {
                    return Err(DebugError::new("NOT_CALLABLE", "The bound method is not a function"));
                };
                (function.code.clone(), Some(receiver.clone()))
            }
            _ => return Err(DebugError::new("NOT_CALLABLE", "The event handler is not a function")),
        };
        let id = self.vm.threads.len();
        let mut thread = Thread::new(id);
        thread.state = ThreadState::Ready;
        thread.enter_code(&mut self.vm.store, code, receiver, args)?;
        self.vm.threads.push(thread);
        Ok(id)
    }

    fn thread_location(&self, thread: &Thread) -> Option<Location> {
        thread.code.as_ref().map(|code| {
            self.location_parts(code, thread.pc, thread.line, thread.source.as_deref())
        })
    }

    fn location_parts(&self, code: &Rc<Code>, pc: usize, line: u32, source: Option<&str>) -> Location {
        let mut file = source
            .map(str::to_string)
            .or_else(|| code.frame.source.clone())
            .unwrap_or_default();
        for instruction in code.frame.instructions.iter().take(pc.saturating_add(1)) {
            if let (Opcode::SourceFile, Operands::Symbol(name)) = (instruction.op, &instruction.operands) {
                file = name.clone();
            }
        }
        let line = code.frame.instructions.get(pc)
            .map(|instruction| instruction.line)
            .filter(|line| *line != 0)
            .unwrap_or(line);
        Location { function: self.function_name(code), file, line }
    }

    fn function_name(&self, code: &Rc<Code>) -> String {
        if let Some(name) = &code.name {
            return name.clone();
        }
        let is_root = code.module
            .and_then(|module| self.vm.module(module).ok())
            .is_some_and(|module| Rc::ptr_eq(&module.root, &code.frame));
        if is_root { "<module>".to_string() } else { "<anonymous>".to_string() }
    }

    fn call_stack(&self, thread: &Thread, inspector: &mut Inspector<'_>) -> Vec<StackFrame> {
        let mut frames = Vec::new();
        if let Some(code) = &thread.code {
            frames.push(self.stack_frame(code, thread.pc, thread.line, thread.source.as_deref(), &thread.stack, inspector));
        }
        for entry in thread.control.iter().rev() {
            if let ControlEntry::Frame(saved) = entry {
                if let Some(code) = &saved.code {
                    frames.push(self.stack_frame(code, saved.pc, saved.line, saved.source.as_deref(), &saved.stack, inspector));
                }
            }
        }
        frames.reverse();
        frames
    }

    fn stack_frame(
        &self,
        code: &Rc<Code>,
        pc: usize,
        line: u32,
        source: Option<&str>,
        stack: &gtts_vm::ValueStack,
        inspector: &mut Inspector<'_>,
    ) -> StackFrame {
        let location = self.location_parts(code, pc, line, source);
        let (locals, truncated) = self.locals(code, stack, inspector);
        StackFrame {
            function: location.function,
            file: location.file,
            line: location.line,
            locals,
            truncated,
        }
    }

    fn locals(
        &self,
        code: &Rc<Code>,
        stack: &gtts_vm::ValueStack,
        inspector: &mut Inspector<'_>,
    ) -> (Vec<NamedValue>, bool) {
        let mut indices = BTreeMap::new();
        let mut truncated = false;
        for parameter in code.frame.params.iter().chain(code.frame.captured.iter()) {
            let (name, name_truncated) = text_prefix(&parameter.name);
            truncated |= name_truncated;
            if !indices.contains_key(&name) {
                if indices.len() >= MAX_VARIABLES {
                    truncated = true;
                } else {
                    indices.insert(name, parameter.index);
                }
            }
        }
        for instruction in &code.frame.instructions {
            if let Operands::SymsIdx { syms, idx } = &instruction.operands {
                if syms.len() == 1 {
                    let (name, name_truncated) = text_prefix(&syms[0]);
                    truncated |= name_truncated;
                    if !indices.contains_key(&name) {
                        if indices.len() >= MAX_VARIABLES {
                            truncated = true;
                        } else {
                            indices.insert(name, *idx);
                        }
                    }
                }
            }
        }
        let mut values = Vec::with_capacity(indices.len());
        for (name, index) in indices {
            if let Some(slot) = stack.var_slot_index(index) {
                values.push(NamedValue {
                    name,
                    value: inspector.value(&stack.slots[slot], 0),
                });
            }
        }
        (values, truncated)
    }

    fn module_variables(&self, inspector: &mut Inspector<'_>) -> (Vec<NamedValue>, bool) {
        let mut values = Vec::new();
        let mut truncated = false;
        let scope_id = self.script_scope.or_else(|| {
            self.current.and_then(|id| self.vm.thread(id).ok()?.scope)
        }).unwrap_or(self.vm.root_scope);
        if let Ok(Object::Scope(scope)) = self.vm.store.get(scope_id) {
            truncated = scope.members.len() > MAX_VARIABLES;
            for (name, value) in scope.members.iter().take(MAX_VARIABLES) {
                let (name, name_truncated) = text_prefix(name);
                truncated |= name_truncated;
                values.push(NamedValue { name, value: inspector.value(value, 0) });
            }
        }
        (values, truncated)
    }
}

fn native_namespaces(frame: &Rc<FrameDef>, names: &mut BTreeSet<String>) {
    for instruction in &frame.instructions {
        let symbols: &[String] = match &instruction.operands {
            Operands::SymsIdx { syms, .. } | Operands::SymList(syms) => syms,
            Operands::Import { mods, .. } => mods,
            _ => &[],
        };
        for symbol in symbols {
            if symbol.starts_with("gtts:") {
                names.insert(symbol.split("::").next().unwrap_or(symbol).to_string());
            }
        }
        if let Some(child) = &instruction.child {
            native_namespaces(child, names);
        }
    }
}

fn find_export(
    vm: &Vm,
    scope_id: ObjId,
    name: &str,
    visited: &mut HashSet<ObjId>,
    depth: usize,
) -> Option<(Value, ObjId)> {
    if depth >= 16 || !visited.insert(scope_id) {
        return None;
    }
    let Object::Scope(scope) = vm.store.get(scope_id).ok()? else {
        return None;
    };
    for (member, value) in &scope.members {
        if member == name {
            if let Value::Object(id) = value {
                if matches!(vm.store.get(*id), Ok(Object::Function(_) | Object::BoundMethod { .. })) {
                    return Some((value.clone(), scope_id));
                }
            }
        }
    }
    for (_, value) in &scope.members {
        let Value::Object(id) = value else { continue };
        if matches!(vm.store.get(*id), Ok(Object::Scope(_))) {
            if let Some(found) = find_export(vm, *id, name, visited, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

pub(crate) fn read_module_file(path: &Path) -> Result<Vec<u8>, DebugError> {
    let before = fs::symlink_metadata(path).map_err(|error| {
        DebugError::new("OPEN_MODULE", format!("Cannot inspect {}: {error}", path.display()))
    })?;
    if !before.file_type().is_file() {
        return Err(DebugError::new(
            "OPEN_MODULE",
            format!("{} is not a regular file", path.display()),
        ));
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NONBLOCK);
    let file = options.open(path).map_err(|error| {
        DebugError::new("OPEN_MODULE", format!("Cannot open {}: {error}", path.display()))
    })?;
    let metadata = file.metadata().map_err(|error| {
        DebugError::new("OPEN_MODULE", format!("Cannot inspect {}: {error}", path.display()))
    })?;
    if !metadata.file_type().is_file() {
        return Err(DebugError::new(
            "OPEN_MODULE",
            format!("{} is not a regular file", path.display()),
        ));
    }
    #[cfg(unix)]
    if metadata.dev() != before.dev() || metadata.ino() != before.ino() {
        return Err(DebugError::new(
            "OPEN_MODULE",
            format!("{} changed while it was being opened", path.display()),
        ));
    }
    let size = metadata.len();
    if size > MAX_MODULE_BYTES {
        return Err(DebugError::new("MODULE_TOO_LARGE", "A built module must be at most 64 MiB"));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(MAX_MODULE_BYTES + 1).read_to_end(&mut bytes).map_err(|error| {
        DebugError::new("OPEN_MODULE", format!("Cannot read {}: {error}", path.display()))
    })?;
    if bytes.len() as u64 > MAX_MODULE_BYTES {
        return Err(DebugError::new("MODULE_TOO_LARGE", "A built module must be at most 64 MiB"));
    }
    Ok(bytes)
}

fn breakpoint_info(
    id: u32,
    file: &str,
    line: u32,
    requested_line: u32,
    module_file: &str,
    module_line: u32,
) -> BreakpointInfo {
    let mapped = file != module_file || line != module_line;
    let (file, file_truncated) = text_prefix(file);
    let (module_file, module_truncated) = text_prefix(module_file);
    let truncated = file_truncated || module_truncated;
    let moved = line != requested_line;
    let message = if moved {
        format!("Breakpoint moved from {file}:{requested_line} to {file}:{line} (module {module_file}:{module_line}) because the requested line has no code.")
    } else if mapped {
        format!("Breakpoint at {file}:{line} (module {module_file}:{module_line}).")
    } else if truncated {
        format!("Breakpoint at {file}:{line}; the file name was truncated.")
    } else {
        format!("Breakpoint at {file}:{line}.")
    };
    BreakpointInfo {
        id,
        file,
        line,
        module_file,
        module_line,
        requested_line,
        moved,
        truncated,
        message,
    }
}

fn frame_key(thread: &Thread) -> Option<(usize, usize)> {
    thread.code.as_ref().map(|code| (Rc::as_ptr(&code.frame) as usize, thread.pc))
}

fn source_lines(frame: &Rc<FrameDef>, source: &str, lines: &mut BTreeSet<u32>, found: &mut bool) {
    let mut file = frame.source.as_deref();
    for instruction in &frame.instructions {
        if let (Opcode::SourceFile, Operands::Symbol(name)) = (instruction.op, &instruction.operands) {
            file = Some(name);
            if name == source {
                *found = true;
            }
            continue;
        }
        if file == Some(source) {
            *found = true;
            if instruction.line != 0 {
                lines.insert(instruction.line);
            }
        }
        if let Some(child) = &instruction.child {
            source_lines(child, source, lines, found);
        }
    }
}

fn step_finished(mode: StepMode, start: &StepStart, thread: &Thread, location: &Location) -> bool {
    let Some((frame, _)) = frame_key(thread) else { return true };
    let line_changed = location.file != start.file || location.line != start.line;
    match mode {
        StepMode::Into => frame != start.frame || thread.call_depth != start.depth || line_changed,
        StepMode::Over => {
            thread.call_depth < start.depth
                || (thread.call_depth == start.depth && (frame != start.frame || line_changed))
        }
        StepMode::Out => thread.call_depth < start.depth,
    }
}
