//! `picture_at` and `find_picture` against a stand-in for the running game, over the connection a real one has.
#![cfg(unix)]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use studio_app::Studio;

const PAINT: &str = r#"[{"name":"p-0123456789abcdef-00ff03","palette":"p-0123456789abcdef-00ff03-64x64","key":"64x64-0123456789abcdef","width":64,"height":64},{"why":"text","key":"32x32-0123456789abcdef","width":32,"height":32}]"#;

struct Game {
    dir: PathBuf,
    studio: Studio,
    said: Arc<Mutex<Vec<String>>>,
    _lock: File,
}

impl Game {
    /// A game that an earlier Studio left running; `answer` is what it says to each line.
    fn new(name: &str, mut answer: impl FnMut(&str) -> String + Send + 'static) -> Game {
        let dir = std::env::temp_dir().join(format!("studio-find-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let (link, lock) = (dir.join("game"), dir.join("lock"));
        let held = File::create(&lock).unwrap();
        held.lock().unwrap();
        let note = json!({ "link_name": link, "secret": "s3cret", "lock": lock, "log": dir.join("log"), "printed": dir.join("out") });
        fs::write(home.join("running-game.json"), note.to_string()).unwrap();
        let listener = UnixListener::bind(&link).unwrap();
        let said = Arc::new(Mutex::new(Vec::new()));
        let heard = said.clone();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for line in BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok) {
                let reply = if line == "auth s3cret" { "ok".into() } else { answer(&line) };
                heard.lock().unwrap().push(line);
                writeln!(stream, "{reply}").unwrap();
            }
        });
        Game { studio: Studio::new(Some(home)), dir, said, _lock: held }
    }

    fn code(&self, name: &str, fields: Value) -> String {
        self.studio.call(name, fields).unwrap_err()[0].code.clone()
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_place_of_the_screen_gives_the_names_to_replace() {
    let game = Game::new("place", |line| if line == "find 10 20" { format!("ok {PAINT}") } else { "error: find <x 0..479> <y 0..271>".into() });
    let found = game.studio.call("picture_at", json!({ "x": 10, "y": 20 })).unwrap();
    assert_eq!(found[0]["name"], "p-0123456789abcdef-00ff03");
    assert_eq!((&found[1]["name"], &found[1]["why"]), (&Value::Null, &json!("text")));
    assert_eq!(game.code("picture_at", json!({ "x": 500, "y": 20 })), "E_GAME_SAID");
}

#[test]
fn the_next_click_is_waited_for() {
    let mut asked = 0;
    let game = Game::new("click", move |line| match line {
        "find click" => "ok 5".into(),
        "find" => {
            asked += 1;
            if asked < 4 { "ok waiting".into() } else { format!("ok {PAINT}") }
        }
        _ => "error: unknown command".into(),
    });
    let found = game.studio.call("find_picture", json!({})).unwrap();
    assert_eq!(found[0]["key"], "64x64-0123456789abcdef");
    assert_eq!(game.said.lock().unwrap()[1..], ["find click", "find", "find", "find", "find"]);
}

#[test]
fn a_search_ends_without_a_click() {
    let game = Game::new("late", |line| if line == "find" { "ok waiting".into() } else { "ok 5".into() });
    assert_eq!(game.code("find_picture", json!({ "seconds": 1 })), "E_NO_CLICK");
    assert_eq!(game.said.lock().unwrap().last().unwrap(), "find off", "the next click is the game's again");

    // Ended from another place, while it waits.
    let off = Arc::new(Mutex::new(false));
    let ended = off.clone();
    let game = Game::new("ended", move |line| {
        let mut off = ended.lock().unwrap();
        *off |= line == "find off";
        if line == "find" && !*off { "ok waiting".into() } else if line == "find" { "ok off".into() } else { "ok 5".into() }
    });
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| game.code("find_picture", json!({ "seconds": 60 })));
        std::thread::sleep(Duration::from_millis(400));
        game.studio.call("find_picture_stop", json!({})).unwrap();
        assert_eq!(waits.join().unwrap(), "E_NO_CLICK");
    });
}

#[test]
fn an_older_game_and_none_are_said() {
    let game = Game::new("old", |line| format!("error: unknown command {}", line.split(' ').next().unwrap()));
    assert_eq!(game.code("find_picture", json!({})), "E_GAME_OLD");
    assert_eq!(game.code("picture_at", json!({ "x": 1, "y": 1 })), "E_GAME_OLD");
    let dir = std::env::temp_dir().join(format!("studio-find-{}-none", std::process::id()));
    let none = Studio::new(Some(dir.clone()));
    assert_eq!(none.call("find_picture", json!({})).unwrap_err()[0].code, "E_NO_GAME_RUNS");
    let _ = fs::remove_dir_all(dir);
}
