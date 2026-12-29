//! The browser's one slim bar, the size a page is shown at, and what to open
//! when no page is.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use serde_json::json;

use crate::app::VouyApp;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::ui::{appear, icon, icon_button, menu_title, popover_row, spinner};

const RECENT: &str = "browser_recent";
/// A desktop page is laid out this wide, however wide the panel is.
const DESKTOP: f32 = 1440.;
pub(crate) const PHONE: (f32, f32) = (390., 844.);

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum PageSize {
    #[default]
    Fit,
    Phone,
    Desktop,
}

impl PageSize {
    fn icon(self) -> &'static str {
        match self {
            PageSize::Fit => "window",
            PageSize::Phone => "phone",
            PageSize::Desktop => "laptop",
        }
    }

    fn next(self) -> Self {
        match self {
            PageSize::Fit => PageSize::Phone,
            PageSize::Phone => PageSize::Desktop,
            PageSize::Desktop => PageSize::Fit,
        }
    }

    /// How small a page is drawn in a panel this wide.
    pub fn zoom(self, width: f32) -> f64 {
        if self == PageSize::Desktop && width > 1. { f64::from((width / DESKTOP).clamp(0.25, 1.)) } else { 1. }
    }
}

/// Pages this project has, found now and then away from the window's thread.
#[derive(Default)]
pub struct Pages {
    cwd: String,
    at: Option<Instant>,
    found: Vec<(PathBuf, u64)>,
}

fn html_in(root: &Path) -> Vec<(PathBuf, u64)> {
    let mut all: Vec<(PathBuf, u64)> = crate::live::look(root)
        .into_iter()
        .filter(|(p, _)| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm")))
        .map(|(p, at)| (p, at.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)))
        .collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    all.truncate(12);
    all
}

/// Local pages opened lately, newest first.
fn recent() -> Vec<(String, u64)> {
    let list = crate::db::pref(RECENT).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    list.iter().filter_map(|v| Some((v["url"].as_str()?.to_string(), v["at"].as_u64()?))).collect()
}

fn with_page(list: Vec<(String, u64)>, url: &str, at: u64) -> Vec<(String, u64)> {
    let mut out = vec![(url.to_string(), at)];
    out.extend(list.into_iter().filter(|(u, _)| u != url));
    out.truncate(8);
    out
}

impl VouyApp {
    pub(crate) fn page_zoom(&self) -> f64 {
        self.page_size.zoom(self.preview_bounds.map_or(0., |b| f32::from(b.size.width)))
    }

    /// Tells the browser its size when that changed.
    pub(crate) fn sync_zoom(&mut self) {
        let Some(id) = self.preview_id else { return };
        let zoom = self.page_zoom();
        if self.zoom_sent.is_none_or(|(at, z)| at != id || (z - zoom).abs() > 0.002) {
            if self.zoom_sent.is_some() || zoom != 1. {
                crate::preview::set_zoom(id, zoom);
                crate::preview::run_js(id, &format!("window.__vouyLive&&window.__vouyLive.size({:.3})", 1. / zoom));
            }
            self.zoom_sent = Some((id, zoom));
        }
    }

    pub(crate) fn set_right_full(&mut self, on: bool, cx: &mut Context<Self>) {
        self.right_full = on;
        self.pending_composer_focus = !on;
        cx.notify();
    }

    /// Remembers a page of this computer for the start page.
    pub(crate) fn remember_page(&self, url: &str) {
        let local = url.starts_with("file://") || crate::live::source_of(url, Path::new("")).is_some();
        if local {
            let list = with_page(recent(), url, crate::threads::now_ms());
            let _ = crate::db::set_pref(RECENT, json!(list.iter().map(|(u, at)| json!({"url": u, "at": at})).collect::<Vec<_>>()));
        }
    }

    pub(crate) fn browser_bar(&mut self, embedded: bool, active_url: String, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let st = self.preview_state.clone();
        let typed = self.preview_url.read(cx).text().to_string();
        let errs = self.preview_errors;
        let menu = self.menu.as_deref() == Some("pv-more");
        let full = self.right_full;
        let bar = div().h(px(36.)).flex_none().flex().items_center().gap(px(2.)).px(px(10.)).pb(px(6.));
        if !embedded {
            return bar
                .child(div().flex_1().min_w_0().h(px(28.)).px(px(8.)).flex().items_center().gap(px(8.)).text_size(px(12.5)).child(icon("globe", 13., t.faint)).child(div().flex_1().min_w_0().child(self.preview_url.clone())))
                .when(!typed.trim().is_empty(), |d| {
                    d.child(icon_button("pv-open", "arrow-right", 14., cx, cx.listener(|this, _, _, cx| {
                        let text = this.preview_url.read(cx).text().to_string();
                        this.open_url_here_or_out(text, cx);
                    })))
                })
                .into_any_element();
        }
        let size = self.page_size;
        bar.when(st.can_back, |d| {
            d.child(icon_button("pv-back", "arrow-left", 14., cx, cx.listener(|this, _, _, cx| {
                if let Some(id) = this.preview_id { crate::preview::back(id); }
                cx.notify();
            })))
        })
        .when(st.can_forward, |d| {
            d.child(icon_button("pv-fwd", "arrow-right", 14., cx, cx.listener(|this, _, _, cx| {
                if let Some(id) = this.preview_id { crate::preview::forward(id); }
                cx.notify();
            })))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(28.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.5))
                .child(if st.loading { spinner("pv-load", 12., t.muted).into_any_element() } else { icon("globe", 13., t.faint).into_any_element() })
                .child(div().flex_1().min_w_0().child(self.preview_url.clone())),
        )
        .child(
            icon_button("pv-size", size.icon(), 14., cx, cx.listener(|this, _, _, cx| {
                this.page_size = this.page_size.next();
                cx.notify();
            }))
            .when(size != PageSize::Fit, |d| d.w_auto().px(px(8.)).gap(px(6.)).bg(t.selected).text_size(px(12.5)).text_color(t.text).child(tr(if size == PageSize::Phone { "Phone" } else { "Desktop" }))),
        )
        .child(
            icon_button("pv-inspect", "cursor", 14., cx, cx.listener(|this, _, _, cx| {
                this.preview_inspect = !this.preview_inspect;
                if let Some(id) = this.preview_id { crate::preview::set_inspect(id, this.preview_inspect); }
                cx.notify();
            }))
            .when(self.preview_inspect, |d| d.bg(t.selected)),
        )
        .child(
            icon_button("pv-full", if full { "collapse" } else { "expand" }, 14., cx, cx.listener(|this, _, window, cx| {
                let on = !this.right_full;
                this.set_right_full(on, cx);
                if on { window.focus(&this.root_focus, cx); }
            }))
            .when(full, |d| d.bg(t.selected)),
        )
        .child(
            div()
                .relative()
                .child(
                    icon_button("pv-more", "more", 14., cx, cx.listener(|this, _, _, cx| {
                        this.menu = if this.menu.as_deref() == Some("pv-more") { None } else { Some("pv-more".into()) };
                        cx.notify();
                    }))
                    .when(menu || self.preview_console_open, |d| d.bg(t.selected))
                    .when(errs > 0, |d| d.w_auto().px(px(7.)).gap(px(4.)).child(div().text_size(px(11.)).text_color(t.danger).child(errs.min(99).to_string()))),
                )
                .when(menu, |d| {
                    d.child(
                        gpui::deferred(gpui::anchored().anchor(gpui::Anchor::TopRight).snap_to_window_with_margin(px(8.)).child(appear(
                            "pv-more-pop",
                            div()
                                .id("pv-more-menu")
                                .mt(px(4.))
                                .w(px(220.))
                                .p(px(5.))
                                .rounded(px(14.))
                                .bg(t.menu)
                                .occlude()
                                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                    this.menu = None;
                                    cx.notify();
                                }))
                                .child(popover_row("pv-shot", "camera", tr("Add a picture to the chat"), None, None, cx).on_click(cx.listener(|this, _, _, cx| {
                                    this.menu = None;
                                    this.attach_preview_screenshot(cx);
                                    cx.notify();
                                })))
                                .child(popover_row("pv-console", "terminal", tr("Console"), None, (errs > 0).then(|| SharedString::from(errs.to_string())), cx).on_click(cx.listener(|this, _, _, cx| {
                                    this.menu = None;
                                    this.preview_console_open = !this.preview_console_open;
                                    if this.preview_console_open && let Some(id) = this.preview_id {
                                        this.preview_console = crate::preview::console_logs(id);
                                    }
                                    cx.notify();
                                })))
                                .child(popover_row("pv-ext", "external", tr("Open in browser"), None, None, cx).on_click(cx.listener(move |this, _, _, cx| {
                                    this.menu = None;
                                    crate::config::reveal(Path::new(&active_url));
                                    cx.notify();
                                })))
                                .child(popover_row("pv-home", "home", tr("Your pages"), None, None, cx).on_click(cx.listener(|this, _, _, cx| {
                                    this.menu = None;
                                    this.leave_page(cx);
                                }))),
                            -4.,
                        )))
                        .priority(1),
                    )
                }),
        )
        .into_any_element()
    }

    /// Back to the start page.
    fn leave_page(&mut self, cx: &mut Context<Self>) {
        self.preview_loaded.clear();
        self.preview_state = Default::default();
        self.preview_errors = 0;
        self.preview_console_open = false;
        self.pages.at = None;
        self.preview_url.update(cx, |i, cx| i.clear(cx));
        if let Some(id) = self.preview_id.take() {
            crate::preview::destroy(id);
        }
        cx.notify();
    }

    fn look_for_pages(&mut self, cx: &mut Context<Self>) {
        let cwd = self.active_cwd();
        if self.pages.cwd != cwd {
            self.pages = Pages { cwd: cwd.clone(), ..Default::default() };
        }
        if self.pages.at.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) || cwd.is_empty() || dirs::home_dir().is_some_and(|h| h == Path::new(&cwd)) {
            return;
        }
        self.pages.at = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            let root = PathBuf::from(&cwd);
            let found = cx.background_executor().spawn(async move { html_in(&root) }).await;
            let _ = this.update(cx, |app, cx| {
                if app.pages.cwd == cwd && app.pages.found != found {
                    app.pages.found = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// What there is to open: running servers, this project's pages, and the
    /// ones opened lately.
    pub(crate) fn browser_start(&mut self, servers: Vec<String>, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.look_for_pages(cx);
        let t = *Theme::get(cx);
        let cwd = PathBuf::from(self.active_cwd());
        // Icon, name, detail, time, address.
        type Row = (&'static str, String, String, String, String);
        let mut seen: Vec<String> = vec![];
        let short = |u: &str| u.split_once("://").map_or(u, |p| p.1).trim_end_matches('/').to_string();
        let file_row = |p: &Path, at: u64| -> Row {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            let dir = p.parent().map(|d| d.strip_prefix(&cwd).unwrap_or(d).to_string_lossy().to_string()).unwrap_or_default();
            ("browser-window", name, dir, crate::threads::ago(at), crate::app::local_file_uri(p))
        };
        let mut fresh = |r: &Row| { let new = !seen.contains(&r.4); seen.push(r.4.clone()); new };
        let running: Vec<Row> = servers.iter().filter(|u| !u.starts_with("file://")).map(|u| ("server", short(u), tr("Running on this computer"), String::new(), u.clone())).filter(&mut fresh).collect();
        let pages: Vec<Row> = self.pages.found.iter().map(|(p, at)| file_row(p, *at)).filter(&mut fresh).collect();
        let lately: Vec<Row> = recent()
            .into_iter()
            .filter_map(|(u, at)| match crate::live::file_of(&u) {
                Some(p) => p.is_file().then(|| file_row(&p, at)),
                None => Some(("globe", short(&u), String::new(), crate::threads::ago(at), u)),
            })
            .filter(&mut fresh)
            .take(5)
            .collect();
        let mut n = 0usize;
        let mut section = |title: &str, rows: Vec<Row>, cx: &mut Context<Self>| -> Option<AnyElement> {
            (!rows.is_empty()).then(|| {
                div()
                    .pb(px(12.))
                    .child(menu_title(tr(title), cx))
                    .children(rows.into_iter().map(|(ic, name, detail, time, url)| {
                        n += 1;
                        div()
                            .id(("pv-page", n))
                            .h(px(36.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .rounded(px(10.))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .child(icon(ic, 16., t.soft))
                            .child(div().flex_none().max_w(gpui::relative(0.6)).truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(name))
                            .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(t.muted).child(detail))
                            .child(div().flex_none().text_size(px(12.)).text_color(t.muted).child(time))
                            .on_click(cx.listener(move |this, _, _, cx| this.open_url_here_or_out(url.clone(), cx)))
                    }))
                    .into_any_element()
            })
        };
        let lists: Vec<AnyElement> = [section("Running", running, cx), section("In this project", pages, cx), section("Recent", lately, cx)].into_iter().flatten().collect();
        let ideas = [
            ("st-design", tr("Design a page"), tr("Tell Vouy what it is for"), true),
        ];
        div()
            .id("pv-start")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .child(appear(
                "pv-list",
                div().w_full().max_w(px(640.)).mx_auto().pt(px(6.)).flex().flex_col().children(lists).child(menu_title(tr("Start something"), cx)).children(ideas.into_iter().enumerate().map(|(i, (ic, name, detail, write))| {
                    div()
                        .id(("pv-idea", i))
                        .h(px(36.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .rounded(px(10.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .child(icon(ic, 16., t.soft))
                        .child(div().flex_none().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(name))
                        .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(t.muted).child(detail))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if write {
                                this.ask_for(tr("Design a page for "), cx);
                            } else {
                                this.open_right_tab(crate::app::RightTab::Design, cx);
                            }
                        }))
                })),
                4.,
            ))
            .into_any_element()
    }

    /// Puts a request in the message box, after what is already there.
    pub(crate) fn ask_for(&mut self, text: String, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| {
            let cur = i.text().trim_end().to_string();
            i.set_text(if cur.is_empty() { text } else { format!("{cur}\n{text}") }, cx);
        });
        self.right_full = false;
        self.pending_composer_focus = true;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_page_shrinks_to_fit_and_others_do_not() {
        assert_eq!(PageSize::Desktop.zoom(720.), 0.5);
        assert_eq!(PageSize::Desktop.zoom(2000.), 1.);
        assert_eq!(PageSize::Desktop.zoom(100.), 0.25);
        assert_eq!(PageSize::Fit.zoom(300.), 1.);
        assert_eq!(PageSize::Phone.zoom(300.), 1.);
    }

    #[test]
    fn recent_pages_are_kept_once_and_few() {
        let mut list = vec![];
        for i in 0..12 { list = with_page(list, &format!("file:///{i}.html"), i); }
        list = with_page(list, "file:///9.html", 99);
        assert_eq!(list.len(), 8);
        assert_eq!(list[0], ("file:///9.html".to_string(), 99));
        assert_eq!(list.iter().filter(|(u, _)| u.ends_with("/9.html")).count(), 1);
    }
}
