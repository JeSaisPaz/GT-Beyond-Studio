//! The other jobs of the helper, in the style of [`crate::import`]: the bytes of a stranger's
//! picture, sound, returned GLB or PSP car go in, and only what the locked-in helper made of them
//! comes out.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use carread::{CarFiles, ImportedCar};
use serde::de::DeserializeOwned;
use studio_media::{
    Audio, EngineRecording, Picture, PictureOptions, PreparedEngine, PreparedPicture,
    PreparedSound, Problem, Severity, SoundOptions,
};

use crate::broker::{self, Answer, Job, crashed};
use crate::{ImportError, Limits, Report, UNLOCKED};

/// Reads strangers' bytes, each call in a helper process of its own with these limits.
/// It is what `studio_media::add`, `replace` and `game_pictures` take.
#[derive(Debug, Default)]
pub struct Helper {
    pub limits: Limits,
    unlocked: AtomicBool,
}

fn result<T: DeserializeOwned>(answer: &Answer) -> Result<T, ImportError> {
    serde_json::from_slice(&answer.result).map_err(|_| crashed())
}

fn only(outputs: Vec<Vec<u8>>) -> Result<Vec<u8>, ImportError> {
    <[Vec<u8>; 1]>::try_from(outputs)
        .map(|[one]| one)
        .map_err(|_| crashed())
}

impl Helper {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    /// The warning to show with what this value has read, if this computer could not lock a helper
    /// in completely. Model reports carry it themselves.
    pub fn warning(&self) -> Option<Problem> {
        let warning = || Problem {
            severity: Some(Severity::Warning),
            ..Problem::new(UNLOCKED.0, UNLOCKED.1)
        };
        self.unlocked.load(Ordering::Relaxed).then(warning)
    }

    fn jobs(&self, job: Job, inputs: &[&[u8]]) -> Result<Answer, ImportError> {
        // Reading a picture or a sound needs far less than a detailed model.
        let most = match job {
            Job::Picture { .. }
            | Job::Pixels { .. }
            | Job::Thumbnails { .. }
            | Job::Drawings { .. } => Some(Duration::from_secs(30)),
            Job::Sound { .. } | Job::Audio { .. } | Job::Engine { .. } => {
                Some(Duration::from_secs(120))
            }
            _ => None,
        };
        let limits = most.map_or(self.limits, |time| Limits {
            time: time.min(self.limits.time),
            memory: self.limits.memory.min(1 << 30),
        });
        let answer = broker::run(job, inputs, None, limits)?;
        self.unlocked.fetch_or(answer.unlocked, Ordering::Relaxed);
        Ok(answer)
    }

    fn run(&self, job: Job, input: &[u8]) -> Result<Answer, ImportError> {
        self.jobs(job, &[input])
    }

    /// A car of the player's own PSP game: `carread::car_files` reads his files here, the
    /// helper looks inside them.
    pub fn convert_car(&self, files: CarFiles) -> Result<ImportedCar, ImportError> {
        let CarFiles {
            car,
            stance,
            body,
            wheel,
            race_body,
            race_wheel,
            info,
        } = files;
        let inputs: [&[u8]; 5] = [&body, &wheel, &race_body, &race_wheel, &info];
        let answer = self.jobs(Job::PspCar { car, stance }, &inputs)?;
        let mut car: ImportedCar = result(&answer)?;
        let [menu, race] = <[Vec<u8>; 2]>::try_from(answer.outputs).map_err(|_| crashed())?;
        if ![&menu, &race].iter().all(|glb| glb.starts_with(b"glTF")) {
            return Err(crashed());
        }
        (car.menu.glb, car.race.glb) = (menu, race);
        Ok(car)
    }

    /// A PNG of each picture (PNG, JPEG, TGA or SVG) that fits `side` x `side`, in the same order.
    pub fn thumbnails(
        &self,
        pictures: &[Vec<u8>],
        side: u32,
        limits: studio_media::Limits,
    ) -> Vec<Result<Vec<u8>, ImportError>> {
        self.each(|| Job::Thumbnails { side, limits }, pictures)
    }

    /// Each SVG of a mod's `pictures/` drawn as `gtmod build` draws it, in the same order.
    pub fn draw_svgs(
        &self,
        svgs: &[Vec<u8>],
        limits: studio_media::Limits,
    ) -> Vec<Result<Vec<u8>, ImportError>> {
        self.each(|| Job::Drawings { limits }, svgs)
    }

    /// Many pictures, a few helpers. A helper that a hostile one ends is followed by one for each
    /// of its pictures, so the others still come.
    fn each(&self, job: impl Fn() -> Job, inputs: &[Vec<u8>]) -> Vec<Result<Vec<u8>, ImportError>> {
        let together =
            |inputs: &[&[u8]]| -> Result<Vec<Result<Vec<u8>, ImportError>>, ImportError> {
                let answer = self.jobs(job(), inputs)?;
                let wrong: Vec<Option<ImportError>> = result(&answer)?;
                if wrong.len() != inputs.len() || answer.outputs.len() != inputs.len() {
                    return Err(crashed());
                }
                Ok(wrong
                    .into_iter()
                    .zip(answer.outputs)
                    .map(|(wrong, png)| match wrong {
                        Some(error) => Err(error),
                        None if png.starts_with(b"\x89PNG") => Ok(png),
                        None => Err(crashed()),
                    })
                    .collect())
            };
        let mut all = Vec::with_capacity(inputs.len());
        let mut rest = inputs;
        while !rest.is_empty() {
            // Up to 64 files and 64 MiB at a time, but always one.
            let mut bytes = 0;
            let fits = rest.iter().take(broker::MAX_BLOBS).take_while(|one| {
                bytes += one.len();
                bytes <= 64 << 20
            });
            let (batch, after) = rest.split_at(fits.count().max(1));
            rest = after;
            let batch: Vec<&[u8]> = batch.iter().map(Vec::as_slice).collect();
            match together(&batch) {
                Ok(done) => all.extend(done),
                Err(error) if batch.len() == 1 => all.push(Err(error)),
                Err(_) => {
                    for one in &batch {
                        all.push(
                            together(&[one]).and_then(|mut done| done.pop().ok_or_else(crashed)?),
                        );
                    }
                }
            }
        }
        all
    }

    /// Check a GLB that another program saved, such as Blender. When this says yes, give exactly
    /// these bytes to the Studio's mesh tools: do not read the file again.
    pub fn check_model(&self, glb: &[u8]) -> Result<Report, ImportError> {
        result(&self.run(Job::CheckModel, glb)?)
    }

    /// `studio_media::prepare_picture`: the PNG the game accepts.
    pub fn prepare_picture(
        &self,
        bytes: &[u8],
        options: &PictureOptions,
        limits: studio_media::Limits,
    ) -> Result<PreparedPicture, ImportError> {
        let answer = self.run(
            Job::Picture {
                options: *options,
                limits,
            },
            bytes,
        )?;
        let mut picture: PreparedPicture = result(&answer)?;
        picture.png = only(answer.outputs)?;
        Ok(picture)
    }

    /// `studio_media::decode_picture`: the pixels.
    pub fn decode_picture(
        &self,
        bytes: &[u8],
        limits: studio_media::Limits,
    ) -> Result<Picture, ImportError> {
        let answer = self.run(Job::Pixels { limits }, bytes)?;
        let mut picture: Picture = result(&answer)?;
        picture.rgba = only(answer.outputs)?;
        if picture.rgba.len() as u64 != picture.frames().saturating_mul(4) {
            return Err(crashed());
        }
        Ok(picture)
    }

    /// `studio_media::prepare_sound`: the finished WAV or OGG.
    pub fn prepare_sound(
        &self,
        bytes: &[u8],
        options: &SoundOptions,
        limits: studio_media::Limits,
    ) -> Result<PreparedSound, ImportError> {
        let answer = self.run(
            Job::Sound {
                options: *options,
                limits,
            },
            bytes,
        )?;
        let mut sound: PreparedSound = result(&answer)?;
        sound.bytes = only(answer.outputs)?;
        Ok(sound)
    }

    /// `studio_media::decode_audio`: the samples.
    pub fn decode_audio(
        &self,
        bytes: &[u8],
        limits: studio_media::Limits,
    ) -> Result<Audio, ImportError> {
        let answer = self.run(Job::Audio { limits }, bytes)?;
        let mut audio: Audio = result(&answer)?;
        let samples = only(answer.outputs)?;
        let (samples, rest) = samples.as_chunks::<4>();
        audio.samples = samples.iter().map(|s| f32::from_le_bytes(*s)).collect();
        if !rest.is_empty()
            || audio.channels == 0
            || !audio.samples.len().is_multiple_of(audio.channels.into())
        {
            return Err(crashed());
        }
        Ok(audio)
    }

    /// `studio_media::prepare_engine_set`: the recordings of one engine, in one helper.
    pub fn prepare_engine_set(
        &self,
        recordings: &[EngineRecording],
        limits: studio_media::Limits,
    ) -> Result<Vec<PreparedEngine>, ImportError> {
        let inputs: Vec<&[u8]> = recordings.iter().map(|r| r.bytes.as_slice()).collect();
        let without = recordings
            .iter()
            .map(|r| EngineRecording {
                source_name: r.source_name.clone(),
                bytes: Vec::new(),
                rpm: r.rpm,
                load: r.load,
                gear: r.gear,
                cylinders: r.cylinders,
            })
            .collect();
        let answer = self.jobs(
            Job::Engine {
                recordings: without,
                limits,
            },
            &inputs,
        )?;
        let mut set: Vec<PreparedEngine> = result(&answer)?;
        if set.len() != answer.outputs.len() {
            return Err(crashed());
        }
        for (recording, bytes) in set.iter_mut().zip(answer.outputs) {
            recording.bytes = bytes;
        }
        Ok(set)
    }
}

fn problem(error: ImportError) -> Problem {
    Problem::new(&error.code, error.message)
}

impl studio_media::Readers for Helper {
    fn thumbnails(
        &self,
        pictures: &[Vec<u8>],
        side: u32,
        limits: studio_media::Limits,
    ) -> Vec<Result<Vec<u8>, Problem>> {
        let made = Helper::thumbnails(self, pictures, side, limits);
        made.into_iter().map(|one| one.map_err(problem)).collect()
    }

    fn picture(
        &self,
        bytes: &[u8],
        options: &PictureOptions,
        limits: studio_media::Limits,
    ) -> Result<PreparedPicture, Problem> {
        self.prepare_picture(bytes, options, limits)
            .map_err(problem)
    }

    fn sound(
        &self,
        bytes: &[u8],
        options: &SoundOptions,
        limits: studio_media::Limits,
    ) -> Result<PreparedSound, Problem> {
        self.prepare_sound(bytes, options, limits).map_err(problem)
    }

    fn engine_set(
        &self,
        recordings: &[EngineRecording],
        limits: studio_media::Limits,
    ) -> Result<Vec<PreparedEngine>, Problem> {
        self.prepare_engine_set(recordings, limits).map_err(problem)
    }
}
