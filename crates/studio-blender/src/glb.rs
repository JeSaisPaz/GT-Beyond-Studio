//! Check that a file is a complete GLB (glTF binary) before Studio takes it back.

use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::{io_problem, Problem};

const MAGIC: u32 = 0x4654_6c67; // "glTF" little-endian
const VERSION: u32 = 2;
const CHUNK_JSON: u32 = 0x4e4f_534a; // "JSON"
const CHUNK_BIN: u32 = 0x004e_4942; // "BIN\0"
const HEADER_LEN: u64 = 12;
const MAX_JSON_LEN: u32 = 64 * 1024 * 1024;

/// Largest model file Studio opens, checks or copies. A file of mods comes from strangers: its
/// size is checked before any bytes are read or memory is allocated.
pub const MAX_MODEL_BYTES: u64 = 512 << 20;

/// Answer `Ok` when `path` is a complete GLB 2.0 file: header, exact length, JSON first and
/// optional BIN chunk right after it, nothing missing and nothing left over. Otherwise a
/// problem for people (`E_GLB_TOO_BIG` or `E_GLB_INCOMPLETE`).
pub fn check_glb(path: &Path) -> Result<(), Problem> {
    let mut file = open_model(path)?;
    let meta = file.metadata().map_err(|e| io_problem(path, e))?;
    check_glb_file(path, &mut file, &meta)
}

pub(crate) fn open_model(path: &Path) -> Result<File, Problem> {
    match File::open(path) {
        Ok(file) => Ok(file),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(Problem::new(
            "E_MODEL_MISSING",
            format!("The model file {} does not exist.", path.display()),
        )),
        Err(e) => Err(io_problem(path, e)),
    }
}

/// Check the GLB from an already opened file handle and its metadata: the same handle is used
/// to copy the backup, so nothing can be swapped between checking and copying.
pub(crate) fn check_glb_file(path: &Path, file: &mut File, meta: &Metadata) -> Result<(), Problem> {
    if !meta.is_file() {
        return Err(Problem::new(
            "E_GLB_INCOMPLETE",
            format!("The model file {} is not a regular file.", path.display()),
        ));
    }
    let len = meta.len();
    if len > MAX_MODEL_BYTES {
        return Err(Problem::new(
            "E_GLB_TOO_BIG",
            format!(
                "The model file {} is too large: it is {} MB, and the limit is {} MB.",
                path.display(),
                len / (1024 * 1024),
                MAX_MODEL_BYTES / (1024 * 1024)
            ),
        ));
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| io_problem(path, e))?;
    verify(file, len).map_err(|why| {
        Problem::new(
            "E_GLB_INCOMPLETE",
            format!("The model file {} is not a complete GLB: {}.", path.display(), why),
        )
    })
}

fn verify<R: Read + Seek>(mut reader: R, file_len: u64) -> Result<(), String> {
    if file_len < HEADER_LEN {
        return Err("the file is too short to be a GLB".to_string());
    }
    let mut header = [0u8; 12];
    reader.read_exact(&mut header).map_err(|e| e.to_string())?;
    let magic = u32::from_le_bytes(header[0..4].try_into().unwrap());
    let version = u32::from_le_bytes(header[4..8].try_into().unwrap());
    let declared = u32::from_le_bytes(header[8..12].try_into().unwrap()) as u64;
    if magic != MAGIC {
        return Err("it does not start with the GLB signature".to_string());
    }
    if version != VERSION {
        return Err(format!("GLB version {version} is not supported"));
    }
    if declared != file_len {
        return Err(format!(
            "its header says {declared} bytes but the file has {file_len} bytes"
        ));
    }

    let mut offset = HEADER_LEN;
    let mut index = 0u32;
    let mut json_seen = false;
    let mut bin_seen = false;
    while offset < file_len {
        if file_len - offset < 8 {
            return Err("a chunk header is cut off".to_string());
        }
        let mut head = [0u8; 8];
        reader.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
        reader.read_exact(&mut head).map_err(|e| e.to_string())?;
        let chunk_len = u32::from_le_bytes(head[0..4].try_into().unwrap());
        let chunk_type = u32::from_le_bytes(head[4..8].try_into().unwrap());
        if chunk_len % 4 != 0 {
            return Err("a chunk length is not a multiple of 4".to_string());
        }
        let data_start = offset + 8;
        let data_end = data_start + chunk_len as u64;
        if data_end > file_len {
            return Err("a chunk extends past the end of the file".to_string());
        }
        if index == 0 {
            if chunk_type != CHUNK_JSON {
                return Err("the first chunk is not JSON".to_string());
            }
            if chunk_len == 0 || chunk_len > MAX_JSON_LEN {
                return Err("the JSON chunk has an impossible size".to_string());
            }
            let mut json = vec![0u8; chunk_len as usize];
            reader.read_exact(&mut json).map_err(|e| e.to_string())?;
            let text = std::str::from_utf8(&json)
                .map_err(|_| "the JSON chunk is not valid UTF-8".to_string())?
                .trim();
            if !text.starts_with('{') || !text.ends_with('}') {
                return Err("the JSON chunk is not a JSON object".to_string());
            }
            if !text.contains("\"asset\"") {
                return Err("the JSON chunk has no asset description".to_string());
            }
            json_seen = true;
        } else if chunk_type == CHUNK_JSON {
            return Err("there is more than one JSON chunk".to_string());
        } else if chunk_type == CHUNK_BIN {
            if index != 1 || bin_seen {
                return Err("the BIN chunk is not in the expected place".to_string());
            }
            bin_seen = true;
        } else {
            return Err(format!("unknown chunk type {chunk_type:#x}"));
        }
        offset = data_end;
        index += 1;
    }
    if !json_seen {
        return Err("there is no JSON chunk".to_string());
    }
    Ok(())
}
