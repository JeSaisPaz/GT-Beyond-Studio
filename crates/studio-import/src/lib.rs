//! Everything the Studio reads from strangers: model files (glTF/GLB, OBJ, FBX) made into one
//! clean GLB by [`import`] (design 5), and pictures, sounds, returned GLBs and the cars of the
//! player's own PSP game by [`Helper`].
//!
//! All of that reading happens in a helper process that is locked in (`sandbox.rs`): it has no
//! network and opens no file. This process hands it the bytes, and for a model also the files
//! beside it that it asks for (`broker.rs`).
//!
//! The mesh tools read GLBs in the Studio's process. Give them only what [`import`] wrote or what
//! [`Helper::check_model`] accepted, also for a `model.glb` that came with someone else's project.
//!
//! A program that calls this crate must hand `import-helper` to [`helper_main`] first thing in
//! `main`, before it starts threads:
//!
//! ```ignore
//! let args: Vec<String> = std::env::args().skip(1).collect();
//! if args.first().is_some_and(|a| a == "import-helper") {
//!     std::process::exit(studio_import::helper_main(&args[1..]));
//! }
//! ```
//!
//! The GLB that comes out: metres, +Y up, +Z forward, origin on the ground in the middle of the
//! car; one root node for each part with a unique name and no transform; POSITION, NORMAL,
//! TEXCOORD_0 and u32 indices; material names unique; pictures embedded as PNG.

mod broker;
mod fbx;
mod gltf;
mod helper;
mod jobs;
mod sandbox;
mod scene;
mod track;

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use helper::helper_main;
pub use jobs::Helper;
/// For the test that proves the helper is locked in.
#[doc(hidden)]
pub use sandbox::lock;
pub use track::{Geometry, MAX_TRACK_FILE, Paint, Pixels, Placing, Shape};

/// Largest model or picture file.
const MAX_FILE: u64 = 512 << 20;
/// All files handed to the helper for one import.
const MAX_ALL_FILES: u64 = 1 << 30;
/// Design 3.6: only extreme files are refused.
const MAX_TRIANGLES: usize = 5_000_000;
const MAX_VERTICES: usize = 10_000_000;

/// Code and sentence for a computer that cannot lock the helper in completely.
const UNLOCKED: (&str, &str) = (
    "W_IMPORT_UNLOCKED",
    "This computer could not lock the importer in completely, so only import files you trust.",
);

/// One thing that was changed, left out or missing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// Stable, for translation.
    pub code: String,
    /// One plain English sentence.
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartInfo {
    pub name: String,
    pub triangles: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PictureInfo {
    pub name: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub triangles: usize,
    pub vertices: usize,
    pub parts: Vec<PartInfo>,
    pub materials: Vec<String>,
    pub pictures: Vec<PictureInfo>,
    /// Width, height and length in metres.
    pub size: [f32; 3],
    pub changes: Vec<Note>,
    pub missing: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportError {
    /// Stable, `E_IMPORT_...`.
    pub code: String,
    /// One plain English sentence.
    pub message: String,
}

impl ImportError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    fn damaged(what: &str) -> Self {
        Self::new(
            "E_IMPORT_DAMAGED",
            format!("The model file is damaged: {what}."),
        )
    }

    fn too_big() -> Self {
        Self::new(
            "E_IMPORT_TOO_BIG",
            "The model is far too large or detailed to be imported.",
        )
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ImportError {}

/// What the helper may use before it is ended.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    /// Bytes of memory.
    pub memory: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(120),
            memory: 4 << 30,
        }
    }
}

impl Limits {
    /// A race track is a hundred times a car.
    pub const TRACK: Self = Self {
        time: Duration::from_secs(600),
        memory: 8 << 30,
    };
}

/// Read the model `source` and write it as one clean GLB to `out_glb`.
pub fn import(source: &Path, out_glb: &Path) -> Result<Report, ImportError> {
    import_with_limits(source, out_glb, Limits::default())
}

pub fn import_with_limits(
    source: &Path,
    out_glb: &Path,
    limits: Limits,
) -> Result<Report, ImportError> {
    import_as(
        source,
        out_glb,
        limits,
        &["glb", "gltf", "obj", "fbx"],
        "Only GLB, glTF, FBX and OBJ models can be imported. Save the model in one of these formats.",
        MAX_FILE,
        |name| broker::Job::Model { name },
    )
}

/// Read the race track `source` and write it as one clean GLB to `out_glb`: metres and directions as they are, each
/// shape once and placed where the file places it, under the file's names.
pub fn import_track(source: &Path, out_glb: &Path) -> Result<Report, ImportError> {
    import_as(
        source,
        out_glb,
        Limits::TRACK,
        &["glb", "gltf"],
        "Tracks are imported from GLB or glTF files. In Blender: File, Export, glTF 2.0.",
        MAX_TRACK_FILE,
        |_| broker::Job::Track,
    )
}

/// What a track's `model.glb` holds, and its bytes as the page takes them. `scenery`: with normals, coordinates and
/// pictures, as the built track needs them.
pub fn track_geometry(model: &[u8], scenery: bool) -> Result<(Geometry, Vec<u8>), ImportError> {
    let answer = broker::run(
        broker::Job::TrackGeometry { scenery },
        &[model],
        None,
        Limits::TRACK,
    )?;
    let [bytes] = <[Vec<u8>; 1]>::try_from(answer.outputs).map_err(|_| broker::crashed())?;
    let geometry = Geometry::from_bytes(&bytes).ok_or_else(broker::crashed)?;
    Ok((geometry, bytes))
}

fn import_as(
    source: &Path,
    out_glb: &Path,
    limits: Limits,
    types: &[&str],
    wrong_type: &str,
    largest: u64,
    job: impl FnOnce(String) -> broker::Job,
) -> Result<Report, ImportError> {
    let not_found = |_| {
        ImportError::new(
            "E_IMPORT_NOT_FOUND",
            format!("The file {} cannot be read.", source.display()),
        )
    };
    let source = source.canonicalize().map_err(not_found)?;
    let extension = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !types.contains(&extension.as_str()) {
        return Err(ImportError::new("E_IMPORT_TYPE", wrong_type));
    }
    let size = std::fs::metadata(&source).map_err(not_found)?;
    if !size.is_file() {
        return Err(not_found(std::io::ErrorKind::InvalidInput.into()));
    }
    if size.len() > largest {
        return Err(ImportError::too_big());
    }
    let main = std::fs::read(&source).map_err(not_found)?;
    // The helper needs the name only to tell the format and to resolve neighbours.
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| safe_name(n));
    let name = name.map_or_else(|| format!("model.{extension}"), str::to_owned);
    let answer = broker::run(job(name), &[&main], source.parent(), limits)?;
    let report = serde_json::from_slice::<Report>(&answer.result).map_err(|_| broker::crashed())?;
    let glb = answer
        .outputs
        .first()
        .filter(|g| g.starts_with(b"glTF"))
        .ok_or_else(broker::crashed)?;
    std::fs::write(out_glb, glb).map_err(|e| {
        ImportError::new(
            "E_IMPORT_WRITE",
            format!("The imported model could not be saved: {e}."),
        )
    })?;
    Ok(report)
}

/// A file name the model may refer to: relative, below the model's folder, nothing clever.
fn safe_name(name: &str) -> bool {
    name.len() <= 1024
        && !name.contains(['\\', ':', '\0'])
        && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
}
