//! Taking an animation out of the app: a video, a GIF, single pictures, an SVG file that moves, or CSS.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, ClipboardItem, Context, PathPromptOptions, Window, div, prelude::*, px};
use vouy_design_core::doc::{Color, Document, NodeId, NodeKind};
use vouy_design_core::export::sanitize_file_name;
use vouy_design_core::file::write_atomic;
use vouy_design_core::ops::{Film, motion_css};
use vouy_design_core::video::{self, Kind, VideoError, Watch};

use crate::overlays::dialogs::Ask;
use crate::theme::Theme;
use crate::ui::{self, Tips, row, section};
use crate::workspace::Workspace;

/// Deeply nested layers need more stack than the threads of the pool have.
const STACK: usize = 32 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Form {
    #[default]
    Gif,
    Pictures,
    Svg,
    Css,
    Video(Kind),
}

impl Form {
    fn ending(self) -> &'static str {
        match self {
            Form::Svg => "svg",
            Form::Video(kind) => kind.ending(),
            _ => "gif",
        }
    }
}

pub struct Save {
    pub form: Form,
    pub scale: f32,
    pub fps: u32,
    /// Pictures a second of a video.
    pub video_fps: u32,
    /// A WebM file without a background.
    pub clear: bool,
    /// Only the selected layer, not the screen it is on.
    pub part: bool,
    pub busy: bool,
    /// The video that is made right now.
    pub watch: Option<Arc<Watch>>,
}

impl Default for Save {
    fn default() -> Self {
        Self { form: Form::Gif, scale: 1., fps: 25, video_fps: 30, clear: false, part: false, busy: false, watch: None }
    }
}

/// What a thread has to know to write the files.
#[derive(Clone)]
pub struct Kept {
    pub doc: Document,
    pub id: NodeId,
    pub form: Form,
    pub scale: f32,
    pub fps: u32,
    pub paper: Color,
    pub clear: bool,
    pub watch: Arc<Watch>,
}

impl Kept {
    /// Writes the file, or the pictures into a folder, and says what was made. Files that exist stay as they are unless `over` allows it.
    pub fn write(&self, to: &Path, over: bool) -> Result<String, String> {
        let mut film = Film::new(&self.doc, self.id).map_err(|e| sentence(&e.to_string()))?;
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match self.form {
            Form::Svg => {
                let (svg, lost) = film.svg();
                write_atomic(to, svg.as_bytes(), over).map_err(|e| e.to_string())?;
                let more = if lost.is_empty() { String::new() } else { format!(" These stand still in an SVG file: {}.", lost.join(", ").to_lowercase()) };
                Ok(format!("Saved {}.{more}", name(to)))
            }
            Form::Pictures => {
                let stem = sanitize_file_name(&self.doc.get(self.id).map(|n| n.name.clone()).unwrap_or_default());
                let moments = film.moments(self.fps);
                film.check(moments.len(), self.scale).map_err(|e| sentence(&e.to_string()))?;
                let files: Vec<PathBuf> = (1..=moments.len()).map(|i| to.join(format!("{stem} {i:04}.png"))).collect();
                if let Some(there) = files.iter().find(|f| f.exists()) {
                    return Err(format!("{} already exists. Choose an empty folder.", name(there)));
                }
                for (t, file) in moments.iter().zip(&files) {
                    let png = film.picture(*t, self.scale).and_then(|p| p.encode_png().ok()).ok_or("The pictures could not be drawn.")?;
                    write_atomic(file, &png, false).map_err(|e| e.to_string())?;
                }
                Ok(format!("Saved {} pictures.", files.len()))
            }
            Form::Video(kind) => {
                let paper = (kind == Kind::Mp4 || !self.clear).then_some(self.paper);
                let options = video::Options { kind, fps: self.fps, scale: self.scale, paper };
                let made = video::write(&mut film, &options, to, over, &self.watch).map_err(|e| e.to_string())?;
                Ok(format!("Saved {}, {} x {} with {} pictures.", name(to), made.width, made.height, made.frames))
            }
            Form::Gif | Form::Css => {
                film.on(self.paper);
                let (bytes, count) = film.gif(self.fps, self.scale).map_err(|e| sentence(&e.to_string()))?;
                write_atomic(to, &bytes, over).map_err(|e| e.to_string())?;
                Ok(format!("Saved {} with {} pictures.", name(to), count))
            }
        }
    }
}

fn sentence(s: &str) -> String {
    let mut all = s.chars();
    all.next().map(|c| c.to_uppercase().chain(all).collect()).unwrap_or_default()
}

/// The rules for a layer and everything in it.
pub fn css_below(doc: &Document, id: NodeId) -> Option<String> {
    let mut out = Vec::new();
    let mut used = std::collections::HashSet::new();
    doc.walk(id, |n, _| {
        if n.motion.is_empty() {
            return;
        }
        let word: String = n.name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let word = word.trim_matches('-').to_string();
        let word = if word.is_empty() || word.starts_with(|c: char| c.is_ascii_digit()) { format!("layer-{word}") } else { word };
        let class = if used.insert(word.clone()) { word } else { format!("{word}-{}", n.id.0) };
        used.insert(class.clone());
        out.extend(motion_css(doc, n.id, &class));
    });
    (!out.is_empty()).then(|| out.join("\n"))
}

impl Workspace {
    /// The screen that moves, and the selected layer in it when that moves too.
    fn film_subjects(&self) -> (Option<NodeId>, Option<NodeId>) {
        let doc = &self.ed.doc;
        let moving = self.ed.animated();
        let holds = |id: NodeId| moving.iter().any(|m| std::iter::successors(Some(*m), |at| doc.get(*at)?.parent).any(|at| at == id));
        let top = |id: NodeId| std::iter::successors(Some(id), |at| doc.get(*at)?.parent.filter(|p| *p != self.ed.page())).last();
        let chosen = self.ed.top_selection();
        let own = if let [id] = chosen[..] { Some(id).filter(|id| holds(*id)) } else { None };
        let whole = chosen.first().and_then(|id| top(*id)).filter(|id| holds(*id)).or_else(|| moving.first().and_then(|id| top(*id)));
        (whole, own.filter(|id| Some(*id) != whole))
    }

    pub fn film_subject(&self) -> Option<NodeId> {
        let (whole, part) = self.film_subjects();
        part.filter(|_| self.motion.save.part).or(whole)
    }

    pub fn save_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let now = self.motion.save.form;
        let forms = [
            (Form::Video(Kind::Mp4), "MP4"),
            (Form::Video(Kind::Webm), "WebM"),
            (Form::Gif, "GIF"),
            (Form::Pictures, "PNG"),
            (Form::Svg, "SVG"),
            (Form::Css, "CSS"),
        ]
        .map(|(form, name)| {
            ui::segment(name, now == form, cx).debug_selector(move || format!("form-{name}")).aria_label(name).text_size(px(12.5)).child(name).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.motion.save.form = form;
                    cx.notify();
                }),
            )
        });
        let mut rows = vec![row(vec![ui::segments(cx).children(forms).into_any_element()])];
        if matches!(now, Form::Gif | Form::Pictures | Form::Video(_)) {
            let scale = self.motion.save.scale;
            let sizes = [(0.5, "0.5x"), (1., "1x"), (2., "2x")].map(|(v, name)| {
                ui::segment(name, scale == v, cx).aria_label(name).text_size(px(12.5)).child(name).on_click(cx.listener(move |this, _, _, cx| {
                    this.motion.save.scale = v;
                    cx.notify();
                }))
            });
            let video = matches!(now, Form::Video(_));
            let fps = if video { self.motion.save.video_fps } else { self.motion.save.fps };
            let speeds = if video { [(24, "24"), (30, "30"), (60, "60")] } else { [(12, "12"), (25, "25"), (50, "50")] };
            let speeds = speeds.map(|(v, name)| {
                ui::segment(name, fps == v, cx).tip(format!("{name} pictures a second")).text_size(px(12.5)).child(name).on_click(cx.listener(
                    move |this, _, _, cx| {
                        *(if video { &mut this.motion.save.video_fps } else { &mut this.motion.save.fps }) = v;
                        cx.notify();
                    },
                ))
            });
            rows.push(row(vec![ui::segments(cx).children(sizes).into_any_element(), ui::segments(cx).children(speeds).into_any_element()]));
        }
        if now == Form::Video(Kind::Webm) {
            let clear = self.motion.save.clear;
            let backs = [(false, "Background"), (true, "Transparent")].map(|(v, name)| {
                ui::segment(name, clear == v, cx).debug_selector(move || format!("back-{name}")).aria_label(name).text_size(px(12.5)).child(name).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.motion.save.clear = v;
                        cx.notify();
                    }),
                )
            });
            rows.push(row(vec![ui::segments(cx).children(backs).into_any_element()]));
        }
        if let (Some(_), Some(_)) = self.film_subjects() {
            let part = self.motion.save.part;
            let parts = [(false, "Whole frame"), (true, "This layer")].map(|(v, name)| {
                ui::segment(name, part == v, cx).aria_label(name).text_size(px(12.5)).child(name).on_click(cx.listener(move |this, _, _, cx| {
                    this.motion.save.part = v;
                    cx.notify();
                }))
            });
            rows.push(row(vec![ui::segments(cx).children(parts).into_any_element()]));
        }
        let name = self.film_subject().map(|id| self.name_of_layer(id)).unwrap_or_default();
        let watch = self.motion.save.watch.clone();
        let name = watch.as_ref().map_or(name, |w| format!("Exporting {}%", w.percent()));
        let label = match (self.motion.save.busy, now) {
            (true, _) if watch.is_some() => "Cancel",
            (true, _) => "Exporting",
            (_, Form::Css) => "Copy the CSS",
            (_, Form::Pictures) => "Save the pictures",
            _ => "Save the file",
        };
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().truncate().text_color(t.faint).child(name))
                .child(ui::button("save-motion", label, false, cx).debug_selector(|| "save-motion".into()).on_click(cx.listener(|this, _, window, cx| {
                    match &this.motion.save.watch {
                        Some(watch) => watch.cancel(),
                        None => this.save_motion(window, cx),
                    }
                })))
                .into_any_element(),
        );
        section("Export", None, rows, cx)
    }

    fn kept(&self) -> Option<Kept> {
        let id = self.film_subject()?;
        let paper = match self.ed.page_node().kind {
            NodeKind::Page { background } => background,
            _ => Color::WHITE,
        };
        let save = &self.motion.save;
        let fps = if matches!(save.form, Form::Video(_)) { save.video_fps } else { save.fps };
        Some(Kept { doc: self.ed.doc.clone(), id, form: save.form, scale: save.scale, fps, paper, clear: save.clear, watch: Arc::default() })
    }

    pub fn save_motion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        let Some(id) = self.film_subject().filter(|_| !self.motion.save.busy) else { return };
        let form = self.motion.save.form;
        if form == Form::Css {
            match css_below(&self.ed.doc, id) {
                Some(css) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(css));
                    self.say("CSS copied. Give each element the class with its name.", false, cx);
                }
                None => self.hint("Nothing here is animated.", cx),
            }
            return;
        }
        if matches!(form, Form::Video(_)) && video::find_ffmpeg().is_none() {
            self.say(VideoError::NoFfmpeg.to_string(), true, cx);
            return;
        }
        let dir = self.save_dir();
        let name = format!("{}.{}", sanitize_file_name(&self.name_of_layer(id)), form.ending());
        let start = if form == Form::Pictures { dir.clone() } else { dir.join(&name) };
        if form == Form::Pictures {
            let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Choose folder".into()) };
            let picked = cx.prompt_for_paths(options);
            cx.spawn_in(window, async move |this, cx| {
                let answer = picked.await;
                let _ = this.update_in(cx, |this, window, cx| match answer {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            this.write_motion_to(path, false, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => this.ask_path(Ask::Motion, start, window, cx),
                });
            })
            .detach();
            return;
        }
        let picked = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let answer = picked.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                // The system dialog already asked before it returned a file that exists.
                Ok(Ok(Some(path))) => this.write_motion_to(path, true, cx),
                Ok(Ok(None)) => {}
                _ => this.ask_path(Ask::Motion, start, window, cx),
            });
        })
        .detach();
    }

    /// Asks for a place for an MP4 file, from any mode.
    pub fn export_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_mode(crate::modes::Mode::Animate, cx);
        if !matches!(self.motion.save.form, Form::Video(_)) {
            self.motion.save.form = Form::Video(Kind::Mp4);
        }
        self.save_motion(window, cx);
    }

    /// Paints the number again while a video is made.
    fn show_percent(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let more = this.update(cx, |this, cx| {
                    cx.notify();
                    this.motion.save.watch.is_some()
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Makes the files on another thread. The window stays usable.
    pub fn write_motion_to(&mut self, path: PathBuf, over: bool, cx: &mut Context<Self>) {
        let Some(kept) = self.kept().filter(|_| !self.motion.save.busy) else { return };
        let ending = kept.form.ending();
        let named = kept.form == Form::Pictures || path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ending));
        let path = if named { path } else { PathBuf::from(format!("{}.{ending}", path.display())) };
        self.motion.save.busy = true;
        if matches!(kept.form, Form::Video(_)) {
            self.motion.save.watch = Some(kept.watch.clone());
            self.show_percent(cx);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let work = move || kept.write(&path, over && named);
            let done = cx
                .background_executor()
                .spawn(async move {
                    let thread = std::thread::Builder::new().stack_size(STACK).spawn(work).map_err(|e| e.to_string())?;
                    thread.join().unwrap_or_else(|_| Err("The animation could not be drawn.".into()))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.motion.save.busy = false;
                let watch = this.motion.save.watch.take();
                match done {
                    Ok(text) => this.say(text, false, cx),
                    Err(e) if watch.is_some_and(|w| w.is_cancelled()) => this.hint(e, cx),
                    Err(e) => this.say(e, true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
