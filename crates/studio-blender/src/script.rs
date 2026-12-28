//! Opening a model in Blender's window with the embedded Python script.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use crate::blender::Blender;
use crate::session::{BackEvent, Watch};
use crate::{io_problem, Problem};

/// The script given to `blender --python`. It empties the start scene, imports the GLB,
/// keeps names and materials, sets metres, and adds "Send back to GT Beyond Studio".
pub const SCRIPT: &str = include_str!("../assets/gt_studio_blender.py");

static SCRIPT_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The command line that opens `model` in Blender's window and runs the script. Paths are
/// passed as separate arguments, never through a shell, so spaces and non-ASCII letters are
/// safe.
pub fn blender_command(blender: &Blender, script: &Path, model: &Path) -> Command {
    let mut command = Command::new(&blender.path);
    command.arg("--python").arg(script).arg("--").arg(model);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Own process group so closing Studio's terminal does not take Blender down.
        command.process_group(0);
    }
    command
}

/// Write the embedded Python script to a free file in the temporary folder.
pub fn script_file() -> Result<PathBuf, Problem> {
    let dir = std::env::temp_dir();
    for _ in 0..1000 {
        let n = SCRIPT_COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
        let path = dir.join(format!("gtstudio-blender-{}-{n}.py", std::process::id()));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_problem(&path, e)),
        };
        file.write_all(SCRIPT.as_bytes()).map_err(|e| io_problem(&path, e))?;
        return Ok(path);
    }
    Err(io_problem(
        &dir,
        std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free script name"),
    ))
}

/// Open `glb` in Blender's window and watch it for what is sent back. The model is expected to
/// be a copy in a temporary folder: Blender replaces it in place. The old bytes stay beside it
/// as a backup and the event names both paths, never deleting either.
pub fn open(blender: &Blender, glb: &Path) -> Result<Handle, Problem> {
    // Watch::new opens the model once, checks the GLB and copies the backup from that handle.
    let watch = Watch::new(glb)?;
    let model = watch.model().to_path_buf();
    let script = match script_file() {
        Ok(script) => script,
        Err(problem) => {
            let _ = std::fs::remove_file(watch.backup());
            return Err(problem);
        }
    };
    let child = match blender_command(blender, &script, &model).spawn() {
        Ok(child) => child,
        Err(e) => {
            let _ = std::fs::remove_file(watch.backup());
            let _ = std::fs::remove_file(&script);
            return Err(Problem::new(
                "E_BLENDER_LAUNCH",
                format!("Blender at {} could not be started: {}.", blender.path.display(), e),
            ));
        }
    };
    Ok(Handle { blender: blender.clone(), script, watch, child, closed: false })
}

/// Something that happened to a model open in Blender.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// Blender replaced the model with a complete GLB. `backup` is the old model, kept for undo.
    SentBack { model: PathBuf, backup: PathBuf },
    /// The Blender window closed normally.
    Closed,
    /// The model that came back is damaged, or Blender failed.
    Error { problem: Problem },
}

/// One model open in Blender's window. Keeps polling non-blocking; never longer than a file
/// check.
#[derive(Debug)]
pub struct Handle {
    blender: Blender,
    script: PathBuf,
    watch: Watch,
    child: Child,
    closed: bool,
}

impl Handle {
    pub fn blender(&self) -> &Blender {
        &self.blender
    }

    pub fn script(&self) -> &Path {
        &self.script
    }

    pub fn model(&self) -> &Path {
        self.watch.model()
    }

    /// The copy of the model from before Blender opened it; undo puts this back.
    pub fn backup(&self) -> &Path {
        self.watch.backup()
    }

    /// Report the next thing that happened, if any: a complete GLB sent back (with the old
    /// model's backup path), Blender closed, or an error. Call it regularly; each event is
    /// answered once.
    pub fn poll(&mut self) -> Option<Event> {
        match self.watch.poll() {
            Ok(Some(BackEvent { model, backup })) => {
                return Some(Event::SentBack { model, backup });
            }
            Ok(None) => {}
            Err(problem) => return Some(Event::Error { problem }),
        }
        if !self.closed {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    self.closed = true;
                    if status.success() {
                        return Some(Event::Closed);
                    }
                    return Some(Event::Error {
                        problem: Problem::new(
                            "E_BLENDER_FAILED",
                            format!(
                                "Blender at {} closed with an error ({}).",
                                self.blender.path.display(),
                                status
                            ),
                        ),
                    });
                }
                Ok(None) => {}
                Err(e) => {
                    self.closed = true;
                    return Some(Event::Error {
                        problem: Problem::new(
                            "E_BLENDER_FAILED",
                            format!("Could not check whether Blender is still open: {e}."),
                        ),
                    });
                }
            }
        }
        None
    }
}
