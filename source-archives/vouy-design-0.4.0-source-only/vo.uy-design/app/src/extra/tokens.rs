//! Design tokens in the window: which file to write, and what a file would change before it does.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, ClipboardItem, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use vouy_design_core::file::write_atomic;
use vouy_design_core::ops::{TokenChange, TokenPlan, TokenTarget};
use vouy_design_core::tokens::{self, Exported, Format, MAX_BYTES, Tokens};

use crate::documents::read_limited;
use crate::extra::ExtraSheet;
use crate::overlays::dialogs::{Ask, Dialog};
use crate::theme::Theme;
use crate::ui;
use crate::workspace::Workspace;

/// Rows that the list of changes shows.
const SHOWN: usize = 300;

#[derive(Default)]
pub struct TokenSheet {
    format: Option<Format>,
    from: String,
    given: Option<Tokens>,
    pub plan: TokenPlan,
    /// The state of the document that the plan was made for.
    seen: u64,
    pub problem: Option<String>,
}

impl TokenSheet {
    fn format(&self) -> Format {
        self.format.unwrap_or(Format::Json)
    }

    pub fn ready(&self) -> bool {
        self.given.is_some() && self.problem.is_none() && self.plan.changes()
    }
}

fn about(format: Format) -> &'static str {
    match format {
        Format::Json => "Variables with their modes and links, and styles. Other design tools and this app can read it back.",
        Format::Css => "Custom properties, with a selector for each mode.",
        Format::Tailwind => "A theme block with names that Tailwind makes classes from.",
        Format::DesignMd => "A page about colors, type, sizes and components, for people and coding agents.",
    }
}

impl Workspace {
    pub fn show_tokens_out(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        self.extra.tokens.problem = None;
        self.dialog = Some(Dialog::Extra(ExtraSheet::TokensOut));
        cx.notify();
    }

    pub fn tokens_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.settle(cx);
        let from = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let given = read_limited(path, MAX_BYTES as u64).map_err(|e| e.to_string()).and_then(|bytes| tokens::read(&bytes).map_err(|e| e.to_string()));
        let format = self.extra.tokens.format;
        self.extra.tokens = TokenSheet { format, from, ..Default::default() };
        match given {
            Ok(given) => {
                self.extra.tokens.given = Some(given);
                self.plan_tokens();
            }
            Err(e) => self.extra.tokens.problem = Some(e),
        }
        self.dialog = Some(Dialog::Extra(ExtraSheet::TokensIn));
        cx.notify();
    }

    fn plan_tokens(&mut self) {
        let sheet = &mut self.extra.tokens;
        let Some(given) = &sheet.given else { return };
        sheet.seen = self.ed.rev();
        match self.ed.compare_tokens(given, &TokenTarget::default()) {
            Ok(plan) => (sheet.plan, sheet.problem) = (plan, None),
            Err(e) => sheet.problem = Some(e.to_string()),
        }
    }

    pub fn apply_tokens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.extra.tokens.ready() {
            return;
        }
        let Some(given) = self.extra.tokens.given.take() else { return };
        match self.ed.import_tokens(&given, &TokenTarget::default()) {
            Ok(plan) => {
                self.close_dialog(window, cx);
                self.extra.tokens = TokenSheet { format: self.extra.tokens.format, ..Default::default() };
                self.say(format!("{} added, {} changed.", plan.count(TokenChange::Added), plan.count(TokenChange::Changed)), false, cx);
            }
            Err(e) => self.extra.tokens.problem = Some(e.to_string()),
        }
        cx.notify();
    }

    fn made_tokens(&mut self, cx: &mut Context<Self>) -> Option<Exported> {
        let made = tokens::export(&self.ed.doc, self.extra.tokens.format());
        self.extra.tokens.problem = made.as_ref().err().map(|e| e.to_string());
        cx.notify();
        made.ok()
    }

    pub fn save_tokens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.made_tokens(cx).is_none() {
            return;
        }
        let dir = self.save_dir();
        let name = self.extra.tokens.format().file_name();
        let picked = cx.prompt_for_new_path(&dir, Some(name));
        let typed = dir.join(name);
        cx.spawn_in(window, async move |this, cx| {
            let answer = picked.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                // The system dialog already asked before it returned a file that exists.
                Ok(Ok(Some(path))) => this.write_tokens(path, true, cx),
                Ok(Ok(None)) => {}
                _ => this.ask_path(Ask::TokensOut, typed, window, cx),
            });
        })
        .detach();
    }

    pub fn write_tokens(&mut self, path: PathBuf, over: bool, cx: &mut Context<Self>) {
        let ending = self.extra.tokens.format().extension();
        // Nobody was asked about the name with the ending added.
        let named = path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ending));
        let path = if named {
            path
        } else {
            let mut name = path.into_os_string();
            name.push(format!(".{ending}"));
            PathBuf::from(name)
        };
        let done = tokens::export(&self.ed.doc, self.extra.tokens.format()).map_err(|e| e.to_string());
        let done = done.and_then(|made| write_atomic(&path, made.text.as_bytes(), over && named).map(|()| made.notes).map_err(|e| e.to_string()));
        match done {
            Ok(notes) => {
                self.dialog = None;
                let more = notes.first().map(|n| format!(" {n}")).unwrap_or_default();
                self.say(format!("Saved as {}.{more}", path.display()), false, cx);
            }
            Err(e) => {
                self.dialog = Some(Dialog::Extra(ExtraSheet::TokensOut));
                self.extra.tokens.problem = Some(e);
            }
        }
        cx.notify();
    }

    fn copy_token_text(&mut self, cx: &mut Context<Self>) {
        if let Some(made) = self.made_tokens(cx) {
            cx.write_to_clipboard(ClipboardItem::new_string(made.text));
            self.say("Copied.", false, cx);
        }
    }

    pub fn tokens_out_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let now = self.extra.tokens.format();
        let rows = Format::ALL.into_iter().zip(Format::NAMES).map(|(format, name)| {
            ui::list_row(("token-format", format as usize), format == now, cx)
                .debug_selector(move || format!("tokens-{name}"))
                .role(gpui::Role::RadioButton)
                .aria_label(format.label())
                .h_auto()
                .px(px(10.))
                .py(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().font_weight(FontWeight::MEDIUM).child(format.label()))
                        .child(div().text_size(px(11.5)).whitespace_normal().text_color(t.muted).child(about(format))),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.extra.tokens.format = Some(format);
                    this.extra.tokens.problem = None;
                    cx.notify();
                }))
        });
        let rows: Vec<_> = rows.collect();
        self.sheet(460., "Export tokens", cx)
            .text_size(px(12.5))
            .child(div().flex().flex_col().gap(px(2.)).children(rows))
            .children(self.extra.tokens.problem.clone().map(|p| div().text_color(t.danger).child(p)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(ui::button("tokens-cancel", "Cancel", false, cx).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))))
                    .child(
                        ui::button("tokens-copy", "Copy", false, cx)
                            .debug_selector(|| "tokens-copy".into())
                            .on_click(cx.listener(|this, _, _, cx| this.copy_token_text(cx))),
                    )
                    .child(
                        ui::button("tokens-save", "Save", true, cx)
                            .debug_selector(|| "tokens-save".into())
                            .on_click(cx.listener(|this, _, window, cx| this.save_tokens(window, cx))),
                    ),
            )
            .into_any_element()
    }

    pub fn tokens_in_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // A tool may have changed the file while the list is open.
        if self.extra.tokens.seen != self.ed.rev() {
            self.plan_tokens();
        }
        let t = Theme::get(cx);
        let sheet = &self.extra.tokens;
        let (added, changed, missing) = (sheet.plan.count(TokenChange::Added), sheet.plan.count(TokenChange::Changed), sheet.plan.count(TokenChange::Missing));
        let head = match &sheet.problem {
            Some(problem) => div().text_color(t.danger).child(format!("{} cannot be used. {problem}", sheet.from)),
            None if !sheet.plan.changes() => div().text_color(t.muted).child(format!("{} has nothing new.", sheet.from)),
            None => div().text_color(t.muted).child(format!("{}: {added} to add, {changed} to change. Layers that use them follow.", sheet.from)),
        };
        let rows: Vec<AnyElement> = if sheet.problem.is_some() {
            Vec::new()
        } else {
            sheet
                .plan
                .rows
                .iter()
                .take(SHOWN)
                .enumerate()
                .map(|(i, r)| {
                    let (word, color) = match r.change {
                        TokenChange::Added => ("Add", t.accent),
                        TokenChange::Changed => ("Change", t.text),
                        TokenChange::Missing => ("Keep", t.faint),
                    };
                    div()
                        .debug_selector(move || format!("token-row-{i}"))
                        .min_h(px(26.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().w(px(52.)).flex_none().text_color(color).child(word))
                        .child(div().w(px(150.)).flex_none().truncate().font_weight(FontWeight::MEDIUM).child(SharedString::from(r.name.clone())))
                        .child(div().flex_1().min_w_0().truncate().text_color(t.muted).child(if r.detail.is_empty() {
                            r.what.to_string()
                        } else {
                            r.detail.clone()
                        }))
                        .into_any_element()
                })
                .collect()
        };
        let hidden = if sheet.problem.is_some() { 0 } else { sheet.plan.rows.len().saturating_sub(SHOWN) };
        let mut foot: Vec<String> = Vec::new();
        if hidden > 0 {
            foot.push(format!("And {hidden} more."));
        }
        if missing > 0 && sheet.problem.is_none() {
            foot.push("What the file does not have is kept.".into());
        }
        foot.extend(sheet.plan.notes.iter().take(6).cloned());
        let apply = ui::button("tokens-apply", "Import", true, cx).debug_selector(|| "tokens-apply".into());
        let apply =
            if sheet.ready() { apply.on_click(cx.listener(|this, _, window, cx| this.apply_tokens(window, cx))) } else { apply.opacity(0.4).cursor_default() };
        self.sheet(520., "Import tokens", cx)
            .text_size(px(12.5))
            .child(head)
            .when(!rows.is_empty(), |d| d.child(div().id("token-rows").max_h(px(330.)).overflow_y_scroll().flex().flex_col().children(rows)))
            .when(!foot.is_empty(), |d| {
                d.child(div().flex().flex_col().gap(px(2.)).text_size(px(11.5)).text_color(t.muted).children(foot.into_iter().map(|n| div().child(n))))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        ui::button("tokens-other", "Choose another file", false, cx)
                            .on_click(cx.listener(|this, _, window, cx| this.pick(Ask::TokensIn, window, cx))),
                    )
                    .child(ui::button("tokens-in-cancel", "Cancel", false, cx).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))))
                    .child(apply),
            )
            .into_any_element()
    }
}
