//! Colour, looks and scopes. Colour and looks use each other throughout, so they are one crate.

pub use vv_desk_base::*;

pub mod colour;
pub mod looks;
pub mod scopes;

use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.part("colour", colour::register);
    r.part("looks", looks::register);
    r.part("scopes", scopes::register);
    r.tool(registry::ToolDef {
        id: colour::TOOL,
        name: "Colour",
        key: "workspace.colour",
        list: Some("looks"),
        head: |cx| match colour::tool::unselected(state::app(cx).read(cx)) {
            Some(c) => registry::ToolHead { on: names::clip_name(&state::app(cx).read(cx).project, &c).into(), facts: Default::default() },
            None => window::on_selection(cx),
        },
        make: colour::tool::make,
        side: Some(scopes::make),
    });
}
