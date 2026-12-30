//! Glide's floating pill on Linux and Windows. It floats at the top of the
//! screen as one compact bar and expands down into a crisp solid neutral drawer
//! with full macOS Glide parity (`apple/glide_hud.swift`) — without glass or
//! blur hacks on Linux.

use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use gpui::MouseButton;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, ClipboardItem, Context, Corners, Entity, Focusable, FontWeight, Hsla, Render, Rgba, ScrollHandle, SharedString, Subscription, Task, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point, prelude::*, px, size,
};

use crate::app::VouyApp;
use crate::i18n::tr;
use crate::markdown;
use crate::theme::Theme;
use crate::ui::text_input::{InputEvent, TextInput};
use crate::ui::{appear, icon, working_indicator};
use crate::view_glide::{Panel, safe_theme, sanitize_level, step_icon};

const WIDTH: f32 = 396.;
const BAR: f32 = 46.;
/// The maximum height the drawer grows before scrolling (matches macOS `most = 400`).
const CHAT: f32 = 400.;
const TITLE: &str = "Vouy Glide";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Closed,
    Main,
    Models,
}

/// Pure solid opaque neutral surfaces for Linux & Windows Glide.
/// Zero glass, zero blur, zero bluish tint: pure `#0A0A0A` / `#141414` / `#1E1E1E`
/// in dark mode and pure `#FFFFFF` / `#F4F4F4` / `#EAEAEA` in light mode.
#[derive(Clone, Copy)]
struct PillSurface {
    #[cfg_attr(not(test), allow(dead_code))]
    dark: bool,
    shell: Hsla,
    card: Hsla,
    elevated: Hsla,
    selected: Hsla,
    rail: Hsla,
    text: Hsla,
    soft: Hsla,
    muted: Hsla,
    faint: Hsla,
    accent: Hsla,
    on_accent: Hsla,
    info: Hsla,
}

fn solid_hex(c: u32) -> Hsla {
    Rgba {
        r: ((c >> 16) & 0xff) as f32 / 255.0,
        g: ((c >> 8) & 0xff) as f32 / 255.0,
        b: (c & 0xff) as f32 / 255.0,
        a: 1.0,
    }
    .into()
}

fn opaque(mut c: Hsla) -> Hsla {
    c.a = 1.0;
    c
}

impl PillSurface {
    fn from_theme(t: &Theme) -> Self {
        let dark = t.is_dark();
        if dark {
            Self {
                dark: true,
                shell: solid_hex(0x0a0a0a),
                card: solid_hex(0x141414),
                elevated: solid_hex(0x1e1e1e),
                selected: solid_hex(0x282828),
                rail: solid_hex(0x2a2a2a),
                text: solid_hex(0xf2f2f2),
                soft: solid_hex(0xd4d4d4),
                muted: solid_hex(0x9e9e9e),
                faint: solid_hex(0x737373),
                accent: opaque(t.accent),
                on_accent: opaque(t.on_accent),
                info: opaque(t.info),
            }
        } else {
            Self {
                dark: false,
                shell: solid_hex(0xffffff),
                card: solid_hex(0xf4f4f4),
                elevated: solid_hex(0xeaeaea),
                selected: solid_hex(0xdfdfdf),
                rail: solid_hex(0xdadada),
                text: solid_hex(0x111111),
                soft: solid_hex(0x333333),
                muted: solid_hex(0x636363),
                faint: solid_hex(0x888888),
                accent: opaque(t.accent),
                on_accent: opaque(t.on_accent),
                info: opaque(t.info),
            }
        }
    }

    /// Matching solid neutral `Theme` for markdown rendering inside the drawer.
    fn markdown_theme(&self, base: &Theme) -> Theme {
        let mut m = *base;
        m.canvas = self.shell;
        m.composer = self.card;
        m.field = self.elevated;
        m.menu = self.card;
        m.bubble = self.card;
        m.code_bg = self.elevated;
        m.hover = self.elevated;
        m.selected = self.selected;
        m.line_strong = self.rail;
        m.text = self.text;
        m.soft = self.soft;
        m.muted = self.muted;
        m.faint = self.faint;
        m.accent = self.accent;
        m.on_accent = self.on_accent;
        m
    }
}

pub struct GlidePill {
    app: WeakEntity<VouyApp>,
    input: Entity<TextInput>,
    menu: Menu,
    folded: bool,
    height: f32,
    /// Measured height of the drawer content below the bar.
    inside: f32,
    /// Last seen `(turns.len(), last_turn.len(), chat_gen)` to avoid per-render allocations.
    turns_sig: (usize, usize, u64),
    cached_turns: Vec<(bool, String)>,
    /// Last seen `(glide.ui_rev, theme.is_dark())` so unrelated `VouyApp` updates skip redraws.
    seen_rev: u64,
    seen_dark: bool,
    /// Tracks busy -> done transition so Vouy celebrates briefly like macOS `GlideFace`.
    was_busy: bool,
    happy_until: Option<Instant>,
    /// Brief "Copied" feedback timestamp for the Copy action.
    copied_until: Option<Instant>,
    /// Keyboard-highlighted choice index when picking an answer.
    lit: Option<usize>,
    /// Double-Escape stop timer (matches macOS `lastEsc`).
    last_esc: Option<Instant>,
    round: f32,
    scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

impl GlidePill {
    fn send(&mut self, cx: &mut Context<Self>) {
        let dictating = self.app.upgrade().is_some_and(|a| a.read(cx).glide.dictating);
        if dictating {
            self.copy_last(cx);
            return;
        }
        let text = self.input.read(cx).text().trim().to_string();
        if !text.is_empty() {
            self.input.update(cx, |i, cx| i.clear(cx));
            self.tell(cx, move |app, cx| app.ask_glide(text, cx));
        }
    }

    fn copy_last(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).text().trim().to_string();
        let text = self
            .app
            .upgrade()
            .and_then(|a| a.read(cx).last_glide_copy_text())
            .or_else(|| (!typed.is_empty()).then_some(typed));
        let Some(text) = text else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied_until = Some(Instant::now() + Duration::from_millis(1400));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1450)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    fn tell(&self, cx: &mut Context<Self>, what: impl FnOnce(&mut VouyApp, &mut Context<VouyApp>)) {
        let _ = self.app.update(cx, what);
    }

    fn menu_row(
        &self,
        id: impl Into<gpui::ElementId>,
        icon_name: Option<&str>,
        label: impl Into<SharedString>,
        selected: bool,
        p: &PillSurface,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let hover = p.elevated;
        let sel = p.selected;
        let text_color = if selected { p.text } else { p.soft };
        let icon_color = if selected { p.text } else { p.muted };
        div()
            .id(id)
            .h(px(30.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(9.))
            .rounded(px(9.))
            .cursor_pointer()
            .occlude()
            .when(selected, move |d| d.bg(sel))
            .hover(move |s| s.bg(hover))
            .text_size(px(13.))
            .font_weight(if selected { FontWeight::MEDIUM } else { FontWeight::NORMAL })
            .text_color(text_color)
            .children(icon_name.map(|n| icon(n, 14., icon_color)))
            .child(div().flex_1().min_w_0().truncate().child(label.into()))
            .when(selected, |d| d.child(icon("check", 13., p.text)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.menu = Menu::Closed;
                act(this, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_menu(&self, p: &PillSurface, cx: &mut Context<Self>) -> AnyElement {
        let Some(app) = self.app.upgrade() else { return div().into_any_element() };
        let list = div().px(px(10.)).pb(px(10.)).pt(px(2.)).flex().flex_col().gap(px(2.));
        if self.menu == Menu::Models {
            let (models, active) = app.read(cx).glide_models();
            let back = div()
                .id("glide-pill-models-back")
                .h(px(28.))
                .px(px(8.))
                .mb(px(2.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .occlude()
                .hover({
                    let hover = p.elevated;
                    move |s| s.bg(hover)
                })
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.muted)
                .child(icon("chevron-left", 12., p.muted))
                .child(tr("Model"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu = Menu::Main;
                    cx.notify();
                }));
            let mut rows = Vec::with_capacity(models.len());
            for (i, (id, name)) in models.into_iter().enumerate() {
                let is_active = id == active;
                rows.push(self.menu_row(("glide-pill-model", i), None, name, is_active, p, cx, move |this, cx| {
                    let id = id.clone();
                    this.tell(cx, move |app, cx| app.pick_glide_model(id, cx));
                }));
            }
            return list.child(back).children(rows).into_any_element();
        }

        let (some, thinking, dictating, watching, copied) = {
            let g = &app.read(cx).glide;
            (
                !g.turns.is_empty(),
                g.thinking_mode,
                g.dictating,
                g.live,
                self.copied_until.is_some_and(|t| Instant::now() < t),
            )
        };
        let sep = || div().h(px(1.)).mx(px(8.)).my(px(3.)).bg(p.rail);
        list.when(some, |d| {
            d.child(self.menu_row("glide-pill-new", Some("compose"), tr("New chat"), false, p, cx, |this, cx| {
                this.tell(cx, |app, cx| app.new_glide_chat(cx));
            }))
            .child(self.menu_row(
                "glide-pill-fold",
                Some(if self.folded { "chevron-down" } else { "chevron-up" }),
                tr(if self.folded { "Show chat" } else { "Hide chat" }),
                false,
                p,
                cx,
                |this, _| this.folded = !this.folded,
            ))
            .child(self.menu_row(
                "glide-pill-copy",
                Some(if copied { "check" } else { "copy" }),
                tr(if copied { "Copied" } else { "Copy" }),
                false,
                p,
                cx,
                |this, cx| this.copy_last(cx),
            ))
            .child(sep())
        })
        .child(self.menu_row("glide-pill-models", Some("glide"), tr("Model"), false, p, cx, |this, _| {
            this.menu = Menu::Models;
        }))
        .child(self.menu_row("glide-pill-think", Some("thought"), tr("Thinking"), thinking, p, cx, |this, cx| {
            this.tell(cx, |app, cx| app.toggle_glide_thinking(cx));
        }))
        .child(self.menu_row("glide-pill-dictation", Some("mic"), tr("Dictation"), dictating, p, cx, |this, cx| {
            this.tell(cx, |app, cx| app.toggle_glide_dictation(cx));
        }))
        .child(self.menu_row("glide-pill-watch", Some("eye"), tr("Watch screen"), watching, p, cx, |this, cx| {
            this.tell(cx, |app, cx| app.toggle_glide_live(cx));
        }))
        .child(sep())
        .child(self.menu_row("glide-pill-page", Some("expand"), tr("Open in Vouy"), false, p, cx, |this, cx| {
            this.tell(cx, |app, cx| app.show_glide_page(cx));
        }))
        .child(self.menu_row("glide-pill-close", Some("close"), tr("Close"), false, p, cx, |this, cx| {
            this.tell(cx, |app, cx| app.close_glide_hud(cx));
        }))
        .into_any_element()
    }

    /// Renders the living Vouy face on the left of the pill bar.
    /// Uses a zero-CPU cached portrait at rest, and animates while working or celebrating.
    fn render_face(&self, panel: &Panel, p: &PillSurface) -> AnyElement {
        let happy = self.happy_until.is_some_and(|t| Instant::now() < t);
        let active_clip = if panel.busy && !panel.asking {
            Some(("vouy-work", None))
        } else if happy && !panel.asking {
            Some(("vouy-happy", Some("vouy-idle")))
        } else {
            None
        };
        let face_el = if let Some((clip, then)) = active_clip {
            let mut sp = crate::sprite::sprite("glide-pill-face", clip, 34.);
            if let Some(next) = then {
                sp = sp.once_then(next);
            }
            sp.into_any_element()
        } else if let Some(img) = crate::sprite::portrait("vouy-idle-small", 72).or_else(|| crate::sprite::portrait("vouy-idle", 72)) {
            gpui::img(img).size(px(34.)).flex_none().into_any_element()
        } else {
            icon("glide", 20., p.text).into_any_element()
        };
        div().size(px(36.)).flex_none().flex().items_center().justify_center().child(face_el).into_any_element()
    }

    /// Renders plan checklist, live step rail, 4×4 kinetic working indicator, and background jobs.
    fn render_working(&self, panel: &Panel, p: &PillSurface, cx: &mut Context<Self>) -> AnyElement {
        let mut col = div().w_full().flex().flex_col().gap(px(6.));

        if !panel.plan.is_empty() {
            let done = panel.plan.iter().filter(|(_, d)| *d).count();
            let total = panel.plan.len();
            let (from, to, active_idx) = plan_window(&panel.plan, 6);
            let mut plan_rows = div().w_full().rounded(px(14.)).bg(p.card).px(px(12.)).py(px(8.)).flex().flex_col().gap(px(4.));
            for (i, (text, is_done)) in panel.plan.iter().enumerate().take(to).skip(from) {
                let is_live = Some(i) == active_idx;
                let (mark, mark_color, text_color) = if *is_done {
                    ("circle", p.faint, p.muted)
                } else if is_live {
                    ("run-node", p.text, p.text)
                } else {
                    ("circle", p.faint, p.soft)
                };
                plan_rows = plan_rows.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .py(px(2.))
                        .child(icon(mark, 14., mark_color))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.5))
                                .line_height(px(18.))
                                .text_color(text_color)
                                .when(is_live, |d| d.font_weight(FontWeight::MEDIUM))
                                .when(*is_done, |d| d.line_through())
                                .child(text.clone()),
                        ),
                );
            }
            let has_steps = !panel.steps.is_empty();
            col = col.child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(16.))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(div().h(px(22.)).flex().items_center().child(icon("plan", 15., p.soft)))
                            .when(has_steps, |d| d.child(div().flex_1().min_h(px(8.)).w(px(1.)).bg(p.rail))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .h(px(22.))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(tr("Plan")))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(p.faint)
                                            .child(crate::tf!("{done} of {total}", done = done, total = total)),
                                    ),
                            )
                            .child(plan_rows),
                    ),
            );
        }

        if !panel.steps.is_empty() {
            let mut steps_col = div().w_full().flex().flex_col();
            let last_idx = panel.steps.len().saturating_sub(1);
            for (i, (kind, words)) in panel.steps.iter().enumerate() {
                if words.trim().is_empty() {
                    continue;
                }
                let (verb, name) = crate::glide::verb_and_name(words);
                let show_rail = i < last_idx;
                steps_col = steps_col.child(
                    div()
                        .w_full()
                        .flex()
                        .gap(px(10.))
                        .child(
                            div()
                                .w(px(16.))
                                .flex_none()
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(div().h(px(24.)).flex().items_center().child(icon(step_icon(kind), 15., p.soft)))
                                .when(show_rail, |d| d.child(div().flex_1().min_h(px(6.)).w(px(1.)).bg(p.rail))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(13.))
                                .when(!verb.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .when(!name.is_empty(), |d| d.flex_none())
                                            .min_w_0()
                                            .truncate()
                                            .text_color(if name.is_empty() { p.soft } else { p.muted })
                                            .child(verb),
                                    )
                                })
                                .when(!name.is_empty(), |d| {
                                    d.child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).text_color(p.text).child(name))
                                }),
                        ),
                );
            }
            col = col.child(steps_col);
        }

        if panel.jobs > 0 {
            col = col.child(
                div()
                    .pl(px(26.))
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .child(crate::tf!("{n} in the background", n = panel.jobs)),
            );
        }

        if panel.busy && !panel.asking {
            let status = if panel.paused { tr("You have the mouse") } else { tr("Working") };
            col = col.child(div().px(px(2.)).pt(px(2.)).child(working_indicator("glide-pill-working", status, cx)));
        }

        col.into_any_element()
    }

    /// Renders a permission card, a numbered choice card, or a quiet setup/error note card.
    fn render_ask(&self, panel: &Panel, p: &PillSurface, cx: &mut Context<Self>) -> AnyElement {
        let allow = panel.allow_prompt && panel.choices.is_empty() && !panel.button.is_empty();
        let pill_btn = |id: &'static str, label: String, primary: bool| {
            let bg = if primary { p.accent } else { p.elevated };
            let fg = if primary { p.on_accent } else { p.text };
            let hover_bg = p.selected;
            div()
                .id(id)
                .h(px(30.))
                .px(px(14.))
                .rounded_full()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .occlude()
                .bg(bg)
                .text_color(fg)
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .when(primary, |d| d.hover(|s| s.opacity(0.88)))
                .when(!primary, move |d| d.hover(move |s| s.bg(hover_bg)))
                .child(label)
        };

        if allow {
            return div()
                .w_full()
                .rounded(px(18.))
                .bg(p.card)
                .p(px(14.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .child(icon("cursor", 15., p.soft))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text)
                                .child(tr("Allow Vouy to use this tool?")),
                        ),
                )
                .when(!panel.note.trim().is_empty(), |d| {
                    d.child(
                        div()
                            .id("glide-pill-perm-what")
                            .max_h(px(120.))
                            .overflow_y_scroll()
                            .rounded(px(10.))
                            .bg(p.elevated)
                            .px(px(10.))
                            .py(px(8.))
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .text_color(p.text)
                            .child(panel.note.clone()),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            pill_btn("glide-pill-yes", panel.button.clone(), true)
                                .on_click(cx.listener(|this, _, _, cx| this.tell(cx, |app, cx| app.answer_glide(true, cx)))),
                        )
                        .child(
                            pill_btn("glide-pill-no", tr("Don't allow"), false)
                                .on_click(cx.listener(|this, _, _, cx| this.tell(cx, |app, cx| app.answer_glide(false, cx)))),
                        ),
                )
                .into_any_element();
        }

        let mut card = div().w_full().rounded(px(18.)).bg(p.card).p(px(12.)).flex().flex_col().gap(px(8.));
        if !panel.note.trim().is_empty() {
            card = card.child(
                div()
                    .px(px(4.))
                    .text_size(px(13.5))
                    .line_height(px(20.))
                    .text_color(p.text)
                    .child(panel.note.clone()),
            );
        }
        if !panel.choices.is_empty() {
            let mut choices_col = div().w_full().flex().flex_col().gap(px(2.));
            for (i, (name, detail)) in panel.choices.iter().enumerate() {
                let is_lit = self.lit == Some(i);
                let hover = p.elevated;
                let selected = p.selected;
                choices_col = choices_col.child(
                    div()
                        .id(("glide-pill-choice", i))
                        .min_h(px(34.))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(9.))
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .cursor_pointer()
                        .occlude()
                        .when(is_lit, move |d| d.bg(selected))
                        .hover(move |s| s.bg(hover))
                        .child(
                            div()
                                .size(px(20.))
                                .flex_none()
                                .rounded(px(6.))
                                .bg(p.elevated)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.muted)
                                .child(format!("{}", i + 1)),
                        )
                        .child(div().flex_1().min_w_0().truncate().text_size(px(13.5)).text_color(p.text).child(name.clone()))
                        .when(!detail.is_empty(), |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .max_w(px(130.))
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .child(detail.clone()),
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.lit = None;
                            this.tell(cx, move |app, cx| app.pick_glide_answer(i, cx));
                        })),
                );
            }
            card = card.child(choices_col);
        }
        if !panel.button.is_empty() {
            card = card.child(
                div().flex().items_center().child(
                    pill_btn("glide-pill-act", panel.button.clone(), true)
                        .on_click(cx.listener(|this, _, _, cx| this.tell(cx, |app, cx| app.press_glide_button(cx)))),
                ),
            );
        }
        card.into_any_element()
    }
}

/// Computes the 6-item sliding window around the first incomplete plan item (matches macOS).
fn plan_window(plan: &[(String, bool)], max_shown: usize) -> (usize, usize, Option<usize>) {
    let total = plan.len();
    if total == 0 {
        return (0, 0, None);
    }
    let active = plan.iter().position(|(_, done)| !*done);
    let pivot = active.unwrap_or(total);
    let from = pivot.saturating_sub(2).min(total.saturating_sub(max_shown));
    let to = total.min(from + max_shown);
    (from, to, active)
}

/// Computes safe pill window bounds that never produce NaN, zero sizes, or off-screen origins.
fn safe_window_bounds(screen: Bounds<gpui::Pixels>) -> Bounds<gpui::Pixels> {
    let sw = f32::from(screen.size.width);
    let sh = f32::from(screen.size.height);
    let ox = f32::from(screen.origin.x);
    let oy = f32::from(screen.origin.y);
    let sw = if sw.is_finite() && sw > 120. { sw } else { 1440. };
    let sh = if sh.is_finite() && sh > 120. { sh } else { 900. };
    let ox = if ox.is_finite() { ox } else { 0. };
    let oy = if oy.is_finite() { oy } else { 0. };
    let w = WIDTH.min((sw - 16.).max(260.));
    let x = (ox + (sw - w) * 0.5).max(ox + 8.);
    let y = oy + 12.0f32.min((sh - BAR).max(0.));
    Bounds::new(point(px(x), px(y)), size(px(w), px(BAR)))
}

fn options(kind: WindowKind, cx: &App) -> Option<WindowOptions> {
    let display = cx.primary_display().or_else(|| cx.displays().into_iter().next())?;
    let bounds = safe_window_bounds(display.bounds());
    Some(WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        // Transparent ONLY for outer rounded-corner cutout; the pill surface itself is
        // 100% solid opaque neutral (#0A0A0A / #FFFFFF) — NEVER Blurred/glass on Linux!
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(gpui::WindowDecorations::Client),
        app_id: Some("uy.vo.app.glide".into()),
        ..Default::default()
    })
}

/// The kinds of window to try, best first. A Wayland desktop only lets a layer
/// float over other windows, and some have no layers at all.
fn kinds() -> Vec<WindowKind> {
    let mut kinds = Vec::new();
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty()) {
        use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
        kinds.push(WindowKind::LayerShell(LayerShellOptions {
            namespace: "vouy-glide".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP,
            margin: Some((px(12.), px(0.), px(0.), px(0.))),
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            ..Default::default()
        }));
    }
    kinds.push(WindowKind::PopUp);
    kinds
}

pub fn open(app: Entity<VouyApp>, cx: &mut App) -> Task<Option<WindowHandle<GlidePill>>> {
    cx.spawn(async move |cx| {
        for kind in kinds() {
            let app = app.clone();
            let opening = cx.update(|cx| Some(cx.open_window(options(kind, cx)?, move |window, cx| build(app, window, cx))));
            if let Some(opening) = opening
                && let Ok(window) = opening.await
            {
                return Some(window);
            }
        }
        None
    })
}

fn build(app: Entity<VouyApp>, window: &mut Window, cx: &mut App) -> Entity<GlidePill> {
    window.set_window_title(TITLE);
    let round = shape(window);
    window.set_client_corner_radii(Corners::all(px(round)));
    let initial_rev = app.read(cx).glide.ui_rev;
    let initial_dark = safe_theme(cx).is_dark();
    cx.new(|cx| {
        let input = cx.new(|cx| TextInput::new("What should I do?", cx).translated());
        window.focus(&input.focus_handle(cx), cx);
        // An X11 pop-up only gets the keyboard when it asks for it, once it is there.
        #[cfg(target_os = "linux")]
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_millis(60)).await;
            take_keys();
        })
        .detach();
        let subs = vec![
            // Only re-render the floating pill when Glide's own visual revision
            // or theme polarity changes — never on unrelated main-window ticks!
            cx.observe(&app, |this: &mut GlidePill, app, cx| {
                let rev = app.read(cx).glide.ui_rev;
                let dark = safe_theme(cx).is_dark();
                if rev != this.seen_rev || dark != this.seen_dark {
                    this.seen_rev = rev;
                    this.seen_dark = dark;
                    cx.notify();
                }
            }),
            cx.subscribe(&input, |this: &mut GlidePill, _, ev: &InputEvent, cx| match ev {
                InputEvent::Submit(_) => this.send(cx),
                _ => cx.notify(),
            }),
        ];
        GlidePill {
            app: app.downgrade(),
            input,
            menu: Menu::Closed,
            folded: false,
            height: BAR,
            inside: 0.,
            turns_sig: (0, 0, 0),
            cached_turns: Vec::new(),
            seen_rev: initial_rev,
            seen_dark: initial_dark,
            was_busy: false,
            happy_until: None,
            copied_until: None,
            lit: None,
            last_esc: None,
            round,
            scroll: ScrollHandle::new(),
            _subs: subs,
        }
    })
}

#[cfg(target_os = "linux")]
fn take_keys() {
    std::thread::spawn(|| crate::desktop::call(serde_json::json!({"title": TITLE}), "focus_own"));
}

fn shape(window: &mut Window) -> f32 {
    // Transparent only for rounded corners; never Blurred/glass.
    window.set_background_appearance(WindowBackgroundAppearance::Transparent);
    BAR / 2.
}

/// Computes safe bar height for each of the four voice bars.
fn wave_bar_height(idx: usize, level: f32, on: bool, busy: bool) -> f32 {
    let rest = [5.0f32, 10.0, 7.0, 4.0];
    let share = [0.6f32, 1.0, 0.85, 0.5];
    let loud = (sanitize_level(level) * 2.4).clamp(0.0, 1.0);
    let i = idx.min(3);
    if busy {
        8.0
    } else if on {
        (4.5 + 11.5 * loud * share[i]).clamp(3.0, 16.0)
    } else {
        rest[i]
    }
}

/// Four crisp voice bars that react to speech or gently breathe when busy.
fn wave(level: f32, on: bool, busy: bool, p: &PillSurface) -> impl IntoElement {
    let color = if on || busy { p.text } else { p.muted };
    let reduce = crate::config::reduced_motion_enabled();
    let animate_breathe = !reduce && (busy || (on && sanitize_level(level) <= 0.02));
    div().size(px(30.)).flex().items_center().justify_center().gap(px(2.)).children((0..4usize).map(move |i| {
        let base_h = wave_bar_height(i, level, on, busy);
        let bar = div().w(px(2.5)).h(px(base_h)).rounded_full().bg(color);
        if animate_breathe {
            let phase = i as f32 * 0.22;
            let period = if busy { 850 } else { 1450 };
            bar.with_animation(
                SharedString::from(format!("glide-wave-{i}-{}", if busy { "b" } else { "l" })),
                Animation::new(Duration::from_millis(period)).repeat().with_easing(gpui::linear),
                move |el, t| {
                    let s = (((t - phase) * std::f32::consts::TAU).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                    let h = if busy { 4.5 + s * 9.5 } else { 4.0 + s * 5.0 };
                    el.h(px(h))
                },
            )
            .into_any_element()
        } else {
            bar.into_any_element()
        }
    }))
}

impl Render for GlidePill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = safe_theme(cx);
        let p = PillSurface::from_theme(&t);
        let md_theme = p.markdown_theme(&t);
        let Some(app) = self.app.upgrade() else { return div().into_any_element() };

        let (panel, turns_sig) = {
            let app_ref = app.read(cx);
            let panel = app_ref.glide_panel();
            let all = &app_ref.glide.turns;
            let sig = (all.len(), all.last().map_or(0, |turn| turn.text.len()), app_ref.glide.chat_gen);
            if sig != self.turns_sig {
                if all.len() > self.turns_sig.0 {
                    self.folded = false;
                    self.scroll.scroll_to_bottom();
                }
                self.turns_sig = sig;
                let from = all.len().saturating_sub(30);
                self.cached_turns = all[from..]
                    .iter()
                    .filter(|turn| !turn.text.trim().is_empty())
                    .map(|turn| (turn.user, turn.text.clone()))
                    .collect();
            }
            self.seen_rev = app_ref.glide.ui_rev;
            self.seen_dark = t.is_dark();
            (panel, sig)
        };
        let _ = turns_sig;

        // Track busy -> done transition for brief happy mascot expression (matches macOS).
        if panel.busy {
            self.was_busy = true;
            self.happy_until = None;
        } else if self.was_busy {
            self.was_busy = false;
            self.happy_until = Some(Instant::now() + Duration::from_secs(3));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(3100)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }

        // Guard keyboard choice selection index against stale state.
        if panel.choices.is_empty() || self.lit.is_some_and(|idx| idx >= panel.choices.len()) {
            self.lit = None;
        }

        let typed = !self.input.read(cx).text().trim().is_empty();
        let working = panel.busy || !panel.steps.is_empty() || !panel.plan.is_empty();
        let has_ask = !panel.note.trim().is_empty() || !panel.choices.is_empty() || !panel.button.is_empty();
        let show_chat = !self.cached_turns.is_empty() && (!self.folded || has_ask) && self.menu == Menu::Closed;
        let show_work = working && !self.folded && self.menu == Menu::Closed;
        let below = show_chat || show_work || (has_ask && self.menu == Menu::Closed) || self.menu != Menu::Closed;

        let safe_inside = if self.inside.is_finite() && self.inside >= 0. { self.inside } else { 0. };
        let want = if below { (BAR + safe_inside.min(CHAT) + 6.).clamp(BAR, BAR + CHAT + 6.) } else { BAR };
        if want.is_finite() && (want - self.height).abs() > 0.5 {
            self.height = want;
            window.resize(size(px(WIDTH), px(want)));
        }

        // Main circular action button (Send / Copy / Stop / Close) — matches macOS `setIcon()`.
        let main_kind = if panel.dictating && (!panel.heard.trim().is_empty() || typed) {
            "copy"
        } else if typed && !panel.dictating {
            "arrow-up"
        } else if panel.busy || panel.asking {
            "stop"
        } else {
            "close"
        };
        let quiet = main_kind == "close";
        let main_btn = div()
            .id("glide-pill-main")
            .size(px(30.))
            .rounded_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .occlude()
            .bg(if quiet { p.elevated } else { p.accent })
            .hover({
                let sel = p.selected;
                move |s| if quiet { s.bg(sel) } else { s.opacity(0.88) }
            })
            .child(icon(
                main_kind,
                if main_kind == "stop" { 11.5 } else { 14.5 },
                if quiet { p.text } else { p.on_accent },
            ))
            .on_click(cx.listener(move |this, _, _, cx| match main_kind {
                "copy" => this.copy_last(cx),
                "arrow-up" => this.send(cx),
                "stop" => this.tell(cx, |app, cx| app.stop_glide_run(cx)),
                _ => this.tell(cx, |app, cx| app.close_glide_hud(cx)),
            }));

        let more_btn = div()
            .id("glide-pill-more")
            .size(px(28.))
            .rounded_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .occlude()
            .when(self.menu != Menu::Closed, |d| d.bg(p.elevated))
            .hover({
                let hover = p.elevated;
                move |s| s.bg(hover)
            })
            .child(icon("more", 15., p.soft))
            .on_click(cx.listener(|this, _, _, cx| {
                this.menu = if this.menu == Menu::Closed { Menu::Main } else { Menu::Closed };
                cx.notify();
            }));

        let voice_btn = div()
            .id("glide-pill-voice")
            .flex_none()
            .cursor_pointer()
            .occlude()
            .rounded_full()
            .hover({
                let hover = p.elevated;
                move |s| s.bg(hover)
            })
            .child(wave(panel.level, panel.listening, panel.busy, &p))
            .on_click(cx.listener(|this, _, _, cx| this.tell(cx, |app, cx| app.switch_glide_voice(cx))));

        let eyes_btn = panel.watching_screen.then(|| {
            div()
                .id("glide-pill-eyes")
                .size(px(26.))
                .rounded_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .occlude()
                .bg(p.elevated)
                .hover({
                    let sel = p.selected;
                    move |s| s.bg(sel)
                })
                .child(icon("eye", 13.5, p.info))
                .on_click(cx.listener(|this, _, _, cx| this.tell(cx, |app, cx| app.toggle_glide_live(cx))))
        });

        let face = self.render_face(&panel, &p);

        // Live hint / voice transcript / dictation overlays the empty composer; typing always wins.
        let line = if !panel.heard.trim().is_empty() { panel.heard.clone() } else { panel.hint.clone() };
        let over = !typed && (panel.busy || panel.speaking || panel.listening || panel.paused || panel.dictating || !panel.heard.trim().is_empty());
        let field = div()
            .relative()
            .flex_1()
            .min_w_0()
            .occlude()
            .text_size(px(14.))
            .child(div().when(over, |d| d.opacity(0.)).child(self.input.clone()))
            .when(over, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if panel.heard.trim().is_empty() { p.muted } else { p.text })
                                .child(line),
                        ),
                )
            });
        #[cfg(target_os = "linux")]
        let field = field.on_mouse_down(MouseButton::Left, |_, _, _| take_keys());

        // Top bar owns window dragging so chat scrolling/selection never hijacks the window.
        let top_bar = crate::ui::window_drag(
            div()
                .h(px(BAR))
                .flex_none()
                .pl(px(5.))
                .pr(px(8.))
                .flex()
                .items_center()
                .gap(px(5.))
                .child(face)
                .child(field)
                .children(eyes_btn)
                .child(voice_btn)
                .child(more_btn)
                .child(main_btn),
        );

        let visible_turns: &[(bool, String)] = if working {
            let start = self.cached_turns.len().saturating_sub(1);
            &self.cached_turns[start..]
        } else {
            &self.cached_turns
        };

        let last_turn_idx = visible_turns.len().saturating_sub(1);
        let bubbles: Vec<AnyElement> = visible_turns
            .iter()
            .enumerate()
            .map(|(i, (user, text))| {
                if *user {
                    div()
                        .w_full()
                        .flex()
                        .justify_end()
                        .child(
                            div()
                                .max_w(px(WIDTH - 96.))
                                .px(px(13.))
                                .py(px(7.))
                                .rounded(px(18.))
                                .bg(p.card)
                                .text_size(px(13.5))
                                .line_height(px(20.))
                                .text_color(p.text)
                                .child(text.clone()),
                        )
                        .into_any_element()
                } else {
                    let copy = text.clone();
                    let group = SharedString::from(format!("glide-pill-reply-{i}"));
                    let speaking_now = panel.speaking && i == last_turn_idx;
                    let hover = p.elevated;
                    div()
                        .id(SharedString::from(format!("glide-pill-msg-{i}")))
                        .group(group.clone())
                        .w_full()
                        .px(px(4.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .w_full()
                                .text_size(px(13.5))
                                .line_height(px(20.))
                                .text_color(p.text)
                                .child(markdown::render(text, &md_theme, 13.5)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .when(speaking_now, |d| {
                                    d.child(
                                        div()
                                            .h(px(20.))
                                            .px(px(8.))
                                            .rounded_full()
                                            .bg(p.elevated)
                                            .flex()
                                            .items_center()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.soft)
                                            .child(tr("Speaking")),
                                    )
                                })
                                .child(
                                    div()
                                        .id(SharedString::from(format!("glide-pill-copy-msg-{i}")))
                                        .size(px(22.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .occlude()
                                        .invisible()
                                        .group_hover(group, |s| s.visible())
                                        .hover(move |s| s.bg(hover))
                                        .child(icon("copy", 12.5, p.muted))
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                        }),
                                ),
                        )
                        .into_any_element()
                }
            })
            .collect();

        let body: AnyElement = if self.menu != Menu::Closed {
            self.render_menu(&p, cx)
        } else {
            div()
                .px(px(14.))
                .pb(px(12.))
                .pt(px(2.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .text_size(px(13.5))
                .line_height(px(20.))
                .text_color(p.text)
                .when(show_chat, |d| d.children(bubbles))
                .when(show_work, |d| d.child(self.render_working(&panel, &p, cx)))
                .when(has_ask, |d| d.child(self.render_ask(&panel, &p, cx)))
                .into_any_element()
        };

        let me = cx.weak_entity();
        let choice_count = panel.choices.len();
        div()
            .size_full()
            .rounded(px(self.round))
            .bg(p.shell)
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_key_down(cx.listener(move |this, ev: &gpui::KeyDownEvent, _, cx| {
                let key = ev.keystroke.key.as_str();
                // Keyboard navigation for numbered choices when input is empty (matches macOS).
                if choice_count > 0 && this.input.read(cx).text().trim().is_empty() && this.menu == Menu::Closed {
                    match key {
                        "down" | "tab" if !ev.keystroke.modifiers.shift => {
                            this.lit = Some(match this.lit {
                                Some(cur) => (cur + 1) % choice_count,
                                None => 0,
                            });
                            cx.notify();
                            return;
                        }
                        "up" | "tab" => {
                            this.lit = Some(match this.lit {
                                Some(cur) => (cur + choice_count - 1) % choice_count,
                                None => choice_count - 1,
                            });
                            cx.notify();
                            return;
                        }
                        "enter" => {
                            if let Some(idx) = this.lit.take() {
                                this.tell(cx, move |app, cx| app.pick_glide_answer(idx, cx));
                                return;
                            }
                        }
                        _ => {}
                    }
                }
                if key != "escape" {
                    return;
                }
                let now = Instant::now();
                let double_esc = this.last_esc.is_some_and(|prev| now.duration_since(prev) < Duration::from_secs(1));
                this.last_esc = if double_esc { None } else { Some(now) };
                if this.menu != Menu::Closed {
                    this.menu = Menu::Closed;
                    cx.notify();
                } else if !this.input.read(cx).is_empty() && !double_esc {
                    this.input.update(cx, |i, cx| i.clear(cx));
                } else {
                    this.tell(cx, |app, cx| {
                        let now = app.glide_panel();
                        if now.busy || now.asking || double_esc {
                            app.stop_glide_run(cx);
                        } else {
                            app.close_glide_hud(cx);
                        }
                    });
                }
            }))
            .child(top_bar)
            .when(below, |d| {
                d.child(
                    div().id("glide-pill-chat").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).child(
                        div()
                            .on_children_prepainted(move |bounds, _, cx| {
                                let tall = bounds.first().map_or(0., |b| f32::from(b.size.height));
                                if !tall.is_finite() || tall < 0. {
                                    return;
                                }
                                let _ = me.update(cx, |this, cx| {
                                    if (this.inside - tall).abs() > 0.5 {
                                        this.inside = tall;
                                        this.scroll.scroll_to_bottom();
                                        cx.notify();
                                    }
                                });
                            })
                            .child(appear(if self.menu == Menu::Closed { "glide-pill-body" } else { "glide-pill-menu" }, div().child(body), 4.)),
                    ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_and_light_pill_surfaces_are_pure_solid_neutral() {
        let dark_t = Theme::resolve("dark", true);
        let dp = PillSurface::from_theme(&dark_t);
        assert!(dp.dark);
        let shell_rgb = Rgba::from(dp.shell);
        let card_rgb = Rgba::from(dp.card);
        let elev_rgb = Rgba::from(dp.elevated);
        // Solid opaque, pure neutral (R == G == B, zero bluish tint, zero glass transparency).
        assert_eq!(shell_rgb.a, 1.0);
        assert_eq!(card_rgb.a, 1.0);
        assert_eq!(elev_rgb.a, 1.0);
        assert!((shell_rgb.r - shell_rgb.b).abs() < 1e-4);
        assert!((card_rgb.r - card_rgb.b).abs() < 1e-4);
        assert!((elev_rgb.r - elev_rgb.b).abs() < 1e-4);
        assert!((shell_rgb.r * 255.0 - 10.0).abs() < 1.0);
        assert!((card_rgb.r * 255.0 - 20.0).abs() < 1.0);
        assert!((elev_rgb.r * 255.0 - 30.0).abs() < 1.0);

        let light_t = Theme::resolve("light", false);
        let lp = PillSurface::from_theme(&light_t);
        assert!(!lp.dark);
        let lshell = Rgba::from(lp.shell);
        assert_eq!(lshell.a, 1.0);
        assert!((lshell.r - 1.0).abs() < 1e-4);
        assert!((lshell.g - 1.0).abs() < 1e-4);
        assert!((lshell.b - 1.0).abs() < 1e-4);
    }

    #[test]
    fn safe_window_bounds_guards_zero_and_nan_screens() {
        let zero = Bounds::new(point(px(0.), px(0.)), size(px(0.), px(0.)));
        let b = safe_window_bounds(zero);
        assert!(f32::from(b.size.width) >= 260.0);
        assert_eq!(f32::from(b.size.height), BAR);

        let nan_screen = Bounds::new(point(px(f32::NAN), px(f32::NAN)), size(px(f32::NAN), px(f32::INFINITY)));
        let b2 = safe_window_bounds(nan_screen);
        assert!(f32::from(b2.origin.x).is_finite());
        assert!(f32::from(b2.origin.y).is_finite());
        assert!(f32::from(b2.size.width).is_finite());
        assert!(f32::from(b2.size.height).is_finite());
    }

    #[test]
    fn wave_bar_height_guards_nan_and_inf() {
        for i in 0..6 {
            let h_nan = wave_bar_height(i, f32::NAN, true, false);
            let h_inf = wave_bar_height(i, f32::INFINITY, true, false);
            let h_neg = wave_bar_height(i, -99.0, true, false);
            assert!(h_nan.is_finite() && (3.0..=16.0).contains(&h_nan));
            assert!(h_inf.is_finite() && (3.0..=16.0).contains(&h_inf));
            assert!(h_neg.is_finite() && (3.0..=16.0).contains(&h_neg));
        }
    }

    #[test]
    fn plan_window_centers_around_active_step() {
        let plan: Vec<(String, bool)> = (0..10).map(|i| (format!("Step {i}"), i < 5)).collect();
        let (from, to, active) = plan_window(&plan, 6);
        assert_eq!(active, Some(5));
        assert_eq!(from, 3);
        assert_eq!(to, 9);
        assert_eq!(plan_window(&[], 6), (0, 0, None));
    }
}
