//! Tests against the real extracted game tables, when `extracted/` is there.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use studio_data::{Catalogue, CarChange, Changes, NewCar, SortKey};

fn extracted() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("GT_GAME_DATA") {
        let p = PathBuf::from(path);
        if p.exists() {
            return Some(p);
        }
    }
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../GT-PC/extracted");
    if p.exists() {
        return Some(p);
    }
    None
}

#[test]
fn reads_the_real_catalogue() {
    let Some(data) = extracted() else {
        eprintln!("extracted/ is not here; skipped");
        return;
    };
    let cat = Catalogue::load(&data).expect("load real catalogue");
    assert!(cat.cars().len() > 800, "cars: {}", cat.cars().len());

    let ac = cat.car("ac_427_sc_66").expect("AC 427");
    assert_eq!(ac.name, "AC Cars 427 S/C '66");
    assert_eq!(ac.maker, "AC Cars");
    assert_eq!(ac.year, 1966);
    assert_eq!(ac.price, 423200);
    assert_eq!(ac.power, 485);
    assert_eq!(ac.weight, 1311);
    assert_eq!(ac.drive, "FR");

    // The drive labels follow the game's own table: FR, FF, 4WD, MR, RR.
    assert_eq!(cat.car("ka_01").unwrap().drive, "FF");
    assert_eq!(cat.car("s2000_99").unwrap().drive, "FR");
    assert_eq!(cat.car("elise_111r_04").unwrap().drive, "MR");
    assert_eq!(cat.car("r34_gtr_v_99").unwrap().drive, "4WD");

    let by_price = cat.sorted(SortKey::Price);
    assert_eq!(by_price.first().map(|c| c.id.as_str()), Some("midget2_d_type_98"));
    assert!(by_price.windows(2).all(|w| w[0].price <= w[1].price));
    let by_power = cat.sorted(SortKey::Power);
    assert!(by_power.windows(2).all(|w| w[0].power <= w[1].power));
    assert!(cat.search("427", SortKey::Name).iter().any(|c| c.id == "ac_427_sc_66"));
    assert!(cat.search("ford", SortKey::Maker).iter().any(|c| c.id == "ka_01"));

    // Part tables that have rows can be read whole; the empty ones are left out of the list.
    let parts = studio_data::part_tables();
    assert_eq!(parts.len(), 17);
    for part in &parts {
        assert!(cat.part_row("ac_427_sc_66", &part.table).is_some() || part.table == "MUFFLER", "{}", part.table);
    }
    for part in &parts {
        if part.table != "MUFFLER" {
            assert!(cat.part_row("ac_427_sc_66", &part.table).is_some(), "{}", part.table);
        }
    }
}

#[test]
fn real_changes_and_new_car_pass_gtmod_build() {
    let Some(data) = extracted() else {
        eprintln!("extracted/ is not here; skipped");
        return;
    };
    let cat = Catalogue::load(&data).expect("load real catalogue");
    let usable = studio_data::part_tables();
    // A car the game has, with a row in every usable part table.
    let like = cat
        .cars()
        .iter()
        .find(|c| usable.iter().all(|p| cat.part_row(&c.id, &p.table).is_some()))
        .map(|c| c.id.clone())
        .expect("a car with every part");
    let donor = cat
        .cars()
        .iter()
        .find(|c| c.id != like && usable.iter().all(|p| cat.part_row(&c.id, &p.table).is_some()))
        .map(|c| c.id.clone())
        .expect("another car with every part");

    let mut take = BTreeMap::new();
    for part in &usable {
        take.insert(part.key.clone(), donor.clone());
    }
    let mut change = CarChange::default();
    change.price = Some(9999);
    change.year = Some(2001);
    change.weight = Some(1000);
    change.power = Some(250);
    change.drive = Some("FF".to_string());
    change.take = take.clone();
    let mut change_map = BTreeMap::new();
    change_map.insert(like.clone(), change);
    let changes = Changes { change: change_map };
    assert!(studio_data::check(&changes, cat.cars()).is_empty());

    let new_car = NewCar {
        id: "data_test_car".to_string(),
        name: "Data Test Car".to_string(),
        like: like.clone(),
        maker: None,
        price: Some(18000),
        year: Some(2026),
        power: Some(300),
        weight: Some(950),
        drive: Some("MR".to_string()),
        take,
    };
    let out = studio_data::script(&changes, &[new_car], &data).expect("real script");
    assert_eq!(out.imports, ["addCar", "specdbUpsert"]);
    for part in &usable {
        assert!(out.statements.contains(&format!("specdbUpsert(\"{}\"", part.table)), "{}", part.table);
        assert!(out.statements.contains(&format!("{}: {{", part.table)), "{}", part.table);
    }
    let (json, code) = common::gtmod_build("real-build", &out);
    assert_eq!(code, 0, "gtmod build failed: {json}");
    assert!(json.contains("patchCount"), "{json}");
}
