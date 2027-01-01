use std::sync::OnceLock;

use base64::Engine;
use serde::Deserialize;
use serde_json::json;

use super::look;
use crate::app::{Attached, Cmd, Cx, DARK, How, LIGHT, Screen, Theme, WebStep};
use crate::kit::{self, EDGE, Tab};
use crate::ui::{Node, On, Said, Web, act, center, col, div, icon, input, rgba, row, scroll, text, white};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Site {
    pub port: u16,
    pub url: String,
    pub project: String,
    pub cwd: String,
    pub title: Option<String>,
    pub command: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Sites {
    pub sites: Vec<Site>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Said2 {
    pub level: String,
    pub text: String,
}

pub struct Browser {
    pub url: Option<String>,
    folder: Option<String>,
    shown: String,
    title: String,
    loading: bool,
    back: bool,
    forward: bool,
    typing: Option<String>,
    console: Vec<Said2>,
    picking: bool,
    night: bool,
    rev: u32,
    broke: Option<(String, i32)>,
}

pub enum Heard {
    Page { url: String, title: String, loading: bool, back: bool, forward: bool, night: bool },
    Broke { url: String, code: i32 },
    Console { level: String, text: String },
    Part { path: String, text: String },
    Snapshot { path: String },
}

pub fn heard(s: &Said) -> Heard {
    match s.web {
        Web::Page => {
            let n = s.n as u8;
            Heard::Page { url: s.text.clone(), title: s.more.clone(), loading: s.on, back: n & 1 == 1, forward: n & 2 == 2, night: n & 4 == 4 }
        }
        Web::Broke => Heard::Broke { url: s.text.clone(), code: s.n as i32 },
        Web::Console => Heard::Console { level: s.more.clone(), text: s.text.clone() },
        Web::Part => Heard::Part { path: s.more.clone(), text: s.text.clone() },
        Web::Snapshot => Heard::Snapshot { path: s.text.clone() },
    }
}

fn inside(folder: &str, cwd: &str) -> bool {
    let rest = cwd.strip_prefix(folder.trim_end_matches('/'));
    rest.is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

pub fn full_url(typed: &str) -> String {
    let w = typed.trim();
    if w.contains("://") || w.starts_with("about:") {
        return w.to_string();
    }
    if w.chars().all(|c| c.is_ascii_digit()) && !w.is_empty() {
        return format!("http://localhost:{w}/");
    }
    if w.starts_with("localhost") || w.starts_with("127.0.0.1") || w.starts_with("[::1]") {
        return format!("http://{w}");
    }
    format!("https://{w}")
}

pub fn web_address(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    u.starts_with("http://") || u.starts_with("https://") || u == "about:blank"
}

pub fn is_local(url: &str) -> bool {
    let host = short_url(url);
    ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| host == *h || host.starts_with(&format!("{h}:")) || host.starts_with(&format!("{h}/")))
}

pub fn port_of(url: &str) -> Option<u16> {
    let place = short_url(url);
    let place = place.split(['/', '?', '#']).next().unwrap_or_default().to_string();
    match place.rsplit_once(':').filter(|(h, _)| !h.contains(':') || h.ends_with(']')) {
        Some((_, p)) => p.parse().ok(),
        None => Some(if url.starts_with("https") { 443 } else { 80 }),
    }
}

fn open_doors(cx: &mut Cx, server: &str, url: &str, shown: &str) -> Option<String> {
    if cx.behind || server == crate::demo::ID || ![url, shown].iter().any(|u| is_local(u)) {
        return None;
    }
    let sites = cx.get::<Sites>("sites.list", json!({}));
    for s in sites.data.iter().flat_map(|d| &d.sites) {
        let _ = cx.core.door(server, s.port);
    }
    if is_local(shown)
        && let Some(port) = port_of(shown)
    {
        let _ = cx.core.door(server, port);
    }
    let port = port_of(url).filter(|_| is_local(url))?;
    cx.core.door(server, port).err()
}

pub fn short_url(url: &str) -> String {
    let w = url.split_once("://").map_or(url, |(_, r)| r);
    w.trim_end_matches('/').to_string()
}

pub const DEMO_ERRORS: [&str; 2] = ["Uncaught TypeError: notes.map is not a function", "Failed to load /api/notes: 500"];

fn demo_html() -> String {
    static PAGE: OnceLock<String> = OnceLock::new();
    PAGE.get_or_init(|| {
        let photo = base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../../../assets/pictures/demo-photo.webp"));
        format!(
            "<!doctype html><html><head><meta name=viewport content=\"width=device-width\"><style>\
            html{{height:100%}}body{{margin:0;height:100%;display:flex;flex-direction:column;background:#f7f3ec;color:#1b1a18;font-family:Geist,-apple-system,system-ui,sans-serif;font-size:16px;line-height:24px;letter-spacing:-.01em;-webkit-font-smoothing:antialiased;overflow:hidden}}\
            header{{display:flex;justify-content:space-between;align-items:center;padding:8px 24px 0}}header span{{font-weight:500}}\
            header b{{font-size:18px;font-weight:600;letter-spacing:-.02em}}\
            main{{padding:32px 24px 0}}\
            h1{{margin:0;font-size:40px;line-height:43px;font-weight:600;letter-spacing:-.035em}}\
            p{{margin:14px 0 0;font-size:17px;line-height:25px;color:#56524b}}\
            a{{display:inline-flex;align-items:center;height:50px;padding:0 24px;margin-top:22px;border-radius:25px;background:#1b1a18;color:#fff;font-size:17px;font-weight:500;text-decoration:none}}\
            .pic{{flex:1;margin-top:34px;background:url(data:image/webp;base64,{photo}) 0 -74.87vw/100vw auto no-repeat}}\
            </style></head><body><header><b>Aurora</b><span>Menu</span></header><main><h1>Notes that stay out of your way</h1>\
            <p>Write it down now, find it again later.</p><a href=\"#\">Start writing</a></main><div class=pic></div>\
            <script>console.error({:?});console.error({:?})</script></body></html>",
            DEMO_ERRORS[0],
            DEMO_ERRORS[1]
        )
    })
    .clone()
}

impl Browser {
    pub fn new(url: Option<String>) -> Self {
        Self {
            folder: url.clone().filter(|u| u.starts_with('/')),
            url: url.filter(|u| web_address(u)),
            shown: String::new(),
            title: String::new(),
            loading: false,
            back: false,
            forward: false,
            typing: None,
            console: Vec::new(),
            picking: false,
            night: false,
            rev: 0,
            broke: None,
        }
    }

    fn errors(&self) -> usize {
        self.console.iter().filter(|c| c.level == "error").count()
    }

    fn go(&mut self, cx: &mut Cx, typed: &str) {
        if typed.trim().is_empty() {
            return;
        }
        let url = full_url(typed);
        if !web_address(&url) {
            cx.sorry("Vouy opens only web addresses here, ones that start with http or https.");
            return;
        }
        self.url = Some(url);
        self.typing = None;
        self.broke = None;
        self.console.clear();
        self.rev += 1;
        cx.blur();
    }

    fn link(&mut self, cx: &mut Cx, url: &str) {
        if is_local(url) { self.go(cx, url) } else { cx.cmd(Cmd::Visit { url: url.to_string() }) }
    }

    fn page(&mut self, cx: &mut Cx, s: &Said) {
        match heard(s) {
            Heard::Page { url, title, loading, back, forward, night } => {
                if url != self.shown {
                    self.console.clear();
                }
                if loading {
                    self.broke = None;
                    self.picking = false;
                }
                (self.shown, self.title, self.loading, self.back, self.forward, self.night) = (url, title, loading, back, forward, night);
            }
            Heard::Broke { url, code } => {
                self.loading = false;
                self.picking = false;
                self.broke = Some((url, code));
            }
            Heard::Console { level, text } => {
                let level = if level == "warning" { "warn".into() } else { level };
                self.console.push(Said2 { level, text });
                if self.console.len() > 200 {
                    self.console.remove(0);
                }
            }
            Heard::Part { .. } if !self.picking => {}
            Heard::Part { path, text } => {
                self.picking = false;
                let page = short_url(&self.shown);
                let words = format!("On {page}, this part of the page: {path}\n\"{}\"\n\n", text.chars().take(300).collect::<String>());
                let cwd = self.cwd(cx);
                look::start(cx, &cwd, &words, vec![]);
            }
            Heard::Snapshot { path } => {
                let name = format!("{}.png", short_url(&self.shown).replace(['/', ':'], "-"));
                let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                let f = Attached { name, mime: "image/png".into(), path: path.into(), size };
                let cwd = self.cwd(cx);
                look::start(cx, &cwd, "", vec![f]);
            }
        }
    }

    fn cwd(&self, cx: &mut Cx) -> String {
        let port = short_url(&self.shown).split(':').nth(1).and_then(|p| p.split('/').next()).and_then(|p| p.parse::<u16>().ok());
        let sites = cx.get::<Sites>("sites.list", json!({}));
        sites.data.and_then(|d| d.sites.iter().find(|s| Some(s.port) == port).map(|s| s.cwd.clone())).unwrap_or_default()
    }

    fn first(&mut self, cx: &mut Cx) -> Option<String> {
        if let Some(u) = &self.url {
            return Some(u.clone());
        }
        let sites = cx.get::<Sites>("sites.list", json!({}));
        let first = sites.data.and_then(|d| d.sites.iter().find(|s| self.folder.as_deref().is_none_or(|f| inside(f, &s.cwd))).map(|s| format!("http://{}/", s.url)));
        if first.is_some() {
            self.url.clone_from(&first);
        }
        first
    }

    fn bar(&self, t: &Theme) -> Node {
        let words = match &self.typing {
            Some(w) => input(w.clone(), "Address")
                .flex1()
                .text_size(16.)
                .text_center()
                .hint_color(t.muted)
                .focus_now(true)
                .spec(|s| {
                    s.tint = Some(t.info);
                    s.keys = crate::ui::Keys::Url;
                })
                .key("address")
                .typed(|s: &mut Self, _, w| s.typing = Some(w.into()))
                .submit(|s: &mut Self, cx| {
                    let w = s.typing.clone().unwrap_or_default();
                    s.go(cx, &w);
                }),
            None => {
                let shown = if self.shown.is_empty() { self.url.clone().unwrap_or_default() } else { self.shown.clone() };
                text(short_url(&shown)).text_size(16.).text_center().one_line().flex1().tap(move |s: &mut Self, _| s.typing = Some(short_url(&shown)))
            }
        };
        let mark = if self.loading { center().size(18.).child(kit::spin(t)) } else { div() };
        kit::glass(row().flex1().h(44.).px(16.).gap(6.).color(t.text), t, 22.).child(words).kids(self.loading.then_some(mark))
    }
}

impl Screen for Browser {
    fn close(&mut self, cx: &mut Cx) {
        cx.core.shut_doors();
    }

    fn dark(&self, _: &crate::app::App) -> bool {
        self.night && self.broke.is_none()
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let lt = match (self.night && self.broke.is_none(), cx.t.dark) {
            (true, false) => DARK,
            (false, true) => LIGHT,
            _ => cx.t,
        };
        let t = cx.t;
        let here = cx.here();
        let demo = cx.demo();
        let url = self.first(cx);
        let top_h = cx.room.top + 56.;
        let shut = url.as_ref().and_then(|u| open_doors(cx, &here, u, &self.shown));
        let page = match &url {
            Some(_) if shut.is_some() => {
                let again = row().mt(16.).child(kit::cap(&lt, "Try again", false).say("Try again").does(|cx| cx.dirty()));
                col().inset(0.).bg(lt.bg).pt(top_h + 40.).px(24. + kit::read_side(cx)).child(text(shut.unwrap_or_default()).font(16., 23.).color(lt.muted)).child(again)
            }
            Some(u) => {
                let html = (demo && u.contains("localhost:3000")).then(demo_html);
                let mut w = look::web_page(u, html, top_h, 150., false);
                if let crate::ui::Inside::Leaf(crate::ui::Kind::Web { rev, .. }) = &mut w.inside {
                    *rev = self.rev;
                }
                w.inset(0.).key("page").act(On::Page, act(|s: &mut Self, cx, said| s.page(cx, said))).act(On::Link, act(|s: &mut Self, cx, said| s.link(cx, &said.text)))
            }
            None => {
                let sites = cx.get::<Sites>("sites.list", json!({}));
                let words = match (&sites.error, sites.busy) {
                    (_, true) => "Looking for sites on your server".to_string(),
                    (Some(why), _) => why.clone(),
                    _ if self.folder.is_some() => format!("{} isn't running right now. Start it, or type an address above.", look::base(self.folder.as_deref().unwrap_or_default())),
                    _ => "Nothing is running on your server right now. Start your app, or type an address above.".to_string(),
                };
                let again = sites.error.is_some().then(|| row().mt(16.).child(kit::cap(&lt, "Try again", false).say("Try again").does(|cx| cx.forget("sites"))));
                col().inset(0.).bg(lt.bg).pt(top_h + 40.).px(24.).child(text(words).font(16., 23.).color(lt.muted)).kids(again)
            }
        };
        let tools = kit::clus(
            &lt,
            [
                kit::part("cursor", "Point at something").when(self.picking, |n| n.color(lt.info)).tap(|s: &mut Self, cx| {
                    s.picking = !s.picking;
                    cx.web(WebStep::Pick);
                }),
                kit::part("more", "More").tap(|s: &mut Self, cx| cx.present(Menu { back: s.back, forward: s.forward, shown: s.shown.clone() }, How::Sheet)),
            ],
        );
        let top = row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).key("top").color(lt.text).child(kit::back(&lt)).child(self.bar(&lt)).child(tools);
        let errors = self.errors();
        let console = look::chip(
            &t,
            [text("Console")].into_iter().chain((errors > 0).then(|| text(errors.to_string()).color(t.bad))),
        )
        .tap(|s: &mut Self, cx| cx.present(Console { lines: s.console.clone(), shown: s.shown.clone() }, How::Sheet));
        let fix = look::chip(&t, [text("Fix errors")]).when(errors == 0, |n| n.opacity(0.5)).tap(|s: &mut Self, cx| {
            let cwd = s.cwd(cx);
            fix_errors(cx, &s.console, &s.shown, cwd);
        });
        let phone = look::chip(&t, [icon("phone", 17.)].into_iter().chain((cx.room.w >= 360. * cx.grow().max(1.)).then(|| text("Phone")))).does(|cx| cx.open(crate::app::Route::Sim));
        let chips = row().gap(8.).mb(10.).child(console).child(fix).child(div().flex1()).child(phone);
        let pill = look::pill(&t, "Tell Vouy what to change", |cx| {
            let mut words = String::new();
            let mut cwd = String::new();
            cx.under::<Self>(|s, cx| {
                words = format!("On {}: ", short_url(&s.shown));
                cwd = s.cwd(cx);
            });
            look::start(cx, &cwd, &words, vec![]);
        });
        let foot = div()
            .abs()
            .left(0.)
            .right(0.)
            .bottom(0.)
            .h(260.)
            .key("foot")
            .child(under(&t))
            .child(kit::wave(cx, "blue"))
            .child(div().abs().left(EDGE + kit::read_side(cx)).right(EDGE + kit::read_side(cx)).bottom(kit::low(cx)).child(chips).child(pill).child(kit::tab_row(&t, Tab::More)));
        let computer = cx.servers().iter().find(|s| s.id == here).map_or("your computer".to_string(), |s| s.name.clone());
        let broke = self.broke.as_ref().map(|(url, code)| {
            let words = why(url, *code, &computer);
            col()
                .inset(0.)
                .key("broke")
                .bg(lt.bg)
                .pt(top_h + 40.)
                .px(24. + kit::read_side(cx))
                .child(text(words).font(16., 23.).color(lt.muted))
                .child(row().mt(16.).child(kit::cap(&lt, "Try again", false).say("Try again").tap(|s: &mut Self, _| {
                    if let Some((url, _)) = s.broke.take()
                        && web_address(&url)
                    {
                        s.url = Some(url);
                    }
                    s.rev += 1;
                })))
        });
        div().bg(lt.bg).child(page).kids(broke).child(top).child(foot)
    }
}

fn under(t: &Theme) -> Node {
    let stops = if t.dark { [rgba(6, 7, 14, 0.8), rgba(9, 10, 20, 0.)] } else { [white(0.84), white(0.)] };
    div().abs().left(0.).right(0.).bottom(0.).h(198.).gradient(0., &[(0., t.bg), (0.313, t.bg), (0.606, stops[0]), (1., stops[1])])
}

pub fn why(url: &str, code: i32, server: &str) -> String {
    let place = short_url(url);
    let host = place.split('/').next().unwrap_or_default();
    match code {
        -1009 => "This phone is offline. The page opens again once you have a connection.".into(),
        -1206..=-1200 => format!("The connection to {host} is not safe, so Vouy did not open it."),
        -1003 if !is_local(url) => format!("There is no site at {host}. Check the address."),
        _ if is_local(url) => format!("{host} is not answering. Start your app on {server}, then try again."),
        _ => format!("{host} did not open. Check the address, or try again in a moment."),
    }
}

fn fix_errors(cx: &mut Cx, lines: &[Said2], shown: &str, cwd: String) {
    let errs: Vec<&str> = lines.iter().filter(|c| c.level == "error").map(|c| c.text.as_str()).collect();
    if errs.is_empty() {
        return cx.toast("No errors on this page");
    }
    let words = format!("Fix these errors on {}:\n{}\n", short_url(shown), errs.iter().map(|e| format!("- {e}")).collect::<Vec<_>>().join("\n"));
    look::start(cx, &cwd, &words, vec![]);
}

struct Console {
    lines: Vec<Said2>,
    shown: String,
}

impl Screen for Console {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let rows: Vec<Node> = if self.lines.is_empty() {
            vec![text("Nothing in the console yet.").font(15., 21.).color(t.muted).px(18.).py(8.)]
        } else {
            self.lines
                .iter()
                .map(|l| {
                    let c = match l.level.as_str() {
                        "error" => t.bad,
                        "warn" => t.wait,
                        _ => t.text,
                    };
                    row().items_start().gap(10.).px(18.).py(6.).child(text(l.level.clone()).w(44.).shrink0().text_size(13.).color(t.muted)).child(text(l.text.clone()).mono().font(13., 19.).color(c).flex1())
                })
                .collect()
        };
        let fix = kit::bt(&t, "Fix errors", kit::Look::Main).tap(|s: &mut Self, cx| {
            let (lines, shown) = (s.lines.clone(), s.shown.clone());
            cx.back();
            let mut cwd = String::new();
            cx.under::<Browser>(|b, cx| cwd = b.cwd(cx));
            fix_errors(cx, &lines, &shown, cwd);
        });
        let clear = kit::bt(&t, "Clear", kit::Look::Fill).grow(0.).basis(140.).does(|cx| {
            cx.under::<Browser>(|b, _| b.console.clear());
            cx.back();
        });
        kit::sheet(cx, "Console", None, [scroll().max_h(420.).child(col().kids(rows)), row().gap(8.).pad(14., 18., 0., 18.).child(clear).child(fix)])
    }
}

struct Menu {
    back: bool,
    forward: bool,
    shown: String,
}

impl Screen for Menu {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let step = |icon: &str, words: &str, step: WebStep, on: bool| {
            kit::menu_row(&t, icon, words, false).when(!on, |n| n.opacity(0.4)).does(move |cx| {
                cx.back();
                if on {
                    cx.under::<Browser>(|_, cx| cx.web(step));
                }
            })
        };
        let mut rows = vec![
            step("chevron-left", "Back", WebStep::Back, self.back),
            step("chevron-right", "Forward", WebStep::Forward, self.forward),
            step("retry", "Reload", WebStep::Reload, true),
            step("camera", "Screenshot to a task", WebStep::Snapshot, true),
        ];
        let shown = self.shown.clone();
        rows.push(kit::menu_row(&t, "browser-window", "Open in Safari", false).does(move |cx| {
            cx.back();
            if !shown.is_empty() {
                cx.cmd(Cmd::Visit { url: shown.clone() });
            }
        }));
        let sites = cx.get::<Sites>("sites.list", json!({}));
        for s in sites.data.map(|d| d.sites.clone()).unwrap_or_default() {
            let words = match &s.title {
                Some(title) => format!("{title}, {}", s.url),
                None => format!("{}, {}", s.project, s.url),
            };
            let url = format!("http://{}/", s.url);
            rows.push(kit::menu_row(&t, "globe", &words, false).does(move |cx| {
                cx.back();
                let url = url.clone();
                cx.under::<Browser>(move |b, cx| b.go(cx, &url));
            }));
        }
        kit::sheet(cx, "", None, rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_opens_its_own_site() {
        assert!(inside("/work/site", "/work/site") && inside("/work/site/", "/work/site/web"));
        assert!(!inside("/work/site", "/work/site-old") && !inside("/work/site", "/work/aurora"));
        let b = Browser::new(Some("/work/site".into()));
        assert_eq!((b.url, b.folder.as_deref()), (None, Some("/work/site")));
    }

    #[test]
    fn addresses_fill_in() {
        assert_eq!(full_url("localhost:3000"), "http://localhost:3000");
        assert_eq!(full_url("3000"), "http://localhost:3000/");
        assert_eq!(full_url("example.com"), "https://example.com");
        assert!(web_address("https://example.com") && web_address("HTTP://localhost:3000/"));
        assert!(!web_address(&full_url("file:///etc/passwd")) && !web_address("javascript:alert(1)") && !web_address(" FILE:///x"));
        assert_eq!(short_url("http://localhost:3000/"), "localhost:3000");
        assert!(is_local("http://localhost:3000/"));
        assert!(is_local("http://[::1]:8080/a"));
        assert!(!is_local("https://localhost.example.com/"));
    }

    #[test]
    fn page_events_are_told_apart() {
        let s = Said { text: "http://localhost:3000/".into(), more: "error".into(), on: false, n: 1., ..Default::default() };
        assert!(matches!(heard(&s), Heard::Page { back: true, forward: false, night: false, .. }));
        assert!(matches!(heard(&Said { n: 6., ..s }), Heard::Page { back: false, forward: true, night: true, .. }));
        assert!(matches!(heard(&Said { web: Web::Page, ..Default::default() }), Heard::Page { .. }));
        let s = Said { text: "boom".into(), more: "error".into(), web: Web::Console, ..Default::default() };
        assert!(matches!(heard(&s), Heard::Console { .. }));
        let s = Said { text: "https://example.com".into(), more: "main > a".into(), web: Web::Part, ..Default::default() };
        assert!(matches!(heard(&s), Heard::Part { .. }));
        let s = Said { text: "/tmp/a.png".into(), web: Web::Snapshot, ..Default::default() };
        assert!(matches!(heard(&s), Heard::Snapshot { .. }));
        let s = Said { n: -1004., web: Web::Broke, ..Default::default() };
        assert!(matches!(heard(&s), Heard::Broke { code: -1004, .. }));
    }

    #[test]
    fn a_page_that_does_not_open_says_why() {
        assert_eq!(why("http://localhost:3000/a", -1004, "Office Mac mini"), "localhost:3000 is not answering. Start your app on Office Mac mini, then try again.");
        assert_eq!(why("http://localhost:3000/", -1003, "Office Mac mini"), "localhost:3000 is not answering. Start your app on Office Mac mini, then try again.");
        assert_eq!(why("https://exmaple.test/a", -1003, ""), "There is no site at exmaple.test. Check the address.");
        assert!(why("https://example.com/", -1202, "").contains("not safe"));
        assert!(why("https://example.com/", -1009, "").contains("offline"));
        assert!(why("https://example.com/", 0, "").starts_with("example.com did not open."));
    }
}
