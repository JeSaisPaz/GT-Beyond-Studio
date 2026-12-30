//! The commands as window, command line and assistant call them.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use studio_app::Studio;

struct Temp {
    dir: PathBuf,
    studio: Studio,
}

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("studio-app-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let t = Temp { studio: Studio::new(Some(dir.join("home"))), dir };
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
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_check_warns_of_letters_the_games_font_has_not() {
    let t = Temp::new("letters");
    t.ok("add_car", json!({ "id": "fox", "name": "赛狐", "like": "s2000_99" }));
    t.ok("add_championship", json!({ "id": "cup", "name": "车队杯" }));
    t.ok("add_round", json!({ "championship": "cup", "course": "autumn_ps2", "laps": 3 }));
    t.ok("add_page", json!({ "name": "main", "title": "Main" }));
    t.ok("add_item", json!({ "page": "main", "kind": "button", "text": "车库" }));
    fs::create_dir_all(t.mod_dir().join("texts")).unwrap();
    // Japanese, accents and Greek are in the game's fonts.
    fs::write(t.mod_dir().join("texts/en.json"), r#"{ "go": "出发！", "fine": "Écurie Ω\n東京", "unseen": "1\u202f000\u200b \ud83c\udfc1\ufe0f" }"#).unwrap();
    // The game's page Mods shows name and author; the description only the launcher and the Workshop, as the page below.
    for (key, value) in [("name", "车"), ("author", "车"), ("description", "车")] {
        t.ok("set", json!({ "file": "mod.toml", "key": [key], "value": value }));
    }
    t.ok("set_page", json!({ "bio": "车" }));
    let problems = t.ok("check", json!({}))["problems"].clone();
    let mut found: Vec<(&str, &str, &str)> = problems.as_array().unwrap().iter().filter(|p| p["code"] == "W_LETTERS").map(|p| {
        assert_eq!(p["severity"], "warning", "{p}");
        (p["file"].as_str().unwrap(), p["key"].as_str().unwrap(), p["message"].as_str().unwrap().rsplit_once(": ").unwrap().1)
    }).collect();
    found.sort_unstable();
    assert_eq!(found, [
        ("cars/fox/car.toml", "car.name", "赛"),
        ("championships/cup.toml", "name", "车 队"),
        ("menus/main.toml", "items.0.text", "车 库"),
        ("mod.toml", "author", "车"),
        ("mod.toml", "name", "车"),
        ("texts/en.json", "go", "发"),
        ("texts/en.json", "unseen", "U+202F U+200B 🏁 U+FE0F"),
    ], "{problems}");
}

#[test]
fn a_game_of_another_library_is_not_started() {
    let t = Temp::new("library");
    let data = t.dir.join("data");
    let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let write = |file: &str, text: &str, seconds: u64| {
        let path = data.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        fs::File::options().write(true).open(path).unwrap().set_modified(at(seconds)).unwrap();
    };
    let built = |release: &str| {
        let text = json!({ "version": format!("{release}+0123456789ab"), "executable": "game/gt_native", "elf": "EBOOT.dec.BIN" });
        write("build/build.json", &text.to_string(), 2000);
    };
    let launched = |profile: &str, library: &str, seconds| {
        write(&format!("profiles/{profile}/profile.resolved.json"), &json!({ "api_version": library }).to_string(), seconds);
    };
    // No program: a game that is let through fails to start, with E_GAME_START.
    write("build/game/gt_native", "", 2000);
    write("build/EBOOT.dec.BIN", "", 2000);
    built("0.5.0");
    t.ok("set_setting", json!({ "name": "game", "value": data }));
    let start = || t.studio.call("start_game", json!({})).unwrap_err().remove(0);
    let refused = |release: &str, code: &str| {
        let problem = start();
        assert_eq!(problem.code, code, "{release}: {problem:?}");
        assert!(problem.message.contains(&format!("GT Beyond {release}.")) && problem.message.ends_with("GT Beyond 0.6.0."), "{problem:?}");
    };

    // The Studio's crates are GT Beyond 0.6.0's. A game takes its own library alone, so 0.5.0's 1.5.0 is too old as well.
    for release in ["0.4.0", "0.5.0"] {
        built(release);
        refused(release, "E_GAME_OLDER");
    }
    // A later patch release may well have the same library; a later minor one is taken for another.
    for release in ["0.6.0", "0.6.99"] {
        built(release);
        assert_eq!(start().code, "E_GAME_START", "{release}");
    }
    // The Studio's own tests leave a profile too: it says nothing about the game.
    assert!(data.join("profiles/studio/profile.resolved.json").is_file());
    built("9.0.0");
    refused("9.0.0", "E_GAME_NEWER");

    // Of a release the Studio does not know, the launcher's last game since the build says the library.
    launched("default", gtcore::API_VERSION, 1000);
    refused("9.0.0", "E_GAME_NEWER");
    launched("default", gtcore::API_VERSION, 3000);
    assert_eq!(start().code, "E_GAME_START");
    built("0.6.99");
    launched("mine", "1.99.0", 4000);
    refused("0.6.99", "E_GAME_NEWER");
    launched("mine", "1.0.0", 4000);
    refused("0.6.99", "E_GAME_OLDER");
}

#[test]
fn a_command_says_which_fields_it_has() {
    let t = Temp::new("fields");
    let add = t.studio.commands().find(|c| c.name == "add_car").unwrap();
    assert!(add.about.starts_with("Add a car"));
    assert_eq!(add.fields["required"], json!(["id", "name", "like"]));
    let problems = t.studio.call("undo", json!({ "steps": 3 })).unwrap_err();
    assert!(problems[0].message.contains("steps"), "{problems:?}");
    assert_eq!(t.code("fly", json!({})), "E_USAGE");
    assert_eq!(t.code("add_car", json!({ "id": 5, "name": "x", "like": "y" })), "E_USAGE");
    // Each command has a name and says what it is for: help and assistants live on it.
    for command in t.studio.commands() {
        assert!(!command.name.is_empty());
        assert!(!command.about.is_empty() || command.name == "close_project", "{}", command.name);
    }
}

#[test]
fn a_car_is_made_changed_and_taken_back() {
    let t = Temp::new("car");
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    assert_eq!(t.code("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" })), "E_EXISTS");
    assert_eq!(t.code("add_car", json!({ "id": "../fox", "name": "Fox", "like": "s2000_99" })), "E_VALUE");
    let set = |key: Value, value: Value| t.studio.call("set", json!({ "file": "cars/fox/car.toml", "key": key, "value": value }));
    set(json!(["fit", "scale"]), json!(0.5)).unwrap();
    // A value that makes the file wrong is not saved.
    assert_eq!(set(json!(["fit", "scale"]), json!(-1)).unwrap_err()[0].key.as_deref(), Some("fit.scale"));
    assert_eq!(set(json!(["wings"]), json!(2)).unwrap_err()[0].code, "E_TOML");
    let car = |t: &Temp| t.ok("project_info", json!({}))["cars"][0].clone();
    assert_eq!(car(&t)["car"]["fit"]["scale"], 0.5);
    assert_eq!(t.ok("undo", json!({}))["what"], "set");
    assert_eq!(car(&t)["car"]["fit"]["scale"], 1.0);

    // A file broken by hand is shown as broken and can be mended value by value.
    fs::write(t.mod_dir().join("cars/fox/car.toml"), "format = 1\n[car]\nname = \"\"\nlike = \"A B\"\n").unwrap();
    assert_eq!(car(&t)["problems"].as_array().unwrap().len(), 2);
    set(json!(["car", "name"]), json!("Fox")).unwrap();
    set(json!(["car", "like"]), json!("s2000_99")).unwrap();
    assert_eq!(car(&t)["problems"], json!([]));
}

#[test]
fn change_car_takes_own_cars_and_writes_car_toml() {
    let t = Temp::new("own-data");
    // add_car can take price and year too; the command help says so.
    let add = t.studio.commands().find(|c| c.name == "add_car").unwrap();
    assert!(add.about.to_lowercase().contains("price"), "{}", add.about);
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99", "price": 45000, "year": 1997 }));
    let car = |t: &Temp| t.ok("project_info", json!({}))["cars"][0]["car"].clone();
    assert_eq!((car(&t)["car"]["price"].as_u64(), car(&t)["car"]["year"].as_u64()), (Some(45000), Some(1997)));
    for (field, value) in [("price", json!(55000)), ("year", json!(1998)), ("power", json!(280)), ("weight", json!(1180)), ("drive", json!("MR"))] {
        t.ok("change_car", json!({ "car": "fox", "field": field, "value": value }));
    }
    let changed = car(&t);
    assert_eq!(changed["car"]["price"], 55000);
    assert_eq!(changed["car"]["year"], 1998);
    assert_eq!(changed["data"]["power"], 280);
    assert_eq!(changed["data"]["weight"], 1180);
    assert_eq!(changed["data"]["drive"], "MR");
    assert_eq!(t.studio.call("change_car", json!({ "car": "fox", "field": "drive", "value": "sideways" })).unwrap_err()[0].code, "E_DATA_FIELD");
    assert_eq!(t.studio.call("change_car", json!({ "car": "fox", "field": "price", "value": "lots" })).unwrap_err()[0].code, "E_DATA_FIELD");
    // A null puts the game's value back, which for an own car means taking the value out of car.toml.
    t.ok("change_car", json!({ "car": "fox", "field": "price", "value": null }));
    assert!(car(&t)["car"].get("price").is_none_or(Value::is_null));
    t.ok("undo", json!({}));
    assert_eq!(car(&t)["car"]["price"], 55000);
    t.ok("check", json!({}));
}

#[test]
fn a_change_from_outside_changes_the_revision() {
    let t = Temp::new("revision");
    let before = t.ok("project_revision", json!({}));
    assert_eq!(t.ok("project_revision", json!({})), before);
    fs::write(t.mod_dir().join("scripts/other.ts"), "export const x = 1;\n").unwrap();
    assert_ne!(t.ok("project_revision", json!({})), before);
}

#[test]
fn files_are_renamed_and_removed_as_folders_too() {
    let t = Temp::new("rename");
    for file in ["scripts/a/one.ts", "scripts/a/two.ts"] {
        t.ok("write_file", json!({ "file": file, "text": file }));
    }
    t.ok("rename", json!({ "file": "scripts/a", "to": "scripts/b" }));
    assert_eq!(t.ok("read_file", json!({ "file": "scripts/b/two.ts" })), "scripts/a/two.ts");
    assert_eq!(t.code("rename", json!({ "file": "scripts/main.ts", "to": "scripts/b/one.ts" })), "E_EXISTS");
    t.ok("remove", json!({ "file": "scripts/b" }));
    assert_eq!(t.code("read_file", json!({ "file": "scripts/b/two.ts" })), "E_MISSING");
    t.ok("undo", json!({}));
    t.ok("undo", json!({}));
    assert_eq!(t.ok("read_file", json!({ "file": "scripts/a/one.ts" })), "scripts/a/one.ts");
}

#[test]
fn recent_projects_are_kept_and_can_be_forgotten() {
    let t = Temp::new("recent");
    let recent = t.ok("recent_projects", json!({}));
    assert_eq!((&recent[0]["name"], &recent[0]["there"]), (&json!("My mod"), &json!(true)));
    t.ok("close_project", json!({}));
    assert_eq!(t.code("project_info", json!({})), "E_NO_PROJECT");
    assert_eq!(t.code("open_project", json!({ "folder": t.dir })), "E_MISSING");
    t.ok("forget_project", json!({ "folder": t.mod_dir() }));
    assert_eq!(t.ok("recent_projects", json!({})), json!([]));
}

#[test]
fn a_brand_and_recordings_come_into_the_mod() {
    let t = Temp::new("sound");
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99", "maker": "foxworks" }));
    let file = |name: &str, bytes: &[u8]| {
        fs::write(t.dir.join(name), bytes).unwrap();
        t.dir.join(name)
    };
    let brand = |logo: PathBuf| json!({ "id": "foxworks", "name": "Foxworks", "country": "IT", "logo": logo });
    assert_eq!(t.code("add_brand", brand(file("logo.png", b"GIF89a"))), "E_VALUE");
    t.ok("add_brand", brand(file("logo.png", b"\x89PNG\r\n\x1a\n...")));
    assert_eq!(t.ok("project_info", json!({}))["brands"][0]["brand"]["logo"], "brands/foxworks.png");

    t.ok("set", json!({ "file": "cars/fox/car.toml", "key": ["engine"], "value": { "like": "s2000_99", "turbo": 2.5 } }));
    let recordings = [file("V8 on_8000.wav", b"a"), file("V8 on_3000.wav", b"b"), file("idle.ogg", b"c")];
    t.ok("add_recordings", json!({ "car": "fox", "sources": recordings, "what": "on" }));
    t.ok("add_recordings", json!({ "car": "fox", "sources": [recordings[0]], "what": "off", "gear": 2 }));
    t.ok("add_recordings", json!({ "car": "fox", "sources": [recordings[2]], "what": "blow_off" }));
    let engine = t.ok("project_info", json!({}))["cars"][0]["car"]["engine"].clone();
    // A game's engine is not mixed with recordings; one without a speed in its name takes a free place.
    let wanted = json!({
        "on": [
            { "rpm": 1000, "file": "sounds/engine/fox/on_idle.ogg" },
            { "rpm": 3000, "file": "sounds/engine/fox/on_v8_on_3000.wav" },
            { "rpm": 8000, "file": "sounds/engine/fox/on_v8_on_8000.wav" },
        ],
        "gears": { "2": { "off": [{ "rpm": 8000, "file": "sounds/engine/fox/gear2_off_v8_on_8000.wav" }] } },
        "blowOff": "sounds/engine/fox/blow_off_idle.ogg",
    });
    assert_eq!(engine, wanted);
}

#[test]
fn on_and_off_recordings_of_the_same_name_keep_their_own_files() {
    let t = Temp::new("same-name");
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    let source = |folder: &str, bytes: &[u8]| {
        let dir = t.dir.join(folder);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("3000.wav");
        fs::write(&path, bytes).unwrap();
        path
    };
    let on = source("on", b"on loop");
    let off = source("off", b"off loop");
    t.ok("add_recordings", json!({ "car": "fox", "sources": [on], "what": "on" }));
    t.ok("add_recordings", json!({ "car": "fox", "sources": [off], "what": "off" }));
    let engine = t.ok("project_info", json!({}))["cars"][0]["car"]["engine"].clone();
    let on_file = engine["on"][0]["file"].as_str().unwrap();
    let off_file = engine["off"][0]["file"].as_str().unwrap();
    assert_ne!(on_file, off_file, "{engine}");
    assert_eq!(fs::read(t.mod_dir().join(on_file)).unwrap(), b"on loop");
    assert_eq!(fs::read(t.mod_dir().join(off_file)).unwrap(), b"off loop");
}

#[test]
fn one_damaged_media_settings_file_leaves_the_other_files_on_both_pages() {
    let t = Temp::new("damaged-media");
    fs::create_dir_all(t.mod_dir().join("pictures")).unwrap();
    fs::create_dir_all(t.mod_dir().join("sounds")).unwrap();
    fs::write(t.mod_dir().join("pictures/a.png"), b"png").unwrap();
    fs::write(t.mod_dir().join("sounds/a.wav"), b"wav").unwrap();
    fs::create_dir_all(t.mod_dir().join("media/pictures")).unwrap();
    fs::create_dir_all(t.mod_dir().join("media/sounds")).unwrap();
    fs::write(t.mod_dir().join("media/pictures/broken.toml"), "not = [valid\n").unwrap();
    fs::write(t.mod_dir().join("media/sounds/broken.toml"), "not = [valid\n").unwrap();

    let pictures = t.ok("picture_list", json!({}));
    assert!(pictures["entries"].as_array().unwrap().iter().any(|entry| entry["generated"] == "pictures/a.png"), "{pictures}");
    let picture_damaged = pictures["damaged"].as_array().unwrap();
    assert_eq!(picture_damaged.len(), 1, "{pictures}");
    assert_eq!(picture_damaged[0]["file"], "media/pictures/broken.toml");

    let sounds = t.ok("sound_list", json!({}));
    assert!(sounds["entries"].as_array().unwrap().iter().any(|entry| entry["generated"] == "sounds/a.wav"), "{sounds}");
    let sound_damaged = sounds["damaged"].as_array().unwrap();
    assert_eq!(sound_damaged.len(), 1, "{sounds}");
    assert_eq!(sound_damaged[0]["file"], "media/sounds/broken.toml");
}

/// The real script compiler: needs node and the checkout `gtmod` was built from (or a kit).
#[test]
fn a_build_leaves_the_authors_folder_alone() {
    let t = Temp::new("build");
    let node = std::process::Command::new(studio_core::kit::node()).arg("--version").output();
    if node.is_err() || !studio_core::kit::root().join("tools/gtts/gtts.mjs").is_file() {
        eprintln!("skipped: no node or no script compiler");
        return;
    }
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    t.ok("write_file", json!({ "file": "scripts/old.ts", "text": "export function main(): void {}\n" }));
    t.ok("build", json!({}));
    let built = t.mod_dir().join("build/mod");
    assert!(built.join("build/adc/scripts/main.adc").is_file());
    assert!(built.join("build/adc/scripts/old.adc").is_file());
    assert!(!built.join("cars").exists() && !built.join("studio.toml").exists());
    // What the author takes out goes out of the finished mod too.
    t.ok("remove", json!({ "file": "scripts/old.ts" }));
    t.ok("write_file", json!({ "file": "scripts/main.ts", "text": "export function main(): void {\n  const x: number = \"a\";\n}\n" }));
    let problems = t.studio.call("build", json!({})).unwrap_err();
    assert_eq!((problems[0].file.as_deref(), problems[0].line), (Some("scripts/main.ts"), Some(2)), "{problems:?}");
    assert!(!built.join("scripts/old.ts").exists());
    assert!(!t.mod_dir().join("build/adc").exists());
}

#[test]
fn a_game_that_is_not_there_is_said_so() {
    let t = Temp::new("nogame");
    t.ok("set_setting", json!({ "name": "game", "value": t.dir.join("nowhere") }));
    assert_eq!(t.code("find_game", json!({})), "E_NOT_THE_GAME");
    // Any other folder, too.
    t.ok("set_setting", json!({ "name": "game", "value": t.dir }));
    assert_eq!(t.code("find_game", json!({})), "E_NOT_THE_GAME");
    // A data folder whose game was never built.
    std::fs::create_dir_all(t.dir.join("data/game")).unwrap();
    assert_eq!(t.code("find_game", json!({})), "E_GAME_NOT_BUILT");
    assert_eq!(t.code("game_command", json!({ "line": "quit" })), "E_NO_GAME_RUNS");
    assert_eq!(t.ok("game_state", json!({}))["running"], false);
}

/// A project of a stranger may have links where the Studio keeps what it makes; what they lead to is not the Studio's.
#[cfg(unix)]
#[test]
fn a_build_touches_nothing_outside_the_project() {
    for place in ["build", "build/mod", "build/mod/scripts", "build/cars"] {
        let t = Temp::new("links");
        let own = t.dir.join("own");
        fs::create_dir_all(own.join("mod/scripts")).unwrap();
        for file in ["letter.txt", "mod/letter.txt", "mod/scripts/main.ts"] {
            fs::write(own.join(file), "mine").unwrap();
        }
        let link = t.mod_dir().join(place);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&own, &link).unwrap();
        assert_eq!(t.code("build", json!({})), "E_PATH", "{place}");
        for file in ["letter.txt", "mod/letter.txt", "mod/scripts/main.ts"] {
            assert_eq!(fs::read_to_string(own.join(file)).ok().as_deref(), Some("mine"), "{file} behind {place}");
        }
        assert_eq!(fs::read_dir(&own).unwrap().count(), 2, "{place}");
    }
}

/// `build/cars/<id>/built.json` may come with the project too: its names are files beside it and no others.
#[test]
fn a_kept_car_brings_no_file_from_elsewhere() {
    let t = Temp::new("kept");
    t.ok("add_car", json!({ "id": "fox", "name": "Fox", "like": "s2000_99" }));
    fs::write(t.mod_dir().join("cars/fox/model.glb"), "no model").unwrap();
    let secret = t.dir.join("secret.txt");
    fs::write(&secret, "secret").unwrap();
    let hash = |bytes: &[u8]| gtcore::sha256_hex(bytes);
    let text = fs::read_to_string(t.mod_dir().join("cars/fox/car.toml")).unwrap();
    let key = hash(format!("{} {text}cars/fox/model.glb {}\n", env!("CARGO_PKG_VERSION"), hash(b"no model")).as_bytes());
    let kept = t.mod_dir().join("build/cars/fox");
    fs::create_dir_all(&kept).unwrap();
    for name in ["../../../../secret.txt", secret.to_str().unwrap()] {
        fs::write(kept.join("built.json"), json!({ "key": key, "files": [name], "warnings": [] }).to_string()).unwrap();
        // The list is not believed, so the model itself is read, and that is none.
        let problems = t.studio.call("build", json!({})).unwrap_err();
        assert!(problems[0].code.starts_with("E_IMPORT"), "{name}: {problems:?}");
    }
}

#[test]
fn a_script_may_register_a_tile_again() {
    let t = Temp::new("tiles");
    let script = r#"import { registerMenuTile, removeMenuTile } from "gtts:ui";
// registerMenuTile({ id: "shop", label: "Old" });
/* registerMenuTile({ id: "shop", label: "Older" }); */
export function main(): void {
  registerMenuTile({ id: "garage", label: "Garage // mine", onPress: () => {
    removeMenuTile("garage");
    registerMenuTile({ id: "garage", label: "Garage, open", onPress: () => {} });
  } });
}
"#;
    fs::write(t.mod_dir().join("scripts/main.ts"), script).unwrap();
    fs::write(t.mod_dir().join("scripts/other.ts"), script.replace("\"garage\"", "\"shop\"")).unwrap();
    let problems = t.studio.call("build", json!({})).err().unwrap_or_default();
    assert!(problems.iter().all(|p| !p.code.contains("TILE")), "{problems:?}");
}

#[test]
fn a_version_brought_back_is_a_step_like_any_other() {
    let t = Temp::new("versions");
    if std::process::Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let read = |file: &str| fs::read_to_string(t.mod_dir().join(file)).ok();
    t.ok("write_file", json!({ "file": "scripts/a.ts", "text": "first" }));
    // The first look at the versions makes the first one.
    let commit = t.ok("version_list", json!({}))["versions"][0]["id"].as_str().unwrap().to_string();
    t.ok("write_file", json!({ "file": "scripts/a.ts", "text": "second" }));
    t.ok("write_file", json!({ "file": "notes.txt", "text": "note" }));
    t.ok("version_restore", json!({ "commit": commit, "file": "scripts/a.ts" }));
    assert_eq!(read("scripts/a.ts").as_deref(), Some("first"));
    t.ok("undo", json!({}));
    assert_eq!((read("scripts/a.ts").as_deref(), read("notes.txt").as_deref()), (Some("second"), Some("note")));
}
