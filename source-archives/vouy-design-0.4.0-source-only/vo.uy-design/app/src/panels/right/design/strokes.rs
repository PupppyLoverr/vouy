//! What a stroke looks like besides its paint: width, sides, dashes, ends and corners.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::ops::LookChange;

use crate::panels::right::*;
use crate::ui::{self, Tips, pair, row};
use crate::workspace::Workspace;

const CAP_ICONS: [(StrokeCap, &str, &str); 3] =
    [(StrokeCap::None, "cap-butt", "Flat ends"), (StrokeCap::Round, "cap-round", "Round ends"), (StrokeCap::Square, "cap-square", "Square ends")];
const JOIN_ICONS: [(StrokeJoin, &str, &str); 3] =
    [(StrokeJoin::Miter, "join-miter", "Sharp corners"), (StrokeJoin::Round, "join-round", "Round corners"), (StrokeJoin::Bevel, "join-bevel", "Cut corners")];
const LINES: [(Dashing, &str, &str); 3] =
    [(Dashing::Solid, "line-solid", "Solid line"), (Dashing::Dashed, "line-dash", "Dashes"), (Dashing::Dotted, "line-dot", "Dots")];
pub const MARKS: [(StrokeEnd, &str); 5] = [
    (StrokeEnd::None, "No mark"),
    (StrokeEnd::Arrow, "Arrow"),
    (StrokeEnd::Triangle, "Triangle"),
    (StrokeEnd::Circle, "Circle"),
    (StrokeEnd::Diamond, "Diamond"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dashing {
    Solid,
    Dashed,
    /// Dashes without a length and with round ends.
    Dotted,
}

fn dashing(s: &Stroke) -> Dashing {
    match s.dashes[..] {
        [] => Dashing::Solid,
        [dash, _] if dash <= 0. && s.cap == StrokeCap::Round => Dashing::Dotted,
        _ => Dashing::Dashed,
    }
}

/// Whether a line has two loose ends, which is where marks can be.
fn has_ends(n: &Node) -> bool {
    match &n.kind {
        NodeKind::Line => true,
        NodeKind::Vector { network: Some(net), .. } => !net.open_chain_ends().is_empty(),
        NodeKind::Vector { paths, .. } => paths.iter().any(|p| !p.cmds.is_empty() && !p.cmds.iter().any(|c| matches!(c, PathCmd::Close))),
        _ => false,
    }
}

impl Workspace {
    fn set_look(&mut self, change: &LookChange, cx: &mut Context<Self>) {
        self.end_text(cx);
        let ids = self.ed.editable_selection();
        let done = self.ed.set_look(&ids, change);
        self.check(done, cx);
    }

    /// Whether the stroke has dashes, ends or corners that somebody chose.
    pub fn stroke_is_special(&self) -> bool {
        self.nodes().any(|n| !n.stroke.dashes.is_empty() || n.stroke.cap != StrokeCap::None || n.stroke.join != StrokeJoin::Miter)
    }

    pub fn stroke_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let all = |this: &Self, f: &dyn Fn(&Node) -> bool| this.nodes().all(f);
        let boxes = all(self, &|n| LookChange::SideWeight(0, 1.).fits(n));
        let ends = all(self, &has_ends);
        let corners = all(self, &|n| !matches!(n.kind, NodeKind::Line | NodeKind::Ellipse(_)));
        let line = all(self, &|n| matches!(n.kind, NodeKind::Line | NodeKind::Connector(_)));
        let split = boxes && (self.split_sides || self.nodes().any(|n| n.stroke.side_weights.is_some()));
        let mut rows = Vec::new();

        let mut first = Vec::new();
        if split {
            for (i, tip) in ["Width at the top", "Width at the right", "Width at the bottom", "Width at the left"].into_iter().enumerate() {
                first.push(self.num(Prop::Fx(FxProp::Side(i as u8)), "", tip, window, cx));
            }
        } else {
            first.push(self.num(Prop::StrokeWeight, "weight", "Stroke width", window, cx));
            if !line {
                let align = name_of(&STROKE_ALIGNS, self.common(|n| Some(n.stroke.align)));
                first.push(self.choose(Choice::StrokeAlign, align, "Which side of the edge the stroke is on", cx));
            }
        }
        let mut sides = None;
        if boxes {
            sides = Some(
                ui::tool("split-sides", "sides", split, true, cx)
                    .debug_selector(|| "split-sides".into())
                    .tip("Set each side on its own")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.split_sides = !split;
                        if split {
                            this.change(cx, |n| {
                                let widest = n.stroke.side_weights.map_or(n.stroke.weight, |s| s.into_iter().fold(0., f32::max));
                                LookChange::StrokeWeight(widest).apply(n);
                            });
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if split || first.len() != 2 {
            first.extend(sides);
            rows.push(row(first));
        } else if let Ok([weight, align]) = <[AnyElement; 2]>::try_from(first) {
            rows.push(pair(weight, align, sides));
        }

        let open = self.stroke_is_special() || ui::shows_more("Stroke", cx);
        let kind = self.common(|n| Some(dashing(&n.stroke)));
        let set = |this: &mut Self, to: Dashing, cx: &mut Context<Self>| {
            this.change(cx, |n| {
                let w = n.stroke.weight.max(1.);
                let (cap, dashes) = match to {
                    Dashing::Solid => (n.stroke.cap, Vec::new()),
                    Dashing::Dotted => (StrokeCap::Round, vec![0., w * 2.]),
                    Dashing::Dashed if dashing(&n.stroke) == Dashing::Dotted => (StrokeCap::None, vec![w * 3., w * 2.]),
                    Dashing::Dashed => (n.stroke.cap, vec![w * 3., w * 2.]),
                };
                n.stroke.cap = cap;
                LookChange::Dashes(dashes).apply(n);
            });
        };
        let mut second = vec![self.icons("line-kind", kind.clone(), &LINES, set, cx)];
        match kind {
            Common::One(Dashing::Dashed) => {
                second.push(self.num(Prop::Dash, "D", "Length of a dash", window, cx));
                second.push(self.num(Prop::Fx(FxProp::DashGap), "G", "Gap between dashes", window, cx));
            }
            Common::One(Dashing::Dotted) => second.push(self.num(Prop::Fx(FxProp::DashGap), "gap", "Distance between dots", window, cx)),
            _ => {}
        }
        if open {
            if second.len() > 1 {
                second[0] = div().w(px(92.)).flex().flex_none().child(second.remove(0)).into_any_element();
            }
            rows.push(row(second));
        }

        // The ends of a dotted line are what makes the dots.
        let caps = kind == Common::One(Dashing::Dashed) || (all(self, &|n| has_ends(n)) && kind != Common::One(Dashing::Dotted));
        let mut third = Vec::new();
        if caps {
            let value = self.common(|n| Some(n.stroke.cap));
            third.push(self.icons("cap", value, &CAP_ICONS, |this, v, cx| this.set_look(&LookChange::StrokeCap(v), cx), cx));
        }
        if corners {
            let value = self.common(|n| Some(n.stroke.join));
            third.push(self.icons("join", value, &JOIN_ICONS, |this, v, cx| this.set_look(&LookChange::StrokeJoin(v), cx), cx));
        }
        if open && !third.is_empty() {
            rows.push(row(third));
        }

        if ends {
            let start = name_of(&MARKS, self.common(|n| Some(n.stroke.start)));
            let end = name_of(&MARKS, self.common(|n| Some(n.stroke.end)));
            rows.push(row(vec![
                self.choose(Choice::StartMark, start, "Mark at the start", cx),
                ui::tool("swap-marks", "swap", false, true, cx)
                    .debug_selector(|| "swap-marks".into())
                    .tip("Swap start and end")
                    .on_click(cx.listener(|this, _, _, cx| this.set_look(&LookChange::SwapMarks, cx)))
                    .into_any_element(),
                self.choose(Choice::EndMark, end, "Mark at the end", cx),
            ]));
        }
        rows
    }
}
