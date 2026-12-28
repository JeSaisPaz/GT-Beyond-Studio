//! Readers of the game's SpecDB tables: GTDB (`.dbt`), GTID (`.idi`), GTST (`.sdb`) and RT03
//! (`.rt2`). Formats are the ones of `runtime/mod/tables/specdb.cpp` and `strdb.cpp` (MIT).
//!
//! Files are input: every offset, count and size is checked before use; nothing panics.

use std::collections::BTreeMap;

const MAX_ROW_SIZE: usize = 0x10000;
const MAX_ROW_BYTES: u64 = 64 << 20;

fn u16_at(b: &[u8], p: usize) -> Result<u16, String> {
    let s = b.get(p..p + 2).ok_or("file truncated")?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], p: usize) -> Result<u32, String> {
    let s = b.get(p..p + 4).ok_or("file truncated")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn c_str(b: &[u8], p: usize) -> Result<&str, String> {
    let rest = b.get(p..).ok_or("string past end of file")?;
    let end = rest.iter().position(|&c| c == 0).ok_or("unterminated string")?;
    std::str::from_utf8(&rest[..end]).map_err(|_| "string is not UTF-8".to_string())
}

/// A GTDB table: row key -> fixed-size row bytes. Rows may be stored raw or Huffman coded.
#[derive(Debug, Clone)]
pub struct Table {
    pub rows: BTreeMap<u32, Vec<u8>>,
}

#[derive(Clone, Copy)]
struct Direct {
    symbol: u8,
    width: u8,
}

struct Codebook {
    width: u8,
    symbol: u8,
    value: u32,
}

#[allow(clippy::too_many_arguments)]
fn decode_row(
    bytes: &[u8],
    row_base: usize,
    row_size: usize,
    start: usize,
    end: usize,
    direct: &[Direct; 256],
    codebook: &[Codebook],
    templates: &[u8],
    template_count: usize,
) -> Result<Vec<u8>, String> {
    if start >= end || end > bytes.len().saturating_sub(row_base) {
        return Err("row range past end of file".into());
    }
    let row_start = row_base + start;
    let count = bytes.get(row_start).copied().ok_or("row past end of file")? as usize;
    if count == 0 {
        return Err("empty row descriptor".into());
    }
    let available = end - start;
    let bits = row_start + 1;
    let avail_bits = (available - 1) as u64 * 8;
    let mut desc = Vec::with_capacity(count);
    let mut bitpos: u64 = 0;
    for _ in 0..count {
        let byte_pos = (bitpos >> 3) as usize;
        let shift = (bitpos & 7) as u32;
        let mut raw: u32 = 0;
        for i in 0..4 {
            if byte_pos + i < available - 1 {
                raw |= u32::from(*bytes.get(bits + byte_pos + i).ok_or("row past end of file")?) << (8 * i);
            }
        }
        let window = raw >> shift;
        let byte = (window & 0xff) as usize;
        let mut symbol = direct[byte].symbol;
        let mut width = direct[byte].width;
        if width == 0 {
            let mut found = false;
            'search: for w in 9..=32u32 {
                let mask = if w == 32 { u32::MAX } else { (1u32 << w) - 1 };
                let target = window & mask;
                for entry in codebook {
                    if u32::from(entry.width) == w && entry.value == target {
                        symbol = entry.symbol;
                        width = entry.width;
                        found = true;
                        break 'search;
                    }
                }
            }
            if !found {
                return Err("no Huffman symbol for descriptor byte".into());
            }
        }
        if width == 0 || width > 32 || bitpos + u64::from(width) > avail_bits {
            return Err("descriptor bit stream truncated".into());
        }
        bitpos += u64::from(width);
        desc.push(symbol);
    }
    let head = *desc.first().ok_or("empty row descriptor")?;
    let mode = head >> 6;
    let tindex = (head & 0x3f) as usize;
    let mut out = vec![0u8; row_size];
    let copy_template = |out: &mut Vec<u8>| -> Result<(), String> {
        if tindex >= template_count {
            return Err("template index out of range".into());
        }
        let at = tindex * row_size;
        let tpl = templates.get(at..at + row_size).ok_or("template past end of table")?;
        out.copy_from_slice(tpl);
        Ok(())
    };
    match mode {
        0 => copy_template(&mut out)?,
        1 => {
            let literal = desc.get(1..1 + row_size).ok_or("literal row payload short")?;
            out.copy_from_slice(literal);
        }
        2 => {
            copy_template(&mut out)?;
            let mask_bytes = row_size.div_ceil(8);
            let mask = desc.get(1..1 + mask_bytes).ok_or("row mask payload short")?;
            let mut repl = 1 + mask_bytes;
            for i in 0..row_size {
                if (mask[i / 8] >> (i % 8)) & 1 != 0 {
                    out[i] = *desc.get(repl).ok_or("replacement payload short")?;
                    repl += 1;
                }
            }
        }
        _ => return Err("unknown row descriptor mode".into()),
    }
    Ok(out)
}

/// Reads a GTDB table. Raw rows (flags bit 0 clear) and compressed rows are both accepted.
pub fn parse_dbt(bytes: &[u8]) -> Result<Table, String> {
    if bytes.len() < 16 || &bytes[..4] != b"GTDB" {
        return Err("not a GTDB table".into());
    }
    let flags = u16_at(bytes, 4)?;
    let header_units = u16_at(bytes, 6)?;
    if header_units != 8 {
        return Err("GTDB header units must be 8".into());
    }
    let count = u32_at(bytes, 8)? as usize;
    let row_size = u32_at(bytes, 12)? as usize;
    if row_size > MAX_ROW_SIZE || (count as u64).saturating_mul(row_size as u64) > MAX_ROW_BYTES {
        return Err("GTDB rows too long or too many".into());
    }
    if count == 0 {
        return Ok(Table { rows: BTreeMap::new() });
    }
    let index_end = 16usize.checked_add(count.checked_mul(8).ok_or("row count too large")?).ok_or("row count too large")?;
    if index_end > bytes.len() {
        return Err("GTDB row index past end of file".into());
    }
    let mut keys = Vec::with_capacity(count);
    let mut offsets = Vec::with_capacity(count);
    for i in 0..count {
        let key = u32_at(bytes, 16 + i * 8)?;
        let off = u32_at(bytes, 16 + i * 8 + 4)? as usize;
        if i > 0 && (key < keys[i - 1] || off < offsets[i - 1]) {
            return Err("GTDB row index not sorted".into());
        }
        keys.push(key);
        offsets.push(off);
    }
    let compressed = flags & 1 != 0;
    let mut rows = BTreeMap::new();
    if compressed {
        let tail = index_end;
        let a1 = u32_at(bytes, tail)? as usize;
        let code_count = u32_at(bytes, tail + 4)? as usize;
        if code_count > 256 || a1 != 0x208 + code_count * 8 {
            return Err("GTDB symbol block size mismatch".into());
        }
        if tail + a1 + 8 > bytes.len() {
            return Err("GTDB symbol/template block past end of file".into());
        }
        let mut direct = [Direct { symbol: 0, width: 0 }; 256];
        for i in 0..256 {
            let p = tail + 8 + i * 2;
            direct[i] = Direct { symbol: bytes[p], width: bytes[p + 1] };
        }
        let mut codebook = Vec::with_capacity(code_count);
        for i in 0..code_count {
            let p = tail + 0x208 + i * 8;
            codebook.push(Codebook { width: bytes[p], symbol: bytes[p + 1], value: u32_at(bytes, p + 4)? });
        }
        let t2 = tail + a1;
        let a2 = u32_at(bytes, t2)? as usize;
        let template_count = u32_at(bytes, t2 + 4)? as usize;
        if template_count > 64 || a2 != 8 + template_count * row_size {
            return Err("GTDB template block size mismatch".into());
        }
        let tbytes = template_count.checked_mul(row_size).ok_or("GTDB templates too large")?;
        let templates = bytes.get(t2 + 8..t2 + 8 + tbytes).ok_or("GTDB templates past end of file")?;
        let row_base = t2 + a2;
        if row_base > bytes.len() {
            return Err("GTDB row base past end of file".into());
        }
        for i in 0..count {
            let start = offsets[i];
            let end = if i + 1 < count { offsets[i + 1] } else { bytes.len() - row_base };
            let data = decode_row(bytes, row_base, row_size, start, end, &direct, &codebook, templates, template_count)?;
            rows.insert(keys[i], data);
        }
    } else {
        let row_base = index_end;
        for i in 0..count {
            let start = offsets[i];
            if start.checked_add(row_size).is_none_or(|e| e > bytes.len().saturating_sub(row_base)) {
                return Err("GTDB raw row past end of file".into());
            }
            let at = row_base + start;
            rows.insert(keys[i], bytes.get(at..at + row_size).ok_or("GTDB raw row past end of file")?.to_vec());
        }
    }
    Ok(Table { rows })
}

/// How many rows each key has: a table such as VARIATION, the colours of the cars, holds several for one.
pub fn count_rows(bytes: &[u8]) -> Result<BTreeMap<u32, usize>, String> {
    let index = bytes.get(16..).filter(|_| bytes.starts_with(b"GTDB")).ok_or("not a GTDB table")?;
    let count = u32_at(bytes, 8)? as usize;
    if count > index.len() / 8 {
        return Err("GTDB row index past end of file".into());
    }
    let mut rows = BTreeMap::new();
    for entry in index.chunks_exact(8).take(count) {
        *rows.entry(u32_at(entry, 0)?).or_default() += 1;
    }
    Ok(rows)
}

/// A GTID name index: label -> row key, with the table id used by 64-bit codes.
#[derive(Debug, Clone)]
pub struct Idi {
    pub by_name: BTreeMap<String, u32>,
    pub by_key: BTreeMap<u32, String>,
}

pub fn parse_idi(bytes: &[u8]) -> Result<Idi, String> {
    if bytes.len() < 16 || &bytes[..4] != b"GTID" {
        return Err("not a GTID index".into());
    }
    let count = u32_at(bytes, 4)? as usize;
    if u32_at(bytes, 8)? != 0 {
        return Err("GTID reserved field must be zero".into());
    }
    let _table_id = u32_at(bytes, 12)?;
    let base = 16usize.checked_add(count.checked_mul(8).ok_or("GTID count too large")?).ok_or("GTID count too large")?;
    if base > bytes.len() {
        return Err("GTID entry table past end of file".into());
    }
    let mut by_name = BTreeMap::new();
    let mut by_key = BTreeMap::new();
    let mut cursor = 0usize;
    for i in 0..count {
        let off = u32_at(bytes, 16 + i * 8)? as usize;
        let key = u32_at(bytes, 16 + i * 8 + 4)?;
        if off != cursor {
            return Err("GTID string offsets not contiguous".into());
        }
        let p = base + off;
        let len = u16_at(bytes, p)? as usize;
        if len < 1 || p.checked_add(2 + len).is_none_or(|e| e > bytes.len()) {
            return Err("GTID string length invalid".into());
        }
        if bytes[p + 2 + len - 1] != 0 {
            return Err("GTID string missing NUL".into());
        }
        let name = std::str::from_utf8(&bytes[p + 2..p + 2 + len - 1]).map_err(|_| "GTID name is not UTF-8")?.to_string();
        by_name.insert(name.clone(), key);
        by_key.insert(key, name);
        cursor += (2 + len + 1) & !1usize;
    }
    if base + cursor != bytes.len() {
        return Err("GTID tail size mismatch".into());
    }
    Ok(Idi { by_name, by_key })
}

/// A GTST string table: index -> text.
pub fn parse_sdb(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.len() < 16 || &bytes[..4] != b"GTST" {
        return Err("not a GTST string table".into());
    }
    let count = u32_at(bytes, 4)? as usize;
    if u32_at(bytes, 8)? != 1 || u32_at(bytes, 12)? != 0 {
        return Err("GTST must be version 1 with no flags".into());
    }
    let base = 16usize.checked_add(count.checked_mul(4).ok_or("GTST count too large")?).ok_or("GTST count too large")?;
    if base > bytes.len() {
        return Err("GTST offset table past end of file".into());
    }
    let mut out = Vec::with_capacity(count.min(16384));
    let mut cursor = 0usize;
    for i in 0..count {
        let off = u32_at(bytes, 16 + i * 4)? as usize;
        if off != cursor {
            return Err("GTST offsets not contiguous".into());
        }
        let p = base + off;
        let len = u16_at(bytes, p)? as usize;
        if len < 1 || p.checked_add(2 + len).is_none_or(|e| e > bytes.len()) {
            return Err("GTST string length invalid".into());
        }
        if bytes[p + 2 + len - 1] != 0 {
            return Err("GTST string missing NUL".into());
        }
        out.push(std::str::from_utf8(&bytes[p + 2..p + 2 + len - 1]).map_err(|_| "GTST string is not UTF-8")?.to_string());
        cursor += (2 + len + 1) & !1usize;
    }
    if base + cursor != bytes.len() {
        return Err("GTST tail size mismatch".into());
    }
    Ok(out)
}

/// `label -> text` of one category of an RT03 (`.rt2`) text table.
pub fn rt2_category(bytes: &[u8], wanted: &str) -> Result<BTreeMap<String, String>, String> {
    if bytes.len() < 16 || &bytes[..4] != b"RT03" {
        return Err("not an RT03 text table".into());
    }
    let categories = u32_at(bytes, 12)? as usize;
    if categories > bytes.len() / 16 {
        return Err("RT03 category count out of bounds".into());
    }
    let mut out = BTreeMap::new();
    for category in 0..categories {
        let record = 16 + 16 * category;
        let name = c_str(bytes, u32_at(bytes, record)? as usize)?;
        if name != wanted {
            continue;
        }
        let count = u32_at(bytes, record + 4)? as usize;
        let entries = u32_at(bytes, record + 8)? as usize;
        if count > bytes.len() / 8 || entries.checked_add(count * 8).is_none_or(|e| e > bytes.len()) {
            return Err("RT03 entry table out of bounds".into());
        }
        for i in 0..count {
            let label = c_str(bytes, u32_at(bytes, entries + 8 * i)? as usize)?;
            let text = c_str(bytes, u32_at(bytes, entries + 8 * i + 4)? as usize)?;
            out.insert(label.to_string(), text.to_string());
        }
    }
    Ok(out)
}
