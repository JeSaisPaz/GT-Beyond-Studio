//! The Data area through the command line, against the real extracted game tables when they are here.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{json, Value};

fn extracted() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("GT_GAME_DATA") {
        let p = PathBuf::from(path);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn gtstudio(home: &PathBuf, game: &PathBuf, args: &[&str]) -> (Value, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_gtstudio"))
        .env("GT_STUDIO_HOME", home)
        .env("GT_GAME_DATA", game)
        .args(args)
        .output()
        .unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    (serde_json::from_str(&said).unwrap_or(Value::String(said)), out.status.code().unwrap())
}

#[test]
fn game_cars_are_changed_taken_back_and_built() {
    let Some(game) = extracted() else {
        eprintln!("extracted/ is not here; skipped");
        return;
    };
    let dir = std::env::temp_dir().join(format!("gtstudio-data-cli-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let home = dir.join("home");
    let project = dir.join("my-mod");
    let p = project.to_str().unwrap();
    let run = |args: &[&str]| gtstudio(&home, &game, args);
    assert_eq!(run(&["new-project", "--folder", p, "--id", "my-mod", "--name", "My Mod", "--author", "me"]).1, 0);

    // List and search the game's cars.
    let (all, code) = run(&["--project", p, "list_cars"]);
    assert_eq!(code, 0);
    let cars = all["value"]["cars"].as_array().unwrap();
    assert!(cars.len() > 800, "cars: {}", cars.len());
    assert!(all["value"]["makers"].as_array().unwrap().iter().any(|m| m == "Honda"));
    let (found, code) = run(&["--project", p, "list_cars", "--query", "427", "--sort", "name"]);
    assert_eq!(code, 0);
    assert!(found["value"]["cars"].as_array().unwrap().iter().any(|c| c["id"] == "ac_427_sc_66"));

    // Change a value, several at once by percent, take a part over, and take one back.
    assert_eq!(run(&["--project", p, "change_car", "--car", "ac_427_sc_66", "--field", "price", "--value", "12345"]).1, 0);
    assert_eq!(run(&["--project", p, "change_car", "--car", "ac_427_sc_66", "--field", "power", "--value", "500"]).1, 0);
    assert_eq!(run(&["--project", p, "change_cars", "--cars", json!(["ac_427_sc_66", "s2000_99"]).to_string().as_str(), "--field", "price", "--mode", "percent", "--value", "10"]).1, 0);
    assert_eq!(run(&["--project", p, "take_part", "--car", "ac_427_sc_66", "--part", "gearbox", "--donor", "s2000_99"]).1, 0);
    let (data, code) = run(&["--project", p, "read_file", "--file", "data/cars.toml"]);
    assert_eq!(code, 0);
    let text = data["value"].as_str().unwrap();
    assert!(text.contains("[change.ac_427_sc_66]"), "{text}");
    assert!(text.contains("gearbox = \"s2000_99\""), "{text}");
    let (changes, code) = run(&["--project", p, "data_changes"]);
    assert_eq!(code, 0);
    let price = changes["value"]["changes"]["ac_427_sc_66"]["price"].as_u64().unwrap();
    assert_eq!(price, 13580, "12345 + 10 % rounded");
    let s2000 = changes["value"]["changes"]["s2000_99"]["price"].as_u64().unwrap();
    let original = cars.iter().find(|c| c["id"] == "s2000_99").unwrap()["price"].as_u64().unwrap();
    assert_eq!(s2000, (original as f64 * 1.1).round() as u64, "its game price + 10 %");

    // The picture of a car is a picture for the assistant's connection, and says which car it is.
    let (pic, code) = run(&["--project", p, "car_picture", "--car", "ac_427_sc_66"]);
    assert_eq!(code, 0, "{pic}");
    assert_eq!(pic["value"]["car"], "ac_427_sc_66");
    let (missing, code) = run(&["--project", p, "car_picture", "--car", "no_such_car"]);
    assert_eq!(code, 1, "{missing}");

    // Build writes the data script of the changes.
    let (built, code) = run(&["--project", p, "build"]);
    assert_eq!(code, 0, "{built}");
    let script = fs::read_to_string(project.join("build/mod/scripts/studio/data.ts")).unwrap();
    assert!(script.contains("specdbUpsert(\"GEAR\", \"ge_ac_427_sc_66"), "{script}");
    assert!(script.contains("price: 13580"), "{script}");

    // Take the change back, then undo brings it back.
    assert_eq!(run(&["--project", p, "reset_car", "--car", "ac_427_sc_66"]).1, 0);
    let (changes, _) = run(&["--project", p, "data_changes"]);
    assert!(changes["value"]["changes"].get("ac_427_sc_66").is_none(), "{changes}");
    assert_eq!(run(&["--project", p, "undo"]).1, 0);
    let (changes, _) = run(&["--project", p, "data_changes"]);
    assert!(changes["value"]["changes"].get("ac_427_sc_66").is_some(), "{changes}");

    fs::remove_dir_all(&dir).unwrap();
}
