//! Live building: while an agent works, the built-in browser follows the files
//! it writes. Styles swap in place, a page is patched where it changed, and a
//! Vouy cursor goes to the spot. All of it happens in the browser. Project
//! files are only read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use gpui::Context;
use serde_json::json;

use crate::app::{RightTab, VouyApp};
use crate::i18n::tr;

const PAGE: &str = include_str!("preview_live.js");
const LOOK_EVERY: Duration = Duration::from_millis(400);
/// A new page stays out of sight this long at most, until its parts can come in.
const HOLD: Duration = Duration::from_millis(1500);
const MAX_FILES: usize = 800;
const MAX_BYTES: u64 = 3_000_000;
const SKIP: [&str; 9] = ["node_modules", "target", "dist", "build", "out", "vendor", "venv", "__pycache__", "coverage"];

/// What a page on screen comes from.
#[derive(Clone, PartialEq, Debug)]
pub enum Source {
    File(PathBuf),
    Server,
}

#[derive(Default)]
pub struct Live {
    /// The page being followed, and the browser it is in.
    page: Option<(i64, String)>,
    /// Another page is on its way, so the script has to go in again.
    fresh: bool,
    ticking: bool,
    looking: bool,
    /// Bring in the parts of the page one by one once it is open.
    play: Option<Instant>,
    seen: HashMap<PathBuf, SystemTime>,
    styles: HashMap<PathBuf, String>,
    root: Option<PathBuf>,
}

impl Live {
    pub fn holds_page(&self) -> bool {
        self.play.is_some_and(|at| at.elapsed() < HOLD)
    }
}

/// The file behind a `file://` address.
pub fn file_of(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?.split(['?', '#']).next()?;
    let mut out = Vec::with_capacity(rest.len());
    let mut bytes = rest.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    let path = String::from_utf8(out).ok()?;
    // `/C:/site` is `C:/site`.
    let drive = path.as_bytes().get(2) == Some(&b':');
    Some(PathBuf::from(if drive { &path[1..] } else { &path }))
}

pub(crate) fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Only a page of this project, or one this computer serves, is followed.
pub fn source_of(url: &str, project: &Path) -> Option<Source> {
    if url.starts_with("file://") {
        let file = file_of(url)?;
        let html = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"));
        return (html && !project.as_os_str().is_empty() && real(&file).starts_with(real(project))).then_some(Source::File(file));
    }
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"))?;
    let place = rest.split(['/', '?', '#']).next()?;
    if place.contains('@') {
        return None;
    }
    let host = if place.starts_with('[') { place.split(']').next()?.trim_start_matches('[') } else { place.split(':').next()? };
    matches!(host, "localhost" | "127.0.0.1" | "::1").then_some(Source::Server)
}

/// An agent may be in the middle of writing. A page counts once it is closed.
fn whole(html: &str) -> bool {
    let low = html.to_lowercase();
    let even = |open: &str, close: &str| low.matches(open).count() <= low.matches(close).count();
    let closed = !(low.contains("<html") || low.contains("<!doctype")) || low.trim_end().ends_with("</html>");
    !low.trim().is_empty() && closed && even("<script", "</script") && even("<style", "</style")
}

/// A call into the page. JSON is also JavaScript, so no text can end the string.
fn call(name: &str, args: &[serde_json::Value]) -> String {
    let args: Vec<String> = args.iter().map(|a| a.to_string().replace('<', "\\u003c").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")).collect();
    format!("window.__vouyLive&&window.__vouyLive.{name}({})", args.join(","))
}

/// The first element a rule's head points at. `.card:hover` points at the card.
fn first_target(head: &str) -> Option<String> {
    let one = head.rsplit("*/").next()?.split(',').next()?.split(':').next()?.trim();
    (!one.is_empty() && one.len() < 80 && !one.starts_with(['@', '/'])).then(|| one.to_string())
}

/// The selector of the first rule that is different.
fn changed_rule(old: &str, new: &str) -> Option<String> {
    let mut at = old.bytes().zip(new.bytes()).position(|(a, b)| a != b).unwrap_or(old.len().min(new.len()));
    while !new.is_char_boundary(at) {
        at -= 1;
    }
    let mut depth = 0i32;
    for (i, c) in new[..at].char_indices().rev() {
        match c {
            '}' => depth += 1,
            '{' if depth > 0 => depth -= 1,
            '{' => return first_target(new[..i].rsplit(['}', '{', ';']).next()?),
            _ => {}
        }
    }
    first_target(new[at..].split('{').next()?)
}

fn kind(p: &Path) -> &'static str {
    match p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default().as_str() {
        "html" | "htm" => "html",
        "css" => "css",
        "js" | "mjs" => "js",
        "ts" | "tsx" | "jsx" | "vue" | "svelte" | "astro" | "scss" | "sass" | "less" | "mdx" => "source",
        "jpg" | "jpeg" | "png" | "webp" | "avif" | "gif" => "image",
        _ => "",
    }
}

/// When each file that can change a page was last written. Bounded.
pub(crate) fn look(root: &Path) -> HashMap<PathBuf, SystemTime> {
    let mut found = HashMap::new();
    let mut todo = std::collections::VecDeque::from([(root.to_path_buf(), 0)]);
    let mut steps = 0;
    while let Some((dir, depth)) = todo.pop_front() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            steps += 1;
            if steps > 5_000 || found.len() >= MAX_FILES {
                return found;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(ft) = e.file_type() else { continue };
            if name.starts_with('.') || ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                if depth < 5 && !SKIP.contains(&name.as_str()) {
                    todo.push_back((e.path(), depth + 1));
                }
            } else if !kind(&e.path()).is_empty()
                && let Some(at) = e.metadata().ok().filter(|m| m.len() <= MAX_BYTES || kind(&e.path()) == "image").and_then(|m| m.modified().ok())
            {
                found.insert(e.path(), at);
            }
        }
    }
    found
}

/// Vouy's own face as a small picture the page can hold.
fn face() -> &'static str {
    static FACE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FACE.get_or_init(|| {
        use base64::Engine as _;
        crate::sprite::still_png("vouy-idle-small", 88).map(|png| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))).unwrap_or_default()
    })
}

impl VouyApp {
    pub(crate) fn live_url(&self) -> String {
        if self.preview_state.url.is_empty() { self.preview_loaded.clone() } else { self.preview_state.url.clone() }
    }

    fn live_wanted(&self) -> bool {
        let working = self.live.play.is_some() || self.session().is_some_and(|s| s.running);
        working && self.right_panel && self.right_tab == RightTab::Browser && crate::preview::supported()
    }

    /// Starts following when an agent works on a page that is on screen. Cheap
    /// enough to ask on every draw.
    pub(crate) fn live_tick(&mut self, cx: &mut Context<Self>) {
        if self.live.ticking || !self.live_wanted() || source_of(&self.live_url(), Path::new(&self.active_cwd())).is_none() {
            return;
        }
        self.live.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(quick) = this.update(cx, |app, _| app.live.play.is_some()) else { break };
                cx.background_executor().timer(if quick { Duration::from_millis(50) } else { LOOK_EVERY }).await;
                if !this.update(cx, |app, cx| app.live_step(cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// One look. False when there is nothing left to follow.
    fn live_step(&mut self, cx: &mut Context<Self>) -> bool {
        // Nothing opened the page: stop waiting to bring it in.
        if self.live.play.is_some_and(|at| at.elapsed() > Duration::from_secs(8)) {
            self.live.play = None;
        }
        let project = PathBuf::from(self.active_cwd());
        let Some(id) = self.preview_id.filter(|_| self.live_wanted()) else {
            if self.live_wanted() { return true; }
            self.live_end();
            return false;
        };
        let st = crate::preview::state(id);
        let url = if st.url.is_empty() { self.preview_loaded.clone() } else { st.url.clone() };
        let Some(source) = source_of(&url, &project) else {
            self.live_end();
            return false;
        };
        if st.loading || (self.live.play.is_some() && file_of(&url).map(|f| real(&f)) != file_of(&self.preview_loaded).map(|f| real(&f))) {
            self.live.fresh = true;
            return true;
        }
        let page = (id, url);
        if self.live.fresh || self.live.page.as_ref() != Some(&page) {
            self.live_begin(id, &source);
            self.live.page = Some(page);
            self.live.fresh = false;
            cx.notify();
        }
        let root = match &source {
            Source::File(f) => f.parent().map(Path::to_path_buf).unwrap_or(project),
            Source::Server => project,
        };
        if !self.live.looking && !root.as_os_str().is_empty() && dirs::home_dir().as_deref() != Some(&root) {
            self.live.looking = true;
            cx.spawn(async move |this, cx| {
                let at = root.clone();
                let now = cx.background_executor().spawn(async move { look(&at) }).await;
                let _ = this.update(cx, |app, _| app.live_compare(root, now));
            })
            .detach();
        }
        true
    }

    fn live_end(&mut self) {
        if let Some((id, _)) = self.live.page.take()
            && self.preview_id == Some(id)
        {
            crate::preview::run_js(id, &call("stop", &[]));
        }
        self.live = Live::default();
    }

    fn live_begin(&mut self, id: i64, source: &Source) {
        let text = match source {
            Source::File(f) => std::fs::read_to_string(f).ok().filter(|t| t.len() as u64 <= MAX_BYTES),
            Source::Server => None,
        };
        let say = json!({"added": tr("Added"), "changed": tr("Changed"), "styled": tr("Styled"), "face": face(), "scale": 1. / self.page_zoom()});
        let mut script = format!("{PAGE}\n{}", call("start", &[say, json!(text)]));
        if self.live.play.take().is_some() {
            script.push_str(&format!(";{}", call("play", &[])));
        }
        crate::preview::run_js(id, &script);
    }

    fn live_compare(&mut self, root: PathBuf, now: HashMap<PathBuf, SystemTime>) {
        self.live.looking = false;
        let known = self.live.root.as_ref() == Some(&root);
        let before = std::mem::replace(&mut self.live.seen, now);
        self.live.root = Some(root);
        if !known {
            // What is there already is not news. Styles are kept to tell rules apart.
            let styles: Vec<PathBuf> = self.live.seen.keys().filter(|p| kind(p) == "css").take(20).cloned().collect();
            for p in styles {
                if let Ok(text) = std::fs::read_to_string(&p) {
                    self.live.styles.insert(p, text);
                }
            }
            return;
        }
        let news = self.live.seen.iter().filter(|(p, at)| before.get(*p) != Some(*at)).map(|(p, _)| p.clone()).collect();
        self.live_changed(news);
    }

    /// Files were written: shows them in the page, if the page uses them.
    fn live_changed(&mut self, mut paths: Vec<PathBuf>) {
        let Some((id, url)) = self.live.page.clone() else { return };
        let Some(source) = source_of(&url, Path::new(&self.active_cwd())) else { return };
        // Styles first, so a new part never shows without them. A new script
        // loads the page again, which brings the rest along.
        paths.sort_by_key(|p| match kind(p) { "css" => 0, "js" => 1, _ => 2 });
        let mut scripts = vec![];
        for path in &paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            scripts.push(match (kind(path), &source) {
                ("css", _) => {
                    let Ok(text) = std::fs::read_to_string(path) else { continue };
                    if text.matches('{').count() != text.matches('}').count() {
                        self.live.seen.remove(path);
                        continue;
                    }
                    let rule = self.live.styles.get(path).and_then(|old| changed_rule(old, &text));
                    self.live.styles.insert(path.clone(), text);
                    call("css", &[json!(name), json!(rule)])
                }
                ("html", Source::File(f)) if real(f) == real(path) => {
                    let Ok(text) = std::fs::read_to_string(path) else { continue };
                    if !whole(&text) {
                        // The last good view stays. The next look reads it again.
                        self.live.seen.remove(path);
                        continue;
                    }
                    call("html", &[json!(text)])
                }
                ("js", _) => {
                    let now = match &source { Source::File(f) => std::fs::read_to_string(f).ok().filter(|t| whole(t)), Source::Server => None };
                    call("script", &[json!(name), json!(now)])
                }
                ("image", _) => call("image", &[json!(name)]),
                ("html" | "source", Source::Server) => call("refetch", &[]),
                _ => continue,
            });
        }
        scripts.dedup();
        if !scripts.is_empty() {
            crate::preview::run_js(id, &scripts.join(";"));
        }
    }

    /// A tool finished: what it wrote does not have to wait for the next look.
    pub(crate) fn live_wrote(&mut self, paths: Vec<String>) {
        let Some(root) = self.live.root.clone() else { return };
        let cwd = PathBuf::from(self.active_cwd());
        let mut news = vec![];
        for p in paths {
            let p = cwd.join(p);
            let Ok(at) = std::fs::metadata(&p).and_then(|m| m.modified()) else { continue };
            if p.starts_with(&root) && !kind(&p).is_empty() && self.live.seen.insert(p.clone(), at) != Some(at) {
                news.push(p);
            }
        }
        self.live_changed(news);
    }

    /// Opens a page Vouy just designed and brings its parts in one by one.
    pub(crate) fn show_designed(&mut self, page: &Path, cx: &mut Context<Self>) {
        if !crate::preview::supported() {
            return;
        }
        let shown = self.right_panel && self.right_tab == RightTab::Browser && file_of(&self.live_url()).is_some_and(|f| real(&f) == real(page));
        if !shown {
            self.live = Live { play: Some(Instant::now()), fresh: true, ticking: self.live.ticking, ..Default::default() };
            self.open_preview(Some(crate::app::local_file_uri(page)), cx);
        }
        self.live_tick(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_pages_go_live() {
        let root = std::env::temp_dir().join(format!("vouy-live-{}", std::process::id()));
        std::fs::create_dir_all(root.join("my site")).unwrap();
        let page = root.join("my site/index.html");
        std::fs::write(&page, "<html></html>").unwrap();
        let uri = crate::app::local_file_uri(&page);
        assert_eq!(source_of(&uri, &root), Some(Source::File(page.clone())));
        assert_eq!(source_of(&format!("{uri}?a=1#top"), &root), Some(Source::File(page)));
        assert_eq!(source_of(&uri, &root.join("other")), None);
        assert_eq!(source_of(&uri, Path::new("")), None);
        for ok in ["http://localhost:3000/", "http://127.0.0.1:8080/a", "https://localhost", "http://[::1]:5173/"] {
            assert_eq!(source_of(ok, &root), Some(Source::Server), "{ok}");
        }
        for no in ["https://example.com", "http://localhost.evil.com/", "http://localhost:80@evil.com/", "https://evil.com/localhost", "data:text/html,hi", "about:blank", "file:///etc/passwd"] {
            assert_eq!(source_of(no, &root), None, "{no}");
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn html_is_sent_safely() {
        let nasty = "</script><script>alert(1)</script>\"\\');\u{2028}`${x}`\n";
        let script = call("html", &[json!(nasty)]);
        assert!(!script.contains('<') && !script.contains('\n') && !script.contains('\u{2028}'));
        let inside = script.strip_prefix("window.__vouyLive&&window.__vouyLive.html(").unwrap().strip_suffix(')').unwrap();
        assert_eq!(serde_json::from_str::<String>(inside).unwrap(), nasty);
    }

    #[test]
    fn a_half_written_page_waits() {
        assert!(whole("<!doctype html><html><body><script>1</script></body></html>\n"));
        assert!(whole("<p>a fragment</p>"));
        for no in ["", "  ", "<!doctype html><html><body><h1>Hi", "<html><script>let a = </html>", "<html><style>a{</html>"] {
            assert!(!whole(no), "{no}");
        }
    }

    #[test]
    fn the_changed_rule_is_found() {
        let old = "/* a */ .hero h1 { color: red } .card, .tile { padding: 4px }";
        assert_eq!(changed_rule(old, &old.replace("red", "blue")).as_deref(), Some(".hero h1"));
        assert_eq!(changed_rule(old, &old.replace("4px", "8px")).as_deref(), Some(".card"));
        assert_eq!(changed_rule(old, &format!("{old} .new:hover {{ top: 0 }}")).as_deref(), Some(".new"));
        assert_eq!(changed_rule("a{}", "@media (x) { b { top: 1px } }").as_deref(), None);
    }
}
