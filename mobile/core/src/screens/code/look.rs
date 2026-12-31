use std::sync::Arc;

use crate::app::{Attached, Cx, How, Route, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Color, Inside, Kind, Mood, Node, Role, black, center, col, div, hex, icon, input, row, svg, text, web};

pub const REMOTE: &str = "vouy/remote";

pub fn well(t: &Theme) -> Color {
    if t.dark { black(0.34) } else { black(0.05) }
}

pub fn pill(t: &Theme, hint: &str, f: impl Fn(&mut Cx) + Send + Sync + 'static) -> Node {
    let plus = center().wh(44., 46.).say("Add").child(icon("plus", 25.)).go(Route::Attach("new".into()));
    let f = Arc::new(f);
    let g = f.clone();
    let words = text(hint).font(17., 24.).color(t.soft).text_center().one_line().flex1().does(move |cx| f(cx));
    let mic = center().wh(44., 46.).say("Dictate").color(t.text).child(icon("mic", 23.)).does(move |cx| crate::screens::write::dictate_into(cx, |cx| g(cx)));
    kit::tinted(row().h(48.).px(4.), t, kit::pill_tint(t), 10., 24.).child(plus).child(words).child(mic)
}

pub fn dock(cx: &Cx, tab: Tab, inside: Node) -> Node {
    let t = &cx.t;
    kit::foot(cx, "blue", div().child(inside).child(kit::tab_row(t, tab)))
}

pub fn chip(t: &Theme, kids: impl IntoIterator<Item = Node>) -> Node {
    kit::tinted(row().h(38.).px(15.).gap(8.).shrink0().text_size(15.).weight(500).track(0.).color(t.text), t, kit::pill_tint(t), 10., 19.).role(Role::Button).kids(kids)
}

pub fn bar(t: &Theme) -> Node {
    kit::tinted(row().h(48.).px(4.).gap(6.), t, kit::pill_tint(t), 10., 24.)
}

pub fn start(cx: &mut Cx, cwd: &str, words: &str, files: Vec<Attached>) {
    let server = cx.here();
    let d = cx.draft("new");
    d.server = Some(server);
    if !cwd.is_empty() {
        d.cwd = Some(cwd.into());
    }
    if !words.is_empty() {
        d.text = words.into();
    }
    for f in files {
        if !d.files.iter().any(|g| g.path == f.path) {
            d.files.push(f);
        }
    }
    cx.open(Route::Write);
}

pub fn remote(name: &str, path: &str, size: u64) -> Attached {
    Attached { name: name.into(), mime: REMOTE.into(), path: path.into(), size }
}

pub fn button(t: &Theme, words: impl Into<String>, main: bool) -> Node {
    let (bg, ink) = if main { (t.text, t.bg) } else { (t.fill2, t.text) };
    center().flex1().h(44.).px(4.).bg(bg).round(14.).role(Role::Button).child(text(words.into()).text_size(16.).weight(500).color(ink).one_line())
}

pub fn capsule(t: &Theme, words: impl Into<String>) -> Node {
    kit::glass(center().h(36.).px(15.).shrink0().role(Role::Button), t, 18.).child(text(words.into()).text_size(15.).weight(500).track(0.).color(t.text).nowrap())
}

pub fn eyes(t: &Theme, mood: Mood) -> Node {
    kit::face(t, mood, 28.)
}

pub fn head(t: &Theme, words: impl Into<String>, top: f32) -> Node {
    row().mt(top).px(24.).h(28.).items_end().text_size(16.).color(t.muted).child(text(words.into()).one_line())
}

pub fn intro(t: &Theme, words: impl Into<String>, top: f32, bottom: f32) -> Node {
    div().pad(top, 24., bottom, 24.).child(text(words.into()).font(16., 23.).color(t.muted))
}

const FOLDER: &str = r##"<svg viewBox="0 0 30 30" fill="none"><path d="M3 9a3 3 0 0 1 3-3h4.5l3 3H24a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3z" fill="#3a9bea"/><rect x="3" y="12" width="24" height="12.5" rx="3.4" fill="#62c8ff"/></svg>"##;

pub fn project_icon(off: bool) -> Node {
    svg(FOLDER, 30., 30.).when(off, |n| n.opacity(0.45))
}

pub fn file_icon(name: &str, dir: bool) -> Node {
    if dir {
        return icon("folder-active", 24.).color(hex(0x5cc3f7));
    }
    let kind = kind_of(name);
    let full = format!("files/{kind}");
    let full = if crate::ui::shape::has(&full) { full } else { "files/document".into() };
    center().size(24.).shrink0().child(icon(&full, 23.))
}

pub fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

pub fn kind_of(name: &str) -> &'static str {
    let low = name.to_lowercase();
    if low.starts_with("readme") {
        return "markdown";
    }
    if low == "dockerfile" {
        return "docker";
    }
    if low == "makefile" {
        return "makefile";
    }
    match ext(name).as_str() {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" | "jsx" => "react-ts",
        "js" | "mjs" | "cjs" => "javascript",
        "py" => "python",
        "go" => "go",
        "swift" => "swift",
        "kt" | "kts" => "kotlin",
        "java" => "java",
        "rb" => "ruby",
        "php" => "php",
        "c" => "c",
        "h" => "h",
        "cpp" | "cc" | "cxx" => "cpp",
        "hpp" => "hpp",
        "cs" => "csharp",
        "css" => "css",
        "scss" | "sass" => "sass",
        "html" | "htm" => "html",
        "json" => "json",
        "md" | "mdx" => "markdown",
        "toml" => "toml",
        "yml" | "yaml" => "yaml",
        "xml" => "xml",
        "sh" | "bash" | "zsh" => "console",
        "sql" => "database",
        "svg" => "svg",
        "vue" => "vue",
        "svelte" => "svelte",
        "lua" => "lua",
        "zig" => "zig",
        "dart" => "dart",
        "lock" => "lock",
        "log" => "log",
        "pdf" => "pdf",
        "zip" | "gz" | "tar" => "zip",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "bmp" | "ico" => "image",
        "mp4" | "mov" | "webm" => "video",
        "mp3" | "wav" | "m4a" => "audio",
        "csv" | "tsv" => "table",
        _ => "document",
    }
}

pub fn picture(name: &str) -> bool {
    matches!(ext(name).as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "bmp" | "ico" | "svg" | "pdf")
}

pub fn size_words(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{} KB", (bytes as f64 / 1024.).round() as u64),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.),
    }
}

pub fn many(n: u64, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

pub fn word(n: usize) -> String {
    const W: [&str; 11] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    W.get(n).map_or_else(|| n.to_string(), |w| (*w).to_string())
}

pub fn base(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

pub fn join(a: &str, b: &str) -> String {
    match (a.trim_end_matches('/'), b.trim_matches('/')) {
        (a, "") => a.to_string(),
        ("", b) => b.to_string(),
        (a, b) => format!("{a}/{b}"),
    }
}

pub fn web_page(url: &str, html: Option<String>, proxy: Option<(String, String, Option<String>)>, top: f32, bottom: f32, dark: bool) -> Node {
    let mut n = web(url);
    if let Inside::Leaf(Kind::Web { html: h, proxy: p, pass, pad_top, pad_bottom, dark: d, pin, .. }) = &mut n.inside {
        *h = html;
        if let Some((at, key, sure)) = proxy {
            *p = Some(at);
            *pass = Some(key);
            *pin = sure;
        }
        (*pad_top, *pad_bottom, *d) = (top, bottom, dark);
    }
    n
}

pub type Then = Arc<dyn Fn(&mut Cx) + Send + Sync>;

pub struct Sure {
    pub head: String,
    pub words: String,
    pub yes: String,
    pub bad: bool,
    pub then: Then,
}

impl Sure {
    pub fn ask(cx: &mut crate::app::App, head: &str, words: &str, yes: &str, bad: bool, then: impl Fn(&mut Cx) + Send + Sync + 'static) {
        cx.present(Self { head: head.into(), words: words.into(), yes: yes.into(), bad, then: Arc::new(then) }, How::Sheet);
    }
}

impl Screen for Sure {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let then = self.then.clone();
        let look = if self.bad { kit::Look::Bad } else { kit::Look::Main };
        let yes = kit::bt(&t, self.yes.clone(), look).does(move |cx| {
            cx.back();
            then(cx);
        });
        kit::sheet(
            cx,
            &self.head,
            None,
            [
                text(self.words.clone()).font(16., 23.).color(t.muted).px(18.).when(self.words.is_empty(), |n| n.h(0.)),
                foot_buttons(&t, cx.room.w, "Cancel", yes),
            ],
        )
    }
}

pub fn foot_buttons(t: &Theme, wide: f32, cancel: &str, yes: Node) -> Node {
    let no = kit::bt(t, cancel, kit::Look::Fill).grow(0.).basis(if wide < 360. { 100. } else { 140. }).does(|cx| cx.back());
    row().gap(8.).pad(14., 18., 0., 18.).child(no).child(yes)
}

pub type Named = Arc<dyn Fn(&mut Cx, String) + Send + Sync>;

pub struct Name {
    pub head: String,
    pub hint: String,
    pub text: String,
    pub yes: String,
    pub then: Named,
}

impl Name {
    pub fn ask(cx: &mut Cx, head: &str, hint: &str, text: &str, yes: &str, then: impl Fn(&mut Cx, String) + Send + Sync + 'static) {
        cx.present(Self { head: head.into(), hint: hint.into(), text: text.into(), yes: yes.into(), then: Arc::new(then) }, How::Sheet);
    }

    fn done(&mut self, cx: &mut Cx) {
        let words = self.text.trim().to_string();
        if words.is_empty() {
            return;
        }
        let then = self.then.clone();
        cx.back();
        then(cx, words);
    }
}

impl Screen for Name {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let field = input(self.text.clone(), self.hint.clone())
            .font(17., 24.)
            .hint_color(t.muted)
            .spec(|s| s.tint = Some(t.info))
            .focus_now(true)
            .key("name")
            .typed(|s: &mut Self, _, words| s.text = words.into())
            .submit(|s: &mut Self, cx| s.done(cx));
        let ready = !self.text.trim().is_empty();
        let yes = kit::bt(&t, self.yes.clone(), kit::Look::Main).when(!ready, |n| n.opacity(0.45)).tap(|s: &mut Self, cx| s.done(cx));
        kit::sheet(cx, &self.head, None, [col().mx(18.).px(16.).py(13.).bg(well(&t)).round(14.).child(field), foot_buttons(&t, cx.room.w, "Cancel", yes)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size_words(612), "612 bytes");
        assert_eq!(size_words(90_112), "88 KB");
        assert_eq!(size_words(3070), "3 KB");
        assert_eq!(size_words(5_400_000), "5.1 MB");
    }

    #[test]
    fn kinds_follow_names() {
        assert_eq!(kind_of("card.rs"), "rust");
        assert_eq!(kind_of("README.md"), "markdown");
        assert_eq!(kind_of("empty.png"), "image");
        assert_eq!(kind_of("Makefile"), "makefile");
        assert!(picture("a.PDF"));
    }

    #[test]
    fn paths_join() {
        assert_eq!(join("/work/aurora", "src/ui"), "/work/aurora/src/ui");
        assert_eq!(join("/work/aurora/", ""), "/work/aurora");
        assert_eq!(base("/work/aurora/"), "aurora");
    }

    #[test]
    fn a_page_gets_the_proxy_key_and_pin_it_is_given() {
        let n = web_page("http://localhost:3000/", None, Some(("10.0.0.2:7332".into(), "k".into(), Some("abc".into()))), 0., 0., true);
        let Inside::Leaf(Kind::Web { proxy, pass, pin, .. }) = &n.inside else { panic!() };
        assert_eq!((proxy.as_deref(), pass.as_deref(), pin.as_deref()), (Some("10.0.0.2:7332"), Some("k"), Some("abc")));
        let n = web_page("https://a.example/", None, None, 0., 0., true);
        let Inside::Leaf(Kind::Web { proxy, pass, pin, .. }) = &n.inside else { panic!() };
        assert_eq!((proxy, pass, pin), (&None, &None, &None));
    }
}
