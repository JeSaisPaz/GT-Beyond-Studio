#![allow(dead_code)]
//! Shared test fixtures: small made-up SpecDB tables and a temporary mod for `gtmod build`.

use std::path::Path;

use studio_data::{part_tables, Script};

/// Raw (uncompressed, flags 0) GTDB table.
pub fn dbt(row_size: usize, rows: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"GTDB");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&(rows.len() as u32).to_le_bytes());
    out.extend_from_slice(&(row_size as u32).to_le_bytes());
    let mut offset = 0u32;
    for (key, _) in rows {
        out.extend_from_slice(&key.to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += row_size as u32;
    }
    for (_, row) in rows {
        assert_eq!(row.len(), row_size);
        out.extend_from_slice(row);
    }
    out
}

pub fn idi(table_id: u32, entries: &[(&str, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"GTID");
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&table_id.to_le_bytes());
    let mut cursor = 0u32;
    for (name, key) in entries {
        let len = name.len() + 1;
        out.extend_from_slice(&cursor.to_le_bytes());
        out.extend_from_slice(&key.to_le_bytes());
        cursor += ((2 + len + 1) & !1) as u32;
    }
    for (name, _) in entries {
        let len = (name.len() + 1) as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        if (2 + len as usize) & 1 != 0 {
            out.push(0);
        }
    }
    out
}

pub fn sdb(strings: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"GTST");
    out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    let mut cursor = 0u32;
    for s in strings {
        out.extend_from_slice(&cursor.to_le_bytes());
        cursor += ((2 + s.len() + 1 + 1) & !1) as u32;
    }
    for s in strings {
        let len = (s.len() + 1) as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(s.as_bytes());
        out.push(0);
        if (2 + len as usize) & 1 != 0 {
            out.push(0);
        }
    }
    out
}

pub fn rt2(category: &str, pairs: &[(&str, &str)]) -> Vec<u8> {
    // Header 16 bytes; one category record at 16; strings and entry table after.
    let mut out = vec![0u8; 32];
    out[..4].copy_from_slice(b"RT03");
    out[12..16].copy_from_slice(&1u32.to_le_bytes());
    // Category name at 32.
    let category_at = out.len() as u32;
    out.extend_from_slice(category.as_bytes());
    out.push(0);
    out.resize((out.len() + 3) & !3, 0);
    let entries_at = out.len() as u32;
    out.resize(out.len() + pairs.len() * 8, 0);
    let mut label_at = Vec::new();
    let mut text_at = Vec::new();
    for (label, _) in pairs {
        let at = out.len() as u32;
        out.extend_from_slice(label.as_bytes());
        out.push(0);
        label_at.push(at);
    }
    for (_, text) in pairs {
        let at = out.len() as u32;
        out.extend_from_slice(text.as_bytes());
        out.push(0);
        text_at.push(at);
    }
    out[16..20].copy_from_slice(&category_at.to_le_bytes());
    out[20..24].copy_from_slice(&(pairs.len() as u32).to_le_bytes());
    out[24..28].copy_from_slice(&entries_at.to_le_bytes());
    for i in 0..pairs.len() {
        let at = entries_at as usize + i * 8;
        out[at..at + 4].copy_from_slice(&label_at[i].to_le_bytes());
        out[at + 4..at + 8].copy_from_slice(&text_at[i].to_le_bytes());
    }
    out
}

const OFFSETS: &[(&str, usize)] = &[
    ("BRAKE", 0),
    ("BRAKECONTROLLER", 8),
    ("SUSPENSION", 16),
    ("ASCC", 24),
    ("TCSC", 32),
    ("CHASSIS", 40),
    ("RACINGMODIFY", 48),
    ("LIGHTWEIGHT", 56),
    ("STEER", 64),
    ("DRIVETRAIN", 72),
    ("GEAR", 80),
    ("ENGINE", 88),
    ("NATUNE", 96),
    ("TURBINEKIT", 104),
    ("PORTPOLISH", 112),
    ("ENGINEBALANCE", 120),
    ("DISPLACEMENT", 128),
    ("COMPUTER", 136),
    ("INTERCOOLER", 144),
    ("MUFFLER", 152),
    ("CLUTCH", 160),
    ("FLYWHEEL", 168),
    ("PROPELLERSHAFT", 176),
    ("LSD", 184),
    ("FRONTTIRE", 192),
    ("REARTIRE", 200),
];

const SIZES: &[(&str, usize)] = &[
    ("BRAKE", 6),
    ("BRAKECONTROLLER", 11),
    ("SUSPENSION", 147),
    ("ASCC", 25),
    ("TCSC", 11),
    ("CHASSIS", 29),
    ("RACINGMODIFY", 29),
    ("STEER", 40),
    ("DRIVETRAIN", 21),
    ("GEAR", 45),
    ("ENGINE", 118),
    ("TURBINEKIT", 18),
    ("MUFFLER", 7),
    ("CLUTCH", 8),
    ("LSD", 27),
    ("FRONTTIRE", 59),
    ("REARTIRE", 57),
];

fn offset(table: &str) -> usize {
    OFFSETS.iter().find(|(t, _)| *t == table).expect("offset").1
}
fn size(table: &str) -> usize {
    SIZES.iter().find(|(t, _)| *t == table).expect("size").1
}

fn row_key(table: &str, car: u32) -> u32 {
    let idx = (offset(table) / 8) as u32;
    if car == 1 {
        1000 + idx
    } else {
        2000 + idx
    }
}

fn put_u16(row: &mut [u8], at: usize, value: u16) {
    row[at..at + 2].copy_from_slice(&value.to_le_bytes());
}
fn put_u32(row: &mut [u8], at: usize, value: u32) {
    row[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// A made-up game folder with two cars: aaa (FF, 800 kg, 100 PS) and bbb (FR, 1200 kg, 200 PS).
pub fn small_game(root: &Path) -> std::path::PathBuf {
    let specdb = root.join("specdb/GT_PSP_JP2817");
    std::fs::create_dir_all(&specdb).unwrap();
    let vol = root;
    std::fs::create_dir_all(vol.join("projects/gt5m/arcade/GB")).unwrap();
    std::fs::write(vol.join("projects/gt5m/arcade/GB/rtext.rt2"), rt2("TunerName", &[("maker1", "Maker One")])).unwrap();

    let mut defaults_a = vec![0u8; 208];
    let mut defaults_b = vec![0u8; 208];
    for (table, off) in OFFSETS {
        put_u32(&mut defaults_a, *off, row_key(table, 1));
        put_u32(&mut defaults_b, *off, row_key(table, 2));
    }
    std::fs::write(specdb.join("DEFAULT_PARTS.dbt"), dbt(208, &[(100, defaults_a.clone()), (101, defaults_b.clone())])).unwrap();
    std::fs::write(specdb.join("DEFAULT_PARTS.idi"), idi(36, &[("df_aaa", 100), ("df_bbb", 101)])).unwrap();

    let mut gen_a = vec![0u8; 25];
    put_u32(&mut gen_a, 0, 100);
    put_u32(&mut gen_a, 8, 10000);
    put_u16(&mut gen_a, 12, 2001);
    gen_a[18] = 2;
    gen_a[19] = 0;
    gen_a[20] = 0;
    let mut gen_b = vec![0u8; 25];
    put_u32(&mut gen_b, 0, 101);
    put_u32(&mut gen_b, 8, 20000);
    put_u16(&mut gen_b, 12, 2002);
    gen_b[19] = 0;
    gen_b[20] = 0;
    std::fs::write(specdb.join("GENERIC_CAR.dbt"), dbt(25, &[(1, gen_a), (2, gen_b)])).unwrap();
    std::fs::write(specdb.join("GENERIC_CAR.idi"), idi(20, &[("aaa", 1), ("bbb", 2)])).unwrap();
    std::fs::write(specdb.join("TUNER.idi"), idi(25, &[("maker1", 0)])).unwrap();
    std::fs::write(specdb.join("MAKER.idi"), idi(24, &[("maker1", 0)])).unwrap();

    let mut names_a = vec![0u8; 12];
    put_u32(&mut names_a, 0, 0);
    put_u32(&mut names_a, 8, 0);
    let mut names_b = vec![0u8; 12];
    put_u32(&mut names_b, 0, 1);
    put_u32(&mut names_b, 8, 1);
    std::fs::write(specdb.join("CAR_NAME_british.dbt"), dbt(12, &[(1, names_a), (2, names_b)])).unwrap();
    std::fs::write(specdb.join("CAR_NAME_british.idi"), idi(21, &[("aaa", 1), ("bbb", 2)])).unwrap();
    std::fs::write(specdb.join("british_StrDB.sdb"), sdb(&["Test Roadster", "Test Cruiser"])).unwrap();

    // Known tables and every usable part table.
    for part in part_tables() {
        let table = part.table.as_str();
        let row_size = size(table);
        let mut row_a = vec![0x11u8; row_size];
        let mut row_b = vec![0x22u8; row_size];
        match table {
            "CHASSIS" => {
                for r in [&mut row_a, &mut row_b] {
                    put_u16(r, 8, 4000);
                    put_u16(r, 10, 1400);
                }
                put_u16(&mut row_a, 12, 800);
                put_u16(&mut row_b, 12, 1200);
            }
            "ENGINE" => {
                put_u16(&mut row_a, 30, 100);
                put_u16(&mut row_b, 30, 200);
            }
            "DRIVETRAIN" => {
                row_a[15] = 1;
                row_a[16] = 1; // FF
                row_b[15] = 1;
                row_b[16] = 0; // FR
            }
            _ => {}
        }
        std::fs::write(
            specdb.join(format!("{table}.dbt")),
            dbt(row_size, &[(row_key(table, 1), row_a), (row_key(table, 2), row_b)]),
        )
        .unwrap();
        let lower = table.to_lowercase();
        std::fs::write(
            specdb.join(format!("{table}.idi")),
            idi(
                1 + offset(table) as u32 / 8,
                &[
                    (&format!("{lower}_aaa"), row_key(table, 1)),
                    (&format!("{lower}_bbb"), row_key(table, 2)),
                ],
            ),
        )
        .unwrap();
    }
    // Unusable tables exist but are empty, as in the game.
    for (table, table_id) in [
        ("LIGHTWEIGHT", 3),
        ("NATUNE", 12),
        ("PORTPOLISH", 15),
        ("ENGINEBALANCE", 16),
        ("DISPLACEMENT", 17),
        ("COMPUTER", 18),
        ("INTERCOOLER", 19),
        ("FLYWHEEL", 22),
        ("PROPELLERSHAFT", 23),
    ] {
        std::fs::write(specdb.join(format!("{table}.dbt")), dbt(4, &[])).unwrap();
        std::fs::write(specdb.join(format!("{table}.idi")), idi(table_id, &[])).unwrap();
    }
    root.to_path_buf()
}

pub fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("gtstudio-data-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes a small mod whose data entry is `script`, then runs `gtmod build`.
pub fn gtmod_build(name: &str, script: &Script) -> (String, i32) {
    let dir = temp_dir(name);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join("mod.toml"),
        "id = \"test-mod\"\nname = \"Test Mod\"\nversion = \"0.1.0\"\nauthor = \"tester\"\ngame = \"UCES01245@2.00\"\napi = \"^1\"\ndata_entry = \"scripts/data.ts\"\n",
    )
    .unwrap();
    let mut text = String::new();
    if !script.imports.is_empty() {
        text.push_str(&format!("import {{ {} }} from \"gtts:data\";\n", script.imports.join(", ")));
    }
    text.push_str("import type { DataResult } from \"gtts:data\";\n\n");
    text.push_str("export function main(): DataResult<nil> {\n");
    for line in script.statements.lines() {
        text.push_str("  ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("  return { ok: true, value: null };\n}\n");
    std::fs::write(dir.join("scripts/data.ts"), text).unwrap();
    let args = vec!["build".to_string(), dir.to_string_lossy().to_string()];
    let (out, code) = gtmod::execute(&args);
    let _ = std::fs::remove_dir_all(&dir);
    (out, code)
}
