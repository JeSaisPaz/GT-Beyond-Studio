//! The program's side of the helper: starts it, hands it the foreign bytes (and, for a model, the
//! files beside it) and takes its answer. This is the trust boundary: the helper has read a
//! stranger's file, so nothing it asks or says is believed without a check.
//!
//! Frames are `[tag][u32 length][bytes]`. Helper to program: H (ready), G (give me a file),
//! W (it is not locked in completely), O (an output file), R (the result, last), E (error, last). Program to helper, after H: the
//! [`Request`] as JSON and its input files, then an answer to each G; the tag is 0 for "here it is".

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use serde::{Deserialize, Serialize};
use studio_media::{EngineRecording, PictureOptions, SoundOptions};
use studio_psp::{GameCar, Stance};

use crate::sandbox;
use crate::{ImportError, Limits, MAX_ALL_FILES, MAX_FILE, safe_name};

pub(crate) const FOUND: u8 = 0;
pub(crate) const NOT_FOUND: u8 = 1;
pub(crate) const REFUSED: u8 = 2;
pub(crate) const TOO_BIG: u8 = 3;

const MAX_REQUESTS: usize = 4000;
/// An engine set, the largest job, has at most 16 files.
pub(crate) const MAX_BLOBS: usize = 64;
/// What a model may refer to. Nothing else beside it can be read.
const EXTENSIONS: [&str; 10] = [
    "gltf", "glb", "bin", "obj", "mtl", "fbx", "png", "jpg", "jpeg", "tga",
];

/// What the helper is to do with its input files.
#[derive(Serialize, Deserialize)]
pub(crate) enum Job {
    /// One model file; its neighbours are asked for. `name` tells the format.
    Model {
        name: String,
    },
    /// One GLB, checked only.
    CheckModel,
    Picture {
        options: PictureOptions,
        limits: studio_media::Limits,
    },
    Pixels {
        limits: studio_media::Limits,
    },
    Sound {
        options: SoundOptions,
        limits: studio_media::Limits,
    },
    Audio {
        limits: studio_media::Limits,
    },
    /// The recordings without their bytes; those are the input files, in order.
    Engine {
        recordings: Vec<EngineRecording>,
        limits: studio_media::Limits,
    },
    /// A PNG that fits `side` x `side` of each input picture.
    Thumbnails {
        side: u32,
        limits: studio_media::Limits,
    },
    /// Each input SVG drawn as the PNG that the game shows.
    Drawings {
        limits: studio_media::Limits,
    },
    /// A car of the player's own PSP game, read from his files by `studio_psp::car_files`; the
    /// input files are body, wheel, race body, race wheel, interior and info.
    PspCar {
        car: GameCar,
        stance: Stance,
    },
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Request {
    pub job: Job,
    pub inputs: usize,
}

pub(crate) struct Answer {
    /// JSON, whose type the job decides.
    pub result: Vec<u8>,
    pub outputs: Vec<Vec<u8>>,
    /// The helper could not be locked in completely.
    pub unlocked: bool,
}

pub(crate) fn crashed() -> ImportError {
    ImportError::new(
        "E_IMPORT_CRASHED",
        "The importer stopped while reading this file. The file is probably damaged or far too large.",
    )
}

/// Start a helper for one job. `dir` is where a model's neighbours may be read from.
pub(crate) fn run(
    job: Job,
    inputs: &[&[u8]],
    dir: Option<&Path>,
    limits: Limits,
) -> Result<Answer, ImportError> {
    let too_slow = || {
        ImportError::new(
            "E_IMPORT_TIMEOUT",
            "Reading this file took too long, so it was stopped.",
        )
    };
    if inputs.len() > MAX_BLOBS || inputs.iter().any(|i| i.len() as u64 > MAX_FILE) {
        return Err(ImportError::too_big());
    }
    let request = serde_json::to_vec(&Request {
        job,
        inputs: inputs.len(),
    })
    .map_err(|_| crashed())?;

    // Windows: a second, less locked-in attempt if the first cannot even start.
    for (attempt, &locked) in sandbox::ATTEMPTS.iter().enumerate() {
        let last = attempt + 1 == sandbox::ATTEMPTS.len();
        let mut child = match sandbox::spawn(locked, limits) {
            Ok(child) => child,
            Err(_) if !last => continue,
            Err(e) => {
                return Err(ImportError::new(
                    "E_IMPORT_START",
                    format!("The importer could not be started: {e}."),
                ));
            }
        };
        let (input, output) = child.pipes();
        let answer = std::thread::scope(|scope| {
            let (tx, rx) = mpsc::channel();
            let request = &request;
            scope.spawn(move || {
                // Nobody listens any more after a time-out.
                let _ = tx.send(serve(request, inputs, dir, input, output));
            });
            let answer = rx.recv_timeout(limits.time);
            // Also ends the thread above: its pipes close.
            child.kill();
            answer
        });
        let ended = child.wait();
        return match answer {
            Err(_) => Err(too_slow()),
            Ok(Ok(done)) => Ok(done),
            Ok(Err(Failure::Told(e))) => Err(e),
            Ok(Err(Failure::Silent { ready: false })) if !last => continue,
            Ok(Err(Failure::Silent { .. })) if ended == sandbox::Ended::OutOfTime => {
                Err(too_slow())
            }
            Ok(Err(Failure::Silent { .. })) => Err(crashed()),
        };
    }
    Err(crashed())
}

enum Failure {
    /// The helper said what is wrong.
    Told(ImportError),
    /// It ended or talked nonsense.
    Silent { ready: bool },
}

fn serve(
    request: &[u8],
    inputs: &[&[u8]],
    dir: Option<&Path>,
    mut input: impl Write,
    mut output: impl Read,
) -> Result<Answer, Failure> {
    let mut ready = false;
    let mut outputs = Vec::new();
    let mut unlocked = false;
    let mut requests = 0;
    let (mut given, mut taken) = (0u64, 0u64);
    loop {
        let silent = |_| Failure::Silent { ready };
        let (tag, data) = read_frame(&mut output).map_err(silent)?;
        match tag {
            b'H' if !ready => {
                ready = true;
                let silent = |_| Failure::Silent { ready: true };
                for bytes in std::iter::once(request).chain(inputs.iter().copied()) {
                    write_frame(&mut input, FOUND, bytes).map_err(silent)?;
                }
            }
            b'G' => {
                let Some(dir) = dir else {
                    return Err(Failure::Silent { ready });
                };
                requests += 1;
                let found = std::str::from_utf8(&data)
                    .map_err(|_| REFUSED)
                    .and_then(|wanted| {
                        if requests > MAX_REQUESTS {
                            Err(REFUSED)
                        } else {
                            resolve(dir, wanted)
                        }
                    })
                    .and_then(|path| read_limited(&path, MAX_ALL_FILES - given));
                let (status, bytes) = match found {
                    Ok(bytes) => (FOUND, bytes),
                    Err(status) => (status, Vec::new()),
                };
                given += bytes.len() as u64;
                write_frame(&mut input, status, &bytes).map_err(silent)?;
            }
            b'W' => unlocked = true,
            b'O' => {
                taken += data.len() as u64;
                if outputs.len() >= MAX_BLOBS || taken > MAX_ALL_FILES {
                    return Err(Failure::Silent { ready });
                }
                outputs.push(data);
            }
            b'R' => {
                return Ok(Answer {
                    result: data,
                    outputs,
                    unlocked,
                });
            }
            b'E' => {
                return Err(
                    serde_json::from_slice(&data).map_or(Failure::Silent { ready }, Failure::Told)
                );
            }
            _ => return Err(Failure::Silent { ready }),
        }
    }
}

pub(crate) fn write_frame(to: &mut impl Write, tag: u8, data: &[u8]) -> io::Result<()> {
    let length = u32::try_from(data.len()).map_err(|_| io::ErrorKind::InvalidData)?;
    to.write_all(&[tag])?;
    to.write_all(&length.to_le_bytes())?;
    to.write_all(data)?;
    to.flush()
}

pub(crate) fn read_frame(from: &mut impl Read) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0; 5];
    from.read_exact(&mut head)?;
    let length = u64::from(u32::from_le_bytes([head[1], head[2], head[3], head[4]]));
    if length > MAX_ALL_FILES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // Grows with what arrives, not with what is claimed.
    let mut data = Vec::new();
    from.take(length).read_to_end(&mut data)?;
    if data.len() as u64 != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok((head[0], data))
}

/// The file `wanted` beside the model: inside `dir` (canonical) also after links are followed.
/// Upper and lower case may differ, as models made on Windows often do.
fn resolve(dir: &Path, wanted: &str) -> Result<PathBuf, u8> {
    let extension = wanted.rsplit_once('.').map_or("", |(_, e)| e);
    if !safe_name(wanted) || !EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(extension)) {
        return Err(REFUSED);
    }
    let mut path = dir.to_owned();
    for part in wanted.split('/') {
        let next = path.join(part);
        path = if next.symlink_metadata().is_ok() {
            next
        } else {
            let same = |e: &std::fs::DirEntry| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(part))
            };
            let entries = std::fs::read_dir(&path).map_err(|_| NOT_FOUND)?;
            entries
                .filter_map(Result::ok)
                .find(same)
                .ok_or(NOT_FOUND)?
                .path()
        };
    }
    let real = path.canonicalize().map_err(|_| NOT_FOUND)?;
    if !real.starts_with(dir) {
        return Err(REFUSED);
    }
    Ok(real)
}

fn read_limited(path: &Path, left: u64) -> Result<Vec<u8>, u8> {
    // A pipe or device would block or never end.
    if !std::fs::metadata(path).map_err(|_| NOT_FOUND)?.is_file() {
        return Err(REFUSED);
    }
    let limit = MAX_FILE.min(left);
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|_| NOT_FOUND)?;
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| NOT_FOUND)?;
    if bytes.len() as u64 > limit {
        return Err(TOO_BIG);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_neighbours_of_the_model_are_handed_out() {
        let base =
            std::env::temp_dir().join(format!("studio-import-broker-{}", std::process::id()));
        let dir = base.join("model");
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        for file in ["secret.png", "model/textures/Paint.PNG", "model/notes.txt"] {
            std::fs::write(base.join(file), "x").unwrap();
        }
        let dir = dir.canonicalize().unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("secret.png"), dir.join("link.png")).unwrap();

        assert_eq!(
            resolve(&dir, "textures/paint.png"),
            Ok(dir.join("textures/Paint.PNG"))
        );
        let outside = base.join("secret.png");
        for wanted in [
            "../secret.png",
            "textures/../../secret.png",
            outside.to_str().unwrap(),
            "notes.txt",
            "c:/x.png",
            "..\\secret.png",
            "http://example.com/x.png",
        ] {
            assert_eq!(resolve(&dir, wanted), Err(REFUSED), "{wanted}");
        }
        #[cfg(unix)]
        assert_eq!(resolve(&dir, "link.png"), Err(REFUSED));
        assert_eq!(resolve(&dir, "missing.png"), Err(NOT_FOUND));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_helper_that_is_not_locked_in_says_so_with_its_result() {
        let answer = |frames: &[(u8, &[u8])]| {
            let mut said = Vec::new();
            for &(tag, data) in frames {
                write_frame(&mut said, tag, data).unwrap();
            }
            serve(b"{}", &[], None, Vec::new(), said.as_slice())
                .ok()
                .unwrap()
                .unlocked
        };
        assert!(answer(&[(b'H', b""), (b'W', b""), (b'R', b"{}")]));
        assert!(!answer(&[(b'H', b""), (b'R', b"{}")]));
    }
}
