//! The second column: the file itself, and under "More" the settings that few films need.

use std::path::Path;

use gpui::{AnyElement, App, Context, Div, IntoElement, SharedString, Window, div, prelude::*, px};
use vv_core::edit::COMMON_RATES;
use vv_core::model::{ColorMode, Sequence, TrackKind};
use vv_engine::media_io::{AudioCodec, ExportSettings, VideoCodec};

use super::checks::lufs;
use super::plan::{self, Format, Span, bytes_name, codecs, goes_deep, guess_bytes, guess_seconds, has_bars, picture_size, profiles, quality_word, takes_quality, time_name};
use super::{DETAILS, Export, count, promised};
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, Phase, button, checkbox, choice, field, h, icon_button, number, property_row, segmented, select, toggle, v};

const SIZES: [(u32, u32, &str); 9] = [
    (3840, 2160, "4K"),
    (2560, 1440, "QHD"),
    (1920, 1080, "Full HD"),
    (1280, 720, "HD"),
    (960, 540, "Small"),
    (2160, 3840, "4K, tall"),
    (1080, 1920, "Tall"),
    (1080, 1350, "4:5"),
    (1080, 1080, "Square"),
];

/// Widths that keep the shape of the film.
const WIDTHS: [u32; 5] = [3840, 2560, 1920, 1280, 960];

const LEVELS: [(f64, &str); 4] = [(-14., "YouTube and social"), (-16., "Podcasts"), (-23., "European television"), (-24., "American television")];

const SPEEDS: [(&str, &str); 5] =
    [("ultrafast", "Fastest, larger file"), ("veryfast", "Fast"), ("medium", "Normal"), ("slow", "Slow, smaller file"), ("veryslow", "Slowest, smallest file")];

/// The steps of the quality, with the number of the codec.
const QUALITIES: [u8; 5] = [14, 18, 21, 25, 30];

const FILES: [(&str, &str); 6] = [("mp4", "MP4"), ("mov", "QuickTime (MOV)"), ("mkv", "Matroska (MKV)"), ("webm", "WebM"), ("mxf", "MXF"), ("gif", "GIF")];

const RATES: [u64; 7] = [64, 96, 128, 160, 192, 256, 320];

type Change = fn(&mut ExportSettings, f64);

fn lossy(a: Option<AudioCodec>) -> bool {
    matches!(a, Some(AudioCodec::Aac | AudioCodec::Opus | AudioCodec::Mp3))
}

/// A label and a control that takes the rest of the line.
pub(super) fn line(label: &'static str, control: impl IntoElement, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    h().w_full().py(px(if s.small { 1. } else { 4. })).gap(px(8.)).child(s.body.on(div()).flex_none().w(px(if s.small { 56. } else { 78. })).text_color(t.dim).child(label)).child(div().flex_1().min_w_0().child(control))
}

/// One line in the weak colour under a control.
pub(super) fn under(text: impl Into<SharedString>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.label.on(div()).pb(px(2.)).text_color(t.dim).child(text.into())
}

impl Export {
    /// A handler that changes the page.
    fn on<A: 'static>(cx: &Context<Self>, f: impl Fn(&mut Self, A) + 'static) -> impl Fn(A, &mut Window, &mut App) + 'static {
        let me = cx.entity();
        move |a, _, cx| me.update(cx, |e, cx| e.change(cx, |e| f(e, a)))
    }

    /// A handler that changes the settings of the shown format.
    fn set<A: 'static>(cx: &Context<Self>, f: impl Fn(&mut Format, A) + 'static) -> impl Fn(A, &mut Window, &mut App) + 'static {
        Self::on(cx, move |e, a| {
            let at = e.at;
            if let Some(x) = e.formats.get_mut(at) {
                f(x, a);
            }
        })
    }

    fn dial(cx: &Context<Self>, f: Change) -> impl Fn(f64, Phase, &mut Window, &mut App) + 'static {
        let set = Self::set(cx, move |x, n: f64| f(&mut x.settings, n));
        move |n, p, window, cx| {
            if p != Phase::Cancel {
                set(n, window, cx);
            }
        }
    }

    pub(super) fn name_part(&self, extension: &str, cx: &App) -> Div {
        let (t, s) = (Theme::get(cx), Sizes::get(cx));
        line("Name", field(&self.name).side().trailing(s.label.number().on(div()).flex_none().text_color(t.faint).child(format!(".{extension}"))), cx)
    }

    pub(super) fn place_part(&self, cx: &Context<Self>) -> Div {
        let (t, s) = (Theme::get(cx), Sizes::get(cx));
        let whole: SharedString = self.folder.display().to_string().into();
        let change = s.label.on(div()).flex_none().text_color(t.dim).child("Change");
        line(
            "Place",
            button("folder", short_path(&tidy(&self.folder))).icon("folder").wide().align_start().trailing(change).tip(whole).on_click(cx.listener(|e, _, window, cx| e.choose_folder(window, cx))),
            cx,
        )
    }

    pub(super) fn file_part(&self, f: &Format, q: &Sequence, cx: &Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let x = &f.settings;
        let mut d = v().w_full();
        if self.formats.len() > 1 {
            // Every chosen format has its own size and quality. This says whose they are.
            let names = self.formats.iter().map(|f| Choose::from(plan::display(f))).collect();
            let me = cx.entity();
            d = d.child(line(
                "Format",
                select("at", names, Some(self.at), move |i, _, cx| {
                    me.update(cx, |e, cx| {
                        e.at = i;
                        cx.notify();
                    })
                })
                .wide(),
                cx,
            ));
        }
        let ranges = [Span::Film, Span::Marked, Span::Scenes];
        let set = Self::on(cx, move |e, i: usize| e.span = ranges[i]);
        let at = ranges.iter().position(|r| *r == self.span).unwrap_or(ranges.len());
        let no_scene = q.scenes.is_empty().then(|| "The film has no scenes".into());
        let spans = vec![choice("Film"), choice("Marked"), choice("Scenes").off(no_scene)];
        d = d.child(self.name_part(&f.extension, cx)).children(self.clash(f, q, cx)).child(self.place_part(cx)).child(line("Part", segmented("span", spans, at, set).wide(), cx));
        d = d.children(self.part_note(q, cx)).child(div().flex_none().h(s.gap_rows));
        if x.video.is_some() {
            d = d.child(self.size_part(f, q, cx));
            if has_bars(x, &q.settings) {
                d = d.child(under("The film has another shape, so the file gets black bars.", cx).text_color(t.text));
            }
        }
        d.child(self.quality_part(f, q, cx))
            .when(x.video.is_some(), |d| d.child(self.caption_part(q, cx)))
            .when(x.audio.is_some(), |d| d.child(self.loudness_part(cx)))
            .into_any_element()
    }

    /// Says it when the name is taken and what the file is called then.
    fn clash(&self, f: &Format, q: &Sequence, cx: &Context<Self>) -> Option<Div> {
        // Many scenes would be many looks at the disk.
        if self.formats.len() > 1 || !matches!(self.span, Span::Film | Span::Marked) {
            return None;
        }
        let names = promised(cx);
        let list = plan::requests(&self.plan(cx), &self.formats, q, &|p| names.iter().any(|n| n == p) || self.exists(p));
        let name = list.first()?.path.file_name()?.to_string_lossy().into_owned();
        let plain = format!("{}.{}", plan::clean(self.name.read(cx).text()), f.extension);
        if name.contains('%') {
            return None;
        }
        let there = self.exists(&self.folder.join(&plain));
        if name == plain {
            return (self.replace && there).then(|| under(format!("{plain} is there already and will be replaced."), cx).text_color(Theme::get(cx).text));
        }
        let why = if there { "is there already" } else { "is in the queue already" };
        (!self.name.read(cx).is_empty()).then(|| under(format!("{plain} {why}, so this one becomes {name}."), cx))
    }

    fn part_note(&self, q: &Sequence, cx: &App) -> Option<Div> {
        let parts = plan::parts(q, self.span);
        let rate = q.settings.rate;
        let text = match (self.span, parts.as_slice()) {
            (Span::Film, _) => return None,
            (Span::Marked, []) => "Nothing is marked. Press I and O in the timeline.".into(),
            (Span::Marked, [(_, r), ..]) => format!("{} to {}, {}", rate.timecode(r[0]), rate.timecode(r[1]), time_name(rate.seconds(r[1] - r[0]))),
            (Span::Markers, []) => "There are no markers. Press M in the timeline.".into(),
            (Span::Markers, p) => format!("{}, one for each marker", count(p.len(), "file")),
            (Span::Scenes, p) => format!("{}, one for each scene", count(p.len(), "file")),
        };
        Some(under(text, cx))
    }

    fn size_part(&self, f: &Format, q: &Sequence, cx: &Context<Self>) -> AnyElement {
        let x = &f.settings;
        let (w, tall) = picture_size(x, &q.settings);
        let size = |w: u32, h: u32| format!("{w} \u{d7} {h}");
        // (width, height) for the settings. The widths come first, since they keep the shape.
        let mut all: Vec<(Option<u32>, Option<u32>)> = vec![(None, None)];
        let film = "In the shape of the film";
        let mut names: Vec<Choose> = vec![Choose { label: size(q.settings.width, q.settings.height).into(), group: Some(film.into()), note: Some("As the film".into()), ..Default::default() }];
        for long in WIDTHS {
            let wide = if q.settings.height > q.settings.width { long * 9 / 16 } else { long };
            let of = picture_size(&ExportSettings { width: Some(wide), height: None, ..x.clone() }, &q.settings);
            if of != (q.settings.width, q.settings.height) {
                all.push((Some(wide), None));
                names.push(Choose { label: size(of.0, of.1).into(), group: Some(film.into()), ..Default::default() });
            }
        }
        for (w, h, name) in SIZES {
            let same = all.iter().any(|a| picture_size(&ExportSettings { width: a.0, height: a.1, ..x.clone() }, &q.settings) == (w, h));
            if !same {
                all.push((Some(w), Some(h)));
                names.push(Choose { label: size(w, h).into(), group: Some("Other shapes".into()), note: Some(name.into()), ..Default::default() });
            }
        }
        let on = all.iter().position(|a| picture_size(&ExportSettings { width: a.0, height: a.1, ..x.clone() }, &q.settings) == (w, tall));
        let pick = Self::set(cx, move |x, i: usize| (x.settings.width, x.settings.height) = all[i]);
        property_row("size-row", "Size").value(select("size", names, on, pick).placeholder(size(w, tall))).into_any_element()
    }

    fn quality_part(&self, f: &Format, q: &Sequence, cx: &Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let x = &f.settings;
        let words = |text: &'static str| property_row("quality-row", "Quality").value(s.body.on(div()).px(px(6.)).text_color(t.text).child(text)).into_any_element();
        let Some(video) = x.video else {
            return if lossy(x.audio) { self.audio_rate(x, "Quality", cx) } else { words("Without loss") };
        };
        if let Some(b) = x.video_bitrate.filter(|_| takes_quality(video)) {
            let on = Self::dial(cx, |s, n| s.video_bitrate = Some((n * 1e6) as u64));
            return property_row("quality-row", "Quality").value(number("bits", b as f64 / 1e6).range(0.1, 800.).step(0.5).decimals(1).unit("Mbit a second").on_change(on)).into_any_element();
        }
        if takes_quality(video) {
            let speed = |quality: u8| {
                let bits = guess_bytes(&ExportSettings { quality, audio: None, ..x.clone() }, &q.settings, 1., Self::learnt(f, cx)) * 8. / 1e6;
                format!("about {} Mbit a second", if bits < 10. { format!("{bits:.1}") } else { format!("{bits:.0}") })
            };
            let names: Vec<Choose> = QUALITIES.iter().map(|n| Choose { label: quality_word(*n).into(), note: Some(speed(*n).into()), ..Default::default() }).collect();
            // A format may stand between two steps. It is shown at the nearest.
            let on = (0..QUALITIES.len()).min_by_key(|i| QUALITIES[*i].abs_diff(x.quality));
            let now = format!("{}, {}", quality_word(x.quality), speed(x.quality));
            let pick = Self::set(cx, |x, i: usize| x.settings.quality = QUALITIES[i]);
            // The number of bits says more than the word alone, where there is room for it.
            let shown = names.into_iter().enumerate().map(|(i, c)| if Some(i) == on && !s.small { Choose { label: now.clone().into(), note: None, ..c } } else { c }).collect();
            return property_row("quality-row", "Quality").value(select("quality", shown, on, pick).placeholder(now)).into_any_element();
        }
        let list = profiles(video);
        if list.is_empty() {
            return words(if video == VideoCodec::Gif { "At most 256 colours" } else { "Without loss" });
        }
        let on = list.iter().position(|p| p.0 == x.profile);
        let pick = Self::set(cx, move |x, i: usize| {
            x.settings.profile = list[i].0.into();
            // The deep profiles are the only ones that store more than 8 bits in DNxHR, and the only ones with transparency in ProRes.
            if x.settings.video == Some(VideoCodec::DnxHr) {
                x.settings.bit_depth = if matches!(list[i].0, "hqx" | "444") { 10 } else { 8 };
            } else if list[i].0 != "4444" {
                x.settings.keep_alpha = false;
            }
        });
        property_row("quality-row", "Quality").value(select("profile", list.iter().map(|p| format!("{} {}", video.name(), p.1).into()).collect(), on, pick)).into_any_element()
    }

    fn audio_rate(&self, x: &ExportSettings, label: &'static str, cx: &Context<Self>) -> AnyElement {
        let on = RATES.iter().position(|r| r * 1000 == x.audio_bitrate);
        let pick = Self::set(cx, |x, i: usize| x.settings.audio_bitrate = RATES[i] * 1000);
        let names = RATES.iter().map(|r| format!("{r} kbit a second").into()).collect();
        property_row("kbits-row", label).value(select("kbits", names, on, pick).placeholder(format!("{} kbit a second", x.audio_bitrate / 1000))).into_any_element()
    }

    fn caption_part(&self, q: &Sequence, cx: &Context<Self>) -> AnyElement {
        let any = q.tracks.iter().any(|t| t.kind == TrackKind::Caption && !t.clips.is_empty());
        if !any {
            return property_row("captions-row", "Captions").value(button("make", "Make captions").command("captions.make")).into_any_element();
        }
        let files = if self.caption_files.is_empty() { ".srt".into() } else { self.caption_files.iter().map(|f| format!(".{f}")).collect::<Vec<_>>().join(" ") };
        let names = vec!["In the picture".into(), format!("File beside it, {files}").into(), format!("In the picture and {files}").into(), "Left out".into()];
        let on = match (self.burn, self.caption_files.is_empty()) {
            (true, true) => 0,
            (false, false) => 1,
            (true, false) => 2,
            (false, true) => 3,
        };
        let pick = Self::on(cx, |e, i: usize| {
            e.burn = i == 0 || i == 2;
            if i == 0 || i == 3 {
                e.caption_files.clear();
            } else if e.caption_files.is_empty() {
                e.caption_files.push("srt".into());
            }
        });
        property_row("captions-row", "Captions").value(select("captions", names, Some(on), pick)).into_any_element()
    }

    fn loudness_part(&self, cx: &Context<Self>) -> AnyElement {
        let mut names: Vec<Choose> = vec!["As it is".into()];
        names.extend(LEVELS.iter().map(|l| Choose { label: format!("Bring to {}", lufs(l.0)).into(), note: Some(l.1.into()), ..Default::default() }));
        let on = match self.loudness {
            None => Some(0),
            Some(l) => LEVELS.iter().position(|x| x.0 == l).map(|i| i + 1),
        };
        let now = self.loudness.map_or(String::new(), |l| format!("Bring to {}", lufs(l)));
        let pick = Self::on(cx, |e, i: usize| e.loudness = i.checked_sub(1).map(|i| LEVELS[i].0));
        property_row("loudness-row", "Loudness").value(select("loudness", names, on, pick).placeholder(now)).into_any_element()
    }

    /// "About 148 MB, 2 min 40 s to write", or "at least 2 min" before the first film was written.
    pub(super) fn guess(&self, q: &Sequence, cx: &App) -> String {
        let parts = plan::parts(q, self.span);
        let seconds: f64 = parts.iter().map(|p| q.settings.rate.seconds(p.1[1] - p.1[0])).sum();
        if seconds <= 0. {
            return String::new();
        }
        let mut size = 0.;
        let mut time = Some(0.);
        // Until a film was written with a format, only the drawing is known, and a busy computer takes longer.
        let mut known = true;
        for f in &self.formats {
            let learnt = Self::learnt(f, cx);
            known &= learnt.is_some_and(|l| l.speed > 0.) || f.settings.video.is_none();
            size += guess_bytes(&f.settings, &q.settings, seconds, learnt);
            time = time.zip(guess_seconds(&f.settings, &q.settings, seconds, learnt, self.checks.frame_seconds)).map(|(a, b)| a + b);
        }
        let files = parts.len() * self.formats.len();
        let files = if files > 1 { format!("{}, about ", count(files, "file")) } else { "About ".into() };
        format!("{files}{}{}", bytes_name(size), time.map_or(String::new(), |x| format!(", {}{} to write", if known { "" } else { "at least " }, time_name(x))))
    }

    /// Everything else about the file.
    pub(super) fn more_part(&self, f: &Format, q: &Sequence, cx: &Context<Self>) -> AnyElement {
        let s = *Sizes::get(cx);
        let gap = || div().flex_none().h(s.gap_rows).into_any_element();
        let x = &f.settings;
        let mut rows: Vec<AnyElement> = vec![];
        if let Some(video) = x.video {
            rows.extend(self.picture_rows(f, video, q, cx));
            rows.push(gap());
            rows.extend(self.colour_rows(x, video, cx));
            rows.push(gap());
        }
        rows.extend(self.sound_rows(f, cx));
        rows.push(gap());
        if x.video.is_some() {
            let me = cx.entity();
            let boxes = h().gap(px(12.)).children(["srt", "vtt", "ass"].map(|ext| {
                let me = me.clone();
                let turn = move |on: bool, _: &mut Window, cx: &mut App| {
                    me.update(cx, |e, cx| {
                        e.change(cx, |e| {
                            e.caption_files.retain(|x| x != ext);
                            if on {
                                e.caption_files.push(ext.into());
                            }
                        })
                    })
                };
                checkbox(ext, self.caption_files.iter().any(|x| x == ext), format!(".{ext}"), turn, cx)
            }));
            rows.push(property_row("caption-files", "Caption files").value(boxes).into_any_element());
        }
        let named = q.markers.iter().filter(|m| !m.name.trim().is_empty()).count();
        let chapters = Self::on(cx, |e, on: bool| e.chapters = on);
        let replace = Self::on(cx, |e, on: bool| e.replace = on);
        let markers = Self::on(cx, |e, on: bool| e.span = if on { Span::Markers } else { Span::Film });
        let why = (named == 0).then(|| "The film has no marker with a name".into());
        rows.push(property_row("chapters-row", "Chapters from the markers").value(toggle("chapters", self.chapters).off(why).on_change(chapters)).into_any_element());
        let why = (q.markers.is_empty() && self.span != Span::Markers).then(|| "The film has no markers. Press M in the timeline to add one".into());
        rows.push(property_row("markers-row", "One file for each marker").value(toggle("markers", self.span == Span::Markers).off(why).on_change(markers)).into_any_element());
        rows.push(property_row("replace-row", "Replace a file of this name").value(toggle("replace", self.replace).on_change(replace)).into_any_element());
        rows.push(gap());
        rows.extend(DETAILS.iter().zip(&self.details).map(|(d, i)| line(d.1, field(i).side(), cx).into_any_element()));
        rows.push(gap());
        let changed = plan::original(&f.id, &q.settings).filter(|p| p.settings != f.settings || p.extension != f.extension);
        let reset = button("reset", "Set the format back").off(changed.is_none().then(|| "Nothing was changed".into())).on_click(cx.listener(move |e, _, _, cx| {
            let Some(p) = changed.clone() else { return };
            e.change(cx, |e| {
                let at = e.at;
                e.formats[at] = p;
            })
        }));
        rows.push(
            h().flex_wrap()
                .gap(px(6.))
                .child(reset)
                .child(button("keep-more", "Keep this format").on_click(cx.listener(|e, _, window, cx| e.save_preset(window, cx))))
                .child(button("still", "Save this frame").command("file.still"))
                .child(button("collect", "Collect the files").command("file.collect"))
                .into_any_element(),
        );
        v().w_full().children(rows).into_any_element()
    }

    fn picture_rows(&self, f: &Format, video: VideoCodec, q: &Sequence, cx: &Context<Self>) -> Vec<AnyElement> {
        let x = &f.settings;
        let mut rows = vec![];
        let mut row = |id: &'static str, label: &'static str, control: AnyElement| rows.push(property_row(id, label).value(control).into_any_element());
        let (w, tall) = picture_size(x, &q.settings);
        let ratio = w as f64 / tall.max(1) as f64;
        let linked = self.linked;
        let even = |n: f64| (n.round().max(2.) as u32).next_multiple_of(2);
        let wide = Self::set(cx, move |x, n: f64| {
            let n = even(n);
            (x.settings.width, x.settings.height) = (Some(n), Some(if linked { even(n as f64 / ratio) } else { tall }));
        });
        let high = Self::set(cx, move |x, n: f64| {
            let n = even(n);
            (x.settings.width, x.settings.height) = (Some(if linked { even(n as f64 * ratio) } else { w }), Some(n));
        });
        let done = |f: Box<dyn Fn(f64, &mut Window, &mut App)>| {
            move |n, p, window: &mut Window, cx: &mut App| {
                if p == Phase::Done {
                    f(n, window, cx)
                }
            }
        };
        let box_of = |id: &'static str, n: u32| number(id, n as f64).range(2., 16384.).step(2.).decimals(0);
        let link = icon_button("link", if linked { "link" } else { "link-off" })
            .active(linked)
            .tip(if linked { "Width and height change together" } else { "Width and height change alone" })
            .on_click(cx.listener(|e, _, _, cx| {
                e.linked = !e.linked;
                cx.notify();
            }));
        row("exact", "Own size", h().gap(px(4.)).child(box_of("w", w).on_change(done(Box::new(wide)))).child(link).child(box_of("h", tall).on_change(done(Box::new(high)))).into_any_element());

        let fps = crate::names::fps_name;
        let mut names: Vec<Choose> = vec![Choose { label: fps(q.settings.rate).into(), note: Some("As the film".into()), ..Default::default() }];
        names.extend(COMMON_RATES.iter().map(|r| Choose::from(fps(r.1))));
        let extra = x.rate.filter(|r| !COMMON_RATES.iter().any(|c| c.1 == *r));
        names.extend(extra.map(|r| Choose::from(fps(r))));
        let on = match x.rate {
            None => Some(0),
            Some(r) => COMMON_RATES.iter().position(|c| c.1 == r).map(|i| i + 1).or(Some(names.len() - 1)),
        };
        let pick = Self::set(cx, move |x, i: usize| x.settings.rate = if i == 0 { None } else { COMMON_RATES.get(i - 1).map(|r| r.1).or(extra) });
        row("rate-row", "Frames", select("rate", names, on, pick).into_any_element());

        let (videos, _) = codecs(&f.extension);
        if f.extension != "png" {
            let kind = FILES.iter().position(|x| x.0 == f.extension);
            let pick = Self::set(cx, |x, i: usize| {
                x.extension = FILES[i].0.into();
                let (v, a) = codecs(FILES[i].0);
                if x.settings.video.is_some_and(|c| !v.contains(&c)) {
                    set_codec(&mut x.settings, v[0]);
                }
                if x.settings.audio.is_none_or(|c| !a.contains(&c)) {
                    x.settings.audio = a.first().copied();
                }
            });
            row("file-row", "File", select("file", FILES.iter().map(|x| x.1.into()).collect(), kind, pick).into_any_element());
        }
        if videos.len() > 1 {
            let codec = videos.iter().position(|c| *c == video);
            let pick = Self::set(cx, move |x, i: usize| set_codec(&mut x.settings, videos[i]));
            row("codec-row", "Codec", select("codec", videos.iter().map(|c| c.name().into()).collect(), codec, pick).into_any_element());
        }
        if takes_quality(video) {
            let pick = Self::set(cx, |x, i: usize| x.settings.video_bitrate = (i == 1).then_some(x.settings.video_bitrate.unwrap_or(12_000_000)));
            row("way-row", "Size of the file by", segmented("way", vec![choice("Quality"), choice("Bits")], x.video_bitrate.is_some() as usize, pick).into_any_element());
        }
        if matches!(video, VideoCodec::H264 | VideoCodec::Vp9) {
            let speed = SPEEDS.iter().position(|s| s.0 == x.speed);
            let pick = Self::set(cx, |x, i: usize| x.settings.speed = SPEEDS[i].0.into());
            row("effort-row", "Effort", select("effort", SPEEDS.iter().map(|x| x.1.into()).collect(), speed, pick).placeholder(x.speed.clone()).into_any_element());
            let on = Self::dial(cx, |s, n| s.keyframe_interval = n);
            row("whole-row", "A whole picture every", number("whole", x.keyframe_interval).range(0.1, 20.).step(0.1).decimals(1).default(2.).unit("s").on_change(on).into_any_element());
        }
        if video == VideoCodec::H264 {
            let turn = Self::set(cx, |x, on: bool| x.settings.hardware = on);
            row("card-row", "Use the graphics card", toggle("card", x.hardware).on_change(turn).into_any_element());
        }
        if video == VideoCodec::H264 && x.hardware {
            let deep = x.bit_depth > 8 || x.color != ColorMode::Rec709;
            let text = if deep { "The card is only used for 8 bit Rec. 709. The processor writes this format." } else { "Without a card that can do this, the processor writes the film." };
            rows.push(under(text, cx).into_any_element());
        }
        rows
    }

    fn colour_rows(&self, x: &ExportSettings, video: VideoCodec, cx: &Context<Self>) -> Vec<AnyElement> {
        let clear = matches!(video, VideoCodec::ProRes | VideoCodec::Vp9 | VideoCodec::Png | VideoCodec::Ffv1 | VideoCodec::Gif);
        let mut rows = vec![];
        if goes_deep(video) {
            let modes = [ColorMode::Rec709, ColorMode::Hdr10, ColorMode::Hlg];
            let on = modes.iter().position(|m| *m == x.color).unwrap_or(0);
            let pick = Self::set(cx, move |x, i: usize| {
                x.settings.color = modes[i];
                if i > 0 {
                    x.settings.bit_depth = 10;
                }
            });
            let depth = Self::set(cx, |x, i: usize| {
                x.settings.bit_depth = if i == 0 { 8 } else { 10 };
                if i == 0 {
                    x.settings.color = ColorMode::Rec709;
                }
            });
            rows.push(property_row("colour-row", "Colour").value(select("colour", vec!["Rec. 709".into(), "HDR10".into(), "HLG".into()], Some(on), pick)).into_any_element());
            rows.push(property_row("depth-row", "Depth").value(segmented("depth", vec![choice("8 bit"), choice("10 bit")], (x.bit_depth > 8) as usize, depth)).into_any_element());
        } else {
            rows.push(under("This codec holds 8 bit Rec. 709 only.", cx).into_any_element());
        }
        if clear {
            let turn = Self::set(cx, |x, on: bool| {
                x.settings.keep_alpha = on;
                if on && x.settings.video == Some(VideoCodec::ProRes) {
                    x.settings.profile = "4444".into();
                }
            });
            rows.push(property_row("clear-row", "Keep the background clear").value(toggle("clear", x.keep_alpha).on_change(turn)).into_any_element());
        }
        rows
    }

    fn sound_rows(&self, f: &Format, cx: &Context<Self>) -> Vec<AnyElement> {
        let x = &f.settings;
        let (_, audios) = codecs(&f.extension);
        let Some(first) = audios.first().copied() else { return vec![under("This kind of file has no sound.", cx).into_any_element()] };
        let mut rows = vec![];
        if x.video.is_some() {
            let turn = Self::set(cx, move |x, on: bool| x.settings.audio = on.then_some(first));
            rows.push(property_row("sound-row", "Write the sound").value(toggle("sound", x.audio.is_some()).on_change(turn)).into_any_element());
        }
        if x.audio.is_none() {
            return rows;
        }
        if audios.len() > 1 {
            let codec = x.audio.and_then(|a| audios.iter().position(|c| *c == a));
            let pick = Self::set(cx, move |x, i: usize| x.settings.audio = Some(audios[i]));
            rows.push(property_row("sound-codec-row", "Sound as").value(select("audio", audios.iter().map(|c| c.name().into()).collect(), codec, pick)).into_any_element());
        }
        if lossy(x.audio) && x.video.is_some() {
            rows.push(self.audio_rate(x, "Bits of the sound", cx));
        }
        if let Some(l) = self.loudness {
            let own = Self::on(cx, |e, n: f64| e.loudness = Some(n));
            let field = number("lufs", l).range(-40., -5.).step(0.5).decimals(1).unit("LUFS").on_change(move |n, p, window, cx| {
                if p != Phase::Cancel {
                    own(n, window, cx)
                }
            });
            rows.push(property_row("lufs-row", "Loudness").value(field).into_any_element());
            rows.push(under("The film is measured first. Peaks stay under \u{2212}1 dB.", cx).into_any_element());
        }
        rows
    }
}

/// Changes the codec and brings the settings that depend on it along.
fn set_codec(s: &mut ExportSettings, v: VideoCodec) {
    s.video = Some(v);
    s.profile = match v {
        VideoCodec::ProRes | VideoCodec::DnxHr => "hq".into(),
        _ => String::new(),
    };
    s.bit_depth = match v {
        VideoCodec::ProRes | VideoCodec::Ffv1 => 10,
        _ if s.color != ColorMode::Rec709 && goes_deep(v) => 10,
        _ => 8,
    };
    if !goes_deep(v) {
        s.color = ColorMode::Rec709;
    }
    s.keep_alpha &= matches!(v, VideoCodec::Vp9 | VideoCodec::Png | VideoCodec::Ffv1 | VideoCodec::Gif);
}

/// A folder the way people write it, with the home folder as "~".
pub(super) fn tidy(p: &Path) -> String {
    match std::env::home_dir().and_then(|h| p.strip_prefix(h).ok().map(|r| r.display().to_string())) {
        Some(r) if r.is_empty() => "Home".into(),
        Some(r) => format!("~/{r}"),
        None => p.display().to_string(),
    }
}

/// The end of a long path, since that is what tells two folders apart.
fn short_path(path: &str) -> String {
    let parts: Vec<&str> = path.split(std::path::MAIN_SEPARATOR).filter(|p| !p.is_empty()).collect();
    if path.chars().count() < 28 || parts.len() < 3 { path.into() } else { format!("\u{2026}/{}", parts[parts.len() - 2..].join("/")) }
}

#[cfg(test)]
mod tests {
    use super::short_path;

    #[test]
    fn a_long_folder_is_named_by_its_end() {
        assert_eq!(short_path("~/Films/Eight minutes"), "~/Films/Eight minutes");
        assert_eq!(short_path("/media/disk/work/2026/films/Eight minutes"), "\u{2026}/films/Eight minutes");
    }
}
