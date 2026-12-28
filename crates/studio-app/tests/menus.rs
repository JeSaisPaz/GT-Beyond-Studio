//! The menu area: pages, their blocks, the tile and the finished script.

use std::fs;
use std::path::PathBuf;

use base64::Engine as _;
use serde_json::{json, Value};
use studio_app::Studio;

struct Temp {
    dir: PathBuf,
    studio: Studio,
}

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("studio-menus-app-{}-{name}", std::process::id()));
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

    fn page(&self, name: &str) -> Value {
        let info = self.ok("read_pages", json!({}));
        info["pages"].as_array().unwrap().iter().find(|page| page["name"] == name).cloned().unwrap_or(Value::Null)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_page_with_every_block_is_made_changed_and_built() {
    let t = Temp::new("all");
    fs::create_dir_all(t.mod_dir().join("pictures")).unwrap();
    let logo = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
        .unwrap();
    fs::write(t.mod_dir().join("pictures/logo.png"), logo).unwrap();
    t.ok("add_page", json!({ "name": "main", "title": "Main" }));
    assert_eq!(t.code("add_page", json!({ "name": "main", "title": "Again" })), "E_MENU_PAGE_EXISTS");
    assert!(t.mod_dir().join("menus/main.toml").is_file());

    for kind in [
        "button", "toggle", "choice", "slider", "input", "label", "heading", "gap", "picture",
        "progress", "table", "cars", "canvas", "seek", "icons",
    ] {
        t.ok("add_item", json!({ "page": "main", "kind": kind, "text": format!("Block {kind}"), "picture": "logo" }));
    }
    let main = t.page("main");
    assert_eq!(main["page"]["items"].as_array().unwrap().len(), 15);
    assert!(main["layout"].as_array().unwrap().len() > 15, "the game's layout gives rows for the blocks");
    assert_eq!(main["problems"], json!([]));

    // Move a block down and back; change one whole; remove one.
    t.ok("move_item", json!({ "page": "main", "from": 0, "to": 14 }));
    let moved = t.page("main");
    assert_eq!(moved["page"]["items"][14]["kind"], "button");
    assert_eq!(moved["page"]["items"][0]["kind"], "toggle");
    t.ok("move_item", json!({ "page": "main", "from": 14, "to": 0 }));
    let mut item = t.page("main")["page"]["items"][0].clone();
    item["text"] = json!("Open details");
    item["action"] = json!({ "kind": "message", "text": "Hello there" });
    t.ok("change_item", json!({ "page": "main", "index": 0, "item": item }));
    assert_eq!(t.page("main")["page"]["items"][0]["text"], "Open details");
    assert_eq!(t.page("main")["page"]["items"][0]["action"]["kind"], "message");
    // An item that breaks the page is refused and the page stays as it was.
    let mut wrong = t.page("main")["page"]["items"][0].clone();
    wrong["action"] = json!({ "kind": "message", "text": "" });
    assert!(!t.studio.call("change_item", json!({ "page": "main", "index": 0, "item": wrong })).is_ok());
    assert_eq!(t.page("main")["page"]["items"][0]["action"]["kind"], "message");
    t.ok("remove_item", json!({ "page": "main", "index": 14 }));
    assert_eq!(t.page("main")["page"]["items"].as_array().unwrap().len(), 14);

    // The main menu tile.
    t.ok("set_tile", json!({ "page": "main", "title": "Start here", "subtitle": "Every block", "picture": "logo" }));
    assert_eq!(t.page("main")["page"]["tile"]["title"], "Start here");

    // Links follow a renamed page.
    t.ok("add_page", json!({ "name": "details", "title": "Details" }));
    t.ok("add_item", json!({ "page": "details", "kind": "button", "text": "Back" }));
    let mut opener = t.page("main")["page"]["items"][0].clone();
    opener["action"] = json!({ "kind": "open_page", "page": "details" });
    t.ok("change_item", json!({ "page": "main", "index": 0, "item": opener }));
    t.ok("rename_page", json!({ "page": "details", "title": "More details", "name": "more" }));
    assert!(!t.mod_dir().join("menus/details.toml").exists());
    assert!(t.mod_dir().join("menus/more.toml").is_file());
    assert_eq!(t.page("main")["page"]["items"][0]["action"]["page"], "more");
    assert_eq!(t.page("more")["page"]["title"], "More details");

    // A copy, and taking a page out, and undo.
    t.ok("copy_page", json!({ "page": "more", "to": "more_copy" }));
    assert_eq!(t.page("more_copy")["page"]["items"][0]["text"], "Back");
    t.ok("remove_page", json!({ "page": "more_copy" }));
    assert!(t.page("more_copy").is_null());
    t.ok("undo", json!({}));
    assert!(!t.page("more_copy").is_null());

    // The finished mod has one script with the pages.
    let node = std::process::Command::new(studio_core::kit::node()).arg("--version").output();
    if node.is_err() || !studio_core::kit::root().join("tools/gtts/gtts.mjs").is_file() {
        eprintln!("skipped build: no node or no script compiler");
        return;
    }
    t.ok("build", json!({}));
    let script = fs::read_to_string(t.mod_dir().join("build/mod/scripts/studio/menus.ts")).unwrap();
    assert!(script.contains("openPage"));
    assert!(script.contains("kind: \"button\""));
}

#[test]
fn a_picture_block_takes_the_shape_of_its_picture_and_says_its_size() {
    let t = Temp::new("picture-size");
    fs::create_dir_all(t.mod_dir().join("pictures")).unwrap();
    // A wide banner: 480 x 136.
    let banner = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAeAAAACICAIAAACwZq9BAAAA1UlEQVR42u3BMQEAAADCoPVPbQ0PoAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAIBXA/2mAAEl6ANzAAAAAElFTkSuQmCC")
        .unwrap();
    fs::write(t.mod_dir().join("pictures/banner.png"), banner).unwrap();
    t.ok("add_page", json!({ "name": "main", "title": "Main" }));
    let done = t.ok("add_item", json!({ "page": "main", "kind": "picture", "picture": "banner", "text": "ignored" }));
    assert_eq!(done["width"], 440, "{done}");
    assert_eq!(done["height"], 125, "{done}");
    assert_eq!(done["size"], json!({ "width": 440, "height": 125 }), "{done}");
    let page = t.page("main");
    assert_eq!(page["page"]["items"][0]["height"], 125, "{page}");
    let rect = page["layout"].as_array().unwrap().iter().find(|r| r["item"] == 0 && r["part"] == "picture").unwrap();
    assert_eq!((&rect["width"], &rect["height"]), (&json!(440.0), &json!(125.0)), "{page}");
    // A square picture does not grow past the 200 dots a page shows without scrolling.
    let square = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAQAAAAEACAIAAADTED8xAAAA1UlEQVR42u3BMQEAAADCoPVP7WULoAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAACAGwEtAAGey8LtAAAAAElFTkSuQmCC")
        .unwrap();
    fs::write(t.mod_dir().join("pictures/square.png"), square).unwrap();
    let done = t.ok("add_item", json!({ "page": "main", "kind": "picture", "picture": "square" }));
    assert_eq!((&done["width"], &done["height"]), (&json!(200), &json!(200)), "{done}");
    // The width of a picture block is honored by the layout the game follows.
    let mut first = t.page("main")["page"]["items"][0].clone();
    first["width"] = json!(320);
    t.ok("change_item", json!({ "page": "main", "index": 0, "item": first }));
    let page = t.page("main");
    let rect = page["layout"].as_array().unwrap().iter().find(|r| r["item"] == 0 && r["part"] == "picture").unwrap();
    assert_eq!(rect["width"], 320.0, "{page}");
    t.ok("check", json!({}));
}

#[test]
fn a_new_picture_block_starts_empty() {
    let t = Temp::new("empty-picture");
    t.ok("add_page", json!({ "name": "main", "title": "Main" }));
    let done = t.ok("add_item", json!({ "page": "main", "kind": "picture" }));
    assert_eq!(done["height"], 100, "{done}");
    let page = t.page("main");
    let item = &page["page"]["items"][0];
    assert!(item.get("picture").is_none_or(Value::is_null), "{page}");
    assert!(page["problems"][0]["message"].as_str().unwrap().contains("Choose a picture"), "{page}");
    assert!(!page.to_string().contains("logo"), "{page}");
}

#[test]
fn a_page_with_a_missing_picture_is_reported() {
    let t = Temp::new("missing-picture");
    t.ok("add_page", json!({ "name": "main", "title": "Main" }));
    t.ok("set_tile", json!({ "page": "main", "title": "Main", "picture": "missing" }));
    let page = t.page("main");
    let problems = page["problems"].as_array().unwrap();
    assert!(problems.iter().any(|p| p["message"].as_str().unwrap_or("").contains("no picture 'missing'")), "{page}");
    let problems = t.studio.call("build", json!({})).expect_err("missing picture");
    assert!(problems.iter().any(|p| p.message.contains("no picture 'missing'")), "{problems:?}");
}
