use std::path::Path;

fn dbt(row_size: usize, rows: &[(u32, Vec<u8>)]) -> Vec<u8> {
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

fn idi(entries: &[(&str, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"GTID");
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&20u32.to_le_bytes());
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

fn put_u32(row: &mut [u8], at: usize, value: u32) {
    row[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Two cars, `aaa` and `bbb`, with different gearbox rows and no other parts.
pub fn small_game(root: &Path) {
    let specdb = root.join("specdb/GT_PSP_JP2817");
    std::fs::create_dir_all(&specdb).unwrap();
    let mut defaults_a = vec![0xffu8; 208];
    let mut defaults_b = vec![0xffu8; 208];
    put_u32(&mut defaults_a, 80, 1000);
    put_u32(&mut defaults_b, 80, 2000);
    std::fs::write(specdb.join("DEFAULT_PARTS.dbt"), dbt(208, &[(100, defaults_a), (101, defaults_b)])).unwrap();

    let mut car_a = vec![0u8; 25];
    let mut car_b = vec![0u8; 25];
    put_u32(&mut car_a, 0, 100);
    put_u32(&mut car_b, 0, 101);
    car_a[19] = 0xff;
    car_a[20] = 0xff;
    car_b[19] = 0xff;
    car_b[20] = 0xff;
    std::fs::write(specdb.join("GENERIC_CAR.dbt"), dbt(25, &[(1, car_a), (2, car_b)])).unwrap();
    std::fs::write(specdb.join("GENERIC_CAR.idi"), idi(&[("aaa", 1), ("bbb", 2)])).unwrap();
    // `aaa` is sold in one colour, `bbb` in three.
    let paint = || vec![0u8; 8];
    std::fs::write(specdb.join("VARIATION.dbt"), dbt(8, &[(1, paint()), (2, paint()), (2, paint()), (2, paint())])).unwrap();
    std::fs::write(specdb.join("GEAR.dbt"), dbt(45, &[(1000, vec![0x11; 45]), (2000, vec![0x22; 45])])).unwrap();
}
