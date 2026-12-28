use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use studio_champ::{CarInfo, ChampionshipData, Lists, courses, load, parts, to_script, ScriptParts};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct ModDir(PathBuf);

impl ModDir {
    fn new(name: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("studio-champ-build-{}-{n}-{name}", std::process::id()));
        fs::create_dir_all(path.join("scripts")).unwrap();
        fs::create_dir_all(path.join("championships")).unwrap();
        fs::write(path.join("mod.toml"), format!("id = \"studio-champ-{name}\"\nname = \"Studio Champ Test\"\nversion = \"1.0.0\"\nauthor = \"Studio Test\"\ndescription = \"Generated championship build test\"\ngame = \"UCES01245@2.00\"\napi = \"^1.2\"\n")).unwrap();
        Self(path)
    }

    fn championship(&self, id: &str, source: &str) -> ChampionshipData {
        let path = self.0.join("championships").join(format!("{id}.toml"));
        fs::write(&path, source).unwrap();
        load(path).unwrap()
    }

    fn script(&self, script: &str) {
        fs::write(self.0.join("scripts/main.ts"), script).unwrap();
    }
}

impl Drop for ModDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn car(id: &str, maker: &str, colours: u32) -> CarInfo {
    CarInfo { id: id.into(), maker: maker.into(), colours }
}

fn catalog() -> (Vec<CarInfo>, Vec<String>, Vec<String>) {
    (
        vec![
            car("s2000_99", "honda", 3),
            car("integra_r_98", "honda", 2),
            car("amuse_s2000_04", "honda", 2),
            car("ac_427_sc_66", "ac", 4),
            car("elise_111r_04", "lotus", 2),
        ],
        courses().into_iter().map(|course| course.id).collect(),
        vec!["cup".into()],
    )
}

fn lists<'a>(cars: &'a [CarInfo], courses: &'a [String], pictures: &'a [String]) -> Lists<'a> {
    Lists { cars: Some(cars), courses, pictures: Some(pictures) }
}

fn source(rounds: usize) -> String {
    let mut source = String::from("name = \"Build Cup\"\ndescription = \"All supported prizes\"\npicture = \"cup\"\npoints = [10, 6, 4, 2]\nentry_fee = 100\nrepeat = \"always\"\n\n[entry]\nmakers = [\"honda\"]\nmax_power_ps = 300\n\n");
    for round in 0..rounds {
        source.push_str(&format!("[[rounds]]\ncourse = \"autumn_ps2\"\nreverse = {}\nlaps = {}\n", round % 2 == 1, round + 1));
        for opponent in 0..3 {
            let car = ["s2000_99", "integra_r_98", "amuse_s2000_04"][opponent];
            source.push_str(&format!("[[rounds.opponents]]\ncar = \"{car}\"\nskill = {}\ncolour = 0\n", 40 + opponent * 10));
        }
    }
    source.push_str("[[prizes]]\ncredits = 1000\ncar = \"ac_427_sc_66\"\n[[prizes]]\ncredits = 500\n[[prizes]]\ncar = \"s2000_99\"\n[[prizes]]\ncredits = 100\ncar = \"integra_r_98\"\n");
    source
}

fn build(dir: &Path) {
    let binary = std::env::var("GTMOD_BIN").expect("set GTMOD_BIN to a built gtmod");
    let output = Command::new(binary)
        .arg("build")
        .arg(dir)
        .arg("--json")
        .current_dir(dir)
        .output()
        .expect("run gtmod");
    assert!(
        output.status.success(),
        "gtmod build failed for {}\nstdout:\n{}\nstderr:\n{}",
        dir.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

fn build_generated(name: &str, rounds: usize) {
    let dir = ModDir::new(name);
    let championship = dir.championship("cup", &source(rounds));
    let (cars, courses, pictures) = catalog();
    let script = to_script(std::slice::from_ref(&championship), &lists(&cars, &courses, &pictures));
    dir.script(&script);
    build(&dir.0);
}

#[test]
#[ignore = "requires GTMOD_BIN"]
fn one_round_with_all_supported_prizes_builds() {
    build_generated("one", 1);
}

#[test]
#[ignore = "requires GTMOD_BIN"]
fn five_rounds_with_all_supported_prizes_builds() {
    build_generated("five", 5);
}

#[test]
#[ignore = "requires GTMOD_BIN"]
fn escaped_text_builds() {
    let dir = ModDir::new("escaping");
    let source = "name = \"Cup \\\"Q\\\" \\\\ ☃\"\ndescription = \"first\\nsecond ☃ \\\"quoted\\\"\"\npicture = \"cup\"\ndrivers = [\"Zoë \\\"Z\\\"\"]\npoints = [10]\nrounds = [{ course = \"autumn_ps2\", laps = 1, opponents = [] }]\nprizes = []\n";
    let championship = dir.championship("cup", source);
    let (cars, courses, pictures) = catalog();
    let script = to_script(std::slice::from_ref(&championship), &lists(&cars, &courses, &pictures));
    dir.script(&script);
    build(&dir.0);
}

fn render(parts: &ScriptParts) -> String {
    let mut out = String::new();
    for (module, names) in &parts.imports {
        out.push_str(&format!("import {{ {} }} from \"{module}\";\n", names.iter().cloned().collect::<Vec<_>>().join(", ")));
    }
    out.push('\n');
    out.push_str(&parts.declarations);
    out.push_str("\nexport function main(): void {\n");
    out.push_str(&parts.main_body);
    out.push_str("}\n");
    out
}

#[test]
#[ignore = "requires GTMOD_BIN"]
fn generated_parts_and_own_code_share_one_main() {
    let dir = ModDir::new("parts");
    let first = dir.championship("one", &source(1).replace("Build Cup", "One"));
    let second = dir.championship("two", &source(1).replace("Build Cup", "Two"));
    let (cars, courses, pictures) = catalog();
    let mut generated = parts(&[first, second], &lists(&cars, &courses, &pictures)).unwrap();
    generated.declarations.push_str("\nfunction own_part(): void {\n}\n");
    generated.main_body.push_str("  own_part();\n");
    dir.script(&render(&generated));
    build(&dir.0);
}

#[test]
#[ignore = "requires GTMOD_BIN"]
fn independent_file_with_two_championships_builds() {
    let dir = ModDir::new("independent");
    let first = dir.championship("one", &source(1).replace("Build Cup", "One"));
    let second = dir.championship("two", &source(1).replace("Build Cup", "Two"));
    let (cars, courses, pictures) = catalog();
    let script = to_script(&[first, second], &lists(&cars, &courses, &pictures));
    dir.script(&script);
    build(&dir.0);
}
