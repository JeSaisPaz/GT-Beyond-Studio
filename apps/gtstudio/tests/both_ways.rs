//! The command line and the AI connection as a program and an assistant use them: exit codes, fields, tools.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gtstudio-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn gtstudio(home: &PathBuf, args: &[&str]) -> (Value, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_gtstudio")).env("GT_STUDIO_HOME", home).args(args).output().unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    (serde_json::from_str(&said).unwrap_or(Value::String(said)), out.status.code().unwrap())
}

#[test]
fn a_mod_from_the_command_line() {
    let dir = folder("cli");
    let home = dir.join("home");
    let project = dir.join("my mod");
    let p = project.to_str().unwrap();
    let run = |args: &[&str]| gtstudio(&home, args);
    assert_eq!(run(&["new-project", "--folder", p, "--id", "my-mod", "--name", "12", "--author", "me"]).1, 0);
    // A name of digits stays a text; other fields are JSON.
    let (info, code) = run(&["--project", p, "project_info"]);
    assert_eq!((code, &info["value"]["manifest"]["name"]), (0, &json!("12")));
    assert_eq!(run(&["add_car", "--id", "fox", "--name", "Fox", "--like", "s2000_99", "--project", p]).1, 0);
    assert_eq!(run(&["--project", p, "set", "--file", "cars/fox/car.toml", "--key", r#"["fit","turn"]"#, "--value", "[0,180,0]"]).1, 0);
    let (info, _) = run(&["--project", p, "project_info"]);
    assert_eq!(info["value"]["cars"][0]["car"]["fit"]["turn"], json!([0.0, 180.0, 0.0]));
    // 1: the mod has a problem. 2: wrong use.
    assert_eq!(run(&["--project", p, "set", r#"{"file":"cars/fox/car.toml","key":["fit","scale"],"value":0}"#]).1, 1);
    assert_eq!(run(&["--project", p, "set", "--fil", "x"]).1, 2);
    assert_eq!(run(&["frobnicate"]).1, 2);
    let (reply, code) = run(&["--project", dir.to_str().unwrap(), "undo"]);
    assert_eq!((code, &reply["problems"][0]["code"]), (1, &json!("E_MISSING")));
    let (help, code) = run(&["help"]);
    assert!(code == 0 && help.as_str().unwrap().contains("add_car"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_assistant_has_every_command_as_a_tool() {
    let dir = folder("mcp");
    let mut child = Command::new(env!("CARGO_BIN_EXE_gtstudio"))
        .env("GT_STUDIO_HOME", dir.join("home"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut number = 0;
    let mut ask = |method: &str, params: Value| -> Value {
        number += 1;
        writeln!(stdin, "{}", json!({ "jsonrpc": "2.0", "id": number, "method": method, "params": params })).unwrap();
        if method == "initialize" {
            writeln!(stdin, "{}", json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).unwrap();
        }
        loop {
            let said: Value = serde_json::from_str(&stdout.next().unwrap().unwrap()).unwrap();
            if said["id"] == number {
                return said["result"].clone();
            }
        }
    };
    let hello = json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } });
    assert_eq!(ask("initialize", hello)["serverInfo"]["name"], "gtstudio");
    let tools = ask("tools/list", json!({}));
    let set = tools["tools"].as_array().unwrap().iter().find(|t| t["name"] == "set").unwrap();
    assert_eq!(set["inputSchema"]["type"], "object");
    assert_eq!(set["inputSchema"]["required"], json!(["file", "key"]));

    let mut call = |name: &str, fields: Value| ask("tools/call", json!({ "name": name, "arguments": fields }));
    let made = call("new_project", json!({ "folder": dir.join("mod"), "id": "my-mod", "name": "M", "author": "me" }));
    assert_eq!(made["structuredContent"]["value"]["id"], "my-mod");
    call("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    let info = call("project_info", json!({}));
    assert_eq!(info["structuredContent"]["value"]["cars"][0]["id"], "fox");
    assert_eq!(call("undo", json!({}))["isError"], false);
    let bad = call("undo", json!({}));
    assert_eq!((&bad["isError"], &bad["structuredContent"]["problems"][0]["code"]), (&json!(true), &json!("E_NOTHING_TO_UNDO")));
    drop(stdin);
    child.wait().unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

/// Four round wheels under a box, as an .obj in centimetres, lying the way many programs write it.
fn little_car() -> String {
    let mut text = String::from("mtllib none.mtl\n");
    let mut points = 0;
    let mut part = |name: &str, material: &str, corners: Vec<[f32; 3]>, faces: Vec<Vec<usize>>| {
        text += &format!("o {name}\nusemtl {material}\n");
        for [x, y, z] in &corners {
            text += &format!("v {x} {y} {z}\n");
        }
        for face in faces {
            text += &format!("f {}\n", face.iter().map(|n| (n + points + 1).to_string()).collect::<Vec<_>>().join(" "));
        }
        points += corners.len();
    };
    let body = |x: f32, low: f32, high: f32, z: f32| {
        (0..8).map(|n| [if n & 1 == 0 { -x } else { x }, if n & 2 == 0 { low } else { high }, if n & 4 == 0 { -z } else { z }]).collect::<Vec<_>>()
    };
    let sides = vec![vec![0, 2, 3, 1], vec![4, 5, 7, 6], vec![0, 1, 5, 4], vec![2, 6, 7, 3], vec![0, 4, 6, 2], vec![1, 3, 7, 5]];
    part("Body", "Paint", body(85.0, 25.0, 90.0, 210.0), sides.clone());
    part("Windscreen", "Glass", body(70.0, 90.0, 125.0, 90.0), sides);
    for (name, x, z) in [("Wheel_FL", 80.0, 130.0), ("Wheel_FR", -80.0, 130.0), ("Wheel_RL", 80.0, -130.0), ("Wheel_RR", -80.0, -130.0)] {
        let round = 24;
        let mut corners = Vec::new();
        for side in [-10.0, 10.0] {
            for n in 0..round {
                let angle = n as f32 / round as f32 * std::f32::consts::TAU;
                corners.push([x + side, 32.0 + 32.0 * angle.sin(), z + 32.0 * angle.cos()]);
            }
        }
        let mut faces: Vec<Vec<usize>> = (0..round).map(|n| vec![n, (n + 1) % round, round + (n + 1) % round, round + n]).collect();
        faces.push((0..round).rev().collect());
        faces.push((round..2 * round).collect());
        part(name, "Tyre", corners, faces);
    }
    text
}

#[test]
fn a_model_comes_in_is_set_up_and_mended() {
    let dir = folder("model");
    let home = dir.join("home");
    let project = dir.join("mod");
    let p = project.to_str().unwrap();
    let run = |args: &[&str]| gtstudio(&home, args);
    assert_eq!(run(&["new-project", "--folder", p, "--id", "my-mod", "--name", "M", "--author", "me"]).1, 0);
    let run = |args: &[&str]| run(&[&["--project", p], args].concat());
    assert_eq!(run(&["add_car", "--id", "fox", "--name", "Fox", "--like", "s2000_99"]).1, 0);

    // A file that is no model leaves everything as it is.
    let bad = dir.join("bad.glb");
    fs::write(&bad, b"glTF but no more").unwrap();
    let (reply, code) = run(&["import_model", "--car", "fox", "--source", bad.to_str().unwrap()]);
    assert_eq!((code, &reply["problems"][0]["code"]), (1, &json!("E_IMPORT_TYPE")));
    assert!(!project.join("cars/fox/model.glb").exists());

    let source = dir.join("car.obj");
    fs::write(&source, little_car()).unwrap();
    let (reply, code) = run(&["import_model", "--car", "fox", "--source", source.to_str().unwrap()]);
    assert_eq!((code, &reply["value"]["report"]["parts"].as_array().unwrap().len()), (0, &6), "{reply}");
    let (reply, code) = run(&["set_up_car", "--car", "fox"]);
    assert_eq!((code, &reply["value"]["problems"]), (0, &json!([])), "{reply}");
    assert_eq!(&reply["value"]["colour"], &json!("Standard"), "{reply}");
    assert_eq!(&reply["value"]["colours"], &json!(["Standard"]), "{reply}");
    let car = || run(&["project_info"]).0["value"]["cars"][0]["car"].clone();
    let done = car();
    let near = |value: &Value, wanted: f64| assert!((value.as_f64().unwrap() - wanted).abs() < 0.03, "{value} is not {wanted}: {done}");
    near(&done["wheels"]["fl"]["centre"][0], 0.8);
    near(&done["wheels"]["fl"]["centre"][2], 1.3);
    near(&done["wheels"]["rr"]["centre"][0], -0.8);
    near(&done["wheels"]["rr"]["radius"], 0.32);
    assert_eq!(done["wheels"]["fl"]["parts"], json!(["Wheel_FL"]));
    assert_eq!((&done["parts"]["Wheel_FL"], &done["parts"]["Windscreen"]), (&json!("wheel"), &json!("glass")));
    // The first own colour takes the place of the paint the model came with, but never of a colour its author changed.
    let red = ["add_colour", "--car", "fox", "--name", "Red", "--paint", "#c8322a"];
    let names = || car()["colours"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(run(&red).1, 0);
    assert_eq!(names(), ["Red"]);
    assert_eq!(run(&["undo"]).1, 0);
    let own = done["colours"][0]["colour"].as_str().unwrap().replace('#', "#0").chars().take(7).collect::<String>();
    let (reply, code) = run(&["set", "--file", "cars/fox/car.toml", "--key", r#"["colours",0,"colour"]"#, "--value", &json!(own).to_string()]);
    assert_eq!(code, 0, "{reply}");
    assert_eq!(run(&red).1, 0);
    assert_eq!(names(), ["Standard", "Red"]);
    assert_eq!((run(&["undo"]).1, run(&["undo"]).1), (0, 0));
    // One step: one undo takes all of it back.
    assert_eq!(run(&["undo"]).1, 0);
    assert_eq!((&car()["wheels"], &car()["parts"]), (&json!({}), &json!({})));

    assert_eq!(run(&["make_simpler_versions", "--car", "fox"]).1, 0);
    assert!(project.join("cars/fox/model.lod3.glb").is_file());
    // Another model: simpler versions of the old one go.
    assert_eq!(run(&["repair_model", "--car", "fox"]).1, 0);
    let (reply, _) = run(&["split_part", "--car", "fox", "--part", "Nothing", "--by", "pieces"]);
    assert_eq!(reply["problems"][0]["code"], "E_MESH_NO_NODE");
    fs::remove_dir_all(&dir).unwrap();
}
