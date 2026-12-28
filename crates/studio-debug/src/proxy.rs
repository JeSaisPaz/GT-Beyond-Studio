use std::collections::VecDeque;
use std::path::Path;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, RecvTimeoutError, Sender},
};
use std::thread;
use std::time::Duration;

use serde_json::Value as JsonValue;

use crate::session::DebugSession;
use crate::{
    BreakpointInfo, DebugError, DebugEvent, FireOutcome, SourceMap, StackFrame, StateSnapshot,
    StepMode, ValueRef, ValuesSnapshot,
};

const DEFAULT_CALL_TIME: Duration = Duration::from_secs(5);
const MAX_EVENTS: usize = 1024;
type EventQueue = Arc<Mutex<VecDeque<DebugEvent>>>;

type ReplySender = Sender<Result<Reply, DebugError>>;

enum Reply {
    Unit,
    State(StateSnapshot),
    Breakpoint(BreakpointInfo),
    Breakpoints(Vec<BreakpointInfo>),
    Cleared(bool),
    Stack(Vec<StackFrame>),
    Values(ValuesSnapshot),
    Fire(FireOutcome),
}

enum Command {
    Load {
        bytes: Vec<u8>,
        source_map: Option<SourceMap>,
        reply: ReplySender,
    },
    SetBreakpoint {
        file: String,
        line: u32,
        reply: ReplySender,
    },
    ClearBreakpoint {
        id: u32,
        reply: ReplySender,
    },
    Breakpoints {
        reply: ReplySender,
    },
    Run {
        limit: u64,
        time_limit: Duration,
        reply: ReplySender,
    },
    Step {
        mode: StepMode,
        limit: u64,
        time_limit: Duration,
        reply: ReplySender,
    },
    State {
        reply: ReplySender,
    },
    Stack {
        reply: ReplySender,
    },
    Values {
        target: ValueRef,
        depth: usize,
        reply: ReplySender,
    },
    Fire {
        event: String,
        fields: JsonValue,
        limit: u64,
        time_limit: Duration,
        reply: ReplySender,
    },
}

/// A Send debugger session. The !Send VM stays on its confined worker thread.
pub struct Session {
    commands: Sender<Command>,
    events: EventQueue,
    pause: Arc<AtomicBool>,
}

impl Session {
    /// Load a built module. `None` uses the source mapping stored in the ADC.
    pub fn load(
        built_module: impl Into<Vec<u8>>,
        source_map: Option<SourceMap>,
    ) -> Result<Self, DebugError> {
        Self::load_bounded(built_module, source_map, DEFAULT_CALL_TIME)
    }

    pub fn load_bounded(
        built_module: impl Into<Vec<u8>>,
        source_map: Option<SourceMap>,
        time_limit: Duration,
    ) -> Result<Self, DebugError> {
        let (reply, response) = mpsc::channel();
        Self::start(
            Command::Load { bytes: built_module.into(), source_map, reply },
            response,
            time_limit,
        )
    }

    pub fn open(
        path: impl AsRef<Path>,
        source_map: Option<SourceMap>,
        time_limit: Duration,
    ) -> Result<Self, DebugError> {
        let bytes = crate::session::read_module_file(path.as_ref())?;
        Self::load_bounded(bytes, source_map, time_limit)
    }

    fn start(
        command: Command,
        response: Receiver<Result<Reply, DebugError>>,
        time_limit: Duration,
    ) -> Result<Self, DebugError> {
        let (commands, work) = mpsc::channel();
        let events = EventQueue::default();
        let event_sender = events.clone();
        let pause = Arc::new(AtomicBool::new(false));
        let worker_pause = pause.clone();
        let worker = thread::Builder::new()
            .name("studio-debug".to_string())
            .spawn(move || worker(work, event_sender, worker_pause))
            .map_err(|error| DebugError::new("WORKER_START", format!("Cannot start the debugger: {error}")))?;
        let session = Self { commands: commands.clone(), events, pause };
        let result = session
            .commands
            .send(command)
            .map_err(|_| closed())
            .and_then(|_| session.wait(response, time_limit));
        if let Err(error) = result {
            drop(session);
            drop(commands);
            let _ = worker.join();
            return Err(error);
        }
        Ok(session)
    }

    pub fn set_breakpoint(
        &self,
        file: &str,
        line: u32,
        time_limit: Duration,
    ) -> Result<BreakpointInfo, DebugError> {
        match self.call(time_limit, |reply| Command::SetBreakpoint {
            file: file.to_string(),
            line,
            reply,
        })? {
            Reply::Breakpoint(breakpoint) => Ok(breakpoint),
            _ => Err(bad_reply()),
        }
    }

    pub fn clear_breakpoint(&self, id: u32, time_limit: Duration) -> Result<bool, DebugError> {
        match self.call(time_limit, |reply| Command::ClearBreakpoint { id, reply })? {
            Reply::Cleared(cleared) => Ok(cleared),
            _ => Err(bad_reply()),
        }
    }

    pub fn breakpoints(&self, time_limit: Duration) -> Result<Vec<BreakpointInfo>, DebugError> {
        match self.call(time_limit, |reply| Command::Breakpoints { reply })? {
            Reply::Breakpoints(breakpoints) => Ok(breakpoints),
            _ => Err(bad_reply()),
        }
    }

    pub fn run(&self, step_limit: u64, time_limit: Duration) -> Result<StateSnapshot, DebugError> {
        match self.call(time_limit, |reply| Command::Run { limit: step_limit, time_limit, reply })? {
            Reply::State(state) => Ok(state),
            _ => Err(bad_reply()),
        }
    }

    /// Ask the worker to pause before its next instruction; this does not wait.
    pub fn pause(&self) {
        self.pause.store(true, Ordering::SeqCst);
    }

    pub fn step_over(&self, step_limit: u64, time_limit: Duration) -> Result<StateSnapshot, DebugError> {
        self.step(StepMode::Over, step_limit, time_limit)
    }

    pub fn step_in(&self, step_limit: u64, time_limit: Duration) -> Result<StateSnapshot, DebugError> {
        self.step(StepMode::Into, step_limit, time_limit)
    }

    pub fn step_out(&self, step_limit: u64, time_limit: Duration) -> Result<StateSnapshot, DebugError> {
        self.step(StepMode::Out, step_limit, time_limit)
    }

    fn step(
        &self,
        mode: StepMode,
        step_limit: u64,
        time_limit: Duration,
    ) -> Result<StateSnapshot, DebugError> {
        match self.call(time_limit, |reply| Command::Step { mode, limit: step_limit, time_limit, reply })? {
            Reply::State(state) => Ok(state),
            _ => Err(bad_reply()),
        }
    }

    pub fn state(&self, time_limit: Duration) -> Result<StateSnapshot, DebugError> {
        match self.call(time_limit, |reply| Command::State { reply })? {
            Reply::State(state) => Ok(state),
            _ => Err(bad_reply()),
        }
    }

    pub fn stack(&self, time_limit: Duration) -> Result<Vec<StackFrame>, DebugError> {
        match self.call(time_limit, |reply| Command::Stack { reply })? {
            Reply::Stack(stack) => Ok(stack),
            _ => Err(bad_reply()),
        }
    }

    pub fn values(
        &self,
        target: ValueRef,
        depth: usize,
        time_limit: Duration,
    ) -> Result<ValuesSnapshot, DebugError> {
        match self.call(time_limit, |reply| Command::Values { target, depth, reply })? {
            Reply::Values(values) => Ok(values),
            _ => Err(bad_reply()),
        }
    }

    pub fn fire(
        &self,
        event: &str,
        fields: JsonValue,
        step_limit: u64,
        time_limit: Duration,
    ) -> Result<FireOutcome, DebugError> {
        match self.call(time_limit, |reply| Command::Fire {
            event: event.to_string(),
            fields,
            limit: step_limit,
            time_limit,
            reply,
        })? {
            Reply::Fire(outcome) => Ok(outcome),
            _ => Err(bad_reply()),
        }
    }

    /// Drain pending stopped, log, finished and error notifications.
    pub fn events(&self) -> Vec<DebugEvent> {
        match self.events.lock() {
            Ok(mut events) => std::mem::take(&mut *events).into_iter().collect(),
            Err(_) => Vec::new(),
        }
    }

    fn call(
        &self,
        time_limit: Duration,
        command: impl FnOnce(ReplySender) -> Command,
    ) -> Result<Reply, DebugError> {
        let (reply, response) = mpsc::channel();
        self.commands.send(command(reply)).map_err(|_| closed())?;
        self.wait(response, time_limit)
    }

    fn wait(
        &self,
        response: Receiver<Result<Reply, DebugError>>,
        time_limit: Duration,
    ) -> Result<Reply, DebugError> {
        match response.recv_timeout(time_limit) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => {
                self.pause.store(true, Ordering::SeqCst);
                Err(DebugError::new("TIME_LIMIT", "The debugger did not answer within the time limit"))
            }
            Err(RecvTimeoutError::Disconnected) => Err(closed()),
        }
    }
}

fn worker(work: Receiver<Command>, event_sender: EventQueue, pause: Arc<AtomicBool>) {
    let mut session: Option<DebugSession> = None;
    while let Ok(command) = work.recv() {
        let (reply_to, result) = match command {
            Command::Load { bytes, source_map, reply } => {
                let result = DebugSession::load_with_source_map(&bytes, source_map, pause.clone()).map(|loaded| {
                    session = Some(loaded);
                    Reply::Unit
                });
                (Some(reply), result)
            }
            Command::SetBreakpoint { file, line, reply } => {
                let result = with_session(&mut session, |session| {
                    session.set_breakpoint(&file, line).map(Reply::Breakpoint)
                });
                (Some(reply), result)
            }
            Command::ClearBreakpoint { id, reply } => {
                let result = with_session(&mut session, |session| {
                    Ok(Reply::Cleared(session.clear_breakpoint(id)))
                });
                (Some(reply), result)
            }
            Command::Breakpoints { reply } => {
                let result = with_session(&mut session, |session| Ok(Reply::Breakpoints(session.breakpoints())));
                (Some(reply), result)
            }
            Command::Run { limit, time_limit, reply } => {
                let result = with_session(&mut session, |session| {
                    session.run_bounded(limit, time_limit).map(Reply::State)
                });
                (Some(reply), result)
            }
            Command::Step { mode, limit, time_limit, reply } => {
                let result = with_session(&mut session, |session| {
                    session.step_bounded(mode, limit, time_limit).map(Reply::State)
                });
                (Some(reply), result)
            }
            Command::State { reply } => {
                let result = with_session(&mut session, |session| Ok(Reply::State(session.state())));
                (Some(reply), result)
            }
            Command::Stack { reply } => {
                let result = with_session(&mut session, |session| Ok(Reply::Stack(session.state().call_stack)));
                (Some(reply), result)
            }
            Command::Values { target, depth, reply } => {
                let result = with_session(&mut session, |session| session.values(target, depth).map(Reply::Values));
                (Some(reply), result)
            }
            Command::Fire { event, fields, limit, time_limit, reply } => {
                let result = with_session(&mut session, |session| {
                    session.fire_event(&event, fields, limit, time_limit).map(Reply::Fire)
                });
                (Some(reply), result)
            }
        };

        let mut error_emitted = false;
        if let Some(session) = &mut session {
            for event in session.events() {
                error_emitted |= matches!(event, DebugEvent::Error { .. });
                emit(&event_sender, event);
            }
        }
        if let Err(error) = &result {
            if !error_emitted {
                emit(&event_sender, DebugEvent::Error { error: error.clone() });
            }
        }
        if let Some(reply) = reply_to {
            let _ = reply.send(result);
        }
    }
}

fn emit(events: &EventQueue, event: DebugEvent) {
    if let Ok(mut events) = events.lock() {
        if events.len() >= MAX_EVENTS {
            events.pop_front();
        }
        events.push_back(event);
    }
}

fn with_session(
    session: &mut Option<DebugSession>,
    call: impl FnOnce(&mut DebugSession) -> Result<Reply, DebugError>,
) -> Result<Reply, DebugError> {
    match session {
        Some(session) => call(session),
        None => Err(DebugError::new("NO_SESSION", "Open a built module first")),
    }
}

fn closed() -> DebugError {
    DebugError::new("SESSION_CLOSED", "The debugger worker has stopped")
}

fn bad_reply() -> DebugError {
    DebugError::new("BAD_REPLY", "The debugger worker returned the wrong answer")
}
