//! The window, the command line and assistants work on one project at the same time, each a program of its own.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};

const WHEELS: [&str; 4] = ["fl", "fr", "rl", "rr"];

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("gtstudio-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let t = Temp(dir);
        let project = t.project();
        t.ok(&["new_project", "--folder", project.to_str().unwrap(), "--id", "my-mod", "--name", "M", "--author", "me"]);
        t
    }

    fn project(&self) -> PathBuf {
        self.0.join("mod")
    }

    fn start(&self, args: &[&str]) -> Child {
        let mut command = Command::new(env!("CARGO_BIN_EXE_gtstudio"));
        command.env("GT_STUDIO_HOME", self.0.join("home")).arg("--project").arg(self.project()).args(args);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        answer(self.start(args))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn answer(child: Child) -> Value {
    let said = child.wait_with_output().unwrap().stdout;
    let reply: Value = serde_json::from_slice(&said).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    reply["value"].clone()
}

fn wheel(name: &str, round: usize) -> Value {
    let centre = [0.7, 0.3, round as f64];
    json!({ "file": "cars/fox/car.toml", "key": ["wheels", name], "value": { "centre": centre, "radius": 0.3, "parts": [name] } })
}

fn wheels_of(project: &Path) -> Vec<(String, f64)> {
    let text = fs::read_to_string(project.join("cars/fox/car.toml")).unwrap();
    let car = studio_core::car::CarFile::parse("cars/fox/car.toml", &text).unwrap();
    car.wheels.each().into_iter().filter_map(|(name, wheel)| Some((name.to_string(), wheel.as_ref()?.centre[2] as f64))).collect()
}

#[test]
fn programs_that_change_one_file_at_once_lose_nothing() {
    let t = Temp::new("sets");
    t.ok(&["add_car", "--id", "fox", "--name", "Fox", "--like", "s2000_99"]);
    for round in 1..=5 {
        let all = WHEELS.map(|name| t.start(&["set", &wheel(name, round).to_string()]));
        all.into_iter().for_each(|one| drop(answer(one)));
        assert_eq!(wheels_of(&t.project()), WHEELS.map(|name| (name.to_string(), round as f64)));
    }
}

#[test]
fn an_assistant_that_asks_for_much_at_once_loses_nothing() {
    let t = Temp::new("mcp-sets");
    t.ok(&["add_car", "--id", "fox", "--name", "Fox", "--like", "s2000_99"]);
    let mut child = t.start(&["mcp"]);
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let hello = json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "0" } });
    writeln!(stdin, "{}", json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": hello })).unwrap();
    lines.next().unwrap().unwrap();
    writeln!(stdin, "{}", json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).unwrap();
    for round in 1..=5 {
        let asked: String = WHEELS.iter().enumerate().map(|(n, name)| {
            let call = json!({ "name": "set", "arguments": wheel(name, round) });
            format!("{}\n", json!({ "jsonrpc": "2.0", "id": round * 10 + n, "method": "tools/call", "params": call }))
        }).collect();
        stdin.write_all(asked.as_bytes()).unwrap();
        for _ in WHEELS {
            let said: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
            assert_eq!(said["result"]["structuredContent"]["ok"], true, "{said}");
        }
        assert_eq!(wheels_of(&t.project()), WHEELS.map(|name| (name.to_string(), round as f64)));
    }
    drop(stdin);
    child.wait().unwrap();
}

#[test]
fn a_build_waits_until_the_other_one_is_done() {
    let t = Temp::new("builds");
    let made = t.project().join("build/mod");
    let held = studio_app::build::hold(&t.project()).unwrap();
    let both = [t.start(&["build"]), t.start(&["check"])];
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!made.exists(), "a build began while the folder belonged to another one");
    drop(held);
    both.into_iter().for_each(|one| drop(answer(one)));
    assert!(made.join("mod.toml").is_file());
}
