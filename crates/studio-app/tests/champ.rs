//! The championships area as commands: add, copy, rounds in order, opponents, prizes, entry rules, and what is wrong.

use std::fs;
use std::path::PathBuf;

use serde_json::{json, Value};
use studio_app::Studio;

struct Temp {
    dir: PathBuf,
    studio: Studio,
}

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("studio-champ-cmd-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let t = Temp { studio: Studio::new(Some(dir.join("home"))), dir };
        // Not the game of this PC: a folder without one.
        fs::create_dir_all(t.dir.join("data/game")).unwrap();
        t.ok("set_setting", json!({ "name": "game", "value": t.dir.join("data") }));
        t.ok("new_project", json!({ "folder": t.mod_dir(), "id": "my-mod", "name": "My mod", "author": "me" }));
        t
    }

    fn mod_dir(&self) -> PathBuf {
        self.dir.join("mod")
    }

    fn ok(&self, name: &str, fields: Value) -> Value {
        self.studio.call(name, fields).unwrap_or_else(|problems| panic!("{name}: {problems:?}"))
    }

    fn code(&self, name: &str, fields: Value) -> String {
        self.studio.call(name, fields).expect_err(name)[0].code.clone()
    }

    fn list(&self) -> Vec<Value> {
        self.ok("championship_list", json!({})).as_array().unwrap().clone()
    }

    fn one(&self) -> Value {
        self.list().into_iter().next().or_else(|| panic!("no championship")).unwrap()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_championship_is_made_changed_copied_and_removed() {
    let t = Temp::new("life");
    t.ok("add_championship", json!({ "id": "cup", "name": "Autumn Cup" }));
    assert_eq!(t.code("add_championship", json!({ "id": "cup", "name": "Again" })), "E_EXISTS");
    assert_eq!(t.code("add_championship", json!({ "id": "../cup", "name": "Bad" })), "E_VALUE");
    assert!(t.mod_dir().join("championships/cup.toml").is_file());

    // Comments of a file from another program stay.
    fs::write(
        t.mod_dir().join("championships/cup.toml"),
        "# a note of mine\nname = \"Autumn Cup\"\npoints = [10]\nrounds = []\nprizes = []\n",
    )
    .unwrap();
    t.ok("change_championship", json!({ "championship": "cup", "description": "Five races" }));
    let text = fs::read_to_string(t.mod_dir().join("championships/cup.toml")).unwrap();
    assert!(text.starts_with("# a note of mine\nname = \"Autumn Cup\""), "{text}");
    assert!(text.contains("description = \"Five races\""), "{text}");

    for (at, course) in ["autumn_ps2", "mini_ps2", "deepforest_ps2", "suzuka_ps2", "tsukuba_ps2"].iter().enumerate() {
        t.ok("add_round", json!({ "championship": "cup", "course": course, "laps": at + 1 }));
    }
    let courses = |t: &Temp| -> Vec<String> {
        t.one()["data"]["rounds"].as_array().unwrap().iter().map(|r| r["course"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(courses(&t), ["autumn_ps2", "mini_ps2", "deepforest_ps2", "suzuka_ps2", "tsukuba_ps2"]);
    assert_eq!(t.code("move_round", json!({ "championship": "cup", "from": 0, "to": 9 })), "E_VALUE");
    t.ok("move_round", json!({ "championship": "cup", "from": 0, "to": 2 }));
    assert_eq!(courses(&t), ["mini_ps2", "deepforest_ps2", "autumn_ps2", "suzuka_ps2", "tsukuba_ps2"]);

    t.ok("change_round", json!({ "championship": "cup", "round": 2, "laps": 7, "reverse": true, "player_car": "s2000_99" }));
    let round = &t.one()["data"]["rounds"][2];
    assert_eq!((round["laps"].as_i64(), round["reverse"].as_bool(), round["player_car"].as_str()), (Some(7), Some(true), Some("s2000_99")));
    t.ok("change_round", json!({ "championship": "cup", "round": 2, "player_car": "" }));
    assert!(t.one()["data"]["rounds"][2].get("player_car").is_none_or(Value::is_null));

    t.ok("add_opponent", json!({ "championship": "cup", "round": 0, "car": "s2000_99", "skill": 60, "colour": 1 }));
    t.ok("add_opponent", json!({ "championship": "cup", "round": 0, "car": "integra_r_98", "after": 0 }));
    assert_eq!(t.one()["data"]["rounds"][0]["opponents"].as_array().unwrap().len(), 2);
    t.ok("change_opponent", json!({ "championship": "cup", "round": 0, "opponent": 0, "car": "ac_427_sc_66", "skill": 70, "colour": -1 }));
    let opponent = &t.one()["data"]["rounds"][0]["opponents"][0];
    assert_eq!((opponent["car"].as_str(), opponent["skill"].as_i64(), opponent.get("colour").is_none_or(Value::is_null)), (Some("ac_427_sc_66"), Some(70), true));
    t.ok("remove_opponent", json!({ "championship": "cup", "round": 0, "opponent": 0 }));
    assert_eq!(t.one()["data"]["rounds"][0]["opponents"][0]["car"], "integra_r_98");

    t.ok("add_prize", json!({ "championship": "cup", "credits": 50000, "car": "ac_427_sc_66" }));
    t.ok("add_prize", json!({ "championship": "cup" }));
    t.ok("change_prize", json!({ "championship": "cup", "place": 0, "credits": 60000, "car": "" }));
    let prize = &t.one()["data"]["prizes"][0];
    assert_eq!(prize["credits"].as_i64(), Some(60000));
    assert!(prize.get("car").is_none_or(Value::is_null));
    assert_eq!(t.one()["data"]["prizes"].as_array().unwrap().len(), 2);
    t.ok("remove_prize", json!({ "championship": "cup", "place": 1 }));
    assert_eq!(t.one()["data"]["prizes"].as_array().unwrap().len(), 1);

    t.ok("change_entry", json!({ "championship": "cup", "cars": ["s2000_99"], "makers": ["honda"], "max_power_ps": 280 }));
    let entry = &t.one()["data"]["entry"];
    assert_eq!(entry["cars"], json!(["s2000_99"]));
    assert_eq!(entry["makers"], json!(["honda"]));
    assert_eq!(entry["max_power_ps"].as_i64(), Some(280));
    t.ok("change_entry", json!({ "championship": "cup", "cars": [], "makers": [], "max_power_ps": 0 }));
    let entry = &t.one()["data"]["entry"];
    assert!(entry["cars"].is_null() && entry["makers"].is_null() && entry["max_power_ps"].is_null(), "{entry}");

    t.ok("change_championship", json!({ "championship": "cup", "points": [10, 6, 4], "drivers": ["A. Rossi", "M. Lind"], "entry_fee": 5000, "repeat": "always" }));
    let data = &t.one()["data"];
    assert_eq!(data["points"], json!([10, 6, 4]));
    assert_eq!(data["drivers"], json!(["A. Rossi", "M. Lind"]));
    assert_eq!(data["entry_fee"].as_i64(), Some(5000));
    assert_eq!(data["repeat"], "always");
    assert_eq!(t.code("change_championship", json!({ "championship": "cup", "repeat": "often" })), "E_VALUE");

    t.ok("copy_championship", json!({ "championship": "cup", "id": "cup2", "name": "Cup Two" }));
    let copy = t.list().into_iter().find(|entry| entry["id"] == "cup2").unwrap();
    assert_eq!(copy["name"], "Cup Two");
    assert_eq!(copy["data"]["rounds"].as_array().unwrap().len(), 5);
    assert_eq!(copy["data"]["rounds"][0]["opponents"][0]["car"], "integra_r_98");
    assert_eq!(copy["data"]["prizes"][0]["credits"].as_i64(), Some(60000));
    let copied_text = fs::read_to_string(t.mod_dir().join("championships/cup2.toml")).unwrap();
    assert!(copied_text.contains("# a note of mine"), "{copied_text}");

    t.ok("remove_championship", json!({ "championship": "cup2" }));
    assert!(!t.mod_dir().join("championships/cup2.toml").exists());
    t.ok("undo", json!({}));
    assert!(t.mod_dir().join("championships/cup2.toml").is_file());
}

#[test]
fn broken_and_outside_files_show_problems_where_they_belong() {
    let t = Temp::new("problems");
    fs::create_dir_all(t.mod_dir().join("championships")).unwrap();
    fs::write(
        t.mod_dir().join("championships/cup.toml"),
        "name = \"Cup\"\npoints = [10]\nrounds = [{ course = \"autumn_ps2\", laps = 0, opponents = [] }]\nprizes = []\n",
    )
    .unwrap();
    let entry = t.one();
    assert!(entry["data"].is_object(), "{entry}");
    let problems = entry["problems"].as_array().unwrap();
    assert!(problems.iter().any(|p| p["key"] == "rounds.0.laps" && p["file"] == "championships/cup.toml"), "{problems:?}");
    assert!(problems.iter().all(|p| p["file"] == "championships/cup.toml"), "{problems:?}");

    fs::write(t.mod_dir().join("championships/bad.toml"), "name = \"unclosed\n").unwrap();
    let bad = t.list().into_iter().find(|e| e["id"] == "bad").unwrap();
    assert!(bad["data"].is_null(), "{bad}");
    assert!(bad["problems"][0]["file"] == "championships/bad.toml", "{bad}");
    assert_eq!(bad["problems"][0]["code"], "E_CHAMP_TOML");
}

#[test]
fn without_a_game_the_car_list_says_why_and_ids_can_be_typed() {
    let t = Temp::new("nogame");
    let catalogue = t.ok("championship_cars", json!({}));
    assert_eq!(catalogue["cars"], json!([]));
    assert_eq!(catalogue["reason"]["code"], "E_GAME_NOT_BUILT");
    let courses = t.ok("championship_courses", json!({}));
    let all = courses["courses"].as_array().unwrap();
    assert!(all.iter().any(|course| course["id"] == "autumn_ps2"), "{all:?}");
    assert_eq!(courses["pictures"], false);
    assert_eq!(t.ok("championship_course_picture", json!({ "course": "autumn_ps2" })), Value::Null);

    t.ok("add_championship", json!({ "id": "cup", "name": "Cup" }));
    t.ok("add_round", json!({ "championship": "cup", "course": "autumn_ps2", "laps": 2 }));
    t.ok("add_opponent", json!({ "championship": "cup", "round": 0, "car": "s2000_99", "skill": 40 }));
    let entry = t.one();
    assert!(entry["data"].is_object());
    let problems = entry["problems"].as_array().unwrap();
    assert!(problems.iter().any(|p| p["message"].as_str().unwrap_or("").contains("car list is needed")), "{problems:?}");

    // The build checks the championship with the same list and refuses for the same reason.
    let problems = t.studio.call("check", json!({})).expect_err("check");
    assert!(problems.iter().any(|p| p.code == "E_CHAMP_VALID"), "{problems:?}");
}

#[test]
fn championships_count_towards_the_eight_tile_limit() {
    let t = Temp::new("tiles");
    for n in 0..8 {
        t.ok("add_page", json!({ "name": format!("p{n}"), "title": format!("Page {n}") }));
    }
    for id in ["one", "two"] {
        t.ok("add_championship", json!({ "id": id, "name": format!("Cup {id}") }));
        t.ok("add_round", json!({ "championship": id, "course": "autumn_ps2", "laps": 1 }));
    }
    let problems = t.studio.call("check", json!({})).expect_err("too many tiles");
    assert!(problems.iter().any(|p| p.code == "E_TOO_MANY_TILES"), "{problems:?}");
}

#[test]
fn own_cars_can_race_in_a_championship() {
    let t = Temp::new("owncar");
    t.ok("add_car", json!({ "id": "fox", "name": "Fox GTP", "like": "s2000_99", "maker": "honda" }));
    t.ok("add_championship", json!({ "id": "cup", "name": "Cup" }));
    t.ok("add_round", json!({ "championship": "cup", "course": "autumn_ps2", "laps": 1 }));
    t.ok("add_opponent", json!({ "championship": "cup", "round": 0, "car": "fox", "skill": 40 }));
    let entry = t.one();
    assert_eq!(entry["problems"], json!([]), "{entry}");
    let catalogue = t.ok("championship_cars", json!({}));
    let cars = catalogue["cars"].as_array().unwrap();
    let fox = cars.iter().find(|car| car["id"] == "fox").expect("own car in the picker list");
    assert_eq!((fox["name"].as_str(), fox["maker"].as_str()), (Some("Fox GTP"), Some("honda")));

    let node = std::process::Command::new(studio_core::kit::node()).arg("--version").output();
    if node.is_ok() && studio_core::kit::root().join("tools/gtts/gtts.mjs").is_file() {
        let checked = t.ok("check", json!({}));
        assert!(checked["problems"].as_array().unwrap().iter().all(|p| p["code"] != "E_CHAMP_VALID"), "{checked}");
        t.ok("build", json!({}));
        let script = fs::read_to_string(t.mod_dir().join("build/mod/scripts/studio/championships.ts")).unwrap();
        assert!(script.contains("\"fox\""), "{script}");
    }
}

#[test]
fn course_pictures_are_there_when_the_game_has_them() {
    let t = Temp::new("pictures");
    let game = t.dir.join("game");
    fs::create_dir_all(game.join("build")).unwrap();
    fs::write(game.join("build/gt_native"), b"x").unwrap();
    fs::write(game.join("build/EBOOT.dec.BIN"), b"x").unwrap();
    fs::create_dir_all(game.join("game/extracted/vol/piece_gt5m/course_map_menu")).unwrap();
    t.ok("set_setting", json!({ "name": "game", "value": game.to_string_lossy() }));
    let courses = t.ok("championship_courses", json!({}));
    assert_eq!(courses["pictures"], true);
    // A course picture that is not there stays null; the game is found and has no car tables here.
    assert_eq!(t.ok("championship_course_picture", json!({ "course": "autumn_ps2" })), Value::Null);
    let catalogue = t.ok("championship_cars", json!({}));
    assert_eq!(catalogue["reason"]["code"], "E_DATA_GAME");
}
