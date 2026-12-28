mod common;

use std::path::PathBuf;

use std::collections::{BTreeMap, BTreeSet};

use studio_car::{script, Problem, Script, ScriptOptions};
use studio_data::Catalogue;
use studio_core::car::{BrandFile, CarFile};

fn parts(id: &str, car: &CarFile, options: &ScriptOptions) -> Result<Script, Vec<Problem>> {
    script(&[(id.to_string(), car.clone())], &BTreeMap::new(), &BTreeSet::from([id.to_string()]), options)
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("studio-car-script-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn gtmod_build(name: &str, script: &studio_data::Script) -> (String, i32) {
    let dir = temp_dir(name);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(dir.join("brands")).unwrap();
    std::fs::write(dir.join("brands/test_maker.png"), common::png()).unwrap();
    std::fs::write(
        dir.join("mod.toml"),
        "id = \"test-mod\"\nname = \"Test Mod\"\nversion = \"0.1.0\"\nauthor = \"tester\"\ngame = \"UCES01245@2.00\"\napi = \"^1\"\ndata_entry = \"scripts/data.ts\"\n",
    )
    .unwrap();
    let mut text = String::new();
    if !script.imports.is_empty() {
        text.push_str(&format!("import {{ {} }} from \"gtts:data\";\n", script.imports.join(", ")));
    }
    text.push_str("import type { DataResult } from \"gtts:data\";\n\nexport function main(): DataResult<nil> {\n");
    for line in script.statements.lines() {
        text.push_str("  ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("  return { ok: true, value: null };\n}\n");
    std::fs::write(dir.join("scripts/data.ts"), text).unwrap();
    let result = gtmod::execute(&["build".into(), dir.to_string_lossy().into_owned()]);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

#[test]
fn current_data_script_is_accepted_by_gtmod_build() {
    let mut car = common::manifest();
    car.car.maker = Some("test_maker".into());
    car.data.as_mut().unwrap().tables.insert(
        "CHASSIS".into(),
        serde_json::Map::from_iter([("mass".into(), serde_json::json!(1100))]),
    );
    let brand = BrandFile { name: "Test Maker".into(), country: "GB".into(), logo: "brands/test_maker.png".into(), every_days: 7 };
    let cars = [("test_car".to_string(), car.clone()), ("test_car_2".to_string(), car)];
    let brands = BTreeMap::from([("test_maker".to_string(), brand)]);
    let script = script(&cars, &brands, &BTreeSet::new(), &ScriptOptions::default()).expect("data script parts");
    assert_eq!(script.statements.matches("addMaker(").count(), 1, "{}", script.statements);
    assert!(script.statements.contains("cars: [\"test_car\", \"test_car_2\"], everyDays: 7"), "{}", script.statements);
    let (output, code) = gtmod_build("current", &script);
    assert_eq!(code, 0, "gtmod build rejected the data script: {output}\n{}", script.statements);
}

#[test]
fn model_engine_and_replacement_are_explicit_api_1_3_output() {
    let mut car = common::manifest();
    car.engine = Some(serde_json::Map::from_iter([("pitch".into(), serde_json::json!(1.25))]));
    let options = ScriptOptions { api_1_3: true, ..ScriptOptions::default() };
    let script = parts("test_car", &car, &options).expect("API 1.3 new car");
    assert!(script.statements.contains("model: \"cars/test_car.gtcar\""), "{}", script.statements);
    assert!(script.statements.contains("engine: {\"pitch\":1.25}"), "{}", script.statements);

    car.car.replaces = true;
    let script = parts("test_car", &car, &options).expect("API 1.3 replacement");
    assert!(script.statements.contains("setCarModel(\"s2000_99\""), "{}", script.statements);
    let errors = parts("test_car", &car, &ScriptOptions::default()).expect_err("replacement needs the new API");
    assert!(errors.iter().any(|problem| problem.code == "E_CAR_API"));
}

#[test]
fn donor_part_uses_the_catalogue_row() {
    let dir = temp_dir("catalogue");
    common::game::small_game(&dir);
    let mut car = common::manifest();
    car.car.like = "aaa".into();
    car.data.as_mut().unwrap().take.insert("gearbox".into(), "bbb".into());
    let options = ScriptOptions { catalogue: Some(&Catalogue::load(&dir).unwrap()), ..ScriptOptions::default() };
    let script = parts("test_car", &car, &options).expect("donor part from catalogue");
    assert!(script.statements.contains(&"22".repeat(45)), "donor gearbox bytes: {}", script.statements);
    assert!(!script.statements.contains(&"11".repeat(45)), "like car's gearbox was used: {}", script.statements);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn donor_parts_are_not_invented_without_game_data() {
    let mut car = common::manifest();
    car.data.as_mut().unwrap().take.insert("gearbox".into(), "donor_car".into());
    let errors = parts("test_car", &car, &ScriptOptions::default()).expect_err("donor bytes need the game catalogue");
    assert!(errors.iter().any(|problem| problem.code == "E_CAR_CATALOGUE"));
}

#[test]
fn a_car_with_a_model_gets_all_its_colours_and_a_replacement_as_many_as_the_game_has() {
    let mut car = common::manifest();
    let options = ScriptOptions { api_1_3: true, ..ScriptOptions::default() };
    let text = parts("test_car", &car, &options).unwrap().statements;
    assert_eq!(text.matches("picture: \"cars/test_car.").count(), car.colours.len(), "{text}");

    let dir = temp_dir("colours");
    common::game::small_game(&dir);
    car.car.like = "bbb".into();
    car.car.replaces = true;
    let options = ScriptOptions { api_1_3: true, catalogue: Some(&Catalogue::load(&dir).unwrap()) };
    car.colours.resize(3, car.colours[0].clone());
    parts("test_car", &car, &options).expect("bbb has three colours");
    car.colours.pop();
    let found = parts("test_car", &car, &options).unwrap_err();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found[0].key.as_deref(), Some("colours"), "{found:?}");
}
