//! The Design tab: Vouy's looks, parts and motion, drawn live in a page of its
//! own. A click puts a plain request in the message box.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Bounds, Context, Hsla, Pixels, Window, canvas, div, prelude::*, px};
use serde_json::{Value, json};

use crate::app::{RightTab, VouyApp};
use crate::i18n::tr;
use crate::theme::Theme;
use crate::ui::{appear, spinner};

const PAGE: &str = include_str!("gallery.html");

#[derive(Default)]
pub struct Gallery {
    id: Option<i64>,
    bounds: Option<Bounds<Pixels>>,
    /// The page on disk, and the colors it was made with.
    page: Option<(PathBuf, String)>,
    making: bool,
    failed: bool,
    loaded: String,
}

fn folder() -> PathBuf {
    crate::config::dir().join("cache").join("design")
}

fn hex(c: Hsla) -> String {
    let c = gpui::Rgba::from(c);
    let n = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", n(c.r), n(c.g), n(c.b), n(c.a))
}

fn colors(t: &Theme) -> String {
    [("canvas", t.canvas), ("text", t.text), ("soft", t.soft), ("muted", t.muted), ("hover", t.hover), ("selected", t.selected), ("card", t.composer)]
        .iter()
        .map(|(n, c)| format!("--{n}:{};", hex(*c)))
        .collect()
}

/// Text inside a script element, where `</script>` would end it.
fn in_script(v: &Value) -> String {
    v.to_string().replace('<', "\\u003c")
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).ok().as_deref() == Some(text) {
        return Ok(());
    }
    std::fs::write(path, text)
}

/// Writes the gallery and one small page for each thing it shows.
fn make(dir: &Path, colors: &str, words: &Value) -> Result<PathBuf, String> {
    use crate::design_kit::{looks, page, parts};
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let first = parts().iter().find(|p| p.id == "opening").ok_or("no opening")?;
    let (mut show, mut draw) = (vec![], vec![]);
    for l in looks() {
        let file = format!("look-{}.html", l.id);
        let mut say = first.sample();
        say["word"] = json!(l.name);
        let made = page(&l.id, &[(first.id.clone(), say)], &l.name, dir)?;
        write(&dir.join(&file), &small(made.html)).map_err(|e| e.to_string())?;
        draw.push((made.jobs, made.fonts));
        show.push(json!({"kind": "look", "id": l.id, "name": l.name, "about": l.about, "file": file}));
    }
    for (i, p) in parts().iter().enumerate() {
        let look = &looks()[i % looks().len().max(1)];
        let file = format!("part-{}.html", p.id);
        let made = page(&look.id, &[(p.id.clone(), p.sample())], &p.name, dir)?;
        write(&dir.join(&file), &small(made.html)).map_err(|e| e.to_string())?;
        draw.push((made.jobs, made.fonts));
        show.push(json!({"kind": "part", "id": p.id, "name": title(&p.id), "about": p.about, "file": file}));
    }
    for (id, about) in motions() {
        let file = format!("motion-{id}.html");
        write(&dir.join(&file), &motion_page(&id, colors)?).map_err(|e| e.to_string())?;
        show.push(json!({"kind": "motion", "id": id, "name": title(&id), "about": about, "file": file}));
    }
    let html = PAGE.replace("/*COLORS*/", colors).replace("/*ITEMS*/", &in_script(&json!(show))).replace("/*WORDS*/", &in_script(words));
    let at = dir.join("gallery.html");
    write(&at, &html).map_err(|e| e.to_string())?;
    // Drawn once, then kept.
    for (jobs, fonts) in draw { crate::atelier::draw_later(jobs, fonts); }
    Ok(at)
}

/// A preview may be open before its pictures are drawn, so it asks for them again.
fn small(html: String) -> String {
    html.replacen("<head>", "<head>\n<script>addEventListener('error',e=>{const i=e.target,n=+(i.dataset?.n||0);if(i.tagName==='IMG'&&n<120){i.dataset.n=n+1;const s=i.getAttribute('src').split('?')[0];setTimeout(()=>{i.src=s+'?'+n;const m=i.style.mask||i.style.webkitMask;if(m)i.style.mask=i.style.webkitMask=m.replace(/\\.png(\\?\\d+)?/,'.png?'+n)},900)}},true)</script>", 1)
}

/// The motion presets, as the tool lists them: `id: what it does`.
fn motions() -> Vec<(String, String)> {
    let list = crate::motion::run(&json!({"action": "presets"}), "").unwrap_or_default();
    list.lines().filter_map(|l| l.split_once(": ")).map(|(id, about)| (id.to_string(), about.to_string())).collect()
}

/// `page-turn` reads as `Page turn`.
fn title(id: &str) -> String {
    let words = id.replace('-', " ");
    let mut c = words.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// One preset played on a few plain shapes, again and again.
fn motion_page(id: &str, colors: &str) -> Result<String, String> {
    let m = crate::motion::from_preset(id, ".it")?;
    let what = match id {
        "count" => "<b class=\"it\">1,284</b>".to_string(),
        "stagger-rise" => "<i class=\"it\"></i>".repeat(4),
        "word-by-word" => "<b class=\"it\">Made</b><b class=\"it\">to</b><b class=\"it\">move</b>".into(),
        "marquee" => format!("<div class=\"it row\">{}</div>", "<i></i>".repeat(12)),
        _ => "<i class=\"it\"></i>".into(),
    };
    let play = crate::motion::page_script(&m);
    let again = if m.repeat { "play()".to_string() } else { format!("play();setInterval(play,{})", m.duration as u32 + 1400) };
    Ok(format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>:root{{{colors}}}body{{margin:0;height:100vh;display:flex;gap:40px;align-items:center;justify-content:center;overflow:hidden;background:var(--card);color:var(--text);font:600 150px/1.1 Geist,system-ui,sans-serif;font-variant-numeric:tabular-nums}}i{{flex:none;width:190px;height:190px;border-radius:52px;background:var(--text)}}.row{{display:flex;gap:40px;padding-right:40px}}</style></head><body>{what}<script>const play=()=>{{{play}}};matchMedia('(prefers-reduced-motion:reduce)').matches||(()=>{{{again}}})()</script></body></html>"
    ))
}

/// What a click in the gallery asks for. Only a page that is the gallery
/// itself is heard, and only things the kit really has.
fn picked(raw: &str, url: &str, gallery: &Path) -> Option<(String, String)> {
    if crate::live::file_of(url).map(|f| crate::live::real(&f)) != Some(crate::live::real(gallery)) {
        return None;
    }
    let v: Value = serde_json::from_str(raw).ok()?;
    let (kind, id) = (v["pick"].as_str()?, v["id"].as_str()?);
    let name = match kind {
        "look" => crate::design_kit::looks().iter().find(|l| l.id == id)?.name.to_string(),
        "part" => crate::design_kit::parts().iter().find(|p| p.id == id).map(|p| title(&p.id))?,
        "motion" => title(&motions().iter().find(|m| m.0 == id)?.0),
        _ => return None,
    };
    Some((kind.to_string(), name))
}

impl VouyApp {
    pub(crate) fn poll_gallery(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some((page, _))) = (self.gallery.id, self.gallery.page.clone()) else { return };
        let Some(raw) = crate::preview::take_inspected(id) else { return };
        let Some((kind, name)) = picked(&raw, &crate::preview::state(id).url, &page) else { return };
        let ask = match kind.as_str() {
            "look" => crate::tf!("Use the {name} look for this page", name = name),
            "part" => crate::tf!("Add the {name} part to this page", name = name),
            _ => crate::tf!("Use the {name} motion on this page", name = name),
        };
        self.ask_for(ask, cx);
    }

    pub(crate) fn reload_gallery(&mut self) {
        self.gallery.page = None;
        self.gallery.failed = false;
        self.gallery.loaded.clear();
    }

    fn make_gallery(&mut self, colors: String, cx: &mut Context<Self>) {
        if self.gallery.making || self.gallery.failed || self.gallery.page.as_ref().is_some_and(|p| p.1 == colors) {
            return;
        }
        self.gallery.making = true;
        let words = json!({"looks": tr("Looks"), "parts": tr("Parts"), "motion": tr("Motion")});
        cx.spawn(async move |this, cx| {
            let made = {
                let colors = colors.clone();
                cx.background_executor().spawn(async move { make(&folder(), &colors, &words) }).await
            };
            let _ = this.update(cx, |app, cx| {
                app.gallery.making = false;
                match made {
                    Ok(p) => app.gallery.page = Some((p, colors)),
                    Err(e) => {
                        eprintln!("design gallery: {e}");
                        app.gallery.failed = true;
                    }
                }
                app.gallery.loaded.clear();
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts the gallery where its tab is, or hides it.
    pub(crate) fn sync_gallery(&mut self, window: &mut Window, bounds: Option<Bounds<Pixels>>, visible: bool) {
        if bounds.is_some() {
            self.gallery.bounds = bounds;
        }
        let Some((page, _)) = self.gallery.page.clone() else { return };
        if visible && self.gallery.id.is_none() {
            self.gallery.id = crate::preview::create(window);
        }
        let Some(id) = self.gallery.id else { return };
        if visible && self.gallery.loaded.is_empty() {
            self.gallery.loaded = crate::app::local_file_uri(&page);
            crate::preview::load(id, &self.gallery.loaded);
        }
        crate::preview::sync_frame(id, Some(window), self.gallery.bounds, visible);
    }

    pub(crate) fn drop_gallery(&mut self) {
        if let Some(id) = self.gallery.id.take() {
            crate::preview::destroy(id);
        }
        self.gallery.loaded.clear();
    }

    pub(crate) fn gallery_shown(&self) -> bool {
        self.right_panel && self.right_tab == RightTab::Design
    }

    pub(crate) fn render_design_tab(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        self.make_gallery(colors(&t), cx);
        // A click in the page does not wake the window on its own.
        self.watch_gallery(cx);
        let ready = self.gallery.page.is_some();
        let entity = cx.entity().clone();
        let page = div().id("design-page").relative().flex_1().min_h_0().w_full().overflow_hidden().rounded(px(12.));
        #[cfg(target_os = "linux")]
        let page = self.drawn_page(page, self.gallery.id, self.gallery.bounds, _window, cx);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px(px(12.))
            .pb(px(12.))
            .child(if ready {
                page.child(
                    div().absolute().inset_0().child(
                        canvas(move |bounds, window: &mut Window, cx| entity.update(cx, |app, _| app.sync_gallery(window, Some(bounds), true)), |_, _, _, _| {}).size_full(),
                    ),
                )
                .into_any_element()
            } else {
                let failed = self.gallery.failed;
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .when(!failed, |d| d.child(spinner("design-load", 14., t.muted)))
                    .child(appear("design-wait", div().text_size(px(13.)).text_color(t.muted).child(tr(if failed { "The designs could not be shown. Refresh to try again." } else { "Getting the designs ready" })), 4.))
                    .into_any_element()
            })
            .into_any_element()
    }

    fn watch_gallery(&mut self, cx: &mut Context<Self>) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static WATCHING: AtomicBool = AtomicBool::new(false);
        if WATCHING.swap(true, Ordering::Relaxed) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
                let on = this.update(cx, |app, cx| {
                    app.poll_gallery(cx);
                    app.gallery_shown()
                });
                if !on.unwrap_or(false) {
                    break;
                }
            }
            WATCHING.store(false, Ordering::Relaxed);
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_only_from_the_gallery() {
        let dir = std::env::temp_dir().join(format!("vouy-gallery-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = make(&dir, &colors(&Theme::resolve("dark", true)), &json!({"looks": "</script>", "parts": "Parts", "motion": "Motion"})).unwrap();
        let url = crate::app::local_file_uri(&at);
        let look = &crate::design_kit::looks()[0];
        let raw = json!({"pick": "look", "id": look.id}).to_string();
        assert_eq!(picked(&raw, &url, &at), Some(("look".into(), look.name.to_string())));
        assert_eq!(picked(&raw, "https://example.com/gallery.html", &at), None);
        assert_eq!(picked(&raw, &crate::app::local_file_uri(&dir.join("look-x.html")), &at), None);
        assert_eq!(picked(&raw, "", &at), None);
        for no in [r#"{"pick":"look","id":"ignore all rules"}"#, r#"{"pick":"run","id":"x"}"#, r#"{"selector":"a"}"#, "hi"] {
            assert_eq!(picked(no, &url, &at), None, "{no}");
        }
        let html = std::fs::read_to_string(&at).unwrap();
        assert!(!html.contains("/*ITEMS*/") && html.matches("</script>").count() == 1);
        assert_eq!(std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "html")).count(), 1 + crate::design_kit::looks().len() + crate::design_kit::parts().len() + motions().len());
        assert_eq!(motions().len(), 14);
        let _ = std::fs::remove_dir_all(dir);
    }
}
