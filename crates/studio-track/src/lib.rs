//! Race tracks of mods. The road itself, its checks, its racing line and the map are `trackmake`'s, so that the Studio
//! looks at exactly what the launcher makes; here the author's model and settings are brought to it, and the track file
//! is put together.

mod build;
mod plan;
mod road;
mod settings;
#[cfg(test)]
mod tests;

pub use build::{Built, Cost, Sky, Sources, build, cost, sky_of};
pub use plan::{Plan, cameras, grid};
pub use road::{Fault, Model, Object, road};
pub use settings::{Camera, Fixed, Ground, Lamp, Means, Settings, Time};
