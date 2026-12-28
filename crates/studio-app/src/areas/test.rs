//! Test: the project's mod in the real game.

use std::time::Duration;

use base64::Engine;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use studio_core::Problem;

use crate::game::{self, E_NO_GAME_RUNS};
use crate::{build, value, Answer, Studio};

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// Where the installed GT Beyond is.
    FindGame,
    /// Build the mod and start the game with it, in a window and with a save of its own. The game's pictures that show on its
    /// screens are kept for `game_pictures`.
    StartGame,
    /// End the game that the Studio started.
    StopGame,
    /// Whether the game runs, and what the mod's scripts and the game said since line `from`.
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
    /// Which of the game's pictures is drawn at this pixel of the 480x272 screen, by its key.
    PictureAt { x: u16, y: u16 },
    /// Play the running game: one line, answered when it is done. A key or a mouse button stays down until the next such line, so
    /// a press is two. `pad cross` presses cross and `pad` lets go; the buttons are up, down, left, right, cross, circle, square,
    /// triangle, start, select, l and r, several in one line, with `accel=255`, `brake=255` for the pedals and `lx=0` to `lx=255`
    /// to steer. `mouse 240 136 left` presses the mouse at a pixel of the 480x272 screen and `mouse 240 136` lets go: a click.
    /// `mouse off` takes the mouse away. `run 1000000` waits for so many microseconds of the game's time: hold a button for
    /// `run 100000`, and give a menu `run 600000` after it. `write TEXT` types into a text field, `write Return` ends it. `screenshot` shows the screen.
    GameCommand { line: String },
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    studio.find_running_game();
    let ask = |line: &str, seconds: u64| -> Result<String, Problem> {
        let mut game = studio.game();
        let game = game.as_mut().ok_or_else(|| Problem::new(E_NO_GAME_RUNS, "The game is not running."))?;
        game.ask(line, Duration::from_secs(seconds))
    };
    match command {
        Do::FindGame => value(game::find(&studio.settings())?),
        Do::StartGame => {
            if studio.game_running() {
                return Err(vec![Problem::new(game::E_GAME_BUSY, "GT Beyond is running already. Close it first.")]);
            }
            let game = game::find(&studio.settings())?;
            let project = studio.project()?;
            let held = build::hold(&project)?;
            let built = build::build(studio, &project, &held)?;
            *studio.game() = Some(game::start(&game, &build::folder(&project), &studio.folder)?);
            Ok(built)
        }
        Do::StopGame => {
            if let Some(game) = studio.game().as_mut() {
                game.stop();
            }
            Ok(Value::Null)
        }
        Do::GameState { from, everything } => match studio.game().as_mut() {
            Some(game) => value(game.state(from, everything)),
            None => Ok(json!({ "running": false, "status": null, "lines": [], "next": 0 })),
        },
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
        Do::PictureAt { x, y } => value(ask(&format!("picture {x} {y}"), 10)?),
        Do::GameCommand { line } => value(ask(&line, 60)?),
    }
}
