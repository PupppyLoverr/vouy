//! The Design tab. Each file draws one group of properties; this one says which groups a selection has.

mod add;
mod choices;
mod component;
mod component_menus;
pub mod effects;
pub mod export;
pub mod glass;
mod layout;
mod look;
mod page;
mod paint;
mod picture;
mod position;
pub mod precise;
mod strokes;
mod styles;
mod text;

pub use component::{Part, PartKey};
pub use position::flow_parent;
pub use styles::style_icon;

use effects::*;
use strokes::MARKS;

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::{Node, NodeKind};

use crate::panels::right::{Key, picture_of};
use crate::ui;
use crate::workspace::Workspace;

impl Workspace {
    /// The search field over the Design tab. It stays in place while the sections scroll.
    pub fn panel_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let field = self.draft(Key::PanelSearch, "Search properties", window, cx);
        div().px(px(8.)).pb(px(4.)).flex_none().child(ui::search_box("panel-search", field, cx).debug_selector(|| "panel-search".into())).into_any_element()
    }

    /// The sections of the selection that fit what is typed in the search field.
    pub fn design_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wanted = self.fields.get(&Key::PanelSearch).map(|(f, _)| f.read(cx).text().trim().to_lowercase()).unwrap_or_default();
        let mut found = if self.ed.top_selection().is_empty() { self.page_sections(&wanted, window, cx) } else { self.layer_sections(&wanted, window, cx) };
        if found.is_empty() && !wanted.is_empty() {
            found.push(ui::empty_state("search", "Nothing found", "The selection has no property with this name.", cx));
        }
        found
    }

    fn page_sections(&mut self, wanted: &str, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if fits(wanted, "page color background variables mode styles") { self.page_section(window, cx) } else { Vec::new() }
    }

    fn layer_sections(&mut self, wanted: &str, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let nodes: Vec<Node> = self.nodes().cloned().collect();
        let all = |f: fn(&Node) -> bool| nodes.iter().all(f);
        let one = (nodes.len() == 1).then(|| nodes[0].clone());
        let shows = |words: &str| fits(wanted, words);
        if self.precise.points.is_some() {
            let mut out = if shows("points corner radius") { self.point_sections(window, cx) } else { Vec::new() };
            for stroke in [false, true] {
                if self.has_paints(stroke) && shows(if stroke { STROKE } else { FILL }) {
                    out.push(self.paint_section(stroke, window, cx));
                }
            }
            if self.has_effects() && shows(EFFECT) {
                out.push(self.effect_section(window, cx));
            }
            out.extend(self.add_row(cx).filter(|_| shows(ADD)));
            return out;
        }
        if all(|n| matches!(n.kind, NodeKind::Connector(_))) {
            let mut out = Vec::new();
            if shows("arrow line start end path") {
                out.push(self.arrow_section(window, cx));
            }
            if shows(LOOK) {
                out.push(self.look_section(&nodes, window, cx));
            }
            if shows(STROKE) {
                out.push(self.paint_section(true, window, cx));
            }
            if self.has_presets() && shows(EXPORT) {
                out.push(self.export_section(window, cx));
            }
            out.extend(self.add_row(cx).filter(|_| shows(ADD)));
            return out;
        }
        let mut out = Vec::new();
        if shows("align distribute position") {
            out.push(self.align_row(cx));
        }
        if self.tool == crate::commands::Tool::Scale && shows("scale resize factor") {
            out.push(self.scale_section(window, cx));
        }
        if shows("position size x y width height rotation turn flip constraints pin sizing hug fill min max") {
            out.push(self.place_section(&nodes, window, cx));
        }
        if nodes.len() > 1 && shows("spacing gap tidy distribute") {
            out.push(self.spacing_section(window, cx));
        }
        if let Some(node) = one.as_ref().filter(|n| n.kind.frame_props().is_some()) {
            if shows("layout auto padding gap space direction wrap align clip cut off grid") {
                out.push(self.layout_section(node, window, cx));
            }
            if shows("repeat copies data grid") {
                out.extend(self.repeat_section(window, cx));
            }
            if shows("original screenshot picture compare") {
                out.extend(self.original_section(cx));
            }
        }
        if shows("component instance variant properties library detach") {
            out.extend(self.component_sections(&nodes, window, cx));
        }
        if shows(LOOK) {
            out.push(self.look_section(&nodes, window, cx));
        }
        if all(|n| matches!(n.kind, NodeKind::Text(_))) && shows("text font weight size line height letter spacing paragraph align case list") {
            out.push(self.text_section(window, cx));
        }
        if all(|n| !matches!(n.kind, NodeKind::Group | NodeKind::Line)) && self.has_paints(false) && shows(FILL) {
            out.push(self.paint_section(false, window, cx));
        }
        if all(|n| picture_of(n).is_some()) && shows("picture image photo crop exposure contrast saturation cut out") {
            out.push(self.picture_section(window, cx));
        }
        if all(|n| !matches!(n.kind, NodeKind::Group)) && self.has_paints(true) && shows(STROKE) {
            out.push(self.paint_section(true, window, cx));
        }
        if self.has_effects() && shows(EFFECT) {
            out.push(self.effect_section(window, cx));
        }
        if all(|n| n.kind.frame_props().is_some()) && self.has_grids() && shows("grid columns rows gutter margin guides") {
            out.push(self.grid_section(window, cx));
        }
        if shows("variables mode theme") {
            out.extend(self.mode_section(cx));
        }
        if self.has_presets() && shows(EXPORT) {
            out.push(self.export_section(window, cx));
        }
        out.extend(self.add_row(cx).filter(|_| shows(ADD)));
        out
    }
}

const LOOK: &str = "appearance opacity blend corner radius rounding smoothing mask visible arc points star polygon";
const FILL: &str = "fill color gradient picture image paint background style";
const STROKE: &str = "stroke border line outline width dash cap join arrow color";
const EFFECT: &str = "effects shadow blur glass noise texture light";
const EXPORT: &str = "export png jpg svg pdf download scale";
const ADD: &str = "add fill stroke effect shadow blur glass grid export";

/// Whether every word that is typed stands in the words of a section.
fn fits(wanted: &str, words: &str) -> bool {
    wanted.split_whitespace().all(|w| words.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_finds_sections_by_any_of_their_words() {
        assert!(fits("", LOOK) && fits("rad", LOOK) && fits("drop shadow", "drop shadow blur") && fits("shadow", EFFECT));
        assert!(!fits("shadow", FILL) && !fits("corner blur", LOOK));
    }
}
