//! Test: the project's mod in the real game.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine;
use gtcore::job::Job;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use studio_core::Problem;

use crate::game::{self, E_NO_GAME_RUNS};
use crate::{build, value, Answer, Studio};

/// `find_picture` ended without a click.
pub const E_NO_CLICK: &str = "E_NO_CLICK";

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// Where the installed GT Beyond is.
    FindGame,
    /// Build the mod, paint the cars of its liveries and start the game with it, in a window and with a save of its own. The game's pictures that show on its
    /// screens are kept for `game_pictures`. With a track of the project, a race on it with three opponents starts when the game's
    /// main menu opens.
    StartGame {
        #[serde(default)]
        track: Option<String>,
    },
    /// End the game that the Studio started, or stop a `start_game` that still paints.
    StopGame,
    /// Whether the game runs, how many cars of how many are painted while it is `starting`, and what the mod's scripts and the game said since line `from`.
    GameState {
        /// `next` of the answer before.
        #[serde(default)]
        from: usize,
        /// Also the game's own system lines, thousands a minute.
        #[serde(default)]
        everything: bool,
    },
    /// Build the mod again and let the running game read its scripts, pictures and sounds anew. Cars, prices and other
    /// tables need a new start; the answer says so.
    ReloadGame,
    /// A picture of the running game: a PNG file, and the same in base64.
    Screenshot,
    /// The pictures drawn at this pixel of the 480x272 screen of the running game, the topmost first. `name` is what
    /// `game_picture_replace` takes for it. In its place stands `why` where a mod cannot replace the picture: `text` is a letter
    /// of a text, `made` a film, a copy of the screen or another one that has a new name each time, `mod` a picture of a mod
    /// itself (`file`), `mod_car` a car of a mod.
    PictureAt { x: u16, y: u16 },
    /// Wait for the user's next click in the window of the running game and say what is there, as `picture_at` does. The game
    /// itself gets nothing of that click.
    FindPicture {
        /// How long to wait, 1 to 600 (absent = 60).
        seconds: Option<u64>,
    },
    /// End a `find_picture` that still waits: the next click is the game's again.
    FindPictureStop,
    /// Play the running game: one line, answered when it is done. A key or a mouse button stays down until the next such line, so
    /// a press is two. `pad cross` presses cross and `pad` lets go; the buttons are up, down, left, right, cross, circle, square,
    /// triangle, start, select, l and r, several in one line, with `accel=255`, `brake=255` for the pedals and `lx=0` to `lx=255`
    /// to steer. `mouse 240 136 left` presses the mouse at a pixel of the 480x272 screen and `mouse 240 136` lets go: a click.
    /// `mouse off` takes the mouse away. `run 1000000` waits for so many microseconds of the game's time: hold a button for
    /// `run 100000`, and give a menu `run 600000` after it. `write TEXT` types into a text field, `write Return` ends it. `screenshot` shows the screen.
    GameCommand { line: String },
}

/// A game that is being started, for the window to show and to stop.
#[derive(Default, Serialize)]
struct Starting {
    #[serde(skip)]
    cancel: Option<Arc<AtomicBool>>,
    /// Cars painted.
    done: u64,
    total: u64,
}

#[derive(Default)]
struct Start(Arc<Mutex<Starting>>);

fn lock(starting: &Mutex<Starting>) -> MutexGuard<'_, Starting> {
    starting.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One start at a time; over when dropped.
struct Busy(Arc<Mutex<Starting>>);

impl Drop for Busy {
    fn drop(&mut self) {
        *lock(&self.0) = Starting::default();
    }
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    let starting = studio.keep(|start: &mut Start| start.0.clone());
    studio.find_running_game();
    let ask = |line: &str, seconds: u64| -> Result<String, Problem> {
        let mut game = studio.game();
        let game = game.as_mut().ok_or_else(|| Problem::new(E_NO_GAME_RUNS, "The game is not running."))?;
        game.ask(line, Duration::from_secs(seconds))
    };
    match command {
        Do::FindGame => value(game::find(&studio.settings())?),
        Do::StartGame { track } => {
            let cancel = Arc::new(AtomicBool::new(false));
            {
                let mut now = lock(&starting);
                if now.cancel.is_some() || studio.game_running() {
                    return Err(vec![Problem::new(game::E_GAME_BUSY, "GT Beyond is running already. Close it first.")]);
                }
                now.cancel = Some(cancel.clone());
            }
            let busy = Busy(starting);
            let shared = busy.0.clone();
            let job = Job::with_cancel(cancel, move |done, total| {
                eprintln!("painted {done} of {total} cars");
                let mut now = lock(&shared);
                (now.done, now.total) = (done, total);
            });
            let game = game::find(&studio.settings())?;
            let project = studio.project()?;
            let held = build::hold(&project)?;
            let built = build::build(studio, &project, &held)?;
            let mod_folder = build::folder(&project);
            let test = match &track {
                Some(track) => {
                    let of = gtcore::Manifest::load(&mod_folder).map_err(Problem::from)?.id;
                    Some(crate::areas::tracks::test_race(studio, &project, track, &of)?)
                }
                None => None,
            };
            *studio.game() = Some(game::start(&game, &mod_folder, test.as_deref(), &studio.folder, &job)?);
            Ok(built)
        }
        Do::StopGame => {
            if let Some(cancel) = &lock(&starting).cancel {
                cancel.store(true, Ordering::Relaxed);
            }
            if let Some(game) = studio.game().as_mut() {
                game.stop();
            }
            Ok(Value::Null)
        }
        Do::GameState { from, everything } => {
            let mut state = match studio.game().as_mut() {
                Some(game) => value(game.state(from, everything))?,
                None => json!({ "running": false, "status": null, "lines": [], "next": 0 }),
            };
            let now = lock(&starting);
            state["starting"] = if now.cancel.is_some() { json!(*now) } else { Value::Null };
            Ok(state)
        }
        Do::ReloadGame => {
            let project = studio.project()?;
            // The game reads the folder until it has answered.
            let held = build::hold(&project)?;
            build::build(studio, &project, &held)?;
            let id = gtcore::Manifest::load(build::folder(&project)).map_err(Problem::from)?.id;
            value(ask(&format!("reload {id}"), 60)?)
        }
        Do::Screenshot => {
            let file = std::env::temp_dir().join(format!("gt-beyond-studio-{}.png", std::process::id()));
            let said = ask(&format!("shot {}", file.display()), 20)?;
            if !file.is_file() {
                return Err(vec![Problem::new(game::E_CONNECTION, format!("The game made no picture: {said}"))]);
            }
            let png = studio_core::files::read_outside(&file)?;
            Ok(json!({ "picture": file, "data": base64::engine::general_purpose::STANDARD.encode(png) }))
        }
        Do::PictureAt { x, y } => pictures(&ask(&format!("find {x} {y}"), 10).map_err(too_old)?),
        Do::FindPicture { seconds } => {
            ask("find click", 10).map_err(too_old)?;
            let until = Instant::now() + Duration::from_secs(seconds.unwrap_or(60).clamp(1, 600));
            loop {
                // Each question is one of its own: the rest of the Studio goes on using the game.
                std::thread::sleep(Duration::from_millis(100));
                match ask("find", 10)?.as_str() {
                    "waiting" if Instant::now() < until => {}
                    "waiting" => {
                        ask("find off", 10)?;
                        return Err(vec![Problem::new(E_NO_CLICK, "Nobody clicked in the game's window.")]);
                    }
                    "off" => return Err(vec![Problem::new(E_NO_CLICK, "The search was ended.")]),
                    found => return pictures(found),
                }
            }
        }
        Do::FindPictureStop => value(ask("find off", 10)?),
        Do::GameCommand { line } => value(ask(&line, 60)?),
    }
}

/// The game's list of pictures at a place of its screen (`find` in `runtime/app/headless_control.hpp` of GT Beyond).
fn pictures(answer: &str) -> Answer {
    let unread = |_| vec![Problem::new(game::E_CONNECTION, format!("The game's answer cannot be read: {answer}"))];
    serde_json::from_str(answer).map_err(unread)
}

/// Before 0.5.0 a game knows no `find`.
fn too_old(problem: Problem) -> Problem {
    if problem.code == game::E_GAME_SAID && problem.message.starts_with("unknown command") {
        return Problem::new(game::E_GAME_OLD, "This GT Beyond cannot find pictures yet: update it to 0.5.0 or newer.");
    }
    problem
}
