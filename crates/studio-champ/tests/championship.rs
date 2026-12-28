use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use studio_champ::{CarInfo, ChampionshipData, Lists, courses, check, load, parse, parts, save, tiles, try_to_script};

static NEXT: AtomicU64 = AtomicU64::new(0);

fn temp_path(name: &str) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("studio-champ-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn load_named(name: &str, source: &str) -> ChampionshipData {
    let path = temp_path(name);
    fs::write(&path, source).unwrap();
    let loaded = load(&path);
    let _ = fs::remove_dir_all(path.parent().unwrap());
    loaded.unwrap()
}

fn load_source(source: &str) -> ChampionshipData {
    load_named("cup.toml", source)
}

fn car(id: &str, maker: &str, colours: u32) -> CarInfo {
    CarInfo { id: id.into(), maker: maker.into(), colours }
}

fn cars() -> Vec<CarInfo> {
    vec![
        car("s2000_99", "honda", 3),
        car("integra_r_98", "honda", 2),
        car("amuse_s2000_04", "honda", 2),
        car("ac_427_sc_66", "ac", 4),
        car("elise_111r_04", "lotus", 2),
    ]
}

fn course_ids() -> Vec<String> {
    courses().into_iter().map(|course| course.id).collect()
}

fn pictures() -> Vec<String> {
    vec!["cup".into(), "logo".into()]
}

fn lists<'a>(cars: &'a [CarInfo], courses: &'a [String], pictures: &'a [String]) -> Lists<'a> {
    Lists { cars: Some(cars), courses, pictures: Some(pictures) }
}

const VALID: &str = r#"# Autumn championship
name = "Autumn Cup"
description = "Three rounds"
picture = "cup"
drivers = ["A. Rossi"]
entry_fee = 5000
repeat = "always"
points = [10, 6, 4, 2]

[entry]
cars = ["s2000_99"]
makers = ["lotus"]
max_power_ps = 280

[[rounds]]
course = "autumn_ps2"
reverse = true
laps = 2
player_car = "s2000_99"

[[rounds.opponents]]
car = "integra_r_98"
skill = 40
colour = 1

[[prizes]]
credits = 60000
car = "amuse_s2000_04"

[[prizes]]
credits = 30000
"#;

#[test]
fn loads_the_championship_data() {
    let championship = load_source(VALID);
    let data = championship.clone();
    assert_eq!(championship.id(), "cup");
    assert_eq!(data.name, "Autumn Cup");
    assert_eq!(data.description.as_deref(), Some("Three rounds"));
    assert_eq!(data.rounds.len(), 1);
    assert!(data.rounds[0].reverse);
    assert_eq!(data.rounds[0].opponents[0].car, "integra_r_98");
    assert_eq!(data.rounds[0].opponents[0].colour, Some(1));
    assert_eq!(data.entry.makers.as_deref(), Some(&["lotus".to_string()][..]));
    assert_eq!(data.prizes[0].credits, Some(60000));
    assert_eq!(data.prizes[0].car.as_deref(), Some("amuse_s2000_04"));
}

#[test]
fn save_keeps_comments_and_the_authors_order() {
    let path = temp_path("save.toml");
    let source = "# leading note\npoints = [10, 6] # points note\nname = \"Old\" # name note\ndescription = \"Keep me\"\npicture = \"cup\"\nrounds = []\nprizes = []\n";
    fs::write(&path, source).unwrap();
    let championship = load(&path).unwrap();
    save(&championship, &path).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    let _ = fs::remove_file(path);
    assert_eq!(saved, source);
}

#[test]
fn course_list_uses_the_manual_names_and_reverse_ids() {
    let all = courses();
    let autumn = all.iter().find(|course| course.id == "autumn_ps2").unwrap();
    assert_eq!(autumn.name, "Autumn Ring");
    assert!(!autumn.reverse);
    let reverse = all.iter().find(|course| course.id == "r_autumn_ps2").unwrap();
    assert_eq!(reverse.name, "Autumn Ring (reverse)");
    assert!(reverse.reverse);
    assert!(all.iter().any(|course| course.name == "Cathedral Rocks trail Ⅰ"));
    assert!(!all.iter().any(|course| course.id == "r_montecarlo_ps2"));
}

#[test]
fn valid_championship_checks_and_generates() {
    let championship = load_source(VALID);
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    let lists = lists(&cars, &courses, &pictures);
    assert_eq!(check(&championship, &lists), Vec::new());
    let script = try_to_script(std::slice::from_ref(&championship), &lists).unwrap();
    assert!(script.contains("defineChampionship({"));
    assert!(script.contains("courseId: \"r_autumn_ps2\""));
    assert!(script.contains("registerMenuTile({"));
    assert!(script.contains("if (!registered.ok)"), "tile registration failures must be logged");
    assert_eq!(tiles(std::slice::from_ref(&championship)), vec!["cup"]);
    assert!(script.contains("elise_111r_04"), "the lotus maker must expand to its car");
    assert!(!script.contains("makers:"));
}

#[test]
fn one_and_five_round_championships_accept_all_supported_prizes() {
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    let lists = lists(&cars, &courses, &pictures);
    for count in [1, 5] {
        let mut source = String::from("name = \"Cup\"\ndescription = \"All prizes\"\npicture = \"cup\"\npoints = [10, 6, 4, 2]\n");
        for round in 0..count {
            source.push_str(&format!("[[rounds]]\ncourse = \"autumn_ps2\"\nlaps = {}\n[[rounds.opponents]]\ncar = \"s2000_99\"\nskill = 50\n", round + 1));
        }
        source.push_str("[[prizes]]\ncredits = 1000\ncar = \"ac_427_sc_66\"\n[[prizes]]\ncredits = 500\n[[prizes]]\ncar = \"s2000_99\"\n[[prizes]]\ncredits = 100\ncar = \"integra_r_98\"\n");
        let championship = load_source(&source);
        assert_eq!(check(&championship, &lists), Vec::new(), "{count} rounds");
        assert!(try_to_script(std::slice::from_ref(&championship), &lists).is_ok(), "{count} rounds");
    }
}

#[test]
fn generator_escapes_quotes_slashes_newlines_and_unicode() {
    let source = "name = \"Cup \\\"quoted\\\" \\\\ slash\"\ndescription = \"first\\nsecond ☃\"\npicture = \"cup\"\npoints = [10]\nrounds = [{ course = \"autumn_ps2\", laps = 1, opponents = [] }]\nprizes = []\n";
    let championship = load_source(source);
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    let script = try_to_script(std::slice::from_ref(&championship), &lists(&cars, &courses, &pictures)).unwrap();
    assert!(script.contains("name: \"Cup \\\"quoted\\\" \\\\ slash\""));
    assert!(script.contains("subtitle: \"first\\nsecond ☃\""));
}

#[test]
fn rejects_values_outside_each_library_limit_with_a_location() {
    let cases: Vec<(&str, String, &str)> = vec![
        ("empty name", VALID.replace("name = \"Autumn Cup\"", "name = \"\""), "name"),
        ("blank tile title", VALID.replace("name = \"Autumn Cup\"", "name = \"   \""), "tile"),
        ("long tile title", VALID.replace("name = \"Autumn Cup\"", &format!("name = \"{}\"", "x".repeat(33))), "32"),
        ("long championship name", VALID.replace("name = \"Autumn Cup\"", &format!("name = \"{}\"", "x".repeat(65))), "64"),
        ("long description", VALID.replace("description = \"Three rounds\"", &format!("description = \"{}\"", "x".repeat(41))), "40"),
        ("bad picture id", VALID.replace("picture = \"cup\"", "picture = \"Bad!\""), "picture"),
        ("unknown picture", VALID.replace("picture = \"cup\"", "picture = \"missing\""), "missing"),
        ("zero laps", VALID.replace("laps = 2", "laps = 0"), "1 to 99"),
        ("too many laps", VALID.replace("laps = 2", "laps = 100"), "1 to 99"),
        ("bad skill", VALID.replace("skill = 40", "skill = 101"), "0 to 100"),
        ("negative colour", VALID.replace("colour = 1", "colour = -1"), "colour"),
        ("unknown colour", VALID.replace("colour = 1", "colour = 2"), "colour"),
        ("unknown opponent car", VALID.replace("car = \"integra_r_98\"", "car = \"missing\""), "missing"),
        ("unknown lent car", VALID.replace("player_car = \"s2000_99\"", "player_car = \"missing\""), "missing"),
        ("unknown course", VALID.replace("course = \"autumn_ps2\"", "course = \"moon\""), "course"),
        ("unknown reverse course", VALID.replace("course = \"autumn_ps2\"", "course = \"montecarlo_ps2\""), "course"),
        ("empty points", VALID.replace("points = [10, 6, 4, 2]", "points = []"), "points"),
        ("too many points", VALID.replace("points = [10, 6, 4, 2]", "points = [10, 6, 4, 2, 1]"), "1 to 4"),
        ("negative points", VALID.replace("points = [10, 6, 4, 2]", "points = [-1]"), "0 to 100000"),
        ("too many points value", VALID.replace("points = [10, 6, 4, 2]", "points = [100001]"), "0 to 100000"),
        ("negative fee", VALID.replace("entry_fee = 5000", "entry_fee = -1"), "0 to 99000000"),
        ("large fee", VALID.replace("entry_fee = 5000", "entry_fee = 99000001"), "0 to 99000000"),
        ("zero power", VALID.replace("max_power_ps = 280", "max_power_ps = 0"), "1 to 9999"),
        ("large power", VALID.replace("max_power_ps = 280", "max_power_ps = 10000"), "1 to 9999"),
        ("unknown entry car", VALID.replace("cars = [\"s2000_99\"]", "cars = [\"missing\"]"), "missing"),
        ("unknown maker", VALID.replace("makers = [\"lotus\"]", "makers = [\"missing\"]"), "maker"),
        ("negative prize", VALID.replace("credits = 60000", "credits = -1"), "0 to 99000000"),
        ("large prize", VALID.replace("credits = 60000", "credits = 99000001"), "0 to 99000000"),
        ("unknown prize car", VALID.replace("car = \"amuse_s2000_04\"", "car = \"missing\""), "missing"),
        ("empty driver", VALID.replace("drivers = [\"A. Rossi\"]", "drivers = [\"\"]"), "driver"),
        ("long driver", VALID.replace("drivers = [\"A. Rossi\"]", &format!("drivers = [\"{}\"]", "x".repeat(32))), "31"),
    ];
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    let lists = lists(&cars, &courses, &pictures);
    for (name, source, expected) in cases {
        let championship = load_source(&source);
        let diagnostics = check(&championship, &lists);
        assert!(!diagnostics.is_empty(), "{name}: no error");
        assert!(diagnostics.iter().any(|d| d.message.contains(expected)), "{name}: {diagnostics:?}");
        assert!(diagnostics.iter().all(|d| d.line.unwrap_or(0) > 0 && d.column.unwrap_or(0) > 0), "{name}: no location");
    }
}

#[test]
fn rejects_too_many_rounds_opponents_prizes_and_drivers() {
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    let lists = lists(&cars, &courses, &pictures);
    let rounds = (0..31).map(|_| "[[rounds]]\ncourse = \"autumn_ps2\"\nlaps = 1\nopponents = []\n").collect::<String>();
    let opponents = (0..4).map(|_| "[[rounds.opponents]]\ncar = \"s2000_99\"\nskill = 50\n").collect::<String>();
    let prizes = (0..5).map(|_| "[[prizes]]\ncredits = 1\n").collect::<String>();
    let cases = [
        ("name = \"Cup\"\npoints = [10]\nrounds = []\nprizes = []\n".to_string(), "1 to 30"),
        (format!("name = \"Cup\"\npoints = [10]\nprizes = []\n{rounds}"), "1 to 30"),
        (format!("name = \"Cup\"\npoints = [10]\nprizes = []\n[[rounds]]\ncourse = \"autumn_ps2\"\nlaps = 1\n{opponents}"), "at most 3"),
        (format!("name = \"Cup\"\npoints = [10]\nrounds = [{{ course = \"autumn_ps2\", laps = 1, opponents = [] }}]\n{prizes}"), "at most 4"),
        (VALID.replace("drivers = [\"A. Rossi\"]", "drivers = [\"A\", \"B\", \"C\", \"D\"]"), "at most 3"),
    ];
    for (source, expected) in cases {
        let diagnostics = check(&load_source(&source), &lists);
        assert!(diagnostics.iter().any(|d| d.message.contains(expected)), "{diagnostics:?}");
    }
}

#[test]
fn maker_expansion_needs_a_car_list_and_obeys_the_500_car_limit() {
    let championship = load_source(VALID);
    let courses = course_ids();
    let pictures = pictures();
    let no_cars = Lists { cars: None, courses: &courses, pictures: Some(&pictures) };
    let diagnostics = check(&championship, &no_cars);
    assert!(diagnostics.iter().any(|d| d.message.contains("car list")), "{diagnostics:?}");

    let many = (0..501).map(|i| car(&format!("car_{i}"), "many", 1)).collect::<Vec<_>>();
    let source = VALID.replace("cars = [\"s2000_99\"]\nmakers = [\"lotus\"]", "makers = [\"many\"]");
    let diagnostics = check(&load_source(&source), &lists(&many, &courses, &pictures));
    assert!(diagnostics.iter().any(|d| d.message.contains("500") && d.line.unwrap_or(0) > 0), "{diagnostics:?}");
}

#[test]
fn unknown_fields_including_tickets_are_located_errors() {
    for source in [
        VALID.replace("[[prizes]]\ncredits = 60000", "[[prizes]]\nticket = \"gold\"\ncredits = 60000"),
        VALID.replace("picture = \"cup\"", "picture = \"cup\"\nunknown = true"),
        VALID.replace("skill = 40", "skill = 40\nunknown = true"),
    ] {
        let diagnostics = parse(&source).unwrap_err();
        assert!(diagnostics.iter().any(|d| d.message.contains("unknown field") && d.line.unwrap_or(0) > 0 && d.column.unwrap_or(0) > 0), "{diagnostics:?}");
    }
}

#[test]
fn malformed_wrong_type_and_oversized_files_are_refused() {
    let path = temp_path("bad.toml");
    fs::write(&path, "name = [\n").unwrap();
    let error = load(&path).unwrap_err();
    assert!(error[0].line.unwrap_or(0) > 0 && error[0].column.unwrap_or(0) > 0);
    fs::write(&path, vec![b'x'; 1024 * 1024 + 1]).unwrap();
    assert!(load(&path).unwrap_err()[0].message.contains("1 MiB"));
    fs::write(&path, [0xff, 0xfe]).unwrap();
    assert!(load(&path).unwrap_err()[0].message.contains("UTF-8"));
    let _ = fs::remove_file(path);

    let diagnostics = parse(&VALID.replace("laps = 2", "laps = \"two\"")).unwrap_err();
    assert!(!diagnostics.is_empty() && diagnostics[0].line.unwrap_or(0) > 0);
}

#[test]
fn parts_rejects_duplicate_ids_and_allows_sixteen_championships() {
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    let lists = lists(&cars, &courses, &pictures);
    let first = load_source(VALID);
    let second = load_source(VALID);
    let diagnostics = parts(&[first, second], &lists).unwrap_err();
    assert!(diagnostics.iter().any(|d| d.message.contains("duplicate")), "{diagnostics:?}");

    let mut championships = (0..16).map(|i| load_named(&format!("cup{i}.toml"), VALID)).collect::<Vec<_>>();
    championships[8].name = "x".repeat(33);
    championships[8].description = Some("x".repeat(41));
    championships[8].picture = Some("not-present".into());
    let script = try_to_script(&championships, &lists).unwrap();
    assert_eq!(script.matches("defineChampionship({").count(), 16);
    assert_eq!(script.matches("registerMenuTile({").count(), 8);
    assert_eq!(tiles(&championships), (0..8).map(|i| format!("cup{i}")).collect::<Vec<_>>());
}

#[test]
fn invalid_file_id_is_an_error() {
    let championship = load_named("Bad!.toml", VALID);
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    let diagnostics = check(&championship, &lists(&cars, &courses, &pictures));
    assert!(diagnostics.iter().any(|d| d.message.contains("id")), "{diagnostics:?}");
}

#[test]
fn load_reports_the_path() {
    let path = Path::new("/definitely/missing/championship.toml");
    let error = load(path).unwrap_err();
    assert_eq!(error[0].file.as_deref(), path.to_str());
}

#[test]
fn course_list_contains_every_base_course_from_the_manual() {
    let expected = [
        "apricot_ps2", "autumn_ps2", "mini_ps2", "20r60r_ps2", "montecarlo_ps2",
        "yosemite_dirt_ps2", "yosemite_dirt_short_ps2", "yosemite_dirt_mini_ps2", "nursnow_ps2",
        "valencia_ps2", "sarthe_old_ps2", "sarthe_ps2", "assisi_ps2", "capri_ps2",
        "deepforest_ps2", "yosemite_ps2", "new_fisco_ps2", "fisco_ps2", "grandcanyon_ps2",
        "grandvalley_ps2", "grandvalley_east_ps2", "highspeedring_ps2", "icerace_ps2",
        "infineon_ps2", "laguna_ps2", "midfield_ps2", "kashiwa_ps2", "newyork_ps2",
        "nurburgring_ps2", "paris_tarmac_ps2", "seattle_ps2", "seoul_ps2", "suzuka_ps2",
        "suzuka_east_ps2", "suzuka_west_ps2", "smtsouth_ps2", "tahiti_maze_ps2", "testcourse_ps2",
        "akasaka_ps2", "trialmt_ps2", "tsukuba_ps2", "motegi_east_ps2", "motegi_ps2",
        "oval_ps2", "motegi_west_ps2",
    ];
    let actual = courses().into_iter().filter(|course| !course.reverse).map(|course| course.id).collect::<Vec<_>>();
    assert_eq!(actual, expected);
}

#[test]
fn semantic_errors_point_to_the_value_not_just_the_file() {
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    let lists = lists(&cars, &courses, &pictures);
    for (source, needle, message) in [
        (VALID.replace("laps = 2", "laps = 0"), "laps = 0", "laps"),
        (VALID.replace("skill = 40", "skill = 101"), "skill = 101", "skill"),
        (VALID.replace("colour = 1", "colour = 2"), "colour = 2", "colour"),
        (VALID.replace("makers = [\"lotus\"]", "makers = [\"missing\"]"), "makers = [\"missing\"]", "maker"),
        (VALID.replace("credits = 60000", "credits = -1"), "credits = -1", "credits"),
        (VALID.replace("points = [10, 6, 4, 2]", "points = [-1]"), "points = [-1]", "points"),
        (VALID.replace("course = \"autumn_ps2\"", "course = \"moon\""), "course = \"moon\"", "course"),
    ] {
        let expected_line = source.lines().position(|line| line == needle).unwrap() + 1;
        let diagnostics = check(&load_source(&source), &lists);
        let diagnostic = diagnostics.iter().find(|diagnostic| diagnostic.message.contains(message)).unwrap();
        assert_eq!(diagnostic.line, Some(expected_line), "{diagnostic:?}");
    }
}

#[test]
fn empty_entry_selection_and_missing_picture_list_are_errors() {
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    for source in [
        VALID.replace("cars = [\"s2000_99\"]\nmakers = [\"lotus\"]", "cars = []"),
        VALID.replace("cars = [\"s2000_99\"]\nmakers = [\"lotus\"]", "makers = []"),
    ] {
        let diagnostics = check(&load_source(&source), &lists(&cars, &courses, &pictures));
        assert!(diagnostics.iter().any(|diagnostic| diagnostic.message.contains("at least one car")), "{diagnostics:?}");
    }
    let no_pictures = Lists { cars: Some(&cars), courses: &courses, pictures: None };
    let diagnostics = check(&load_source(VALID), &no_pictures);
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.message.contains("picture list")), "{diagnostics:?}");
}

#[test]
fn maker_expansion_accepts_500_and_rejects_501_cars() {
    let courses = course_ids();
    let pictures = pictures();
    for (extra, valid) in [(499, true), (500, false)] {
        let mut catalogue = cars();
        catalogue.extend((0..extra).map(|index| car(&format!("custom_{index}"), "many", 1)));
        let source = VALID.replace("makers = [\"lotus\"]", "makers = [\"many\"]");
        let diagnostics = check(&load_source(&source), &lists(&catalogue, &courses, &pictures));
        let over = diagnostics.iter().any(|diagnostic| diagnostic.message.contains("500"));
        assert_eq!(!over, valid, "extra={extra}: {diagnostics:?}");
    }
}

#[test]
fn invalid_repeat_is_a_located_schema_error() {
    let diagnostics = parse(&VALID.replace("repeat = \"always\"", "repeat = \"sometimes\"")).unwrap_err();
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.message.contains("unknown value") && diagnostic.line.unwrap_or(0) > 1), "{diagnostics:?}");
}

#[test]
fn parts_enforces_the_sixteen_championship_limit() {
    let cars = cars();
    let courses = course_ids();
    let pictures = pictures();
    let lists = lists(&cars, &courses, &pictures);
    let championships = (0..17).map(|index| load_named(&format!("cup{index}.toml"), VALID)).collect::<Vec<_>>();
    let diagnostics = parts(&championships, &lists).unwrap_err();
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.message.contains("16")), "{diagnostics:?}");
    assert!(!diagnostics.iter().any(|diagnostic| diagnostic.message.contains("menu tiles")), "{diagnostics:?}");
}
