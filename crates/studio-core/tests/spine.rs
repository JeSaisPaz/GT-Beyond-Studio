//! Spine tests (M0 exit criteria, docs/obsidian/10 - Plan M0 - Spine.md).

use std::path::{Path, PathBuf};

use studio_core::op::{self, CarField, Op};
use studio_core::project;

fn temp_project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gtstudio-spine-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn new_project(dir: &Path) {
    let (json, code) = project::new(&dir.to_string_lossy(), "test-mod", Some("Test Mod"), Some("tester"));
    assert_eq!(code, 0, "new failed: {json}");
}

fn car_toml(project: &Path, id: u32) -> String {
    std::fs::read_to_string(project.join("cars").join(id.to_string()).join("car.toml")).expect("car.toml")
}

#[test]
fn new_creates_studio_layout() {
    let dir = temp_project("layout");
    new_project(&dir);
    for f in ["mod.toml", "studio.toml", "scripts/main.ts"] {
        assert!(dir.join(f).is_file(), "missing {f}");
    }
    for d in ["cars", "pictures", "menus", "championships", "sounds", "build", ".studio"] {
        assert!(dir.join(d).is_dir(), "missing {d}/");
    }
    let studio_toml = std::fs::read_to_string(dir.join("studio.toml")).unwrap();
    assert!(studio_toml.contains("format = 1"), "studio.toml: {studio_toml}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn add_car_set_data_undo_round_trip() {
    let dir = temp_project("roundtrip");
    new_project(&dir);
    let project = dir.as_path();

    let ok = op::apply(project, &Op::AddCar { id: 838, name: "My Car".into(), brand: "My Brand".into() })
        .expect("add_car");
    assert_eq!(ok.files, vec!["cars/838/car.toml".to_string()]);
    let text = car_toml(project, 838);
    let doc = text.parse::<toml_edit::DocumentMut>().expect("parse car.toml");
    let defaulted: Vec<&str> = doc["data"]["defaulted"]
        .as_array()
        .expect("defaulted array")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert_eq!(defaulted, vec!["price", "power", "weight"], "defaults marked (design 6.4): {text}");

    op::apply(project, &Op::SetCarData { car: 838, field: CarField::Price, value: 12000.0 })
        .expect("set price");
    let text = car_toml(project, 838);
    let doc = text.parse::<toml_edit::DocumentMut>().expect("parse car.toml");
    assert_eq!(doc["data"]["price"].as_integer(), Some(12000), "price set: {text}");
    let defaulted: Vec<&str> = doc["data"]["defaulted"]
        .as_array()
        .expect("defaulted array")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert_eq!(defaulted, vec!["power", "weight"], "price default mark cleared: {text}");

    op::apply(project, &Op::Undo).expect("undo set_car_data");
    let text = car_toml(project, 838);
    let doc = text.parse::<toml_edit::DocumentMut>().expect("parse car.toml");
    assert_eq!(doc["data"]["price"].as_integer(), Some(0), "price restored: {text}");
    let defaulted: Vec<&str> = doc["data"]["defaulted"]
        .as_array()
        .expect("defaulted array")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(defaulted.contains(&"price"), "default mark restored: {text}");

    op::apply(project, &Op::Undo).expect("undo add_car");
    assert!(!project.join("cars/838/car.toml").exists(), "add_car undone");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn set_data_on_missing_car_is_diagnostic() {
    let dir = temp_project("missing");
    new_project(&dir);
    let err = op::apply(dir.as_path(), &Op::SetCarData { car: 999, field: CarField::Price, value: 1.0 })
        .expect_err("missing car must fail");
    assert_eq!(err.code, "E_MOD_NOT_FOUND");
    assert!(!dir.join("cars/999").exists(), "no directory created for a failed op");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_car_toml_is_untouched() {
    let dir = temp_project("malformed");
    new_project(&dir);
    let project = dir.as_path();
    op::apply(project, &Op::AddCar { id: 838, name: "My Car".into(), brand: "My Brand".into() }).expect("add_car");
    let file = project.join("cars/838/car.toml");
    let garbage = b"this is not [valid toml";
    std::fs::write(&file, garbage).unwrap();
    let err = op::apply(project, &Op::SetCarData { car: 838, field: CarField::Price, value: 5.0 })
        .expect_err("malformed file must fail");
    assert_eq!(err.code, "E_CAR");
    assert_eq!(std::fs::read(&file).unwrap(), garbage, "trust boundary: file byte-identical");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn op_json_rejects_unknown_fields_and_ops() {
    assert!(op::parse_op(r#"{"op":"set_car_data","car":838,"field":"price","value":1,"extra":true}"#).is_err());
    assert!(op::parse_op(r#"{"op":"launch_missiles"}"#).is_err());
    assert!(op::parse_op(r#"{"op":"add_car","id":838}"#).is_err(), "missing name/brand");
    assert!(op::parse_op(r#"{"op":"undo"}"#).is_ok());
    assert!(op::parse_op(r#"{"op":"set_car_data","car":838,"field":"top_speed","value":1}"#).is_err(), "unknown field enum");
}

#[test]
fn car_id_outside_u16_is_rejected() {
    let dir = temp_project("badid");
    new_project(&dir);
    let err = op::apply(dir.as_path(), &Op::AddCar { id: 70000, name: "X".into(), brand: "Y".into() })
        .expect_err("id above 65535 must fail (16-bit record limit)");
    assert_eq!(err.code, "E_MANIFEST_FIELD");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undo_with_empty_journal_is_diagnostic() {
    let dir = temp_project("emptyjournal");
    new_project(&dir);
    let err = op::apply(dir.as_path(), &Op::Undo).expect_err("nothing to undo");
    assert_eq!(err.code, "E_JOURNAL");
    let _ = std::fs::remove_dir_all(&dir);
}
