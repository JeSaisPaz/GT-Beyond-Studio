//! Car proposals and `gtts:data` script parts. Checks and builds are `carpaint`'s.

mod propose;
mod script;

pub use propose::{propose, propose_in, propose_toml, render_proposal, usual_turn, Confidence, Proposal};
pub use script::{list_picture, script, ScriptOptions};
pub use studio_core::Problem;
pub use studio_data::Script;
