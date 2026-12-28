//! For the upload: chapters, transcript, covers and credits, to copy and to save. Nothing is sent from here.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, App, ClipboardItem, Context, Div, IntoElement, Render, RenderImage, Window, canvas, div, prelude::*, px};
use vv_core::Project;
use vv_engine::ai::planners::publish::{self, Chapters, Cover, Credits, Paragraph, Source};
use vv_engine::render::Options;

use crate::files;
use crate::state::{app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{Tone, button, checkbox, choice, drop_picture, h, icon_button, nth, paint_picture, scroll_area, segmented, spacer, to_image, toast, toast_with, v};

/// Paragraphs that are drawn. Copying takes all of them.
const DRAWN: usize = 150;

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Chapters,
    Transcript,
    Covers,
    Credits,
}

const PARTS: [Part; 4] = [Part::Chapters, Part::Transcript, Part::Covers, Part::Credits];

struct Texts {
    film: Arc<Project>,
    chapters: Chapters,
    paragraphs: Vec<Paragraph>,
    credits: Credits,
}

struct Covers {
    /// The film as it was looked at, without its captions.
    film: Arc<Project>,
    seen: Arc<Project>,
    list: Vec<(Cover, Option<Arc<RenderImage>>)>,
}

pub struct Publish {
    part: Part,
    times: bool,
    texts: Option<Texts>,
    error: Option<String>,
    reading: bool,
    again: bool,
    covers: Option<Covers>,
    looking: bool,
    /// Counts up when the page is cleared, so that covers that were looked for before do not arrive in it.
    round: usize,
}

/// Closed by the button of the page.
pub struct Done;
impl gpui::EventEmitter<Done> for Publish {}

impl Publish {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self { part: Part::Chapters, times: true, texts: None, error: None, reading: false, again: false, covers: None, looking: false, round: 0 }
    }

    /// Reads the film on another thread.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading {
            self.again = true;
            return;
        }
        let film = app(cx).read(cx).project.clone();
        if self.texts.as_ref().is_some_and(|t| Arc::ptr_eq(&t.film, &film)) {
            return;
        }
        self.reading = true;
        let work = cx.background_executor().spawn(async move {
            let id = film.active_sequence;
            let made = publish::chapters(&film, id).and_then(|c| Ok((c, publish::transcript(&film, id)?)));
            made.map(|(chapters, paragraphs)| Texts { credits: publish::credits(&film, id), chapters, paragraphs, film }).map_err(|e| e.to_string())
        });
        cx.spawn(async move |me, cx| {
            let made = work.await;
            me.update(cx, |p, cx| {
                p.reading = false;
                match made {
                    Ok(t) => (p.texts, p.error) = (Some(t), None),
                    Err(e) => (p.texts, p.error) = (None, Some(e)),
                }
                cx.notify();
                if std::mem::take(&mut p.again) {
                    p.read(cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Another film is open, or the page is closed.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.texts = None;
        self.part = Part::Chapters;
        self.looking = false;
        self.round += 1;
        self.drop_covers(cx);
        cx.notify();
    }

    fn drop_covers(&mut self, cx: &mut Context<Self>) {
        for image in self.covers.take().into_iter().flat_map(|c| c.list).filter_map(|c| c.1) {
            drop_picture(image, cx);
        }
    }

    fn go(&mut self, part: Part, cx: &mut Context<Self>) {
        self.part = part;
        if part == Part::Covers && self.covers.is_none() {
            self.look(cx);
        }
        cx.notify();
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        if self.looking {
            return;
        }
        self.drop_covers(cx);
        self.looking = true;
        cx.notify();
        let seen = app(cx).read(cx).project.clone();
        let (me, round) = (cx.entity(), self.round);
        app(cx).update(cx, |s, cx| {
            let now = seen.clone();
            s.run(
                move |session| {
                    let id = now.active_sequence;
                    let film = Arc::new(publish::without_captions(&now, id));
                    let scale = publish::cover_scale(&now.active().settings);
                    let beside = session.beside();
                    let draw = |f: i64| beside.render(&film, id, f, Options { scale, sdr_preview: true, ..Default::default() });
                    let found = publish::covers(&now, id, publish::COVERS, &|f| Some(draw(f)), &|n, work| session.spread(n, work)).map_err(|e| e.to_string())?;
                    let list = found.into_iter().map(|c| { let image = to_image(&draw(c.frame)); (c, image) }).collect::<Vec<_>>();
                    Ok::<_, String>((film, list))
                },
                move |_, made, cx| {
                    me.update(cx, |p, cx| {
                        if p.round != round {
                            return;
                        }
                        p.looking = false;
                        match made {
                            Ok((film, list)) => p.covers = Some(Covers { film, seen, list }),
                            Err(e) => toast(Tone::Bad, e, cx),
                        }
                        cx.notify();
                    })
                },
                cx,
            )
        });
    }

    fn save(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((film, frame)) = self.covers.as_ref().and_then(|c| Some((c.film.clone(), c.list.get(i)?.0.frame))) else { return };
        let at = film.active().settings.rate.timecode(frame).replace([':', ';'], "-");
        files::pick_new("Save the picture", &format!("{} cover {at}.png", film.name), window, cx, move |path, _, cx| {
            let film = film.clone();
            app(cx).update(cx, |s, cx| {
                s.run(
                    move |session| {
                        let f = session.render_project(&film, film.active_sequence, frame, Options { sdr_preview: true, ..Default::default() });
                        vv_engine::media_io::write_image(&path, &f).map(|()| path).map_err(|e| e.to_string())
                    },
                    |_, r: Result<PathBuf, String>, cx| match r {
                        Ok(path) => toast_with(Tone::Good, "The picture was saved.", "Show file", move |_, cx| cx.reveal_path(&path), cx),
                        Err(e) => toast(Tone::Bad, e, cx),
                    },
                    cx,
                )
            });
        });
    }

    fn use_chapters(&mut self, cx: &mut Context<Self>) {
        let list = self.to_set(cx);
        let done = !list.is_empty() && app(cx).update(cx, |s, cx| s.edit_all("Use as chapters", list, cx).is_some());
        if done {
            super::acts::undoable("The markers name the chapters now. \"Chapters from the markers\" in the export writes them into the file.", cx);
        }
    }

    /// What has to change for the markers to say these chapters.
    fn to_set(&self, cx: &App) -> Vec<vv_core::Command> {
        let s = app(cx).read(cx);
        // Texts of an older state of the film are read anew in a moment.
        self.texts.as_ref().filter(|t| Arc::ptr_eq(&t.film, &s.project)).map(|t| publish::chapter_markers(s.sequence(), &t.chapters.list)).unwrap_or_default()
    }

    /// The text of the part that is shown, as Copy takes it.
    fn text(&self) -> String {
        let Some(t) = &self.texts else { return String::new() };
        let rate = t.film.active().settings.rate;
        match self.part {
            Part::Chapters => publish::chapter_lines(rate, &t.chapters.list),
            Part::Transcript => publish::transcript_text(rate, &t.paragraphs, self.times),
            Part::Credits => t.credits.lines.join("\n"),
            Part::Covers => String::new(),
        }
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let say = |s: String| z.body.on(div()).py(px(4.)).max_w(px(760.)).text_color(t.dim).child(s);
        if let Some(e) = &self.error {
            return say(e.clone()).text_color(t.text).into_any_element();
        }
        let Some(x) = &self.texts else { return say("Reading the film".into()).into_any_element() };
        let rate = x.film.active().settings.rate;
        let stamp = |f: i64| z.body.number().on(div()).w(px(64.)).flex_none().text_color(t.faint).child(publish::stamp(rate, f));
        match self.part {
            Part::Chapters => {
                let intro = match x.chapters.from {
                    Source::Markers => "From the named markers of the film.",
                    Source::Chapters => "From the chapters of the film.",
                    Source::Scenes => "From the scenes of the film.",
                    Source::Talk => "Proposed from pauses and changes in the talk. Each name is the first words said there. Use them as chapters, then rename the markers in the list Notes.",
                    Source::Nothing => "",
                };
                let rows = x.chapters.list.iter().enumerate().map(|(i, m)| {
                    let frame = m.frame;
                    h().h(z.h_row).gap(px(10.)).child(stamp(frame)).child(z.body.on(div()).min_w_0().flex_1().truncate().child(m.name.clone())).child(icon_button(nth("to", i as u64), "player-play").tip("Play from here").on_click(move |_, _, cx| play(frame, cx)))
                });
                let intro = (!intro.is_empty()).then(|| say(intro.into()));
                scroll_area("chapters").child(v().max_w(px(560.)).children(intro).children(rows).children(x.chapters.remarks.iter().map(|r| say(r.clone())))).into_any_element()
            }
            Part::Transcript => {
                if x.paragraphs.is_empty() {
                    return say("No words of this film are written down yet. \"Make captions from speech\" writes them down.".into()).into_any_element();
                }
                let rows = x.paragraphs.iter().take(DRAWN).map(|p| {
                    let who = (!p.speaker.is_empty()).then(|| z.body.on(div()).text_color(t.dim).child(p.speaker.clone()));
                    h().items_start().gap(px(10.)).pb(px(10.)).when(self.times, |d| d.child(stamp(p.frame))).child(v().min_w_0().flex_1().children(who).child(z.body.on(div()).child(p.text.clone())))
                });
                let more = x.paragraphs.len().saturating_sub(DRAWN);
                let more = (more > 0).then(|| say(format!("{more} more paragraphs are not shown here. Copy takes all of them.")));
                scroll_area("transcript").child(v().max_w(px(760.)).children(rows).children(more)).into_any_element()
            }
            Part::Credits => {
                let c = &x.credits;
                let lines = c.lines.iter().map(|l| z.body.on(div()).py(px(4.)).child(l.clone()));
                let none = c.lines.is_empty().then(|| say("Nothing in this film is noted with a maker to name.".into()));
                let open = (!c.open.is_empty()).then(|| {
                    let names: Vec<String> = c.open.iter().take(6).map(|n| format!("'{n}'")).collect();
                    let more = if c.open.len() > 6 { format!(" and {} more", c.open.len() - 6) } else { String::new() };
                    say(format!("Nobody noted who made {}{more}. Name the maker if it is not you.", names.join(", ")))
                });
                scroll_area("credits").child(v().max_w(px(860.)).children(lines).children(none).children(open)).into_any_element()
            }
            Part::Covers => self.pictures(say, cx),
        }
    }

    fn pictures(&self, say: impl Fn(String) -> Div, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let Some(c) = self.covers.as_ref().filter(|_| !self.looking) else { return say("Looking for sharp, well lit frames".into()).into_any_element() };
        if c.list.is_empty() {
            return say("No frame of this film is sharp and light enough for a cover.".into()).into_any_element();
        }
        let s = &c.film.active().settings;
        let tall = 132.;
        let wide = (tall * s.width as f32 / s.height.max(1) as f32).clamp(74., 320.);
        let rate = s.rate;
        let cards = c.list.iter().enumerate().map(|(i, (x, image))| {
            let (image, frame) = (image.clone(), x.frame);
            let picture = canvas(|_, _, _| {}, move |b, _, window, _| {
                if let Some(image) = &image {
                    paint_picture(image, b, false, px(4.), window);
                }
            });
            v().w(px(wide.max(150.)))
                .gap(px(4.))
                .child(div().id(nth("cover", i as u64)).w(px(wide)).h(px(tall)).child(picture.size_full()).on_click(move |_, _, cx| transport(cx).update(cx, |t, cx| t.seek(frame, cx))))
                .child(h().gap(px(8.)).child(z.body.number().on(div()).text_color(t.faint).child(publish::stamp(rate, frame))).child(z.body.on(div()).min_w_0().flex_1().truncate().text_color(t.dim).child(x.why.clone())))
                .child(h().child(button(nth("save", i as u64), "Save the picture").on_click(cx.listener(move |p, _, window, cx| p.save(i, window, cx)))))
        });
        let old = (!Arc::ptr_eq(&c.seen, &app(cx).read(cx).project)).then(|| say("The film has changed since these were found.".into()));
        scroll_area("covers").child(v().children(old).child(h().flex_wrap().items_start().gap(px(16.)).children(cards))).into_any_element()
    }
}

fn play(frame: i64, cx: &mut App) {
    transport(cx).update(cx, |t, cx| {
        t.seek(frame, cx);
        t.play(1., cx);
    });
}

impl Render for Publish {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let on = PARTS.iter().position(|p| *p == self.part).unwrap_or(0);
        let parts = segmented("part", ["Chapters", "Transcript", "Covers", "Credits"].into_iter().map(choice).collect(), on, move |i, _, cx| me.update(cx, |p, cx| p.go(PARTS[i], cx)));
        let me = cx.entity();
        let times = (self.part == Part::Transcript).then(|| {
            checkbox("times", self.times, "With times", move |on, _, cx| {
                me.update(cx, |p, cx| {
                    p.times = on;
                    cx.notify();
                })
            }, cx)
        });
        let covers = self.part == Part::Covers;
        let (empty, busy) = (self.text().is_empty(), self.looking);
        let copy = (!covers).then(|| {
            button("copy", "Copy").off(empty.then(|| "There is nothing to copy".into())).on_click(cx.listener(|p, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(p.text()));
                toast(Tone::Good, "Copied.", cx);
            }))
        });
        let again = covers.then(|| button("again", "Look again").off(busy.then(|| "It is looking".into())).on_click(cx.listener(|p, _, _, cx| p.look(cx))));
        let set = (self.part == Part::Chapters).then(|| {
            let why = if empty { Some("There are no chapters".into()) } else if self.to_set(cx).is_empty() { Some("The named markers say this already".into()) } else { None };
            button("use", "Use as chapters").primary().tip("Sets a named marker for each chapter").off(why).on_click(cx.listener(|p, _, _, cx| p.use_chapters(cx)))
        });
        let bar = h()
            .flex_none()
            .pb(px(8.))
            .gap(px(12.))
            .child(parts)
            .children(times)
            .child(spacer())
            .child(button("close", "Close").ghost().on_click(cx.listener(|_, _, _, cx| cx.emit(Done))))
            .children(copy)
            .children(again)
            .children(set);
        v().size_full().child(bar).child(div().flex_1().min_h_0().child(self.body(cx)))
    }
}
