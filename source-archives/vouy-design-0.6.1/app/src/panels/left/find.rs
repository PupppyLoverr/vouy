//! The Find tab: find and replace in texts and layer names, and the commands that select what is alike.

use gpui::{AnyElement, Context, FontWeight, HighlightStyle, ScrollStrategy, StyledText, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list};
use vouy_design_core::doc::NodeId;
use vouy_design_core::doc::find::{FindOptions, Match, MatchField, Scope};
use vouy_design_core::ops::{FindQuery, Same};

use super::layers::{layer_icon, layer_title};
use crate::commands::Cmd;
use crate::overlays::menus::Row;
use crate::panels::right::Key;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

const ROW: f32 = 42.;
/// Letters shown in front of a match.
const LEAD: usize = 14;
const SNIPPET: usize = 90;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Where {
    #[default]
    Page,
    Selection,
    Document,
}

#[derive(Default)]
pub struct Seek {
    pub options: FindOptions,
    skip_texts: bool,
    skip_names: bool,
    pub place: Where,
    /// The layers that were selected when the search was limited to them.
    among: Vec<NodeId>,
    pub found: Vec<Match>,
    pub error: Option<String>,
    seen: Option<(u64, FindQuery)>,
    pub at: Option<usize>,
    scroll: UniformListScrollHandle,
    /// The layers in the dialog that renames many.
    pub renaming: Vec<NodeId>,
    pub rename_options: FindOptions,
}

/// The line around a match, and where the match is in it.
fn snippet(text: &str, range: &std::ops::Range<usize>) -> (String, std::ops::Range<usize>) {
    let line = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line..range.start];
    let from = before.char_indices().rev().nth(LEAD - 1).map_or(0, |(i, _)| i);
    let mut out = String::from(if from > 0 { "…" } else { "" });
    out.push_str(before[from..].trim_start());
    let start = out.len();
    out.push_str(&text[range.clone()]);
    let end = out.len();
    out.extend(text[range.end..].chars().take_while(|c| *c != '\n').take(SNIPPET));
    (out.replace('\n', " "), start..end)
}

impl Workspace {
    pub fn focus_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.draft_text(Key::FindText, cx);
        self.edit_field(Key::FindText, &now, window, cx);
    }

    fn query(&self, cx: &gpui::App) -> FindQuery {
        let scope = match self.seek.place {
            Where::Page => Scope::Page(self.ed.page()),
            Where::Selection => Scope::Nodes(self.seek.among.iter().copied().filter(|id| self.ed.doc.get(*id).is_some()).collect()),
            Where::Document => Scope::Document,
        };
        FindQuery {
            text: self.draft_text(Key::FindText, cx),
            options: self.seek.options,
            scope,
            in_texts: !self.seek.skip_texts,
            in_names: !self.seek.skip_names,
        }
    }

    /// Searches again when the document or the question changed.
    pub fn search_again(&mut self, cx: &gpui::App) {
        let now = (self.ed.rev(), self.query(cx));
        if self.seek.seen.as_ref() == Some(&now) {
            return;
        }
        if self.seek.seen.as_ref().is_some_and(|(_, q)| *q != now.1) {
            self.seek.at = None;
        }
        (self.seek.found, self.seek.error) = match self.ed.find(&now.1) {
            Ok(found) => (found, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        self.seek.at = self.seek.at.filter(|at| *at < self.seek.found.len());
        self.seek.seen = Some(now);
    }

    fn matched(&self, m: &Match) -> Option<&str> {
        let node = self.ed.doc.get(m.node)?;
        match m.field {
            MatchField::Name => Some(&node.name),
            MatchField::Text => node.kind.any_text().map(|t| t.content.as_str()),
        }
    }

    pub fn find_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let find = self.draft(Key::FindText, "Find", window, cx);
        let with = self.draft(Key::FindWith, "Replace with", window, cx);
        self.search_again(cx);
        let t = Theme::get(cx);
        let count = self.seek.found.len();
        let asked = self.seek.seen.as_ref().is_some_and(|(_, q)| !q.text.is_empty());

        let option = |label: &'static str, tip: &'static str, on: bool, set: fn(&mut Seek), cx: &mut Context<Self>| {
            ui::word(label, label, on, cx).debug_selector(|| format!("find-{label}")).px(px(6.)).when(on, |d| d.bg(t.selected)).tip(tip).on_click(cx.listener(
                move |this, _, _, cx| {
                    set(&mut this.seek);
                    cx.notify();
                },
            ))
        };
        let o = self.seek.options;
        let (texts, names) = (!self.seek.skip_texts, !self.seek.skip_names);
        let options = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(1.))
            .child(option("Aa", "Match case", o.match_case, |s| s.options.match_case ^= true, cx))
            .child(option("Ab|", "Whole words only", o.whole_word, |s| s.options.whole_word ^= true, cx))
            .child(option(".*", "Regular expression. In the replacement $1 is the first group.", o.regex, |s| s.options.regex ^= true, cx))
            .child(div().flex_1())
            // One of the two always stays on.
            .child(option(
                "Text",
                "Look in the words of text layers",
                texts,
                |s| {
                    s.skip_texts ^= true;
                    s.skip_names &= !s.skip_texts;
                },
                cx,
            ))
            .child(option(
                "Names",
                "Look in the names of layers",
                names,
                |s| {
                    s.skip_names ^= true;
                    s.skip_texts &= !s.skip_names;
                },
                cx,
            ));

        let places = [(Where::Page, "Page"), (Where::Selection, "Selection"), (Where::Document, "All pages")].map(|(place, label)| {
            ui::segment(label, self.seek.place == place, cx).debug_selector(|| format!("place-{label}")).aria_label(label).child(label).on_click(cx.listener(
                move |this, _, _, cx| {
                    if place == Where::Selection {
                        this.seek.among = this.ed.top_selection();
                        if this.seek.among.is_empty() {
                            this.hint("Select the layers to look in first.", cx);
                            return;
                        }
                    }
                    this.seek.place = place;
                    cx.notify();
                },
            ))
        });

        let act = |id: &'static str, label: &'static str, tip: &'static str, act: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>| {
            let button = ui::button(id, label, false, cx).debug_selector(|| id.into()).h(px(26.)).px(px(10.)).text_size(px(12.5)).tip(tip);
            if count == 0 { button.opacity(0.4).cursor_default() } else { button.on_click(cx.listener(move |this, _, _, cx| act(this, cx))) }
        };
        let replace = div()
            .flex()
            .flex_none()
            .gap(px(6.))
            .child(div().flex_1())
            .child(act("replace-one", "Replace", "Replace this one and go to the next", Self::replace_match, cx))
            .child(act("replace-all", "Replace all", "Replace everything in the list", Self::replace_all, cx));

        let line = asked.then(|| {
            let text = match (count, self.seek.at) {
                (0, _) => "Nothing found".to_string(),
                (n, Some(at)) => format!("{} of {n}", at + 1),
                (n, None) => format!("{n} found"),
            };
            let tools = (count > 0).then(|| {
                let step = |id: &'static str, icon: &'static str, tip: &'static str, by: i32, cx: &mut Context<Self>| {
                    ui::tool(id, icon, false, true, cx)
                        .debug_selector(|| id.into())
                        .tip(tip)
                        .on_click(cx.listener(move |this, _, _, cx| this.next_match(by, cx)))
                };
                div()
                    .flex()
                    .child(step("find-back", "chevron-up", "Previous", -1, cx))
                    .child(step("find-next", "chevron-down", "Next", 1, cx))
                    .child(
                        ui::tool("find-select", "select-same", false, true, cx)
                            .debug_selector(|| "find-select".into())
                            .tip("Select the layers in the list")
                            .on_click(cx.listener(|this, _, _, cx| this.select_found(cx))),
                    )
                    .child(
                        ui::tool("find-rename", "pencil", false, true, cx)
                            .debug_selector(|| "find-rename".into())
                            .tip("Rename the layers in the list")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let ids = this.matched_layers();
                                this.open_rename(ids, window, cx);
                            })),
                    )
            });
            div()
                .h(px(26.))
                .flex()
                .flex_none()
                .items_center()
                .pl(px(4.))
                .text_color(t.muted)
                .child(div().flex_1().min_w_0().truncate().child(text))
                .children(tools)
        });

        let body = if let Some(error) = self.seek.error.clone() {
            div().px(px(4.)).pt(px(4.)).text_color(t.danger).child(error).into_any_element()
        } else if count > 0 {
            let list = uniform_list(
                "found",
                count,
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| range.filter_map(|i| this.match_row(i, cx)).collect::<Vec<_>>()),
            );
            list.track_scroll(&self.seek.scroll).flex_1().min_h_0().into_any_element()
        } else if asked {
            div().into_any_element()
        } else {
            ui::empty_state("search", "Find and replace", "Looks in the words and the names of layers. Enter goes to the next one.", cx)
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(ui::search_box("find-text", find, cx))
            .child(ui::field_box("find-with", cx).flex_none().w_full().child(ui::icon("pencil", 13., t.faint)).child(div().flex_1().min_w_0().child(with)))
            .child(options)
            .child(div().flex().flex_none().child(ui::segments(cx).children(places)))
            .child(replace)
            .children(line)
            .child(body)
            .into_any_element()
    }

    fn match_row(&self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = self.seek.found.get(i)?;
        let t = Theme::get(cx);
        let node = self.ed.doc.get(m.node)?;
        let on = self.seek.at == Some(i);
        let (text, range) = snippet(self.matched(m)?, &m.range);
        let mark = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), color: Some(t.text), ..Default::default() };
        let page = self.ed.doc.page_of(m.node).filter(|p| *p != self.ed.page()).and_then(|p| self.ed.doc.get(p)).map(|p| p.name.clone());
        let under = match (m.field, page) {
            (MatchField::Name, None) => "Layer name".to_string(),
            (MatchField::Name, Some(page)) => format!("Layer name on {page}"),
            (MatchField::Text, page) => {
                // Most texts are named after their words, so what they are in says more.
                let home = node.parent.and_then(|p| self.ed.doc.get(p)).map(layer_title).unwrap_or_default();
                page.filter(|p| *p != home).map_or(format!("In {home}"), |page| format!("In {home} on {page}"))
            }
        };
        Some(
            ui::stop(div().id(("match", i)))
                .debug_selector(|| format!("match-{i}"))
                .h(px(ROW))
                .w_full()
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .when(on, |d| d.bg(t.selected))
                .when(!on, |d| d.hover(|s| s.bg(t.hover)))
                .child(ui::icon(layer_icon(node), 13., t.muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().text_color(t.soft).child(StyledText::new(text).with_highlights([(range, mark)])))
                        .child(div().truncate().text_size(px(11.5)).text_color(t.faint).child(under)),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.show_match(i, cx)))
                .into_any_element(),
        )
    }

    /// Selects the layer of a match and brings it into view.
    pub fn show_match(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(node) = self.seek.found.get(i).map(|m| m.node) else { return };
        self.settle(cx);
        if let Some(page) = self.ed.doc.page_of(node) {
            self.go_to_page(page, cx);
        }
        self.ed.select([node]);
        self.seek.at = Some(i);
        self.seek.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        self.bring_into_view(self.ed.selection_bounds(), cx);
        cx.notify();
    }

    /// Moves the view to an area unless it is in plain sight.
    pub fn bring_into_view(&mut self, area: Option<vouy_design_core::doc::Rect>, cx: &mut Context<Self>) {
        let Some(area) = area else { return };
        let free = self.free();
        let (a, b) = (self.view.to_screen(vouy_design_core::doc::Vec2::new(area.x, area.y)), area.w.max(area.h) * self.view.zoom);
        let end = self.view.to_screen(vouy_design_core::doc::Vec2::new(area.x + area.w, area.y + area.h));
        let inside = a.x >= free.x && a.y >= free.y && end.x <= free.x + free.w && end.y <= free.y + free.h;
        if !inside || (b > 0. && b < 16.) {
            self.fly_to(Some(area), cx);
        }
    }

    pub fn next_match(&mut self, by: i32, cx: &mut Context<Self>) {
        self.search_again(cx);
        let count = self.seek.found.len() as i32;
        if count > 0 {
            let at = match self.seek.at {
                Some(at) => (at as i32 + by).rem_euclid(count),
                None if by > 0 => 0,
                None => count - 1,
            };
            self.show_match(at as usize, cx);
        }
    }

    pub fn replace_match(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        self.search_again(cx);
        let Some(at) = self.seek.at else {
            self.next_match(1, cx);
            return;
        };
        let Some(old) = self.seek.found.get(at).cloned() else { return };
        let before = self.matched(&old).map_or(0, str::len);
        let (query, with) = (self.query(cx), self.draft_text(Key::FindWith, cx));
        let done = self.ed.replace(&query, Some(&old), &with);
        if self.check(done, cx).is_none() {
            return;
        }
        // What was put in may match as well. It is not replaced again.
        let after = self.matched(&old).map_or(0, str::len);
        let end = (old.range.end + after).saturating_sub(before);
        self.search_again(cx);
        let made = self.seek.found.iter().skip(at).take_while(|m| m.node == old.node && m.field == old.field && m.range.start < end).count();
        let count = self.seek.found.len();
        if count > 0 {
            self.show_match((at + made) % count, cx);
        }
    }

    pub fn replace_all(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let (query, with) = (self.query(cx), self.draft_text(Key::FindWith, cx));
        let done = self.ed.replace(&query, None, &with);
        if let Some(count) = self.check(done, cx) {
            self.say(if count == 1 { "Replaced one.".to_string() } else { format!("Replaced {count}.") }, false, cx);
        }
    }

    fn matched_layers(&self) -> Vec<NodeId> {
        let mut ids: Vec<NodeId> = Vec::new();
        for m in &self.seek.found {
            if ids.last() != Some(&m.node) {
                ids.push(m.node);
            }
        }
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| seen.insert(*id));
        ids
    }

    /// Selects the layers in the list that are on this page.
    fn select_found(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let page = self.ed.page();
        let ids: Vec<NodeId> = self.matched_layers().into_iter().filter(|id| self.ed.doc.page_of(*id) == Some(page)).collect();
        if ids.is_empty() {
            self.hint("None of them is on this page.", cx);
        } else {
            self.ed.select(ids);
        }
        cx.notify();
    }

    // Select what is alike

    pub fn can_match(&self, same: Same) -> bool {
        let ids = self.ed.top_selection();
        let any = |f: fn(&vouy_design_core::doc::Node) -> bool| ids.iter().filter_map(|id| self.ed.doc.get(*id)).any(f);
        match same {
            Same::Component => any(|n| matches!(n.kind, vouy_design_core::doc::NodeKind::Instance { .. })),
            Same::Font => any(|n| matches!(n.kind, vouy_design_core::doc::NodeKind::Text(_))),
            _ => !ids.is_empty(),
        }
    }

    pub fn select_same(&mut self, same: Same, cx: &mut Context<Self>) {
        let before = self.ed.selection().len();
        let count = self.ed.select_same(same);
        if count > before {
            self.say(format!("{count} layers are selected."), false, cx);
        } else {
            self.hint("No other layer on this page matches.", cx);
        }
    }

    pub fn same_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use Same::*;
        let rows = [Look, Fill, Stroke, Effect, Font, Style, Component, Kind, Name].map(|same| Row::Do(Cmd::Same(same), self.can_match(same)));
        self.rows(rows.into_iter().chain([Row::Line, Row::Do(Cmd::SelectOthers, true), Row::Do(Cmd::SelectParent, true)]).collect(), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snippet_marks_the_match_in_its_line() {
        let text = "First line\nA rather long line with a word in it\nLast";
        let at = text.find("word").unwrap();
        let (shown, range) = snippet(text, &(at..at + 4));
        assert_eq!((shown.as_str(), &shown[range]), ("…g line with a word in it", "word"));
        let (shown, range) = snippet("ä ö ü", &(3..5));
        assert_eq!((shown.as_str(), &shown[range]), ("ä ö ü", "ö"));
    }
}
