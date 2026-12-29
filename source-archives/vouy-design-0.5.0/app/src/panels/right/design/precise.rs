//! Points of a shape, even gaps, scaling, layout grids, and the finer settings of text.

use gpui::{AnyElement, ClickEvent, Context, SharedString, Window, div, prelude::*, px};
use vouy_design_core::canvas::vector_edit::PointMark;
use vouy_design_core::doc::*;
use vouy_design_core::ops::{Axis, TypeChange};

use crate::canvas::fine::{FineCmd, MIRRORS};
use crate::commands::Cmd;
use crate::overlays::picker::Target;
use crate::panels::left::layers::{layer_icon, layer_title};
use crate::panels::right::*;
use crate::theme::Theme;
use crate::ui::{self, Tips, row, section};
use crate::workspace::Workspace;

/// Features that fonts have on unless a text switches them off.
const ON_BY_FONT: [&str; 4] = ["liga", "calt", "clig", "kern"];

const GRIDS: [(u8, &str); 3] = [(0, "Columns"), (1, "Rows"), (2, "Grid")];

fn kind_of(grid: &LayoutGrid) -> u8 {
    match grid {
        LayoutGrid::Columns { .. } => 0,
        LayoutGrid::Rows { .. } => 1,
        LayoutGrid::Grid { .. } => 2,
    }
}

pub fn grid_color(grid: &LayoutGrid) -> Color {
    let (LayoutGrid::Grid { color, .. } | LayoutGrid::Columns { color, .. } | LayoutGrid::Rows { color, .. }) = grid;
    *color
}

pub fn set_grid_color(grid: &mut LayoutGrid, to: Color) {
    let (LayoutGrid::Grid { color, .. } | LayoutGrid::Columns { color, .. } | LayoutGrid::Rows { color, .. }) = grid;
    *color = to;
}

fn grid_of(kind: u8, color: Color) -> LayoutGrid {
    match kind {
        0 => LayoutGrid::Columns { count: 12, gutter: 16., offset: 24., color },
        1 => LayoutGrid::Rows { count: 8, gutter: 16., offset: 24., color },
        _ => LayoutGrid::Grid { size: 8., color },
    }
}

impl Workspace {
    fn command(&self, cmd: Cmd, icon: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let on = self.can(cmd);
        ui::tool(SharedString::from(format!("do-{icon}")), icon, false, on, cx)
            .debug_selector(move || format!("do-{icon}"))
            .cmd_tip(cmd)
            .when(on, |d| d.on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx))))
            .into_any_element()
    }

    /// Everything the inspector shows while the points of a shape are open.
    pub fn point_sections(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let picked = self.picked_points();
        let any = self.points_place().is_some();
        let mut rows = Vec::new();
        if any {
            rows.push(row(vec![
                self.exact_field(Exact::PointX, "X", "Distance of the points from the left", window, cx),
                self.exact_field(Exact::PointY, "Y", "Distance of the points from the top", window, cx),
            ]));
        }
        let radius = self.exact_field(
            Exact::PointRadius,
            "radius",
            if picked.is_empty() { "Corner radius of all points" } else { "Corner radius of the points" },
            window,
            cx,
        );
        if picked.is_empty() {
            rows.push(row(vec![radius]));
        } else {
            let mirror = |p: &PointMark| p.mirror;
            let first = mirror(&picked[0]);
            let value = if picked.iter().all(|p| mirror(p) == first) { Common::One(first) } else { Common::Mixed };
            rows.push(row(vec![radius, self.icons("mirror", value, &MIRRORS, |this, v, cx| this.point_change(cx, |p, ed| p.set_mirror(ed, v)), cx)]));
        }
        let title = match picked.len() {
            0 => "Points",
            1 => "Point",
            _ => "Points",
        };
        let count = self.point_marks().map_or(0, |m| m.points.len());
        let t = Theme::get(cx);
        let note = if picked.is_empty() { format!("{count} in all") } else { format!("{} of {count}", picked.len()) };
        let head = div().text_size(px(11.5)).text_color(t.faint).child(note).into_any_element();
        vec![self.align_row(cx), section(title, Some(head), rows, cx)]
    }

    /// Gaps and places of several layers.
    pub fn spacing_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut head = vec![self.command(Cmd::Fine(FineCmd::Round), "pixels", cx), self.command(Cmd::Fine(FineCmd::Tidy), "tidy", cx)];
        if self.can(Cmd::Fine(FineCmd::Swap)) {
            head.insert(0, self.command(Cmd::Fine(FineCmd::Swap), "swap", cx));
        }
        let gaps = self.ed.smart_gaps(&self.ed.editable_selection());
        let mut fields = Vec::new();
        if let Some(gaps) = &gaps {
            if gaps.across.is_some() {
                fields.push(self.exact_field(Exact::GapX, "distribute-x", "Gap between columns", window, cx));
            }
            if gaps.down.is_some() {
                fields.push(self.exact_field(Exact::GapY, "distribute-y", "Gap between rows", window, cx));
            }
        }
        let rows = if fields.is_empty() {
            let t = Theme::get(cx);
            vec![div().text_color(t.muted).child("Tidy up makes the gaps even.").into_any_element()]
        } else {
            vec![row(fields)]
        };
        section("Spacing", Some(div().flex().gap(px(1.)).children(head).into_any_element()), rows, cx)
    }

    /// The factor and the still place of the scale tool.
    pub fn scale_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let anchor = self.precise.anchor;
        let places = (0..3usize).map(|y| {
            div().flex().children((0..3usize).map(|x| {
                let at = Vec2::new(x as f32 / 2., y as f32 / 2.);
                let on = anchor == at;
                ui::stop(div().id(("anchor", y * 3 + x)))
                    .debug_selector(move || format!("anchor-{x}-{y}"))
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(div().size(px(if on { 9. } else { 5. })).rounded(px(5.)).bg(if on { t.text } else { t.faint }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.precise.anchor = at;
                        cx.notify();
                    }))
            }))
        });
        let places = div()
            .id("anchors")
            .flex()
            .flex_col()
            .flex_none()
            .rounded(px(8.))
            .bg(t.field)
            .p(px(3.))
            .tip("The place that stays still")
            .children(places.collect::<Vec<_>>());
        let quick = [("Half", 0.5), ("Double", 2.)].map(|(name, by)| {
            ui::word(name, name, false, cx)
                .debug_selector(move || format!("scale-{name}"))
                .flex_1()
                .justify_center()
                .bg(t.field)
                .on_click(cx.listener(move |this, _, _, cx| this.set_exact(Exact::Factor, by, cx)))
        });
        let factor = self.exact_field(Exact::Factor, "×", "Scale the size, the text and the strokes by this", window, cx);
        let side = div().flex_1().min_w_0().flex().flex_col().gap(px(6.)).child(div().flex().child(factor)).child(div().flex().gap(px(6.)).children(quick));
        section("Scale", None, vec![div().flex().gap(px(8.)).child(side).child(places).into_any_element()], cx)
    }

    // Layout grids

    pub fn has_grids(&self) -> bool {
        self.nodes().any(|n| n.kind.frame_props().is_some_and(|f| !f.grids.is_empty()))
    }

    pub fn add_grid(&mut self, cx: &mut Context<Self>) {
        self.ed.aids.grids = true;
        let ids = self.ed.editable_selection();
        let done = self.ed.add_layout_grid(&ids, grid_of(0, Color { r: 1., g: 0.2, b: 0.35, a: 0.1 }));
        self.check(done, cx);
    }

    pub fn grid_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let grids = self.common(|n| n.kind.frame_props().map(|f| f.grids.clone())).one().unwrap_or_default();
        let shown = self.ed.aids.grids;
        let add = ui::tool("add-grid", "plus", false, true, cx)
            .debug_selector(|| "add-grid".into())
            .tip("Add a layout grid")
            .on_click(cx.listener(|this, _, _, cx| this.add_grid(cx)));
        let cmd = Cmd::Fine(FineCmd::Grids);
        let eye = (!grids.is_empty()).then(|| {
            ui::tool("show-grids", if shown { "eye" } else { "eye-off" }, false, true, cx)
                .debug_selector(|| "show-grids".into())
                .cmd_tip(cmd)
                .on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)))
        });
        let head = div().flex().gap(px(1.)).children(eye).child(add).into_any_element();
        let mut rows = Vec::new();
        for (i, grid) in grids.iter().enumerate() {
            let at = i as u8;
            let kind = self.choose(Choice::GridKind(at), name_of(&GRIDS, Common::One(kind_of(grid))), "Kind of grid", cx);
            let remove = ui::tool(("grid-remove", i), "minus", false, true, cx).debug_selector(move || format!("grid-remove-{i}")).tip("Remove").on_click(
                cx.listener(move |this, _, _, cx| {
                    this.picker = None;
                    let ids = this.ed.editable_selection();
                    let done = this.ed.remove_layout_grid(&ids, i);
                    this.check(done, cx);
                }),
            );
            rows.push(row(vec![kind, remove.flex_none().into_any_element()]));
            if let LayoutGrid::Grid { .. } = grid {
                rows.push(row(vec![self.exact_field(Exact::GridSize(at), "grid", "Size of a cell", window, cx), self.color_row(Target::Grid(at), window, cx)]));
            } else {
                rows.push(row(vec![
                    self.exact_field(Exact::GridCount(at), "#", "How many", window, cx),
                    self.exact_field(Exact::GridGutter(at), "gap", "Gap between them", window, cx),
                    self.exact_field(Exact::GridMargin(at), "pad-x", "Margin at the ends", window, cx),
                ]));
                rows.push(row(vec![self.color_row(Target::Grid(at), window, cx)]));
            }
        }
        section("Layout grid", Some(head), rows, cx)
    }

    pub fn grid_menu(&mut self, at: u8, cx: &mut Context<Self>) -> AnyElement {
        let i = at as usize;
        let now = self.common(|n| n.kind.frame_props()?.grids.get(i).cloned()).one();
        let rows = GRIDS.iter().map(|(kind, name)| {
            let (kind, now) = (*kind, now.clone());
            let on = now.as_ref().is_some_and(|g| kind_of(g) == kind);
            ui::menu_row(("grid-kind", kind as usize), *name, None, on, true, cx).debug_selector(move || format!("grid-kind-{kind}")).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.menu = None;
                    if let Some(old) = now.as_ref().filter(|g| kind_of(g) != kind) {
                        let ids = this.ed.editable_selection();
                        let done = this.ed.set_layout_grid(&ids, i, grid_of(kind, grid_color(old)));
                        this.check(done, cx);
                    }
                    cx.notify();
                },
            ))
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    // Text

    pub fn list_kind(&self) -> Common<Option<ListKind>> {
        if let Some(text) = &self.text {
            return Common::One(text.list(&self.ed));
        }
        self.common(|n| match &n.kind {
            NodeKind::Text(t) => {
                let mut kinds = t.paragraph_lists().into_iter().map(|l| l.map(|l| l.kind));
                Some(kinds.next().flatten().filter(|first| kinds.all(|k| k == Some(*first))))
            }
            _ => None,
        })
    }

    /// Whether a text has lists, a most of lines, trimmed lines or font features.
    pub fn type_is_special(&self) -> bool {
        self.list_kind() != Common::One(None)
            || self.style(|s| s.features.is_empty()) != Common::One(true)
            || self.nodes().any(|n| {
                matches!(&n.kind, NodeKind::Text(t) if t.max_lines.is_some()
                || t.paragraph.leading_trim != LeadingTrim::None
                || t.direction != TextDirection::Auto
                || t.style.paragraph_spacing != 0.)
            })
    }

    pub fn type_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let trimmed = self.common(|n| match &n.kind {
            NodeKind::Text(t) => Some(t.paragraph.leading_trim),
            _ => None,
        }) == Common::One(LeadingTrim::CapHeight);
        let kinds = [(None, "text-left", "No list"), (Some(ListKind::Bullet), "list", "Bullets"), (Some(ListKind::Numbered), "list-numbers", "Numbers")];
        let list = self.icons("list", self.list_kind(), &kinds, |this, v, cx| this.set_list(v, cx), cx);
        let lines = self.exact_field(Exact::MaxLines, "text-top", "Most lines that show. The rest ends with dots.", window, cx);
        let ways = [
            (TextDirection::Auto, "text-way", "Direction of each paragraph from its first letter"),
            (TextDirection::Ltr, "text-ltr", "Left to right"),
            (TextDirection::Rtl, "text-rtl", "Right to left"),
        ];
        let way = self.common(|n| match &n.kind {
            NodeKind::Text(t) => Some(t.direction),
            _ => None,
        });
        let way = self.icons(
            "direction",
            way,
            &ways,
            |this, way, cx| {
                this.end_text(cx);
                let ids = this.ed.editable_selection();
                let done = this.ed.set_type(&ids, &TypeChange::Direction(way));
                this.check(done, cx);
            },
            cx,
        );
        let space = self.num(Prop::ParagraphSpacing, "paragraph", "Space between paragraphs", window, cx);
        let mut rows = vec![
            row(vec![list, lines]),
            row(vec![way, space]),
            ui::switch("Trim to the capitals", trimmed, cx, move |this, cx| {
                this.end_text(cx);
                let ids = this.ed.editable_selection();
                let to = if trimmed { LeadingTrim::None } else { LeadingTrim::CapHeight };
                let done = this.ed.set_type(&ids, &TypeChange::Trim(to));
                this.check(done, cx);
            }),
        ];
        if let Some(id) = self.ed.selection().first()
            && !self.ed.text_features(*id).is_empty()
        {
            let set = self.style(|s| s.features.clone()).one().map_or(0, |f| f.len());
            let value = match set {
                0 => "Font features".into(),
                1 => "1 font feature set".to_string(),
                n => format!("{n} font features set"),
            };
            rows.push(row(vec![self.choose(Choice::Features, value, "OpenType features of the font", cx)]));
        }
        rows
    }

    /// Stays open, because features are often tried one after the other.
    pub fn feature_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(id) = self.ed.selection().first().copied() else { return div().into_any_element() };
        let set = self.style(|s| s.features.clone()).one().unwrap_or_default();
        let mut features = self.ed.text_features(id);
        // The long numbered rows come after those with a name of their own.
        features.sort_by_key(|f| f.tag.starts_with("ss") as u8 + 2 * f.tag.starts_with("cv") as u8);
        let rows = features.into_iter().enumerate().map(|(i, f)| {
            let value = set.iter().find(|(tag, _)| *tag == f.tag).map(|(_, v)| *v);
            let on = value.map_or(ON_BY_FONT.contains(&f.tag.as_str()), |v| v > 0);
            let tag = f.tag.clone();
            let name = format!("feature-{tag}");
            ui::menu_row(("feature", i), f.name, Some(f.tag), on, true, cx).debug_selector(move || name.clone()).on_click(cx.listener(move |this, _, _, cx| {
                // What the font does anyway is not written down.
                let plain = ON_BY_FONT.contains(&tag.as_str());
                let to = (plain == on).then_some(!on as u32);
                if this.text.is_some() {
                    let tag = tag.clone();
                    this.change_style(cx, move |s| {
                        s.features.retain(|(t, _)| *t != tag);
                        s.features.extend(to.map(|v| (tag.clone(), v)));
                    });
                } else {
                    let ids = this.ed.editable_selection();
                    let done = this.ed.set_type(&ids, &TypeChange::Feature(tag.clone(), to));
                    this.check(done, cx);
                }
            }))
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    /// Every layer under a point, the topmost first.
    pub fn under_menu(&mut self, p: Vec2, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows = self.layers_under(p).into_iter().filter_map(|id| Some((id, self.ed.doc.get(id)?))).enumerate().map(|(i, (id, n))| {
            let on = self.ed.is_selected(id);
            ui::reachable(ui::list_row(("under", i), on, cx), cx)
                .debug_selector(move || format!("under-{i}"))
                .pr(px(9.))
                .text_size(px(12.5))
                .child(ui::icon(layer_icon(n), 14., t.soft))
                .child(div().flex_1().min_w_0().truncate().child(layer_title(n)))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    let now = over.then_some(id);
                    if *over || this.hover == Some(id) {
                        this.hover = now;
                        this.redraw_canvas(cx);
                    }
                }))
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    (this.menu, this.hover) = (None, None);
                    if e.modifiers().shift {
                        this.ed.toggle_selected(id);
                    } else {
                        this.ed.select([id]);
                    }
                    cx.notify();
                }))
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    pub fn layers_under(&mut self, p: Vec2) -> Vec<NodeId> {
        self.index();
        let slack = 3. / self.view.zoom;
        self.hits.as_ref().map(|(_, _, index)| index.all_at(&self.ed, p, slack)).unwrap_or_default()
    }

    /// Buttons that line up need two points, those that spread need three.
    pub fn aligns(&self, cmd: Cmd) -> Option<bool> {
        self.precise.points.as_ref()?;
        Some(self.aligns_points(if matches!(cmd, Cmd::Distribute(Axis::Horizontal | Axis::Vertical)) { 3 } else { 2 }))
    }
}
