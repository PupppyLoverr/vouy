//! The right side while a file of the footage is chosen: what it is, and what a person says about it.

use std::path::Path;
use std::sync::Arc;

use gpui::{AnyElement, App, AppContext, Context, Entity, Focusable, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_core::edit::MediaPatch;
use vv_core::model::{MediaItem, MediaKind, Project};
use vv_core::Id;

use super::used;
use crate::file_dialog::size_name;
use crate::files;
use crate::names::{fps_name, length_name};
use crate::state::{AppEvent, app};
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, InputEvent, Scroller, TextInput, button, h, icon_button, nth, property_row, scroll_area, select, v};

/// What stands in the rows, in order. A fact the file does not say is left out.
pub fn facts(m: &MediaItem, p: &Project, missing: bool) -> Vec<(&'static str, String)> {
    let i = &m.info;
    let mut out = vec![];
    let mut say = |name, value: String| {
        if !value.is_empty() {
            out.push((name, value));
        }
    };
    if m.kind != MediaKind::Image {
        say("Length", length_name(i.duration));
    }
    if m.kind != MediaKind::Audio && i.width > 0 {
        say("Size", format!("{} \u{d7} {}", i.width, i.height));
    }
    if m.kind == MediaKind::Video {
        say("Frames", fps_name(i.rate));
    }
    if m.kind != MediaKind::Audio {
        say("Picture", codec_name(&i.video_codec));
    }
    if i.has_audio {
        let rate = if i.sample_rate > 0 { format!("{} kHz", (i.sample_rate as f64 / 100.).round() / 10.) } else { String::new() };
        say("Sound", [channels(i.channels), rate, codec_name(&i.audio_codec)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
    }
    if let Some(start) = &i.start {
        say("Starts at", start.text(if i.rate.fps() > 0. { i.rate } else { p.active().settings.rate }));
    }
    say("Recorded", i.recorded.as_deref().map(day).unwrap_or_default());
    say("Reel", i.reel.clone().unwrap_or_default());
    if i.size_bytes > 0 {
        say("On the disk", if missing { "Missing".into() } else { size_name(i.size_bytes) });
    }
    say(
        "In the film",
        match used(p, m.id) {
            0 => "Not yet".into(),
            1 => "Once".into(),
            2 => "Twice".into(),
            n => format!("{n} times"),
        },
    );
    out
}

fn channels(n: u32) -> String {
    match n {
        0 => String::new(),
        1 => "Mono".into(),
        2 => "Stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} channels"),
    }
}

/// The names of codecs as people know them.
fn codec_name(c: &str) -> String {
    match c {
        "h264" => "H.264".into(),
        "prores" => "ProRes".into(),
        "dnxhd" => "DNxHD".into(),
        "mjpeg" => "JPEG".into(),
        c if c.starts_with("pcm") => "PCM".into(),
        c => c.to_uppercase(),
    }
}

/// The tags in a text with commas.
fn words(text: &str) -> Vec<String> {
    text.split(',').map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect()
}

/// "14 March 2026, 09:26" for the time a file gives as 2026-03-14T09:26:53+01:00.
fn day(at: &str) -> String {
    let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (date, time) = at.split_once(['T', ' ']).unwrap_or((at, ""));
    let mut parts = date.split('-');
    let (y, m, d) = (parts.next().unwrap_or(""), parts.next().and_then(|m| m.parse::<usize>().ok()), parts.next().and_then(|d| d.parse::<u8>().ok()));
    let (Some(m), Some(d)) = (m.and_then(|m| months.get(m.wrapping_sub(1))), d) else { return at.to_string() };
    let day = format!("{d} {m} {y}");
    if time.len() >= 5 && time.is_char_boundary(5) { format!("{day}, {}", &time[..5]) } else { day }
}

pub struct Facts {
    tags: Entity<TextInput>,
    /// The files the tag field was filled for, and with what.
    of: Option<(Vec<Id>, String)>,
    scroller: Scroller,
}

impl Facts {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = app(cx);
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&state, |_, _, _: &AppEvent, cx| cx.notify()).detach();
        let tags = cx.new(|cx| TextInput::new("Tags, with commas", cx));
        cx.subscribe(&tags, |f: &mut Self, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Submit(_)) {
                f.keep_tags(cx);
            }
        })
        .detach();
        cx.on_blur(&tags.focus_handle(cx), window, |f, _, cx| f.keep_tags(cx)).detach();
        Self { tags, of: None, scroller: Scroller::new() }
    }

    fn keep_tags(&mut self, cx: &mut Context<Self>) {
        let Some((ids, was)) = self.of.clone() else { return };
        let now = self.tags.read(cx).text().to_string();
        if now != was {
            self.of = Some((ids.clone(), now.clone()));
            super::menus::change("Change the tags", &ids, || MediaPatch { tags: Some(words(&now)), ..Default::default() }, cx);
        }
    }

    fn chosen(&self, cx: &App) -> Vec<Arc<MediaItem>> {
        let s = app(cx).read(cx);
        s.selection.media.iter().filter_map(|id| s.project.media(*id).cloned()).collect()
    }

    /// The rows a person can change. Where several files are chosen, they change for all of them.
    fn own(&mut self, all: &[Arc<MediaItem>], window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = *Theme::get(cx);
        let ids: Vec<Id> = all.iter().map(|m| m.id).collect();
        let Some(m) = all.last() else { return vec![] };
        let same = |f: &dyn Fn(&MediaItem) -> u8| all.iter().all(|x| f(x) == f(m));
        let rating = if same(&|m| m.rating) { m.rating } else { 0 };
        let stars = h().mr(px(-4.)).gap(px(1.)).children((1..=5u8).map(|n| {
            let ids = ids.clone();
            let on = rating >= n;
            icon_button(nth("star", n as u64), if on { "star-filled" } else { "star" })
                .small()
                .color(if on { t.text } else { t.faint })
                .tip(format!("{n} of 5"))
                .on_click(move |_, _, cx| {
                    let to = if rating == n { 0 } else { n };
                    super::menus::change("Change the rating", &ids, || MediaPatch { rating: Some(to), ..Default::default() }, cx)
                })
        }));
        let mut choices = vec![Choose::from("None")];
        choices.extend((1..=super::menus::LABEL_COUNT).map(|n| Choose::from(format!("Label {n}"))));
        let on = same(&|m| m.label).then_some(m.label as usize);
        let of = ids.clone();
        let label = select("label", choices, on, move |i, _, cx| {
            super::menus::change("Change the label", &of, || MediaPatch { label: Some(i as u8), ..Default::default() }, cx);
        });
        let tags = if all.iter().all(|x| x.tags == m.tags) { m.tags.join(", ") } else { String::new() };
        if self.of.as_ref().is_none_or(|o| o.0 != ids || (o.1 != tags && !self.tags.focus_handle(cx).is_focused(window))) {
            self.of = Some((ids, tags.clone()));
            self.tags.update(cx, |i, cx| i.set_text(tags, cx));
        }
        vec![
            property_row("rating", "Rating").value(stars).into_any_element(),
            property_row("label", "Label").value(label).into_any_element(),
            property_row("tags", "Tags").value(crate::ui::field(&self.tags)).above().into_any_element(),
        ]
    }
}

impl Render for Facts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let all = self.chosen(cx);
        let Some(m) = all.last().cloned() else { return div() };
        let s = app(cx).read(cx);
        let (project, missing) = (s.project.clone(), s.session.is_offline(m.id));
        let own = self.own(&all, window, cx);
        let one = all.len() == 1;
        let value = |text: SharedString| z.body.on(div()).truncate().text_color(t.text).child(text);
        let facts: Vec<_> = if one { facts(&m, &project, missing) } else { vec![("Files", all.len().to_string())] };
        let facts = facts.into_iter().map(|(name, what)| property_row(name, name).value(value(what.into())));
        let id = m.id;
        let act = if missing {
            button("find", "Find the file again").on_click(move |_, window, cx| files::relink(id, window, cx))
        } else {
            let path = m.path.clone();
            button("show", "Show in folder").on_click(move |_, _, cx| cx.reveal_path(Path::new(&path)))
        };
        let body = v().w_full().pr(px(8.)).pb(px(8.)).children(facts).child(div().h(z.gap_rows)).children(own).when(one, |d| d.child(h().pt(px(10.)).child(act)));
        // The bar stands beside the values, not on them.
        v().size_full().child(div().flex_1().min_h_0().mr(px(-8.)).child(scroll_area("facts").track(&self.scroller).on(t.stage).child(body)))
    }
}

/// Sets the tags of files, for tests and the field.
#[cfg(test)]
fn tag(id: Id, text: &str) -> vv_core::Command {
    vv_core::Command::UpdateMedia { id, patch: Box::new(MediaPatch { tags: Some(words(text)), ..Default::default() }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::file;

    #[test]
    fn a_file_says_what_it_knows_and_nothing_else() {
        let mut p = Project::new("Film");
        let mut m = file(900, "Osprey", MediaKind::Video, 34.);
        m.info.rate = vv_core::Rate::new(24, 1);
        (m.info.video_codec, m.info.audio_codec, m.info.channels, m.info.sample_rate) = ("prores".into(), "pcm_s24le".into(), 2, 48_000);
        m.info.recorded = Some("2026-03-14T09:26:53+01:00".into());
        let all = facts(&m, &p, false);
        let of = |name| all.iter().find(|f| f.0 == name).map(|f| f.1.as_str());
        assert_eq!(of("Frames"), Some("24 fps"));
        assert_eq!(of("Picture"), Some("ProRes"));
        assert_eq!(of("Sound"), Some("Stereo, 48 kHz, PCM"));
        assert_eq!(of("Recorded"), Some("14 March 2026, 09:26"));
        assert_eq!(of("In the film"), Some("Not yet"));
        assert_eq!((of("Reel"), of("Starts at")), (None, None));
        p.media.push(Arc::new(m));
        vv_core::ops::apply(&mut p, &tag(900, " bird, sky ,,")).unwrap();
        assert_eq!(p.media[0].tags, ["bird", "sky"]);
    }

    #[test]
    fn days_are_written_as_people_write_them() {
        assert_eq!(day("2026-12-01T18:05:00"), "1 December 2026, 18:05");
        assert_eq!(day("2026-12-01"), "1 December 2026");
        assert_eq!(day("yesterday"), "yesterday");
    }
}
