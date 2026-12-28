//! Watching `model.glb` for what Blender saved, keeping the old model for undo.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use serde::Serialize;

use crate::glb::{check_glb_file, MAX_MODEL_BYTES};
use crate::{io_problem, Problem};

static BACKUP_COUNTER: AtomicU64 = AtomicU64::new(0);
const COPY_CHUNK: usize = 64 * 1024;

/// The model that came back and the old model saved beside it. Nothing is deleted: the project's
/// undo copies `backup` back to `model` when the author asks for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackEvent {
    /// The new `model.glb` written by Blender.
    pub model: PathBuf,
    /// The copy of the model from before Blender opened (`model.before-blender-N.glb`).
    pub backup: PathBuf,
}

/// Polls one model file for a change made by Blender. The file is replaced in one step by
/// Blender, so a poll never sees half a model; a changed file is still checked to be a complete
/// GLB before Studio uses it.
#[derive(Debug)]
pub struct Watch {
    model: PathBuf,
    backup: PathBuf,
    seen: Stamp,
}

impl Watch {
    /// Start watching `model`, keeping a copy of the model as it is now beside it. The copy is
    /// never overwritten or deleted; later openings get their own numbered name.
    pub fn new(model: impl AsRef<Path>) -> Result<Watch, Problem> {
        Watch::new_with(model, || {})
    }

    fn new_with(model: impl AsRef<Path>, after_validate: impl FnOnce()) -> Result<Watch, Problem> {
        let model = absolute(model.as_ref())?;
        // Open once: check the GLB and copy the backup from this same handle, so the backup is
        // exactly the accepted bytes even if the path is replaced in the meantime.
        let mut file = crate::glb::open_model(&model)?;
        let meta = file.metadata().map_err(|e| io_problem(&model, e))?;
        check_glb_file(&model, &mut file, &meta)?;
        let seen = Stamp::from_meta(&meta);
        after_validate();
        let backup = save_backup(&model, &mut file, meta.len())?;
        Ok(Watch { model, backup, seen })
    }

    pub fn model(&self) -> &Path {
        &self.model
    }

    pub fn backup(&self) -> &Path {
        &self.backup
    }

    /// Notice a replaced model once it is a complete GLB. `Ok(None)` means no change since the
    /// last poll; `Err` with `E_GLB_INCOMPLETE` means the file changed but is damaged (the backup
    /// stays untouched and the damaged file is reported only once).
    pub fn poll(&mut self) -> Result<Option<BackEvent>, Problem> {
        self.poll_with(|| {})
    }

    fn poll_with(&mut self, mut after_validate: impl FnMut()) -> Result<Option<BackEvent>, Problem> {
        // Open the finished file once, check it and stamp it from that same handle. If the path
        // is replaced while checking, start again: the stamp always belongs to the checked file.
        for _ in 0..8 {
            let mut file = crate::glb::open_model(&self.model)?;
            let meta = file.metadata().map_err(|e| io_problem(&self.model, e))?;
            let now = Stamp::from_meta(&meta);
            if now == self.seen {
                return Ok(None);
            }
            let checked = check_glb_file(&self.model, &mut file, &meta);
            after_validate();
            let path_meta = fs::metadata(&self.model).map_err(|e| io_problem(&self.model, e))?;
            if Stamp::from_meta(&path_meta) != now {
                continue;
            }
            self.seen = now;
            return checked.map(|()| {
                Some(BackEvent { model: self.model.clone(), backup: self.backup.clone() })
            });
        }
        Ok(None)
    }
}

fn save_backup(model: &Path, file: &mut File, len: u64) -> Result<PathBuf, Problem> {
    if len > MAX_MODEL_BYTES {
        return Err(Problem::new(
            "E_GLB_TOO_BIG",
            format!(
                "The model file {} is too large: it is {} MB, and the limit is {} MB.",
                model.display(),
                len / (1024 * 1024),
                MAX_MODEL_BYTES / (1024 * 1024)
            ),
        ));
    }
    let dir = model.parent().unwrap_or_else(|| Path::new("."));
    let stem = model.file_stem().and_then(|s| s.to_str()).unwrap_or("model");
    let ext = model.extension().and_then(|s| s.to_str()).unwrap_or("glb");
    file.seek(SeekFrom::Start(0)).map_err(|e| io_problem(model, e))?;
    for _ in 0..10_000 {
        let n = BACKUP_COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
        let path = dir.join(format!("{stem}.before-blender-{n}.{ext}"));
        let mut out = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_problem(&path, e)),
        };
        match copy_limited(file, &mut out, len) {
            Ok(()) => {
                out.sync_all().ok();
                return Ok(path);
            }
            Err(problem) => {
                drop(out);
                let _ = fs::remove_file(&path);
                return Err(problem);
            }
        }
    }
    Err(io_problem(
        dir,
        io::Error::new(io::ErrorKind::AlreadyExists, "no free backup name"),
    ))
}

/// Copy exactly `len` bytes (or up to the end) in fixed-size chunks; no whole-file buffer.
fn copy_limited(src: &mut File, dst: &mut File, len: u64) -> Result<(), Problem> {
    let mut buf = vec![0u8; COPY_CHUNK];
    let mut total = 0u64;
    loop {
        let n = src.read(&mut buf).map_err(|e| Problem::new("E_IO", format!("Could not read the model file: {e}.")))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > len {
            return Err(Problem::new(
                "E_IO",
                "The model file changed while it was being copied.".to_string(),
            ));
        }
        dst.write_all(&buf[..n])
            .map_err(|e| Problem::new("E_IO", format!("Could not write the model backup: {e}.")))?;
    }
    if total != len {
        return Err(Problem::new(
            "E_IO",
            "The model file changed while it was being copied.".to_string(),
        ));
    }
    Ok(())
}

pub(crate) fn absolute(path: &Path) -> Result<PathBuf, Problem> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    std::path::absolute(path).map_err(|e| io_problem(path, e))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime: (i64, i64),
    #[cfg(windows)]
    created: Option<SystemTime>,
}

impl Stamp {
    fn from_meta(meta: &Metadata) -> Stamp {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Stamp {
                len: meta.len(),
                modified: meta.modified().ok(),
                ino: meta.ino(),
                ctime: (meta.ctime(), meta.ctime_nsec()),
            }
        }
        #[cfg(not(unix))]
        {
            Stamp {
                len: meta.len(),
                modified: meta.modified().ok(),
                #[cfg(windows)]
                created: meta.created().ok(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_glb(fill: u8) -> Vec<u8> {
        let mut json = br#"{"asset":{"version":"2.0"}}"#.to_vec();
        while json.len() % 4 != 0 {
            json.push(b' ');
        }
        let bin = [fill; 4];
        let total = (12 + 8 + json.len() + 8 + bin.len()) as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&total.to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&json);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin);
        out
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Temp {
            let p = std::env::temp_dir().join(format!(
                "studio-blender-unit-{}-{tag}-{}",
                std::process::id(),
                BACKUP_COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Temp(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn replace(path: &Path, bytes: &[u8]) {
        let tmp = path.with_file_name("replacement.glb");
        fs::write(&tmp, bytes).unwrap();
        fs::rename(&tmp, path).unwrap();
    }

    #[test]
    fn backup_comes_from_the_checked_handle_even_if_path_is_replaced() {
        let temp = Temp::new("same-handle");
        let model = temp.0.join("model.glb");
        let original = minimal_glb(1);
        let newer = minimal_glb(2);
        fs::write(&model, &original).unwrap();
        let watch = Watch::new_with(&model, || replace(&model, &newer)).unwrap();
        // The backup holds the checked bytes from the opened handle, not the file now at path.
        assert_eq!(fs::read(watch.backup()).unwrap(), original);
        assert_eq!(fs::read(&model).unwrap(), newer);
        // The path's newer bytes are reported once on the first poll.
        let mut watch = watch;
        assert!(watch.poll().unwrap().is_some());
        assert_eq!(watch.poll().unwrap(), None);
    }

    #[test]
    fn poll_does_not_report_the_old_stamp_when_path_changes_while_checking() {
        let temp = Temp::new("poll-race");
        let model = temp.0.join("model.glb");
        let first = minimal_glb(1);
        let second = minimal_glb(2);
        let third = minimal_glb(3);
        fs::write(&model, &first).unwrap();
        let mut watch = Watch::new(&model).unwrap();
        replace(&model, &second);
        let mut swapped = false;
        let event = watch
            .poll_with(|| {
                if !swapped {
                    swapped = true;
                    replace(&model, &third);
                }
            })
            .unwrap()
            .unwrap();
        assert_eq!(event.model, model);
        // The event and stamp belong to the file now at the path (the third), reported once.
        assert_eq!(fs::read(&event.model).unwrap(), third);
        assert_eq!(watch.poll().unwrap(), None);
    }
}
