//! Several cameras of one moment (`docs/design.md`, 6.8).
//!
//! - `run`: the parts of a camera clip and where things stand, without drawing
//! - `make`: a camera clip out of files or clips, and putting one in step again
//! - `tool`: what stands in the place of the timeline
//! - `wall`: the cameras side by side, all at the same moment
//! - `cuts`: the ruler, the parts and the sound
//! - `side`: the right side

pub use vv_desk_base::*;

pub mod cuts;
pub mod make;
pub mod run;
pub mod side;
pub mod tool;
pub mod wall;

use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.part("cameras", tool::register);
}
