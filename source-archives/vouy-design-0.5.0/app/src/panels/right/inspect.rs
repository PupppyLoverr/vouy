//! The Inspect tab: what a developer needs from the selected layers. Nothing here changes the document.

use std::rc::Rc;

use gpui::{AnyElement, ClipboardItem, Context, ElementId, SharedString, Stateful, Window, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::export::{css_color, css_variable_reference, font_family_css};
use vouy_design_core::ops::{Code, UsedColor, UsedFont};

use super::{WEIGHTS, blur, shadow};
use crate::canvas::number;
use crate::commands::Cmd;
use crate::overlays::picker::swatch;
use crate::theme::Theme;
use crate::ui::{self, Tips, section};
use crate::workspace::Workspace;

/// Lines of code that are shown. The copy always has all of them.
const LINES: usize = 200;
/// Code for more layers than this is only made to be copied.
const LAYERS: usize = 1500;
const COLORS: usize = 40;

pub const CODES: [(Code, &str); 4] = [(Code::Css, "CSS"), (Code::Tailwind, "Tailwind"), (Code::Html, "HTML"), (Code::React, "React")];

pub struct Inspect {
    pub code: Code,
    /// React with Tailwind classes instead of inline styles.
    pub tailwind: bool,
    pub json: bool,
    seen: Option<(Seen, Rc<Found>)>,
}

impl Default for Inspect {
    fn default() -> Self {
        Self { code: Code::Css, tailwind: false, json: false, seen: None }
    }
}

/// What the last answer was made for.
#[derive(PartialEq)]
struct Seen {
    file: u64,
    rev: u64,
    ids: Vec<NodeId>,
    code: Code,
    json: bool,
}

struct Found {
    colors: Vec<UsedColor>,
    fonts: Vec<UsedFont>,
    layers: usize,
    /// `None` when there are too many layers to show it.
    code: Option<String>,
    tokens: String,
}

impl Inspect {
    pub fn kind(&self) -> Code {
        if self.code == Code::React && self.tailwind { Code::ReactTailwind } else { self.code }
    }
}

impl Workspace {
    pub fn copy_out(&mut self, text: String, what: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.say(format!("Copied {what}."), false, cx);
    }

    pub fn copy_code(&mut self, code: Code, cx: &mut Context<Self>) {
        let ids = self.ed.top_selection();
        let made = self.ed.code_of(&ids, code);
        if let Some(text) = self.check(made, cx) {
            let what = match code {
                Code::Css => "the CSS",
                Code::Html => "the HTML",
                Code::Tailwind => "the HTML with Tailwind classes",
                Code::React => "the React component",
                Code::ReactTailwind => "the React component with Tailwind classes",
                Code::ReactKit => "the React code with its components",
                Code::TailwindKit => "the React and Tailwind code with its components",
                Code::SwiftUi => "the SwiftUI code",
            };
            self.copy_out(text, what, cx);
        }
    }

    pub fn copy_tokens(&mut self, json: bool, cx: &mut Context<Self>) {
        let text = if json { self.ed.tokens_json() } else { self.ed.tokens_css() };
        self.copy_out(text, if json { "the variables as JSON" } else { "the variables as CSS" }, cx);
    }

    fn inspected(&mut self) -> Rc<Found> {
        let selected = self.ed.top_selection();
        let ids = if selected.is_empty() { self.ed.page_node().children.clone() } else { selected.clone() };
        let key = Seen { file: self.file.serial, rev: self.ed.rev(), ids: selected, code: self.inspect.kind(), json: self.inspect.json };
        if let Some((seen, found)) = &self.inspect.seen
            && *seen == key
        {
            return found.clone();
        }
        let mut layers = 0;
        for id in &ids {
            self.ed.doc.walk(*id, |_, _| layers += 1);
        }
        let few = layers <= LAYERS || key.code == Code::Css;
        let found = Rc::new(Found {
            colors: self.ed.used_colors(&ids),
            fonts: self.ed.used_fonts(&ids),
            layers,
            code: if !few {
                None
            } else if key.ids.is_empty() {
                Some(String::new())
            } else {
                self.ed.code_of(&key.ids, key.code).ok()
            },
            tokens: match (self.ed.doc.variables.is_empty(), key.json) {
                (true, _) => String::new(),
                (_, true) => self.ed.tokens_json(),
                _ => self.ed.tokens_css(),
            },
        });
        self.inspect.seen = Some((key, found.clone()));
        found
    }

    pub fn inspect_tab(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = Theme::get(cx);
        let found = self.inspected();
        let some = !self.ed.top_selection().is_empty();
        let mut out = Vec::new();
        if some {
            out.push(self.measures(cx));
            out.push(self.code_section(&found, cx));
        } else if self.ed.page_node().children.is_empty() {
            out.push(ui::empty_state("sliders", "Nothing to inspect yet", "Draw something and select it to see its sizes, colors, fonts and code.", cx));
        } else {
            let text = "Select a layer to see its sizes and code. These are the colors and fonts of the whole page.";
            out.push(div().px(px(12.)).pb(px(8.)).text_size(px(12.5)).text_color(t.faint).child(text).into_any_element());
        }
        if !found.colors.is_empty() {
            out.push(self.used_color_list(&found, cx));
        }
        if !found.fonts.is_empty() {
            out.push(self.used_font_list(&found, cx));
        }
        out.push(self.token_section(&found, cx));
        out
    }

    fn measures(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<(&'static str, String)> = Vec::new();
        let ids = self.ed.top_selection();
        let unit = |v: f32| format!("{}px", number(v));
        let title = if let [id] = ids.as_slice()
            && let Some(n) = self.ed.doc.get(*id)
        {
            if let Ok(p) = self.ed.position_of(*id) {
                rows.push(("Width", unit(p.w.unwrap_or(n.size.x))));
                rows.push(("Height", unit(p.h.unwrap_or(n.size.y))));
                rows.push(("Left", unit(p.x.unwrap_or_default())));
                rows.push(("Top", unit(p.y.unwrap_or_default())));
                rows.extend(p.rotation.filter(|r| r.abs() > 0.005).map(|r| ("Rotation", format!("{}deg", number(r)))));
            }
            let sides = |v: [f32; 4]| match v {
                [a, b, c, d] if a == b && b == c && c == d => unit(a),
                [a, b, c, d] if a == c && b == d => format!("{} {}", unit(a), unit(b)),
                v => v.map(unit).join(" "),
            };
            if n.corner_radii != [0.; 4] {
                rows.push(("Corners", sides(n.corner_radii)));
            }
            if let Some(l) = n.kind.frame_props().and_then(|f| f.auto_layout) {
                rows.push(("Padding", sides(l.padding)));
                rows.push(("Gap", unit(l.item_spacing)));
            }
            if n.stroke.weight > 0. && n.stroke.paints.iter().any(|p| p.visible) {
                rows.push(("Stroke", n.stroke.side_weights.map_or_else(|| unit(n.stroke.weight), sides)));
            }
            if n.opacity < 1. {
                rows.push(("Opacity", format!("{}%", number(n.opacity * 100.))));
            }
            for e in &n.effects {
                match e {
                    Effect::DropShadow { visible: true, .. } | Effect::InnerShadow { visible: true, .. } => {
                        if let Some((c, by, radius, spread)) = shadow(e) {
                            let inset = if matches!(e, Effect::InnerShadow { .. }) { "inset " } else { "" };
                            rows.push(("Shadow", format!("{inset}{} {} {} {} {}", unit(by.x), unit(by.y), unit(radius), unit(spread), css_color(&c, 1.))));
                        }
                    }
                    Effect::LayerBlur { visible: true, .. } => rows.extend(blur(e).map(|r| ("Blur", unit(r)))),
                    Effect::BackgroundBlur { visible: true, .. } => rows.extend(blur(e).map(|r| ("Blur behind", unit(r)))),
                    _ => {}
                }
            }
            SharedString::from(n.name.clone())
        } else {
            if let Some(b) = self.ed.bounds_of(&ids) {
                rows.extend([("Width", unit(b.w)), ("Height", unit(b.h)), ("Left", unit(b.x)), ("Top", unit(b.y))]);
            }
            SharedString::from(format!("{} layers", ids.len()))
        };
        let t = Theme::get(cx);
        let rows = rows.into_iter().enumerate().map(|(i, (label, value))| {
            copy_row(("measure", i), &value, cx)
                .debug_selector(move || format!("measure-{label}"))
                .child(div().w(px(78.)).flex_none().text_color(t.muted).child(label))
                .child(div().flex_1().min_w_0().truncate().child(value.clone()))
                .child(copy_mark(cx))
                .on_click(cx.listener(move |this, _, _, cx| this.copy_out(value.clone(), &value, cx)))
                .into_any_element()
        });
        let rows = rows.collect();
        div().px(px(12.)).pb(px(12.)).flex().flex_col().gap(px(5.)).child(ui::section_head(title, cx).text_color(t.text)).child(list(rows)).into_any_element()
    }

    fn used_color_list(&self, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows = found.colors.iter().take(COLORS).enumerate().map(|(i, used)| {
            let variable = used.variable.as_ref().and_then(|id| self.ed.doc.variables.get(id));
            let css = css_color(&used.color, 1.);
            let copied = variable.map_or_else(|| css.clone(), css_variable_reference);
            copy_row(("used-color", i), &copied, cx)
                .debug_selector(move || format!("used-color-{i}"))
                .child(swatch(Some(&Paint::solid(used.color)), 17., cx))
                .child(div().flex_1().min_w_0().truncate().child(variable.map_or(css, |v| v.name.clone())))
                .child(count(used.layers.len(), &t))
                .child(copy_mark(cx))
                .on_click(cx.listener(move |this, _, _, cx| this.copy_out(copied.clone(), &copied, cx)))
                .into_any_element()
        });
        let mut rows: Vec<AnyElement> = rows.collect();
        let more = found.colors.len().saturating_sub(COLORS);
        if more > 0 {
            rows.push(div().pt(px(4.)).text_size(px(12.5)).text_color(t.faint).child(format!("and {more} more")).into_any_element());
        }
        section("Colors", None, vec![list(rows)], cx)
    }

    fn used_font_list(&self, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows = found.fonts.iter().take(COLORS).enumerate().map(|(i, used)| {
            let weight = WEIGHTS.iter().find(|(w, _)| *w == used.weight).map_or_else(|| used.weight.to_string(), |(_, name)| name.to_string());
            let detail = format!("{weight}{}, {}", if used.italic { " italic" } else { "" }, number(used.size));
            let css = format!(
                "font: {}{} {}px {};",
                if used.italic { "italic " } else { "" },
                used.weight,
                number(used.size),
                font_family_css(&used.family.replace(['"', '\\', '\n'], ""))
            );
            copy_row(("used-font", i), &css, cx)
                .debug_selector(move || format!("used-font-{i}"))
                .child(div().min_w_0().truncate().child(used.family.clone()))
                .child(div().flex_1().min_w_0().truncate().text_color(t.muted).child(detail))
                .child(count(used.layers.len(), &t))
                .child(copy_mark(cx))
                .on_click(cx.listener(move |this, _, _, cx| this.copy_out(css.clone(), "the font as CSS", cx)))
                .into_any_element()
        });
        section("Fonts", None, vec![list(rows.collect())], cx)
    }

    fn code_section(&self, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        let kind = self.inspect.kind();
        let chosen = self.inspect.code;
        let tabs = CODES.map(|(code, name)| {
            ui::segment(name, chosen == code, cx).debug_selector(move || format!("code-{name}")).aria_label(name).child(name).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.inspect.code = code;
                    cx.notify();
                },
            ))
        });
        let mut rows = vec![ui::segments(cx).flex_none().children(tabs).into_any_element()];
        if chosen == Code::React {
            rows.push(ui::switch("Tailwind classes", self.inspect.tailwind, cx, |this, cx| {
                this.inspect.tailwind = !this.inspect.tailwind;
                cx.notify();
            }));
        }
        let mut assets = false;
        let note = match &found.code {
            Some(code) => {
                rows.push(code_box("code", code, kind == Code::Css, cx));
                assets = code.contains("/assets/");
                assets.then(|| "Shapes and photos are pictures here. Put them in the assets folder of your site.".to_string())
            }
            None => Some(format!("{} layers are too many to show. Copy takes the code of all of them.", found.layers)),
        };
        rows.extend(note.map(|text| hint(text, cx)));
        if assets {
            let button = ui::button("code-assets", "Export the pictures", false, cx).debug_selector(|| "code-assets".into());
            rows.push(div().flex().child(button.on_click(cx.listener(|this, _, _, cx| this.show_code_assets(cx)))).into_any_element());
        }
        let copy = copy_button("copy-code", "Copy the code", cx).on_click(cx.listener(move |this, _, _, cx| this.copy_code(kind, cx)));
        section("Code", Some(copy.into_any_element()), rows, cx)
    }

    fn token_section(&self, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        if found.tokens.is_empty() {
            return section("Variables", None, vec![hint("This file has no variables.", cx)], cx);
        }
        let json = self.inspect.json;
        let tabs = [(false, "CSS"), (true, "JSON")].map(|(on, name)| {
            let id = if on { "tokens-json" } else { "tokens-css" };
            ui::segment(id, json == on, cx).debug_selector(move || id.into()).aria_label(name).child(name).on_click(cx.listener(move |this, _, _, cx| {
                this.inspect.json = on;
                cx.notify();
            }))
        });
        let rows = vec![ui::segments(cx).flex_none().children(tabs).into_any_element(), code_box("tokens", &found.tokens, !json, cx)];
        let cmd = if json { Cmd::CopyTokens(true) } else { Cmd::CopyTokens(false) };
        let copy = copy_button("copy-tokens", "Copy the variables", cx).on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)));
        section("Variables", Some(copy.into_any_element()), rows, cx)
    }
}

/// A value that a click copies. It lines up with the title above it and lights up beyond it.
fn copy_row(id: impl Into<ElementId>, copies: &str, cx: &mut Context<Workspace>) -> Stateful<gpui::Div> {
    let t = Theme::get(cx);
    ui::stop(div().id(id))
        .group("copy")
        .relative()
        .h(px(26.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(12.5))
        .hover(|s| s.bg(t.hover))
        .tip(format!("Copy {copies}"))
}

fn copy_mark(cx: &mut Context<Workspace>) -> AnyElement {
    let t = Theme::get(cx);
    div().absolute().right(px(8.)).invisible().group_hover("copy", |s| s.visible()).child(ui::icon("copy", 12., t.muted)).into_any_element()
}

fn copy_button(id: &'static str, tip: &'static str, cx: &mut Context<Workspace>) -> Stateful<gpui::Div> {
    ui::word(id, "Copy", false, cx).mr(px(-6.)).debug_selector(move || id.into()).tip(tip)
}

fn count(n: usize, t: &Theme) -> AnyElement {
    div()
        .flex_none()
        .group_hover("copy", |s| s.invisible())
        .text_size(px(11.5))
        .text_color(t.faint)
        .child(if n == 1 { String::new() } else { format!("{n} layers") })
        .into_any_element()
}

fn list(rows: Vec<AnyElement>) -> AnyElement {
    div().mx(px(-8.)).mt(px(-5.)).flex().flex_col().children(rows).into_any_element()
}

fn hint(text: impl Into<SharedString>, cx: &mut Context<Workspace>) -> AnyElement {
    let t = Theme::get(cx);
    div().text_size(px(12.5)).text_color(t.faint).child(text.into()).into_any_element()
}

fn code_box(id: &'static str, code: &str, css: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let t = Theme::get(cx);
    let lines = code.lines().take(LINES).map(|line| {
        let text = line.trim_start();
        let deep = (line.len() - text.len()).min(24) as f32;
        let row = div().flex_none().min_h(px(17.)).pl(px(deep * 5.));
        match text.split_once(": ").filter(|_| css && !text.starts_with("/*")) {
            // One text with two colors, so that a long value wraps under its name.
            Some((name, value)) => {
                let name = format!("{name}: ");
                let runs = vec![(0..name.len(), gpui::HighlightStyle { color: Some(t.muted), ..Default::default() })];
                row.child(gpui::StyledText::new(format!("{name}{value}")).with_highlights(runs))
            }
            None => row.child(text.to_string()),
        }
    });
    let lines: Vec<_> = lines.collect();
    let more = code.lines().count().saturating_sub(LINES);
    div()
        .id(id)
        .debug_selector(move || format!("box-{id}"))
        .max_h(px(300.))
        .overflow_y_scroll()
        .p(px(9.))
        .rounded(px(10.))
        .bg(t.field)
        .font_family("Geist Mono")
        .text_size(px(11.5))
        .line_height(px(17.))
        .flex()
        .flex_col()
        .children(lines)
        .when(more > 0, |d| d.child(div().pt(px(6.)).font_family("Geist").text_color(t.faint).child(format!("and {more} more lines"))))
        .into_any_element()
}
