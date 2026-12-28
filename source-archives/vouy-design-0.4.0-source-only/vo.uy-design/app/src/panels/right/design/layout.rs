//! Auto layout of a frame.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::{EditResult, Editor};

use crate::panels::right::*;
use crate::theme::Theme;
use crate::ui::{self, Tips, row, section, switch};
use crate::workspace::Workspace;

impl Workspace {
    pub fn layout_section(&mut self, node: &Node, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let props = node.kind.frame_props();
        let layout = props.and_then(|f| f.auto_layout);
        let clips = props.is_some_and(|f| f.clips_content);
        let id = node.id;
        let mode = layout.map(|l| l.direction);
        let modes = [
            (None, "layout-off", "No layout"),
            (Some(LayoutDirection::Horizontal), "layout-x", "Side by side"),
            (Some(LayoutDirection::Vertical), "layout-y", "On top of each other"),
        ];
        let set = move |this: &mut Self, to: Option<LayoutDirection>, cx: &mut Context<Self>| {
            this.end_text(cx);
            let now = this.ed.doc.get(id).and_then(|n| n.kind.frame_props()).and_then(|f| f.auto_layout);
            let done = match (now, to) {
                (Some(_), None) => this.ed.set_auto_layout(id, None),
                (None, Some(direction)) => this.ed.set_auto_layout(id, Some(AutoLayout::default())).and_then(|_| turn(&mut this.ed, id, direction)),
                (Some(_), Some(direction)) => turn(&mut this.ed, id, direction),
                (None, None) => Ok(()),
            };
            this.check(done, cx);
        };
        let mut rows = vec![row(vec![self.icons("layout", Common::One(mode), &modes, set, cx)])];
        if let Some(l) = layout {
            let padding: Vec<AnyElement> = if self.linked_padding {
                vec![
                    self.num(Prop::PadX, "pad-x", "Space at the left and right", window, cx),
                    self.num(Prop::PadY, "pad-y", "Space at the top and bottom", window, cx),
                ]
            } else {
                [(0, "T", "Space at the top"), (1, "R", "Space at the right"), (2, "B", "Space at the bottom"), (3, "L", "Space at the left")]
                    .into_iter()
                    .map(|(i, icon, tip)| self.num(Prop::Pad(i), icon, tip, window, cx))
                    .collect()
            };
            let split =
                ui::tool("split-padding", "corners", !self.linked_padding, true, cx).tip("Set each side on its own").on_click(cx.listener(|this, _, _, cx| {
                    this.linked_padding = !this.linked_padding;
                    cx.notify();
                }));
            let gap = self.num(Prop::Gap, "gap", "Space between the layers", window, cx);
            let grid = self.align_grid(id, l, cx);
            let mut side = vec![row(vec![gap])];
            let columns = l.columns;
            side.push(row(vec![
                ui::word("grid-columns", if columns == 0 { "Grid".into() } else { format!("Grid of {columns}") }, true, cx)
                    .h(px(ui::LINE))
                    .flex_1()
                    .justify_center()
                    .when(columns == 0, |d| d.bg(t.field))
                    .tip("Columns of one width. Click to step through 2, 3, 4, 6 and off")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_layout(id, cx, |l| {
                            l.columns = match l.columns {
                                0 => 2,
                                2 => 3,
                                3 => 4,
                                4 => 6,
                                _ => 0,
                            };
                            l.wrap = false;
                        })
                    }))
                    .into_any_element(),
            ]));
            if l.wrap || columns > 0 {
                side.push(row(vec![self.num(Prop::RowGap, "gap-y", "Space between the lines", window, cx)]));
            }
            let spread = l.primary_align == LayoutAlign::SpaceBetween;
            side.push(row(vec![
                ui::word("spread", "Spread", spread, cx)
                    .h(px(ui::LINE))
                    .flex_1()
                    .justify_center()
                    .when(!spread, |d| d.bg(t.field))
                    .tip("Put the free space between the layers")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_layout(id, cx, |l| l.primary_align = if spread { LayoutAlign::Start } else { LayoutAlign::SpaceBetween })
                    }))
                    .into_any_element(),
                ui::tool("wrap", "wrap", l.wrap, l.direction == LayoutDirection::Horizontal, cx)
                    .tip("Wrap onto more lines")
                    .on_click(cx.listener(move |this, _, _, cx| this.change_layout(id, cx, |l| l.wrap = !l.wrap && l.direction == LayoutDirection::Horizontal)))
                    .into_any_element(),
            ]));
            rows.push(div().flex().gap(px(6.)).child(grid).child(div().flex_1().min_w_0().flex().flex_col().gap(px(6.)).children(side)).into_any_element());
            rows.push(div().flex().items_center().gap(px(6.)).children(padding).child(split).into_any_element());
        }
        if let Some(l) = layout {
            let first = l.reverse_z;
            rows.push(switch("First layer on top", first, cx, move |this, cx| this.change_layout(id, cx, |l| l.reverse_z = !first)));
        }
        rows.push(switch("Cut off what sticks out", clips, cx, move |this, cx| {
            this.change(cx, |n| {
                if let Some(f) = n.kind.frame_props_mut() {
                    f.clips_content = !clips;
                }
            })
        }));
        section("Layout", None, rows, cx)
    }

    pub fn change_layout(&mut self, id: NodeId, cx: &mut Context<Self>, f: impl Fn(&mut AutoLayout)) {
        self.end_text(cx);
        let done = self.ed.edit_nodes(&[id], |n| {
            if let Some(l) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
                f(l);
            }
        });
        self.check(done, cx);
    }

    /// Nine places for the content of a frame with a layout.
    pub fn align_grid(&self, id: NodeId, l: AutoLayout, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let steps = [LayoutAlign::Start, LayoutAlign::Center, LayoutAlign::End];
        let across = l.direction == LayoutDirection::Horizontal;
        let spread = l.primary_align == LayoutAlign::SpaceBetween;
        let cell = |x: usize, y: usize| {
            let (primary, counter) = if across { (steps[x], steps[y]) } else { (steps[y], steps[x]) };
            let on = l.counter_align == counter && (spread || l.primary_align == primary);
            ui::stop(div().id(("align-cell", y * 3 + x)))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .child(div().size(px(if on { 7. } else { 3. })).rounded(px(2.)).bg(if on { t.text } else { t.faint }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_layout(id, cx, |l| {
                        l.counter_align = counter;
                        if l.primary_align != LayoutAlign::SpaceBetween {
                            l.primary_align = primary;
                        }
                    })
                }))
        };
        let lines: Vec<_> = (0..3).map(|y| div().flex_1().flex().children((0..3).map(|x| cell(x, y)).collect::<Vec<_>>())).collect();
        div().w(px(84.)).h(px(60.)).flex_none().p(px(3.)).flex().flex_col().rounded(px(8.)).bg(t.field).children(lines).into_any_element()
    }
}

pub fn turn(ed: &mut Editor, id: NodeId, direction: LayoutDirection) -> EditResult {
    ed.edit_nodes(&[id], |n| {
        if let Some(l) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut())
            && l.direction != direction
        {
            l.direction = direction;
            l.wrap = false;
            std::mem::swap(&mut l.primary_sizing, &mut l.counter_sizing);
        }
    })
    .map(|_| ())
}
