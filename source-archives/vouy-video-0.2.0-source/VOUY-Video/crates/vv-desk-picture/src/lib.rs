//! The picture and the time row under it (`docs/design.md`, 3.7).

pub use vv_desk_base::*;

mod dropper;
mod grips;
mod inset;
mod lines;
pub mod monitor;
mod time_row;
mod two;

use registry::{Registry, TimeSwitch};

pub fn register(r: &mut Registry) {
    r.part("monitor", |r| {
        monitor::register(r);
        lines::register(r);
        // What each tool switches on the picture (6.0). A tool that is rebuilt registers its own.
        for (tool, command) in [("colour", "colour.bypass"), ("colour", "colour.compare"), ("movement", "picture.path"), ("movement", "view.safe_areas")] {
            r.time_switch(TimeSwitch { tool: Some(tool), command });
        }
    });
}
