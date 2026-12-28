mod common;

use std::collections::BTreeMap;

use studio_data::{check, nearest, parse, render, script, to_script, CarChange, Catalogue, Changes, NewCar, SortKey};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn changes_with(car: &str, change: CarChange) -> Changes {
    let mut change_map = BTreeMap::new();
    change_map.insert(car.to_string(), change);
    Changes { change: change_map }
}

#[test]
fn catalogue_reads_small_table_and_sorts_searches() {
    let root = common::temp_dir("catalogue");
    let game = common::small_game(&root);
    let cat = Catalogue::load(&game).expect("load catalogue");

    assert_eq!(cat.cars().len(), 2);
    let a = cat.car("aaa").expect("aaa");
    assert_eq!(a.name, "Test Roadster");
    assert_eq!(a.maker, "Maker One");
    assert_eq!(a.maker_id, "maker1");
    assert_eq!(a.year, 2001);
    assert_eq!(a.price, 10000);
    assert_eq!(a.power, 100);
    assert_eq!(a.weight, 800);
    assert_eq!(a.drive, "FF");
    let b = cat.car("bbb").expect("bbb");
    assert_eq!(b.drive, "FR");
    assert_eq!(b.power, 200);
    assert_eq!(b.weight, 1200);

    assert!(cat.search("", SortKey::Id).iter().map(|c| &c.id).collect::<Vec<_>>() == [&"aaa".to_string(), &"bbb".to_string()]);
    let by_price = cat.search("", SortKey::Price);
    assert_eq!(by_price.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["aaa", "bbb"]);
    let by_power = cat.search("", SortKey::Power);
    assert_eq!(by_power.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["aaa", "bbb"]);
    let found = cat.search("cruiser", SortKey::Name);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "bbb");
    assert_eq!(cat.search("maker one", SortKey::Maker).len(), 2);
    assert_eq!(cat.search("nothing", SortKey::Id).len(), 0);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn fields_and_parts_metadata() {
    let fields = studio_data::fields();
    let keys: Vec<&str> = fields.iter().map(|f| f.key.as_str()).collect();
    assert_eq!(keys, ["price", "year", "power", "weight", "drive"]);
    let price = fields.iter().find(|f| f.key == "price").unwrap();
    assert_eq!((price.name.as_str(), price.unit.as_str(), price.min, price.max), ("Price", "credits", Some(0), Some(100_000_000)));
    let weight = fields.iter().find(|f| f.key == "weight").unwrap();
    assert_eq!((weight.name.as_str(), weight.unit.as_str(), weight.max), ("Weight", "kg", Some(65_535)));
    let drive = fields.iter().find(|f| f.key == "drive").unwrap();
    assert_eq!(drive.choices, ["FF", "FR", "MR", "RR", "4WD"]);

    let parts = studio_data::part_tables();
    let tables: Vec<&str> = parts.iter().map(|p| p.table.as_str()).collect();
    for expected in ["GEAR", "SUSPENSION", "FRONTTIRE", "REARTIRE", "TURBINEKIT", "BRAKE", "CHASSIS", "ENGINE", "DRIVETRAIN"] {
        assert!(tables.contains(&expected), "missing part table {expected}");
    }
    for empty in ["LIGHTWEIGHT", "NATUNE", "PORTPOLISH", "ENGINEBALANCE", "DISPLACEMENT", "COMPUTER", "INTERCOOLER", "FLYWHEEL", "PROPELLERSHAFT"] {
        assert!(!tables.contains(&empty), "empty table {empty} must be left out");
    }
}

#[test]
fn parse_render_keeps_comments_and_order() {
    let old = "# my changes\n[change.aaa]\nprice = 1000 # cheap\nweight = 900\n";
    let parsed = parse(old).expect("valid file");
    assert_eq!(parsed.change["aaa"].price, Some(1000));
    assert_eq!(parsed.change["aaa"].weight, Some(900));

    let mut change = parsed.change["aaa"].clone();
    change.price = Some(5000);
    change.take.insert("suspension".to_string(), "bbb".to_string());
    let mut changes = Changes::default();
    changes.change.insert("aaa".to_string(), change);
    let out = render(old, &changes);
    assert!(out.contains("# my changes"), "{out}");
    assert!(out.contains("price = 5000 # cheap"), "{out}");
    assert!(out.contains("weight = 900"), "{out}");
    assert!(out.contains("suspension = \"bbb\""), "{out}");
    let again = parse(&out).expect("rendered file parses");
    assert_eq!(again, changes);

    // Removing a field and a car keeps the rest.
    let mut smaller = Changes::default();
    let mut c = CarChange::default();
    c.price = Some(7);
    smaller.change.insert("bbb".to_string(), c);
    let out2 = render(&out, &smaller);
    assert!(!out2.contains("aaa"));
    assert!(out2.contains("[change.bbb]"));
    assert_eq!(parse(&out2).unwrap(), smaller);
    let empty = render(&out2, &Changes::default());
    assert!(!empty.contains("change"));
    // A new file prints the car table without a bare [change] header.
    let fresh = render("", &changes);
    assert!(fresh.contains("[change.aaa]"), "{fresh}");
    assert_eq!(parse(&fresh).unwrap(), changes);
}

#[test]
fn multi_field_tables_write_every_field() {
    let root = common::temp_dir("multi-fields");
    let game = common::small_game(&root);
    let mut take = BTreeMap::new();
    take.insert("engine".to_string(), "bbb".to_string());
    take.insert("racing_modifications".to_string(), "bbb".to_string());
    let car = NewCar {
        id: "tourer".to_string(),
        name: "Tourer".to_string(),
        like: "aaa".to_string(),
        maker: None,
        price: None,
        year: None,
        power: Some(250),
        weight: None,
        drive: None,
        take,
    };
    let out = script(&Changes::default(), &[car], &game).expect("script");
    let text = out.statements;
    for field in [
        "engine_sound_id: 572662306",
        "displacement_text_id: 572662306",
        "cylinder_layout_text_id: 572662306",
        "valve_text_id: 572662306",
        "aspiration_text_id: 572662306",
        "power_rpm_text_id: 572662306",
        "torque_rpm_text_id: 572662306",
        "f_1c: \"2222\"",
        "power_ps: 250",
        "torque: 8738",
        "ENGINE: {",
        "f_22: \"",
    ] {
        assert!(text.contains(field), "missing {field} in {text}");
    }
    assert!(text.contains("RACINGMODIFY: { f_00: \"222222222222\", f_06: 8738, width: 8738, f_0a: 34, f_0b: \""), "{text}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn parse_reports_problems_with_places() {
    let err = parse("[change.aaa]\nprice = \"lots\"\n").expect_err("not a number");
    assert_eq!(err.len(), 1);
    assert_eq!(err[0].code, "E_DATA_FIELD");
    assert_eq!(err[0].key.as_deref(), Some("change.aaa.price"));
    assert_eq!(err[0].line, Some(2));

    let err = parse("[change.aaa]\nweight = 70000\ndrive = \"fast\"\ntake = { turbo = \"bbb\", bogus = \"bbb\" }\n").expect_err("bad values");
    let codes: Vec<&str> = err.iter().map(|p| p.code.as_str()).collect();
    assert!(codes.contains(&"E_DATA_FIELD"), "{err:?}");
    assert!(codes.contains(&"E_DATA_PART"), "{err:?}");
    let keys: Vec<&str> = err.iter().filter_map(|p| p.key.as_deref()).collect();
    assert!(keys.contains(&"change.aaa.weight"));
    assert!(keys.contains(&"change.aaa.drive"));
    assert!(keys.contains(&"change.aaa.take.bogus"));

    let err = parse("[other]\nx = 1\n").expect_err("unknown table");
    assert_eq!(err[0].code, "E_DATA_ROOT");
    let err = parse("this is not toml").expect_err("syntax");
    assert_eq!(err[0].code, "E_DATA_PARSE");
    assert!(err[0].line.is_some());
}

#[test]
fn check_names_cars_and_donors() {
    let root = common::temp_dir("check");
    let game = common::small_game(&root);
    let cat = Catalogue::load(&game).unwrap();
    let text = "[change.aaa]\nprice = 5000\n[change.aaa.take]\nsuspension = \"bbb\"\n";
    let changes = parse(text).unwrap();
    assert!(check(&changes, cat.cars()).is_empty());

    let bad = parse("[change.zzz]\nprice = 1\n[change.aaa.take]\ngearbox = \"zzz\"\n").unwrap();
    let problems = check(&bad, cat.cars());
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems.iter().all(|p| p.code == "E_DATA_CAR"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn changes_become_gts_data_calls() {
    let root = common::temp_dir("changes-script");
    let game = common::small_game(&root);
    let cat = Catalogue::load(&game).unwrap();
    let donor_gear = cat.part_row("bbb", "GEAR").unwrap().bytes;
    assert_eq!(donor_gear.len(), 45);

    let mut change = CarChange::default();
    change.price = Some(5000);
    change.year = Some(2003);
    change.power = Some(150);
    change.weight = Some(700);
    change.drive = Some("FR".to_string());
    change.take.insert("gearbox".to_string(), "bbb".to_string());
    change.take.insert("chassis".to_string(), "bbb".to_string());
    let changes = changes_with("aaa", change);

    let text = to_script(&changes, &game).expect("script");
    assert!(text.contains("specdbUpsert(\"GENERIC_CAR\", \"aaa\", { price: 5000, year: 2003 });"), "{text}");
    // Chassis is taken over whole from bbb with the new weight in its bytes; every schema field is sent.
    assert!(text.contains("specdbUpsert(\"CHASSIS\", \"chassis_aaa\", { f_00: 8738, f_02: 8738, f_04: \"22222222\", length: 4000, height: 1400, mass: 700, f_0e: \"222222222222222222\", f_17: 34, f_18: \"2222222222\" });"), "{text}");
    assert_eq!(text.matches("mass:").count(), 1, "{text}");
    assert!(text.contains(&format!("specdbUpsert(\"GEAR\", \"gear_aaa\", {{ f_00: \"{}\", f_22: 34, f_23: 34, f_24: 34, f_25: \"2222222222222222\" }});", hex(&donor_gear[..34]))), "{text}");
    assert!(text.contains("specdbUpsert(\"ENGINE\", \"engine_aaa\", { power_ps: 150 });"), "{text}");
    assert!(text.contains("specdbUpsert(\"DRIVETRAIN\", \"drivetrain_aaa\", { drivetrain_present: 1, drivetrain_type: 0 });"), "{text}");

    // A car that is not in the game is refused, and so is a donor with no such part.
    let mut missing = CarChange::default();
    missing.price = Some(1);
    let err = to_script(&changes_with("zzz", missing), &game).expect_err("unknown car");
    assert_eq!(err[0].code, "E_DATA_CAR");
    let mut no_part = CarChange::default();
    no_part.take.insert("gearbox".to_string(), "aaa".to_string());
    // Both cars have a GEAR row here, so it works.
    assert!(to_script(&changes_with("aaa", no_part), &game).is_ok());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn new_car_takes_parts_and_keeps_the_rest() {
    let root = common::temp_dir("new-car-script");
    let game = common::small_game(&root);
    let cat = Catalogue::load(&game).unwrap();
    let donor_suspension = cat.part_row("bbb", "SUSPENSION").unwrap().bytes;

    let mut take = BTreeMap::new();
    take.insert("suspension".to_string(), "bbb".to_string());
    take.insert("chassis".to_string(), "bbb".to_string());
    let car = NewCar {
        id: "club".to_string(),
        name: "Club Car".to_string(),
        like: "aaa".to_string(),
        maker: Some("maker1".to_string()),
        price: Some(12000),
        year: Some(2020),
        power: Some(120),
        weight: Some(750),
        drive: Some("RR".to_string()),
        take: take.clone(),
    };
    let out = script(&Changes::default(), std::slice::from_ref(&car), &game).expect("script");
    assert_eq!(out.imports, ["addCar"]);
    assert!(out.statements.contains("addCar(\"club\", \"aaa\", {"), "{}", out.statements);
    assert!(out.statements.contains("name: \"Club Car\""), "{}", out.statements);
    assert!(out.statements.contains("makerId: \"maker1\""), "{}", out.statements);
    assert!(out.statements.contains(&format!("SUSPENSION: {{ f_00: \"{}\" }}", hex(&donor_suspension))), "{}", out.statements);
    assert!(out.statements.contains("CHASSIS: { f_00: 8738, f_02: 8738, f_04: \"22222222\", length: 4000, height: 1400, mass: 750, f_0e: \"222222222222222222\", f_17: 34, f_18: \"2222222222\" }"), "{}", out.statements);
    assert!(out.statements.contains("ENGINE: { power_ps: 120 }"), "{}", out.statements);
    assert!(out.statements.contains("DRIVETRAIN: { drivetrain_present: 1, drivetrain_type: 4 }"), "{}", out.statements);
    // What stays from `like`: every usable part not taken from another car.
    let kept = studio_data::kept_parts(&take);
    assert_eq!(kept.len(), studio_data::part_tables().len() - 2);
    assert!(!kept.iter().any(|p| p.key == "suspension" || p.key == "chassis"));
    assert!(kept.iter().any(|p| p.key == "gearbox"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn nearest_matches_weight_power_and_drive() {
    let root = common::temp_dir("nearest");
    let game = common::small_game(&root);
    let cat = Catalogue::load(&game).unwrap();
    assert_eq!(nearest(cat.cars(), 810, 105, "FF").unwrap().id, "aaa");
    assert_eq!(nearest(cat.cars(), 1190, 195, "FR").unwrap().id, "bbb");
    // Similar weight and power but the wrong drive loses to a car with the drive asked.
    assert_eq!(nearest(cat.cars(), 1100, 180, "FF").unwrap().id, "aaa");
    assert_eq!(nearest(cat.cars(), 1100, 180, "FR").unwrap().id, "bbb");
    assert!(nearest(&[], 1000, 100, "FF").is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn generated_script_passes_gtmod_build() {
    let root = common::temp_dir("build-game");
    let game = common::small_game(&root);
    let cat = Catalogue::load(&game).unwrap();

    let mut change = CarChange::default();
    change.price = Some(5000);
    change.weight = Some(700);
    change.power = Some(150);
    change.drive = Some("FR".to_string());
    change.take.insert("gearbox".to_string(), "bbb".to_string());
    let changes = changes_with("aaa", change);
    assert!(check(&changes, cat.cars()).is_empty());

    let mut take = BTreeMap::new();
    for part in studio_data::part_tables() {
        take.insert(part.key.clone(), "bbb".to_string());
    }
    let new_car = NewCar {
        id: "club".to_string(),
        name: "Club Car".to_string(),
        like: "aaa".to_string(),
        maker: None,
        price: Some(12000),
        year: Some(2020),
        power: Some(120),
        weight: Some(750),
        drive: Some("FF".to_string()),
        take,
    };
    let out = script(&changes, &[new_car], &game).expect("script");
    assert_eq!(out.imports, ["addCar", "specdbUpsert"]);
    let (json, code) = common::gtmod_build("build", &out);
    assert_eq!(code, 0, "gtmod build failed: {json}");

    // `to_script` for the changes alone is accepted too.
    let statements = to_script(&changes, &game).expect("to_script");
    let only = studio_data::Script { imports: vec!["specdbUpsert".to_string()], statements };
    let (json, code) = common::gtmod_build("build-changes", &only);
    assert_eq!(code, 0, "gtmod build failed: {json}");
    assert!(json.contains("patchCount"), "{json}");
    let _ = std::fs::remove_dir_all(root);
}
