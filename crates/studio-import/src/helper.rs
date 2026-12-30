//! The helper process: locks itself in, takes the model from the program over its pipes, turns it
//! into the clean GLB and sends that back.

use std::io::{self, Write};
use std::mem::take;
use std::time::Duration;

use carread::CarFiles;

use crate::broker::{
    FOUND, Job, MAX_BLOBS, NOT_FOUND, Request, TOO_BIG, crashed, read_frame, write_frame,
};
use crate::sandbox;
use crate::scene::{Files, Scene};
use crate::{ImportError, Limits, MAX_ALL_FILES, UNLOCKED, fbx, gltf};

/// The hidden mode `import-helper`: `args` are those after it. Returns the exit code.
/// Call it first thing in `main`, before the program starts threads.
pub fn helper_main(args: &[String]) -> i32 {
    let number = |i: usize| args.get(i).and_then(|a| a.parse::<u64>().ok());
    let default = Limits::default();
    let memory = number(0).unwrap_or(default.memory);
    let seconds = number(1)
        .map_or(default.time, Duration::from_secs)
        .as_secs();
    let confinement = sandbox::lock(memory, seconds);
    match run(confinement) {
        Ok(()) => 0,
        // The program on the other side is gone.
        Err(_) => 1,
    }
}

fn run(confinement: sandbox::Confinement) -> io::Result<()> {
    let mut out = io::stdout().lock();
    let mut pipe = Pipe {
        input: io::stdin().lock(),
        output: &mut out,
        largest: MAX_ALL_FILES,
    };
    write_frame(pipe.output, b'H', &[])?;
    let request: Request = serde_json::from_slice(&read_frame(&mut pipe.input, MAX_ALL_FILES)?.1)?;
    let caps = request.job.caps();
    pipe.largest = caps.file;
    let inputs = (0..request.inputs.min(MAX_BLOBS))
        .map(|_| read_frame(&mut pipe.input, caps.file).map(|(_, data)| data))
        .collect::<io::Result<Vec<_>>>()?;
    let unlocked = !confinement.files || !confinement.network;
    if unlocked {
        write_frame(pipe.output, b'W', &[])?;
    }
    match work(request.job, inputs, &mut pipe, unlocked) {
        Ok((result, outputs)) => {
            for output in outputs {
                write_frame(pipe.output, b'O', &output)?;
            }
            write_frame(pipe.output, b'R', &result)
        }
        Err(error) => write_frame(pipe.output, b'E', &serde_json::to_vec(&error)?),
    }
}

/// Reads one picture of many.
type Each<'a> = &'a dyn Fn(&[u8]) -> Result<Vec<u8>, ImportError>;

/// The job's result as JSON, and its output files.
type Done = (Vec<u8>, Vec<Vec<u8>>);

fn work(
    job: Job,
    mut inputs: Vec<Vec<u8>>,
    files: &mut dyn Files,
    unlocked: bool,
) -> Result<Done, ImportError> {
    fn done(result: &impl serde::Serialize, outputs: Vec<Vec<u8>>) -> Result<Done, ImportError> {
        Ok((serde_json::to_vec(result).map_err(|_| crashed())?, outputs))
    }
    let problem = |p: studio_media::Problem| ImportError::new(&p.code, p.message);
    if let Job::Engine {
        mut recordings,
        limits,
    } = job
    {
        if recordings.len() != inputs.len() {
            return Err(crashed());
        }
        for (recording, bytes) in recordings.iter_mut().zip(inputs) {
            recording.bytes = bytes;
        }
        let mut set = studio_media::prepare_engine_set(&recordings, limits).map_err(problem)?;
        let outputs = set.iter_mut().map(|r| take(&mut r.bytes)).collect();
        return done(&set, outputs);
    }
    // Many pictures in one helper: one that cannot be read does not take the others with it.
    let each = |read: Each| {
        let mut wrong = Vec::with_capacity(inputs.len());
        let outputs = inputs
            .iter()
            .map(|bytes| {
                let made = read(bytes);
                wrong.push(made.as_ref().err().cloned());
                made.unwrap_or_default()
            })
            .collect();
        done(&wrong, outputs)
    };
    if let Job::Thumbnails { side, limits } = job {
        return each(&|bytes| studio_media::thumbnail(bytes, side, limits).map_err(problem));
    }
    if let Job::Drawings { limits } = job {
        return each(&|bytes| draw(bytes, limits));
    }
    if let Job::PspCar { car, stance } = job {
        let [body, wheel, race_body, race_wheel, info] =
            inputs.try_into().map_err(|_| crashed())?;
        let files = CarFiles {
            car,
            stance,
            body,
            wheel,
            race_body,
            race_wheel,
            info,
        };
        let mut car = carread::convert(files).map_err(|e| ImportError::new(&e.code, e.message))?;
        let models = vec![take(&mut car.menu.glb), take(&mut car.race.glb)];
        return done(&car, models);
    }
    let input = inputs.pop().ok_or_else(crashed)?;
    let mut scene = Scene::default();
    if unlocked {
        scene.change(UNLOCKED.0, UNLOCKED.1);
    }
    match job {
        Job::Model { name } => {
            convert(&name, input, files, &mut scene)?;
            let (report, glb) = scene.finish(is(&name, "obj"))?;
            done(&report, vec![glb])
        }
        Job::CheckModel => {
            gltf::check(&input, &mut scene)?;
            done(&scene.checked()?, Vec::new())
        }
        Job::Track => {
            scene.track = Some(Vec::new());
            gltf::read(&input, files, &mut scene)?;
            drop(input);
            let (report, glb) = scene.finish_track()?;
            done(&report, vec![glb])
        }
        Job::TrackGeometry { scenery } => {
            scene.track = Some(Vec::new());
            scene.no_pictures = !scenery;
            gltf::read_alone(&input, &mut scene)?;
            drop(input);
            done(&(), vec![scene.geometry(scenery)?.to_bytes()])
        }
        Job::Picture { options, limits } => {
            let mut picture =
                studio_media::prepare_picture(&input, &options, limits).map_err(problem)?;
            let png = take(&mut picture.png);
            done(&picture, vec![png])
        }
        Job::Pixels { limits } => {
            let mut picture = studio_media::decode_picture(&input, limits).map_err(problem)?;
            let rgba = take(&mut picture.rgba);
            done(&picture, vec![rgba])
        }
        Job::Sound { options, limits } => {
            let mut sound =
                studio_media::prepare_sound(&input, &options, limits).map_err(problem)?;
            let bytes = take(&mut sound.bytes);
            done(&sound, vec![bytes])
        }
        Job::Audio { limits } => {
            let mut audio = studio_media::decode_audio(&input, limits).map_err(problem)?;
            let samples = take(&mut audio.samples)
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect();
            done(&audio, vec![samples])
        }
        Job::Engine { .. } | Job::Thumbnails { .. } | Job::Drawings { .. } | Job::PspCar { .. } => {
            Err(crashed())
        }
    }
}

/// The PNG of a mod's `pictures/<name>.svg`, as `gtmod build` makes it (the same drawing
/// library, size and mark), so that the Studio's build never draws an SVG outside this process.
fn draw(svg: &[u8], limits: studio_media::Limits) -> Result<Vec<u8>, ImportError> {
    // The largest a picture of a mod is drawn (`gtmod::pictures`).
    const BOX: (f32, f32) = (1920.0, 1088.0);
    let unreadable = |why: &str| {
        ImportError::new(
            "E_PICTURE_DECODE",
            format!("This SVG cannot be drawn: {why}."),
        )
    };
    studio_media::check_svg_cheaply(svg, limits)
        .map_err(|p| ImportError::new(&p.code, p.message))?;
    let tree = hdart::parse(svg).map_err(|e| unreadable(&e))?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let scale = (BOX.0 / width).min(BOX.1 / height);
    let side = |n: f32| ((n * scale).round() as u32).max(1);
    let (width, height) = (
        side(width).min(BOX.0 as u32),
        side(height).min(BOX.1 as u32),
    );
    let mut pixels = vec![0; width as usize * height as usize * 4];
    hdart::draw(&tree, width, height, &mut pixels).ok_or_else(|| unreadable("it has no size"))?;
    if pixels.iter().all(|&p| p == 0) {
        return Err(unreadable(
            "it draws nothing, as text and linked or embedded pictures are left out",
        ));
    }
    gtcore::picture::encode(&pixels, width, height).map_err(|e| unreadable(&e))
}

fn is(name: &str, extension: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
}

fn convert(
    name: &str,
    main: Vec<u8>,
    files: &mut dyn Files,
    scene: &mut Scene,
) -> Result<(), ImportError> {
    // The content decides between the binary and the text form of glTF, not the name.
    if main.starts_with(b"glTF") || is(name, "gltf") || is(name, "glb") {
        gltf::read(&main, files, scene)
    } else {
        fbx::read(name, main, is(name, "obj"), files, scene)
    }
}

struct Pipe<'a, W: Write> {
    input: io::StdinLock<'a>,
    output: &'a mut W,
    /// Of one file the program sends.
    largest: u64,
}

impl<W: Write> Files for Pipe<'_, W> {
    fn get(&mut self, name: &str) -> Result<Vec<u8>, &'static str> {
        let gone = |_| "it could not be read";
        write_frame(self.output, b'G', name.as_bytes()).map_err(gone)?;
        match read_frame(&mut self.input, self.largest).map_err(gone)? {
            (FOUND, data) => Ok(data),
            (NOT_FOUND, _) => Err("it is not beside the model"),
            (TOO_BIG, _) => Err("it is too large"),
            _ => Err("only model and picture files inside the model's folder are read"),
        }
    }
}
