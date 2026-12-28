//! Changes to a project on the disk: undo loses nothing, and nothing leaves the project.

use std::fs;
use std::path::PathBuf;

use serde_json::json;
use studio_core::car::CarFile;
use studio_core::history::{self, commit, redo, undo};
use studio_core::set::{set, Key};
use studio_core::{car, files, project, Change};

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("studio-core-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        project::create(&dir, "my-mod", "My \"Mod\"", "me").unwrap();
        Temp(dir)
    }

    fn read(&self, file: &str) -> Option<String> {
        files::read_if(&self.0, file).unwrap().map(|b| String::from_utf8(b).unwrap())
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn steps_go_back_and_forth() {
    let t = Temp::new("steps");
    let p = &t.0;
    commit(p, "write_file", "", vec![Change::put("cars/fox/car.toml", "one"), Change::put("cars/fox/a.png", [0, 159])]).unwrap();
    commit(p, "write_file", "", vec![Change::put("cars/fox/car.toml", "two")]).unwrap();
    // Nothing new makes no step.
    assert!(commit(p, "write_file", "", vec![Change::put("cars/fox/car.toml", "two")]).unwrap().is_empty());
    commit(p, "remove", "", vec![Change::remove("cars/fox/car.toml"), Change::remove("cars/fox/a.png")]).unwrap();
    assert!(!p.join("cars/fox").exists());
    undo(p).unwrap();
    assert_eq!(fs::read(p.join("cars/fox/a.png")).unwrap(), [0, 159]);
    undo(p).unwrap();
    assert_eq!(t.read("cars/fox/car.toml").as_deref(), Some("one"));
    redo(p).unwrap();
    assert_eq!(t.read("cars/fox/car.toml").as_deref(), Some("two"));
    // A new change forgets what could have been done again.
    commit(p, "write_file", "", vec![Change::put("cars/fox/car.toml", "three")]).unwrap();
    assert_eq!(redo(p).unwrap_err().code, history::E_NOTHING_TO_REDO);
    for _ in 0..3 {
        undo(p).unwrap();
    }
    assert_eq!(undo(p).unwrap_err().code, history::E_NOTHING_TO_UNDO);
    assert_eq!(t.read("cars/fox/car.toml"), None);
}

#[test]
fn what_another_program_wrote_is_not_lost() {
    let t = Temp::new("outside");
    let p = &t.0;
    commit(p, "write_file", "", vec![Change::put("scripts/a.ts", "studio")]).unwrap();
    fs::write(p.join("scripts/a.ts"), "by hand").unwrap();
    assert_eq!(undo(p).unwrap().what, history::OUTSIDE);
    assert_eq!(t.read("scripts/a.ts").as_deref(), Some("studio"));
    redo(p).unwrap();
    assert_eq!(t.read("scripts/a.ts").as_deref(), Some("by hand"));
    undo(p).unwrap();
    undo(p).unwrap();
    assert_eq!(t.read("scripts/a.ts"), None);
    // Doing it again must not write over what stands there now.
    fs::write(p.join("scripts/a.ts"), "new").unwrap();
    assert_eq!(redo(p).unwrap_err().code, history::E_CHANGED_OUTSIDE);
    assert_eq!(t.read("scripts/a.ts").as_deref(), Some("new"));
}

#[test]
fn a_change_from_outside_leaves_the_steps_taken_back_where_they_are() {
    let t = Temp::new("outside-later");
    let p = &t.0;
    commit(p, "write_file", "", vec![Change::put("scripts/a.ts", "studio")]).unwrap();
    for n in 1..=3 {
        commit(p, "write_file", "", vec![Change::put(format!("notes/{n}.txt"), n.to_string())]).unwrap();
    }
    fs::write(p.join("scripts/a.ts"), "by hand").unwrap();
    let all = || (t.read("scripts/a.ts"), [1, 2, 3].map(|n| t.read(&format!("notes/{n}.txt"))));
    let before = all();
    for _ in 0..4 {
        undo(p).unwrap();
    }
    assert_eq!(t.read("scripts/a.ts").as_deref(), Some("studio"));
    for _ in 0..4 {
        redo(p).unwrap();
    }
    assert_eq!(all(), before);
}

#[test]
fn what_was_taken_back_comes_again_over_a_change_from_outside() {
    let t = Temp::new("outside-same");
    let p = &t.0;
    for text in ["one", "two"] {
        commit(p, "write_file", "", vec![Change::put("scripts/a.ts", text)]).unwrap();
    }
    undo(p).unwrap();
    fs::write(p.join("scripts/a.ts"), "by hand").unwrap();
    undo(p).unwrap();
    let mut seen = vec![t.read("scripts/a.ts").unwrap()];
    while redo(p).is_ok() {
        seen.push(t.read("scripts/a.ts").unwrap());
    }
    assert_eq!(seen, ["one", "by hand", "two"]);
}

#[test]
fn a_step_happens_whole_or_not_at_all() {
    let t = Temp::new("whole");
    let p = &t.0;
    fs::create_dir_all(p.join("pictures/x.png")).unwrap();
    let changes = vec![Change::put("a.txt", "a"), Change::put("mod.toml/b", "b")];
    assert!(commit(p, "x", "", changes).is_err());
    assert_eq!(t.read("a.txt"), None);
    assert!(history::steps(p).steps.is_empty());
}

#[test]
fn no_path_leaves_the_project() {
    let t = Temp::new("paths");
    let p = &t.0;
    for file in ["../x", "/etc/passwd", "a/../../x", "C:\\x", "a\\b", "", "build/x", ".studio/lock", ".GIT/config", "a//b", "con", "x\n"] {
        assert!(commit(p, "x", "", vec![Change::put(file, "x")]).is_err(), "{file:?}");
    }
    #[cfg(unix)]
    {
        let outside = p.with_extension("outside");
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret"), "s").unwrap();
        std::os::unix::fs::symlink(&outside, p.join("pictures")).unwrap();
        assert!(commit(p, "x", "", vec![Change::put("pictures/x", "x")]).is_err());
        assert!(files::read(p, "pictures/secret").is_err());
        assert!(files::list(p).unwrap().iter().all(|f| !f.file.contains("secret")));
        fs::remove_dir_all(&outside).unwrap();
    }
}

#[test]
fn a_car_file_is_checked_as_a_whole() {
    let file = "cars/fox/car.toml";
    let text = car::new_text("The \"Fox\"", "s2000_99", None);
    let car = CarFile::parse(file, &text).unwrap();
    assert_eq!((car.car.name.as_str(), car.fit.scale), ("The \"Fox\"", 1.0));

    let key = |names: &[&str]| names.iter().map(|n| Key::Name(n.to_string())).collect::<Vec<_>>();
    let good = [
        (key(&["wheels", "fl"]), json!({ "centre": [0.74, 0.3, 1], "radius": 0.3, "parts": ["Wheel.FL"] })),
        (key(&["parts", "wind screen.001"]), json!("glass")),
        (key(&["fit", "scale"]), json!(0.01)),
        (key(&["colours"]), json!([{ "name": "Red", "colour": "#ff0000" }])),
        (key(&["materials", "Paint", "kind"]), json!("paint")),
        (key(&["data", "power"]), json!(300)),
    ];
    let mut whole = text;
    for (key, value) in good {
        whole = set(file, &whole, &key, &value).unwrap();
        CarFile::parse(file, &whole).unwrap_or_else(|e| panic!("{key:?}: {e:?}\n{whole}"));
    }
    let bad = [
        (key(&["fit", "scale"]), json!(0)),
        (key(&["fit", "scale"]), json!("big")),
        (key(&["wheels", "fl", "radius"]), json!(-1)),
        (key(&["wheels", "fm"]), json!({ "centre": [0, 0, 0], "radius": 0.3 })),
        (key(&["parts", "x"]), json!("wing")),
        (key(&["car", "like"]), json!("../x")),
        (key(&["materials", "Paint", "colour"]), json!("red")),
    ];
    for (key, value) in bad {
        let text = set(file, &whole, &key, &value).unwrap();
        assert!(CarFile::parse(file, &text).is_err(), "{key:?} {value}");
    }
}
