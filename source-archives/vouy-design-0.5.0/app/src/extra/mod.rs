//! Repeat grids, data in designs and more tools that work on what is there already.
//! Each has a file of its own; this one holds their commands and their state.

pub mod arrows;
pub mod colors;
pub mod compare;
pub mod cutout;
pub mod data;
pub mod dropper;
pub mod history;
pub mod live;
pub mod plugins;
pub mod proposal;
pub mod recreate;
pub mod repeat;
pub mod tokens;
pub mod vision;

use gpui::{AnyElement, Context, CursorStyle, Modifiers, Pixels, Point, Window};
use vouy_design_core::doc::{NodeId, NodeKind};

use crate::overlays::dialogs::Ask;
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExtraCmd {
    Repeat,
    FillData,
    Join,
    Section,
    See(vision::Vision),
    Versions,
    CutOut,
    Recreate(recreate::Source),
    /// Shows or hides the original of a frame.
    Original,
    AgentRequest,
    TokensIn,
    TokensOut,
    Proposal(proposal::Answer),
    Compare(compare::CompareCmd),
    PickColor,
    Plugins,
    Live,
}

impl ExtraCmd {
    pub fn icon(self) -> &'static str {
        match self {
            ExtraCmd::Repeat => "grid",
            ExtraCmd::FillData => "list",
            ExtraCmd::Join => "arrow-elbow",
            ExtraCmd::Section => "st-box",
            ExtraCmd::See(_) => "eye",
            ExtraCmd::Versions => "files",
            ExtraCmd::CutOut | ExtraCmd::Recreate(_) => "image",
            ExtraCmd::Original => "eye",
            ExtraCmd::AgentRequest => "copy",
            ExtraCmd::TokensIn => "download",
            ExtraCmd::TokensOut => "external",
            ExtraCmd::Proposal(answer) => answer.icon(),
            ExtraCmd::Compare(_) => "files",
            ExtraCmd::PickColor => "eyedropper",
            ExtraCmd::Plugins => "list",
            ExtraCmd::Live => "external",
        }
    }
}

/// What these tools keep while they are open.
#[derive(Default)]
pub struct Extra {
    pub repeats: repeat::Known,
    pub data: data::DataFill,
    pub tokens: tokens::TokenSheet,
    pub shades: colors::Shades,
    pub history: history::History,
    pub compare: compare::Compare,
    pub vision: vision::Vision,
    /// A picture is being worked on.
    pub cutting: bool,
    pub recreate: recreate::Recreate,
    pub offers: proposal::Offers,
    /// Open while a color is picked from the canvas.
    pub dropper: Option<dropper::Dropper>,
    pub plugins: plugins::PluginSheet,
    /// Another folder for the plugins, for tests.
    pub plugin_folder: Option<std::path::PathBuf>,
    pub live: live::Live,
}

/// What a drag on the canvas has hold of.
pub enum ExtraDrag {
    Repeat(repeat::RepeatDrag),
    Arrow(arrows::ArrowDrag),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExtraSheet {
    Data,
    Versions,
    TokensIn,
    TokensOut,
    Proposal,
    Compare,
    Merge,
    Plugins,
    Live,
}

impl Workspace {
    pub fn begin_extra(&mut self, at: Point<Pixels>) -> Option<ExtraDrag> {
        self.begin_repeat(at).map(ExtraDrag::Repeat).or_else(|| self.begin_arrow(at).map(ExtraDrag::Arrow))
    }

    pub fn drag_extra(&mut self, drag: &mut ExtraDrag, at: Point<Pixels>, keys: Modifiers, cx: &mut Context<Self>) {
        match drag {
            ExtraDrag::Repeat(drag) => self.drag_repeat(drag, at, cx),
            ExtraDrag::Arrow(drag) => self.drag_arrow(drag, at, keys, cx),
        }
    }

    pub fn cancel_extra(&mut self, drag: ExtraDrag) {
        match drag {
            ExtraDrag::Repeat(drag) => self.cancel_repeat(drag),
            ExtraDrag::Arrow(_) => self.ed.cancel_live(),
        }
    }

    pub fn has_extra_at(&self, at: Point<Pixels>) -> bool {
        self.extra_cursor(at).is_some()
    }

    pub fn extra_cursor(&self, at: Point<Pixels>) -> Option<CursorStyle> {
        self.repeat_cursor(at).or_else(|| self.arrow_end_at(at).map(|_| CursorStyle::Crosshair))
    }

    pub fn paint_extra(&self, held: Option<&ExtraDrag>, window: &mut Window, cx: &mut Context<Self>) {
        self.paint_repeat(if let Some(ExtraDrag::Repeat(drag)) = held { Some(drag) } else { None }, window, cx);
        self.paint_arrow_ends(if let Some(ExtraDrag::Arrow(drag)) = held { Some(drag) } else { None }, window);
    }

    pub fn run_extra(&mut self, cmd: ExtraCmd, ids: &[NodeId], window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            ExtraCmd::Repeat => self.make_repeat(ids, cx),
            ExtraCmd::FillData => self.show_data(cx),
            ExtraCmd::Join => self.join(cx),
            ExtraCmd::Section => {
                self.settle(cx);
                let done = self.ed.section_around(ids);
                self.check(done, cx);
            }
            ExtraCmd::See(vision) => self.see_as(vision, cx),
            ExtraCmd::Versions => self.show_versions(window, cx),
            ExtraCmd::CutOut => self.remove_backdrop(cx),
            ExtraCmd::Recreate(from) => self.recreate_from(from, window, cx),
            ExtraCmd::Original => self.flip_original(cx),
            ExtraCmd::AgentRequest => self.copy_agent_request(cx),
            ExtraCmd::TokensIn => self.pick(Ask::TokensIn, window, cx),
            ExtraCmd::TokensOut => self.show_tokens_out(cx),
            ExtraCmd::Proposal(answer) => self.answer_proposal(answer, window, cx),
            ExtraCmd::Compare(cmd) => self.run_compare(cmd, window, cx),
            ExtraCmd::PickColor => self.start_dropper(cx),
            ExtraCmd::Plugins => self.show_plugins(cx),
            ExtraCmd::Live => self.show_live(window, cx),
        }
    }

    pub fn can_extra(&self, cmd: ExtraCmd, ids: &[NodeId]) -> bool {
        match cmd {
            ExtraCmd::Repeat => !ids.is_empty() && self.repeat_now().is_none(),
            ExtraCmd::See(_) | ExtraCmd::Plugins | ExtraCmd::Live | ExtraCmd::Versions | ExtraCmd::TokensIn | ExtraCmd::TokensOut | ExtraCmd::PickColor => true,
            ExtraCmd::CutOut => self.can_cut_out(),
            ExtraCmd::Recreate(from) => from != recreate::Source::Layer || self.has_lone_picture(),
            ExtraCmd::Original | ExtraCmd::AgentRequest => self.original_target().is_some(),
            ExtraCmd::Proposal(_) => self.offer().is_some(),
            ExtraCmd::Compare(cmd) => self.can_compare(cmd),
            ExtraCmd::Join => self.can_join(ids),
            ExtraCmd::Section => !ids.is_empty() && ids.iter().all(|id| self.on_the_page(*id)),
            ExtraCmd::FillData => (0..2).any(|columns| !self.ed.data_items(ids, columns).is_empty()),
        }
    }

    pub fn extra_sheet(&mut self, sheet: ExtraSheet, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match sheet {
            ExtraSheet::Data => self.data_dialog(cx),
            ExtraSheet::Versions => self.versions_dialog(window, cx),
            ExtraSheet::TokensIn => self.tokens_in_dialog(cx),
            ExtraSheet::TokensOut => self.tokens_out_dialog(cx),
            ExtraSheet::Proposal => self.proposal_dialog(cx),
            ExtraSheet::Compare => self.compare_dialog(cx),
            ExtraSheet::Merge => self.merge_dialog(cx),
            ExtraSheet::Plugins => self.plugins_dialog(cx),
            ExtraSheet::Live => self.live_dialog(window, cx),
        }
    }

    pub fn confirm_extra(&mut self, sheet: ExtraSheet, window: &mut Window, cx: &mut Context<Self>) {
        match sheet {
            ExtraSheet::Data => self.fill_now(window, cx),
            ExtraSheet::Versions => self.name_version(cx),
            ExtraSheet::TokensIn => self.apply_tokens(window, cx),
            ExtraSheet::TokensOut => self.save_tokens(window, cx),
            ExtraSheet::Proposal => self.answer_proposal(proposal::Answer::Accept, window, cx),
            ExtraSheet::Compare => self.close_dialog(window, cx),
            ExtraSheet::Merge => self.take_merge(window, cx),
            ExtraSheet::Plugins => self.close_dialog(window, cx),
            ExtraSheet::Live => self.join_typed(window, cx),
        }
    }

    /// Whether a layer lies on the page or in a section of it, and not in a frame.
    pub fn on_the_page(&self, id: NodeId) -> bool {
        let parent = self.ed.doc.get(id).and_then(|n| self.ed.doc.get(n.parent?));
        parent.is_some_and(|p| matches!(p.kind, NodeKind::Page { .. } | NodeKind::Section))
    }
}
