//! The tool Masks and tracking: the masks of a clip on its own time, what they follow, and how sure that is.

pub use vv_desk_base::*;

mod follow;
mod handles;
mod masks;
mod shape;
mod side;
mod view;

use registry::{Registry, TimeSwitch, ToolDef};

/// The tool, as the frame knows it.
const TOOL: &str = "masks";

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.part("masks", |r| {
        asks::masks::answer(asks::masks::Answers { over_picture: masks::over_picture, handles: handles::handles });
        r.tool(ToolDef { id: TOOL, name: "Masks and tracking", key: "open.masks", list: None, head: window::on_selection, make: view::view, side: Some(side::view) });
        r.tool_head(TOOL, view::head);
        r.time_switch(TimeSwitch { tool: Some(TOOL), command: "masks.only" });
        masks::register(r);
    });
}
