use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use gtts_vm::{Host, NativeId, Object, Value, Vm, VmError, VmResult};
use serde::{Deserialize, Serialize};

use crate::session::DebugEvent;
use crate::value::Inspector;

const MAX_OUTPUT: usize = 1024;
const MAX_SUBSCRIPTIONS: usize = 1024;
const MAX_SAVE_VALUES: usize = 1024;
const MAX_TEXT_CHARS: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UiCall {
    pub name: String,
    pub args: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct Subscription {
    pub(crate) id: i32,
    pub(crate) event: String,
    pub(crate) callback: Value,
    pub(crate) once: bool,
}

pub(crate) struct DebugHost {
    native_ids: HashMap<String, NativeId>,
    next_native: NativeId,
    pub(crate) logs: VecDeque<String>,
    pub(crate) ui_calls: VecDeque<UiCall>,
    pub(crate) output_truncated: bool,
    pub(crate) events: VecDeque<DebugEvent>,
    saved: BTreeMap<String, Value>,
    random_state: u64,
    time_ms: i64,
    subscriptions: Vec<Subscription>,
    next_subscription: i32,
    pub(crate) skip_breakpoint: Option<u32>,
    pub(crate) breakpoint_hit: Option<u32>,
    pause: Arc<AtomicBool>,
}

impl DebugHost {
    pub(crate) fn new(pause: Arc<AtomicBool>) -> Self {
        Self {
            native_ids: HashMap::new(),
            next_native: 1,
            logs: VecDeque::new(),
            ui_calls: VecDeque::new(),
            output_truncated: false,
            events: VecDeque::new(),
            saved: BTreeMap::new(),
            random_state: 1,
            time_ms: 0,
            subscriptions: Vec::new(),
            next_subscription: 1,
            skip_breakpoint: None,
            breakpoint_hit: None,
            pause,
        }
    }

    pub(crate) fn event_subscribers(&mut self, event: &str) -> Vec<Subscription> {
        let snapshot: Vec<Subscription> = self
            .subscriptions
            .iter()
            .filter(|subscription| subscription.event == event)
            .cloned()
            .collect();
        self.subscriptions.retain(|subscription| {
            !(subscription.event == event
                && subscription.once
                && snapshot.iter().any(|taken| taken.id == subscription.id))
        });
        snapshot
    }

    fn log(&mut self, text: String) {
        if self.logs.len() >= MAX_OUTPUT {
            self.output_truncated = true;
            return;
        }
        self.logs.push_back(text.clone());
        if self.events.len() >= MAX_OUTPUT {
            self.output_truncated = true;
        } else {
            self.events.push_back(DebugEvent::Log { text });
        }
    }

    fn result(vm: &mut Vm, ok: bool, value: Value, code: &str, message: &str) -> VmResult<Value> {
        let mut fields = vec![("ok".to_string(), Value::Bool(ok))];
        if ok {
            fields.push(("value".to_string(), value));
        } else {
            fields.push(("code".to_string(), Value::String(code.to_string())));
            fields.push(("message".to_string(), Value::String(message.to_string())));
        }
        Ok(Value::Object(vm.store.new_instance(None, None, fields)?))
    }

    fn ok(vm: &mut Vm, value: Value) -> VmResult<Value> {
        Self::result(vm, true, value, "", "")
    }

    fn error(vm: &mut Vm, code: &str, message: &str) -> VmResult<Value> {
        Self::result(vm, false, Value::Nil, code, message)
    }

    fn save_key(args: &[Value]) -> Result<String, VmError> {
        match args.first() {
            Some(Value::String(key)) | Some(Value::Symbol(key))
                if !key.is_empty() && key.len() <= 256 => Ok(key.clone()),
            _ => Err(VmError::runtime("BAD_SAVE_KEY", "A saved-data key must be a non-empty string of at most 256 bytes")),
        }
    }

    fn callable(vm: &Vm, value: &Value) -> bool {
        match value {
            Value::Object(id) => matches!(
                vm.store.get(*id),
                Ok(Object::Function(_) | Object::BoundMethod { .. })
            ),
            _ => false,
        }
    }
}

fn argument_text(vm: &Vm, value: &Value, limit: usize) -> String {
    let text = match value {
        Value::Object(_) => {
            let snapshot = Inspector::new(vm).value(value, 0);
            serde_json::to_string(&snapshot).unwrap_or_else(|_| "\"unprintable\"".to_string())
        }
        _ => value.scalar_text(),
    };
    text.chars().take(limit).collect()
}

impl Host for DebugHost {
    fn resolve_native(&mut self, name: &str) -> Option<NativeId> {
        if !name.starts_with("gtts:") {
            return None;
        }
        if let Some(id) = self.native_ids.get(name) {
            return Some(*id);
        }
        let id = self.next_native;
        self.next_native = self.next_native.saturating_add(1);
        self.native_ids.insert(name.to_string(), id);
        Some(id)
    }

    fn invoke_native(
        &mut self,
        _id: NativeId,
        name: &str,
        args: &mut [Value],
        vm: &mut Vm,
    ) -> VmResult<Value> {
        match name {
            "gtts:devtools::log" => {
                let text = args.first().map(|value| argument_text(vm, value, MAX_TEXT_CHARS)).unwrap_or_default();
                self.log(text);
                Ok(Value::Nil)
            }
            "gtts:time::milliseconds" => {
                let now = self.time_ms;
                self.time_ms = self.time_ms.saturating_add(16);
                Ok(Value::Long(now))
            }
            "gtts:time::randomSeed" => {
                self.random_state = args.first().map(Value::as_ulong).unwrap_or(0);
                Ok(Value::Nil)
            }
            "gtts:time::random" => {
                let min = args.first().map(Value::as_long).unwrap_or(0);
                let max = args.get(1).map(Value::as_long).unwrap_or(min);
                if max < min {
                    return Err(VmError::runtime("BAD_RANDOM_RANGE", "random's second argument must not be smaller than its first"));
                }
                self.random_state = self
                    .random_state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_880_800_963);
                let span = max as i128 - min as i128 + 1;
                let offset = self.random_state as i128 % span;
                Ok(Value::Long((min as i128 + offset) as i64))
            }
            "gtts:time::clock" => {
                let fields = vec![
                    ("year".to_string(), Value::Int(1970)),
                    ("month".to_string(), Value::Int(1)),
                    ("day".to_string(), Value::Int(1)),
                    ("hour".to_string(), Value::Int(0)),
                    ("minute".to_string(), Value::Int(0)),
                    ("second".to_string(), Value::Int(0)),
                    ("millisecond".to_string(), Value::Long(self.time_ms)),
                ];
                let value = Value::Object(vm.store.new_instance(None, None, fields)?);
                Self::ok(vm, value)
            }
            "gtts:save::set" | "gtts:save::setInt" | "gtts:save::setObject" => {
                let key = Self::save_key(args)?;
                let value = args.get(1).cloned().ok_or_else(|| {
                    VmError::runtime("BAD_SAVE_VALUE", "Saving data needs a key and a value")
                })?;
                if !self.saved.contains_key(&key) && self.saved.len() >= MAX_SAVE_VALUES {
                    return Self::error(vm, "save_full", "The debug saved data is full");
                }
                self.saved.insert(key, value);
                Self::ok(vm, Value::Nil)
            }
            "gtts:save::get" | "gtts:save::getInt" | "gtts:save::getObject" => {
                let key = Self::save_key(args)?;
                match self.saved.get(&key).cloned() {
                    Some(value) => Self::ok(vm, value),
                    None => Self::error(vm, "not_found", &format!("No saved value named {key}")),
                }
            }
            "gtts:save::remove" => {
                let key = Self::save_key(args)?;
                if self.saved.remove(&key).is_some() {
                    Self::ok(vm, Value::Nil)
                } else {
                    Self::error(vm, "not_found", &format!("No saved value named {key}"))
                }
            }
            "gtts:save::keys" => {
                let keys = self.saved.keys().map(|key| Value::String(key.clone())).collect();
                let value = Value::Object(vm.store.new_array(keys)?);
                Self::ok(vm, value)
            }
            "gtts:events::on" | "gtts:events::once" => {
                let event = match args.first() {
                    Some(Value::String(event)) | Some(Value::Symbol(event))
                        if !event.is_empty() && event.len() <= 64 => event.clone(),
                    _ => return Self::error(vm, "invalid_event", "An event name must be a non-empty string of at most 64 bytes"),
                };
                let callback = args.get(1).cloned().unwrap_or(Value::Nil);
                if !Self::callable(vm, &callback) {
                    return Self::error(vm, "invalid_handler", "The event handler must be a function");
                }
                if self.subscriptions.len() >= MAX_SUBSCRIPTIONS {
                    return Self::error(vm, "too_many_handlers", "The debugger has too many event handlers");
                }
                if self.next_subscription <= 0 {
                    return Self::error(vm, "too_many_handlers", "No event handler ids remain");
                }
                let subscription = self.next_subscription;
                self.next_subscription = self.next_subscription.wrapping_add(1);
                self.subscriptions.push(Subscription {
                    id: subscription,
                    event,
                    callback,
                    once: name == "gtts:events::once",
                });
                Self::ok(vm, Value::Int(subscription))
            }
            "gtts:events::off" => {
                let subscription = args.first().map(Value::as_int).unwrap_or(0);
                let before = self.subscriptions.len();
                self.subscriptions.retain(|entry| entry.id != subscription);
                if self.subscriptions.len() == before {
                    Self::error(vm, "invalid_subscription", &format!("Unknown event handler {subscription}"))
                } else {
                    Self::ok(vm, Value::Nil)
                }
            }
            _ if name.starts_with("gtts:ui::") => {
                let call = UiCall {
                    name: name.to_string(),
                    args: args
                        .iter()
                        .take(8)
                        .map(|value| argument_text(vm, value, 1024))
                        .collect(),
                };
                if self.ui_calls.len() >= MAX_OUTPUT {
                    self.output_truncated = true;
                } else {
                    self.ui_calls.push_back(call);
                }
                match name {
                    "gtts:ui::notify" => Ok(Value::Nil),
                    "gtts:ui::language" => Ok(Value::String("en".to_string())),
                    "gtts:ui::text" => Ok(args.first().cloned().unwrap_or(Value::Nil)),
                    "gtts:ui::menuTiles" => {
                        let value = Value::Object(vm.store.new_array(Vec::new())?);
                        Self::ok(vm, value)
                    }
                    _ => Self::ok(vm, Value::Nil),
                }
            }
            _ => Err(VmError::runtime(
                "NO_DEBUG_ANSWER",
                format!("No debug answer is available for {name}. The debugger provides time, seeded random, saved data in memory, UI recording and events."),
            )),
        }
    }

    fn on_breakpoint(&mut self, id: u32, _thread: &gtts_vm::Thread, _vm: &mut Vm) -> bool {
        if self.skip_breakpoint == Some(id) {
            self.skip_breakpoint = None;
            return false;
        }
        self.breakpoint_hit = Some(id);
        self.pause.store(true, Ordering::SeqCst);
        true
    }
}
