//! Movement: the layers of what is selected, their keyframes as rows and curves, and the path on the picture.

pub use vv_desk_base::*;

pub mod keyframes;
pub mod layers;

use gpui::AppContext;
use registry::{Registry, ToolDef};

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    keyframes::register(r);
    layers::register(r);
    r.tool(ToolDef {
        id: "movement",
        name: "Movement",
        key: "workspace.motion",
        list: Some("effects"),
        head: window::on_selection,
        make: |_, cx| cx.new(keyframes::Keyframes::new).into(),
        side: Some(|window, cx| cx.new(|cx| keyframes::side::Side::new(window, cx)).into()),
    });
    r.tool_head("movement", keyframes::head);
}
