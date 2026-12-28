//! Car proposals, located checks, `gt.car.v1` builds and `gtts:data` script parts.

mod build;
mod check;
mod picture;
mod propose;
mod script;
mod show;

pub use build::{build_car, Built};
pub use check::{check, wheelbase_warning};
pub use propose::{propose, propose_in, propose_toml, render_proposal, usual_turn, Confidence, Proposal};
pub use script::{list_picture, script, ScriptOptions};
pub use show::Shown;
pub use studio_core::Problem;
pub use studio_data::Script;
