//! SVG pictures of a mod are drawn by the locked-in helper, for the page's thumbnails and for the build.

use std::fs;
use std::process::Command;

use serde_json::Value;

#[test]
fn a_hostile_svg_is_a_problem_of_that_file_and_a_good_one_is_built() {
    let dir = std::env::temp_dir().join(format!("gtstudio-{}-svg", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let project = dir.join("mod");
    let run = |args: &[&str]| -> (Value, Option<i32>) {
        let out = Command::new(env!("CARGO_BIN_EXE_gtstudio"))
            .env("GT_STUDIO_HOME", dir.join("home"))
            .arg("--project")
            .arg(&project)
            .args(args)
            .output()
            .unwrap();
        (serde_json::from_slice(&out.stdout).unwrap_or(Value::Null), out.status.code())
    };
    let (made, _) = run(&["new_project", "--folder", project.to_str().unwrap(), "--id", "my-mod", "--name", "M", "--author", "me"]);
    assert_eq!(made["ok"], true, "{made}");
    let svg = |body: &str| format!("<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32'>{body}</svg>");
    fs::create_dir_all(project.join("pictures")).unwrap();
    fs::write(project.join("pictures/logo.svg"), svg("<rect width='9' height='9' fill='red'/>")).unwrap();
    // Nested so deeply that reading it overflowed the stack and ended the whole program.
    let deep = svg(&format!("{}<rect width='9' height='9'/>{}", "<g>".repeat(5000), "</g>".repeat(5000)));
    fs::write(project.join("pictures/deep.svg"), deep).unwrap();

    let (thumb, code) = run(&["picture_thumb", "--file", "pictures/deep.svg"]);
    assert_eq!((thumb["ok"].as_bool(), code), (Some(false), Some(1)), "{thumb}");
    let (built, code) = run(&["build"]);
    assert_eq!((built["ok"].as_bool(), code), (Some(false), Some(1)), "{built}");
    assert!(built.to_string().contains("pictures/deep.svg"), "{built}");

    fs::remove_file(project.join("pictures/deep.svg")).unwrap();
    let (built, _) = run(&["build"]);
    assert_eq!(built["ok"], true, "{built}");
    // The finished mod has the drawing, and no SVG for `gtmod` to draw again in the Studio.
    let drawn = fs::read(project.join("build/mod/pictures/logo.png")).unwrap();
    assert!(drawn.starts_with(b"\x89PNG"));
    assert!(!project.join("build/mod/pictures/logo.svg").exists());
    fs::remove_dir_all(&dir).unwrap();
}
