use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value as JsonValue};
use studio_debug::{
    DebugEvent, JsonLines, NamedValue, Reason, Session, SourceFileMap, SourceMap, Status, ValueRef,
    ValueSnapshot,
};

const MAIN: &[u8] = include_bytes!("fixtures/main.adc");
const ENDLESS: &[u8] = include_bytes!("fixtures/endless.adc");
const EVENTS: &[u8] = include_bytes!("fixtures/events.adc");
const UNKNOWN: &[u8] = include_bytes!("fixtures/unknown.adc");
const SOURCE: &str = include_str!("fixtures/main.ts");
const TIME: Duration = Duration::from_secs(5);
const STEPS: u64 = 1_000_000;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn temporary_path(name: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("studio-debug-{name}-{}-{nonce}", std::process::id()))
}

fn line(needle: &str) -> u32 {
    SOURCE
        .lines()
        .position(|line| line.contains(needle))
        .map(|index| index as u32 + 1)
        .unwrap_or_else(|| panic!("fixture line not found: {needle}"))
}

fn named<'a>(values: &'a [NamedValue], name: &str) -> &'a ValueSnapshot {
    &values
        .iter()
        .find(|variable| variable.name == name)
        .unwrap_or_else(|| panic!("variable not found: {name}; have {values:?}"))
        .value
}

fn scalar_int(value: &ValueSnapshot) -> Option<i64> {
    match value {
        ValueSnapshot::Scalar { kind, value, .. } if kind == "int" || kind == "long" => value.as_i64(),
        _ => None,
    }
}

fn json_command(lines: &mut JsonLines, command: JsonValue) -> JsonValue {
    let output = lines.handle_line(&command.to_string());
    serde_json::from_str(output.trim()).expect("one JSON response")
}

#[test]
fn breakpoint_moves_to_code_and_steps_into_over_and_out() {
    let session = Session::load(MAIN, None).unwrap();
    let call_line = line("total = total + twice(i)");
    let breakpoint = session.set_breakpoint("main.ts", call_line - 1, TIME).unwrap();
    assert_eq!(breakpoint.line, call_line);
    assert!(breakpoint.moved);
    assert!(breakpoint.message.contains("moved"));

    let state = session.run(STEPS, TIME).unwrap();
    assert_eq!(state.status, Status::Paused);
    assert_eq!(state.reason, Reason::Breakpoint);
    assert_eq!(state.location.unwrap().line, call_line);

    let state = session.step_in(STEPS, TIME).unwrap();
    assert_eq!(state.call_stack.last().unwrap().function, "twice");
    assert!(state.call_stack.len() >= 2);

    let state = session.step_out(STEPS, TIME).unwrap();
    assert_eq!(state.call_stack.last().unwrap().function, "main");

    let state = session.step_over(STEPS, TIME).unwrap();
    assert_ne!(state.location.unwrap().line, call_line);

    let mut next_iteration = false;
    for _ in 0..32 {
        let state = session.step_over(STEPS, TIME).unwrap();
        if state.status == Status::Done {
            break;
        }
        if state.location.as_ref().map(|at| at.line) == Some(call_line) {
            let locals = &state.call_stack.last().unwrap().locals;
            assert_eq!(scalar_int(named(locals, "i")), Some(1));
            next_iteration = true;
            break;
        }
    }
    assert!(next_iteration, "stepping did not come around the loop again");
}

#[test]
fn a_supplied_source_map_is_used() {
    let module_line = line("total = total + twice(i)");
    let mut source_map = SourceMap::default();
    source_map.files.insert(
        "renamed.ts".to_string(),
        SourceFileMap {
            module_file: "main.ts".to_string(),
            lines: BTreeMap::from([(900, module_line)]),
        },
    );
    let session = Session::load(MAIN, Some(source_map)).unwrap();
    let breakpoint = session.set_breakpoint("renamed.ts", 899, TIME).unwrap();
    assert_eq!(breakpoint.file, "renamed.ts");
    assert_eq!(breakpoint.line, 900);
    assert_eq!(breakpoint.module_file, "main.ts");
    assert_eq!(breakpoint.module_line, module_line);
    assert!(breakpoint.moved);
    let state = session.run(STEPS, TIME).unwrap();
    assert_eq!(state.reason, Reason::Breakpoint);
    let location = state.location.unwrap();
    assert_eq!(location.file, "main.ts");
    assert_eq!(location.line, module_line);
}

#[test]
fn stepping_over_the_last_statement_finishes() {
    let session = Session::load(MAIN, None).unwrap();
    session.set_breakpoint("main.ts", line("on(\"race_finish\""), TIME).unwrap();
    assert_eq!(session.run(STEPS, TIME).unwrap().status, Status::Paused);
    for _ in 0..64 {
        let state = session.step_over(STEPS, TIME).unwrap();
        if state.status == Status::Done {
            assert!(session.events().iter().any(|event| matches!(event, DebugEvent::Finished { .. })));
            return;
        }
    }
    panic!("stepping over the last statement did not finish");
}

#[test]
fn inspection_shows_an_object_and_its_cycle() {
    let session = Session::load(MAIN, None).unwrap();
    session.set_breakpoint("main.ts", line("randomSeed(7);"), TIME).unwrap();
    let state = session.run(STEPS, TIME).unwrap();
    let locals = &state.call_stack.last().unwrap().locals;
    let ValueSnapshot::Object { id, fields, .. } = named(locals, "object") else {
        panic!("object local was not an object: {:?}", named(locals, "object"));
    };
    assert!(matches!(named(fields, "name"), ValueSnapshot::Scalar { kind, .. } if kind == "string"));
    assert!(matches!(named(fields, "self"), ValueSnapshot::Cycle { id: cycle } if cycle == id));
    assert_eq!(scalar_int(named(&state.module_variables, "lastFinish")), Some(-1));
}

#[test]
fn host_answers_and_user_events_run_without_the_game() {
    let session = Session::load(MAIN, None).unwrap();
    let state = session.run(STEPS, TIME).unwrap();
    assert_eq!(state.status, Status::Done);
    let seed = 7u64;
    let random = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_880_800_963);
    let dice = 1 + random % 6;
    let expected = format!("total 6 dice {dice} time 0 object car");
    assert!(state.logs.iter().any(|entry| entry == &expected), "{:?}", state.logs);
    assert_eq!(state.ui_calls[0].name, "gtts:ui::notify");
    assert_eq!(state.ui_calls[0].args, ["saved 1"]);

    let fired = session.fire("menu_open", json!({"menuId": "GTTopRoot"}), STEPS, TIME).unwrap();
    assert_eq!(fired.handlers, 1);
    assert_eq!(fired.state.status, Status::Done);
    assert!(fired.state.logs.iter().any(|entry| entry == "menu GTTopRoot"));
    assert_eq!(scalar_int(named(&fired.state.module_variables, "visits")), Some(1));

    let fired = session
        .fire(
            "race_finish",
            json!({"car": 0, "position": 3, "timeMs": 83_456, "replay": false}),
            STEPS,
            TIME,
        )
        .unwrap();
    assert_eq!(fired.handlers, 1);
    assert_eq!(scalar_int(named(&fired.state.module_variables, "lastFinish")), Some(3));
}

#[test]
fn an_event_handler_can_be_debugged() {
    let session = Session::load(MAIN, None).unwrap();
    assert_eq!(session.run(STEPS, TIME).unwrap().status, Status::Done);
    let handler_line = line("visits = visits + 1;");
    session.set_breakpoint("main.ts", handler_line, TIME).unwrap();

    let fired = session.fire("menu_open", json!({"menuId": "BootRoot"}), STEPS, TIME).unwrap();
    assert_eq!(fired.state.status, Status::Paused);
    assert_eq!(fired.state.reason, Reason::Breakpoint);
    assert_eq!(fired.state.location.unwrap().line, handler_line);

    let state = session.run(STEPS, TIME).unwrap();
    assert_eq!(state.status, Status::Done);
    assert!(state.logs.iter().any(|entry| entry == "menu BootRoot"));
    assert_eq!(scalar_int(named(&state.module_variables, "visits")), Some(1));
}

#[test]
fn handler_error_and_limit_restore_the_paused_main_script() {
    let session = Session::load(EVENTS, None).unwrap();
    let after_line = include_str!("fixtures/events.ts")
        .lines()
        .position(|line| line.contains("log(\"after\")"))
        .map(|index| index as u32 + 1)
        .unwrap();
    session.set_breakpoint("events.ts", after_line, TIME).unwrap();
    assert_eq!(session.run(STEPS, TIME).unwrap().status, Status::Paused);

    let error = session
        .fire("menu_open", json!({"menuId": "boom"}), 1000, TIME)
        .unwrap_err();
    assert_eq!(error.code, "NO_DEBUG_ANSWER");
    let state = session.state(TIME).unwrap();
    assert_eq!(state.status, Status::Paused);
    assert_eq!(state.location.unwrap().line, after_line);

    let error = session
        .fire("menu_open", json!({"menuId": "endless"}), 64, TIME)
        .unwrap_err();
    assert_eq!(error.code, "EVENT_STEP_LIMIT");
    let state = session.state(TIME).unwrap();
    assert_eq!(state.status, Status::Paused);
    assert_eq!(state.location.unwrap().line, after_line);

    let state = session.run(STEPS, TIME).unwrap();
    assert_eq!(state.status, Status::Done);
    assert!(state.logs.iter().any(|entry| entry == "after"));
    let error = session
        .fire("menu_open", json!({"menuId": "boom"}), 1000, TIME)
        .unwrap_err();
    assert_eq!(error.code, "NO_DEBUG_ANSWER");
}

#[cfg(target_os = "linux")]
#[test]
fn open_rejects_a_fifo_without_leaking_workers() {
    if std::env::var_os("STUDIO_DEBUG_FIFO_CHILD").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("open_rejects_a_fifo_without_leaking_workers")
            .arg("--exact")
            .arg("--test-threads=1")
            .env("STUDIO_DEBUG_FIFO_CHILD", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let dir = temporary_path("fifo");
    std::fs::create_dir_all(&dir).unwrap();
    let fifo = dir.join("module.adc");
    assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let threads = || {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| {
                status.lines().find_map(|line| {
                    line.strip_prefix("Threads:").map(|count| count.trim().parse::<usize>().unwrap())
                })
            })
            .unwrap()
    };
    let before = threads();
    let mut codes = Vec::new();
    for _ in 0..3 {
        codes.push(Session::open(&fifo, None, Duration::from_millis(50)).err().unwrap().code);
    }
    let after = threads();
    std::fs::remove_file(&fifo).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    assert_eq!(codes, ["OPEN_MODULE"; 3]);
    assert_eq!(before, after);
}

#[cfg(unix)]
#[test]
fn open_rejects_a_symlink() {
    let dir = temporary_path("symlink");
    std::fs::create_dir_all(&dir).unwrap();
    let link = dir.join("module.adc");
    std::os::unix::fs::symlink(fixture("main.adc"), &link).unwrap();
    let error = Session::open(&link, None, Duration::from_millis(50)).err().unwrap();
    std::fs::remove_file(&link).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    assert_eq!(error.code, "OPEN_MODULE");
}

#[test]
fn endless_script_obeys_pause_and_step_limit() {
    let session = Session::load(ENDLESS, None).unwrap();
    session.pause();
    let state = session.run(64, TIME).unwrap();
    assert_eq!(state.status, Status::Paused);
    assert_eq!(state.reason, Reason::Pause);
    assert_eq!(state.instructions, 0);

    let state = session.run(64, TIME).unwrap();
    assert_eq!(state.status, Status::StepLimit);
    assert_eq!(state.reason, Reason::StepLimit);
    assert_eq!(state.instructions, 64);
    assert!(state.location.is_some());
}

#[test]
fn another_thread_can_pause_an_endless_script() {
    let session = std::sync::Arc::new(Session::load(ENDLESS, None).unwrap());
    let runner = session.clone();
    let running = std::thread::spawn(move || runner.run(100_000_000, Duration::from_secs(5)));
    session.pause();
    let state = running.join().unwrap().unwrap();
    assert_eq!(state.status, Status::Paused);
    assert_eq!(state.reason, Reason::Pause);
}

#[test]
fn wall_clock_limit_also_stops_an_endless_script() {
    let session = Session::load(ENDLESS, None).unwrap();
    match session.run(100_000_000, Duration::from_millis(1)) {
        Ok(state) => assert_eq!(state.status, Status::TimeLimit),
        Err(error) => assert_eq!(error.code, "TIME_LIMIT"),
    }
}

#[test]
fn a_native_without_an_answer_has_a_clear_error() {
    let session = Session::load(UNKNOWN, None).unwrap();
    let error = session.run(STEPS, TIME).unwrap_err();
    assert_eq!(error.code, "NO_DEBUG_ANSWER");
    assert!(error.message.contains("gtts:gameplay::car"), "{}", error.message);
    assert!(error.message.contains("No debug answer"), "{}", error.message);
    assert_eq!(session.state(TIME).unwrap().status, Status::Error);
    assert!(session.events().iter().any(|event| matches!(event, DebugEvent::Error { .. })));
}

#[test]
fn send_session_exposes_stack_values_and_drained_events() {
    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}
    assert_send::<Session>();
    assert_sync::<Session>();
    assert_send::<JsonLines>();

    let session = Session::load(MAIN, None).unwrap();
    let breakpoint = session.set_breakpoint("main.ts", line("randomSeed(7);"), TIME).unwrap();
    assert_eq!(session.run(STEPS, TIME).unwrap().status, Status::Paused);
    let stack = session.stack(TIME).unwrap();
    let values = session.values(ValueRef::Frame(stack.len() - 1), 4, TIME).unwrap();
    let ValueSnapshot::Object { id, .. } = named(&values.values, "object") else {
        panic!("object local was not an object");
    };
    let object = session.values(ValueRef::Object(*id), 4, TIME).unwrap();
    assert!(matches!(named(&object.values, "self"), ValueSnapshot::Cycle { .. }));
    assert!(session.events().iter().any(|event| matches!(event, DebugEvent::Stopped { .. })));

    session.clear_breakpoint(breakpoint.id, TIME).unwrap();
    assert_eq!(session.run(STEPS, TIME).unwrap().status, Status::Done);
    let events = session.events();
    assert!(events.iter().any(|event| matches!(event, DebugEvent::Log { .. })));
    assert!(events.iter().any(|event| matches!(event, DebugEvent::Finished { .. })));
}

#[test]
fn json_lines_drives_the_same_session() {
    let mut lines = JsonLines::new();
    let opened = json_command(
        &mut lines,
        json!({"cmd": "open", "path": fixture("main.adc"), "step_limit": 10_000}),
    );
    assert_eq!(opened["ok"], true, "{opened}");

    let ran = json_command(&mut lines, json!({"cmd": "run"}));
    assert_eq!(ran["result"]["state"]["status"], "done", "{ran}");
    let fired = json_command(
        &mut lines,
        json!({"cmd": "fire", "event": "menu_open", "fields": {"menuId": "GTTopRoot"}}),
    );
    assert_eq!(fired["result"]["handlers"], 1, "{fired}");

    let broke = json_command(
        &mut lines,
        json!({"cmd": "break", "file": "main.ts", "line": line("visits = visits + 1;")}),
    );
    assert_eq!(broke["ok"], true, "{broke}");
    let fired = json_command(
        &mut lines,
        json!({"cmd": "fire", "event": "menu_open", "fields": {"menuId": "BootRoot"}}),
    );
    assert_eq!(fired["result"]["state"]["status"], "paused", "{fired}");
    let state = json_command(&mut lines, json!({"cmd": "state"}));
    assert_eq!(state["result"]["state"]["reason"], "breakpoint", "{state}");
    assert!(state["result"]["state"].get("call_stack").is_some());
    assert!(state["result"]["state"].get("callStack").is_none());
}
