//! CLI contract tests: JSON on stdout, exit 0/1/2 as gtmod (design §5).

use std::path::PathBuf;
use std::process::Command;

fn gtstudio(args: &[&str]) -> (String, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_gtstudio"))
        .args(args)
        .output()
        .expect("run gtstudio");
    (String::from_utf8_lossy(&out.stdout).to_string(), out.status.code().unwrap_or(-1))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gtstudio-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn unknown_command_exits_2_with_json() {
    let (out, code) = gtstudio(&["frobnicate"]);
    assert_eq!(code, 2);
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout is JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(v["diagnostics"][0]["code"], "E_USAGE");
}

#[test]
fn no_command_prints_usage_and_exits_2() {
    let (out, code) = gtstudio(&[]);
    assert_eq!(code, 2);
    assert!(out.contains("usage: gtstudio"));
}

#[test]
fn test_and_publish_are_honest_stubs() {
    // mcp is a real server now (tests/mcp.rs); test and publish wait for their milestones.
    for cmd in ["test", "publish"] {
        let (out, code) = gtstudio(&[cmd]);
        assert_eq!(code, 2, "{cmd} must exit 2 until its milestone");
        let v: serde_json::Value = serde_json::from_str(&out).expect("stdout is JSON");
        assert_eq!(v["diagnostics"][0]["code"], "E_NOT_IMPLEMENTED", "{cmd}: {out}");
    }
}

#[test]
fn op_with_bad_json_exits_2() {
    let (out, code) = gtstudio(&["op", "{not json"]);
    assert_eq!(code, 2);
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout is JSON");
    assert_eq!(v["diagnostics"][0]["code"], "E_USAGE");
}

#[test]
fn full_flow_exit_codes() {
    let dir = temp_dir("flow");
    let d = dir.to_string_lossy().to_string();

    let (out, code) = gtstudio(&["new", &d, "--id", "flow-mod", "--name", "Flow"]);
    assert_eq!(code, 0, "new: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["files"].as_array().unwrap().iter().any(|f| f == "studio.toml"), "studio layer: {out}");

    let (out, code) = gtstudio(&["op", r#"{"op":"add_car","id":838,"name":"My Car","brand":"My Brand"}"#, "--project", &d]);
    assert_eq!(code, 0, "add_car: {out}");

    let (out, code) = gtstudio(&["op", r#"{"op":"set_car_data","car":838,"field":"power","value":300}"#, "--project", &d]);
    assert_eq!(code, 0, "set_car_data: {out}");

    let (out, code) = gtstudio(&["undo", "--project", &d]);
    assert_eq!(code, 0, "undo: {out}");

    let (out, code) = gtstudio(&["op", r#"{"op":"set_car_data","car":999,"field":"power","value":1}"#, "--project", &d]);
    assert_eq!(code, 1, "operation failure exits 1: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["diagnostics"][0]["code"], "E_MOD_NOT_FOUND");

    // Delegation contract: check returns gtmod's JSON shape and never a usage error here.
    // (Script compilation itself needs node + typescript; see docs/obsidian/02.)
    let (out, code) = gtstudio(&["check", "--project", &d]);
    assert_ne!(code, 2, "check must not be a usage error: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("check stdout is JSON");
    assert_eq!(v["command"], "check");

    let _ = std::fs::remove_dir_all(&dir);
}
