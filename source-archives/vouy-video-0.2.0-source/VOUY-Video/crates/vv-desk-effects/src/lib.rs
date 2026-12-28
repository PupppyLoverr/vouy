//! The tool Effects: the effects of a clip as a row of columns, or as a graph where its picture has branches.

pub use vv_desk_base::*;

pub mod nodes;
mod shows;
mod side;
mod view;

use registry::{Registry, TimeSwitch, ToolDef};

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.part("nodes", nodes::register);
    r.part("effects", |r| {
        shows::answer();
        r.tool(ToolDef { id: "effects", name: "Effects", key: "open.effects", list: Some("effects"), head: window::on_selection, make: view::view, side: Some(side::view) });
        r.tool_head("effects", view::head);
        r.time_switch(TimeSwitch { tool: Some("effects"), command: "colour.bypass" });
    });
}
