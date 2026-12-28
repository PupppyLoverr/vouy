//! What lies over the whole timeline and moves without it: the playhead, the part an AI holds and its place in time,
//! notes, and the bar that shows while the lanes scroll. It is drawn with every picture of the film, so it only draws
//! a few lines.

use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Context, Entity, Hsla, IntoElement, Render, SharedString, Window, canvas, div, fill, outline, prelude::*, px};
use vv_core::model::{Sequence, TrackRole};

use super::geometry::View;
use super::lanes::Lanes;
use super::paint::pen::{Area, area, quad, width, write};
use super::paint::ruler::{labels, time_label};
use super::stack::Stack;
use crate::ai_state::{self, AiView, Area as Part, WorkState};
use crate::state::{app, transport};
use crate::theme::{BW, R_CLIP, Sizes, Theme};
use crate::ui::{nth, thumb, tip};

/// The head of the playhead in the ruler.
const HEAD: (f32, f32) = (12., 9.);
/// From a line to the tab that belongs to it.
const BESIDE: f32 = 8.;
/// Around the words of a tab.
const PAD: f32 = 6.;
const CORNER: f32 = 11.;
const LINE: f32 = 2.;
/// How long the bar stays after the last step of the lanes.
const BAR_STAYS: Duration = Duration::from_millis(900);

/// A note on the timeline: whose it is, and what was answered.
#[derive(Clone, Debug, PartialEq)]
struct Pin {
    frame: i64,
    words: String,
    answer: Option<String>,
}

/// All notes in the order of time: those of the film and those an AI has with it.
fn pins(s: &Sequence, ai: &AiView, built_in: &str) -> Vec<Pin> {
    let who = |by: &str| match by {
        "user" | "" => "You".to_string(),
        "assistant" => built_in.to_string(),
        by => by.to_string(),
    };
    let mut out: Vec<Pin> = ai.notes().iter().map(|(_, n)| Pin { frame: n.frame, words: format!("You: {}", n.text), answer: n.answer.clone() }).collect();
    for n in &s.notes {
        let pin = Pin { frame: n.frame, words: format!("{}: {}", who(&n.by), n.text), answer: n.answers.last().map(|a| a.text.clone()) };
        if !out.iter().any(|p| p.frame == pin.frame && p.words == pin.words) {
            out.push(pin);
        }
    }
    out.sort_by_key(|p| p.frame);
    out
}

/// Which notes have room for their words, as places and widths from the left. One that would run into the next is
/// drawn with its number only.
fn roomy(tabs: &[(f32, f32)]) -> Vec<bool> {
    (0..tabs.len()).map(|i| tabs.get(i + 1).is_none_or(|next| tabs[i].0 + tabs[i].1 + 4. <= next.0)).collect()
}

/// The height at which notes stand: over the titles, which are above the pictures, or over the first lane. Never under
/// the ruler or out of sight.
fn note_top(stack: &Stack, v: &View, tall: f32) -> f32 {
    let lane = stack.block(TrackRole::Title).map(|b| b.0).or_else(|| stack.lanes.first().copied());
    lane.map_or(0., |l| l.top - v.y).clamp(LINE + 1., (v.height - tall).max(LINE + 1.))
}

/// The stretch of a part that is in sight, in pixels, and whether its two ends are. `open` ends lie out of sight.
fn in_sight(v: &View, (from, to): (i64, i64), open: (bool, bool)) -> Option<(f32, f32, bool, bool)> {
    let a = if open.0 { f32::NEG_INFINITY } else { v.at(from as f64) };
    let b = if open.1 { f32::INFINITY } else { v.at(to as f64) };
    (b > 0. && a < v.width).then(|| (a.max(0.), b.min(v.width), a >= 0., b <= v.width))
}

pub struct Marks {
    lanes: Entity<Lanes>,
}

/// A tab in the ruler: whose part this is, where an AI is, where the person is.
struct Flag {
    place: Area,
    words: String,
    back: Hsla,
    text: Hsla,
    edge: Option<Hsla>,
}

/// A note as it stands on the timeline.
struct Tab {
    frame: i64,
    /// Where its frame is.
    line: f32,
    at: (f32, f32),
    tall: f32,
    words: String,
    wide: f32,
    answer: Option<(String, f32)>,
    /// Which note of the film it is, from 1.
    number: usize,
    /// All of its words, when only the number has room.
    tip: Option<SharedString>,
}

impl Tab {
    fn whole(&self) -> f32 {
        self.wide + self.answer.as_ref().map_or(0., |a| a.1)
    }
}

/// Where a tab begins that the head of the playhead at `x` would cover: on the nearer side of it, inside the view.
fn beside_head(left: f32, wide: f32, x: f32, view: (f32, f32)) -> f32 {
    let clear = HEAD.0 / 2. + 2.;
    if x + clear <= left || x - clear >= left + wide {
        return left;
    }
    let (before, after) = (x - clear - wide, x + clear);
    let fits = |at: &f32| *at >= view.0 && at + wide <= view.1;
    let mut both = [after, before];
    both.sort_by(|a, b| (a - left).abs().total_cmp(&(b - left).abs()));
    both.into_iter().find(fits).unwrap_or(left)
}

/// Which words each tab shows, where tabs of parts side by side would touch: the tab of the shorter part gives way. It
/// shows its short words where they have room, and else nothing. Each tab: the length of its part, left, and the widths of its
/// whole and its short words.
fn give_way(tabs: &[(i64, f32, f32, f32)]) -> Vec<Option<bool>> {
    let mut order: Vec<usize> = (0..tabs.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(tabs[*i].0));
    let mut out = vec![None; tabs.len()];
    let mut taken: Vec<(f32, f32)> = vec![];
    for i in order {
        let (_, left, whole, short) = tabs[i];
        let free = |wide: f32| !taken.iter().any(|(a, b)| left < b + 4. && left + wide + 4. > *a);
        out[i] = if free(whole) { Some(true) } else if free(short) { Some(false) } else { None };
        if let Some(whole_words) = out[i] {
            taken.push((left, left + if whole_words { whole } else { short }));
        }
    }
    out
}

impl Marks {
    pub fn new(lanes: Entity<Lanes>, cx: &mut Context<Self>) -> Self {
        crate::state::on_playhead(cx, |_, cx| cx.notify());
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        let mut last = None;
        cx.observe(&lanes, move |_, l, cx| {
            cx.notify();
            let at = l.read(cx).scrolled;
            if at != last {
                last = at;
                cx.spawn(async move |me, cx| {
                    cx.background_executor().timer(BAR_STAYS + Duration::from_millis(20)).await;
                    _ = me.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        })
        .detach();
        Self { lanes }
    }
}

/// Everything the marks are drawn from.
struct Drawing {
    t: Theme,
    z: Sizes,
    v: View,
    stack: Rc<Stack>,
    s: std::sync::Arc<Sequence>,
    frame: i64,
    ai: std::sync::Arc<AiView>,
    pins: Vec<Pin>,
    bar: bool,
    /// The names of held tracks: where the lanes of each are.
    held: Vec<(f32, f32)>,
}

impl Drawing {
    fn flag(&self, words: String, x: f32, foot: f32, colors: (Hsla, Hsla, Option<Hsla>), window: &Window) -> Flag {
        let tall = f32::from(self.z.h_tab);
        let place = area(x.round(), (foot - tall).round(), width(words.clone(), self.z.label, window) + PAD * 2., tall);
        Flag { place, words, back: colors.0, text: colors.1, edge: colors.2 }
    }

    /// The tabs in the ruler. A time that one of them would cut in two gives way.
    fn flags(&self, b: Area, flags: &[Flag], window: &mut Window, cx: &mut App) {
        let (t, ty) = (&self.t, self.z.label);
        let rate = self.s.settings.rate;
        if !flags.is_empty() {
            for (f, x) in labels(&self.v, rate) {
                let wide = width(time_label(f, rate), ty.number(), window);
                let time = area(f32::from(b.left()) + x - 2., f32::from(b.top()) + (f32::from(self.z.h_ruler) - 16.) / 2. - 1., wide + 4., 16.);
                if flags.iter().any(|f| f.place.intersects(&time)) {
                    quad(time, t.bg, window);
                }
            }
        }
        for f in flags {
            window.paint_quad(fill(f.place, f.back).corner_radii(R_CLIP));
            if let Some(c) = f.edge {
                window.paint_quad(outline(f.place, c, gpui::BorderStyle::Solid).corner_radii(R_CLIP).border_widths(BW));
            }
            let at = (f32::from(f.place.left()) + PAD, f32::from(f.place.top()) + (f32::from(f.place.size.height) - 16.) / 2.);
            write(f.words.clone(), ty, f.text, at, 16., window, cx);
        }
    }

    /// A line or mark of an AI. On a light surface yellow alone is too weak, so it has an edge.
    fn yellow(&self, b: Area, color: Hsla, window: &mut Window) {
        if !self.t.dark {
            quad(b.dilate(px(1.)), self.t.ai_edge, window);
        }
        quad(b, color, window);
    }

    /// The parts the AIs hold (7.3). Gives back where their tabs are.
    fn parts(&self, b: Area, window: &mut Window) -> Vec<Flag> {
        let (t, z, v) = (&self.t, &self.z, &self.v);
        let (left, top): (f32, f32) = (b.left().into(), f32::from(b.top() + z.h_ruler));
        let mut tabs: Vec<(i64, Flag, Flag)> = vec![];
        for a in self.ai.agents.iter().filter(|a| a.holds()) {
            // Cut around what the person took back (7.7). The tab stands at the first stretch in sight.
            let Some(span) = a.gets.span(&self.s) else { continue };
            // Of a film that is empty yet there is no end to draw.
            let endless = matches!(a.gets, Part::Film | Part::Tracks(_)) && span.1 <= 0;
            let mut first = true;
            let paused = a.state == WorkState::Paused;
            let color = if paused { t.ai_weak } else { t.ai_bg };
            for part in a.stretches(&self.s) {
                let Some((xa, xb, starts, ends)) = in_sight(v, part, (endless, endless)) else { continue };
                let (xa, xb) = (left + xa.round(), left + xb.round());
                self.yellow(area(xa, top, (xb - xa).max(LINE), LINE), color, window);
                // The lower corners lie under the last lane, where that can be seen.
                let foot = top + (self.stack.height - v.y + 2.).min(v.height - LINE);
                let last = self.stack.height - v.y <= v.height + 4.;
                for (x, seen, right) in [(xa, starts, false), (xb - LINE, ends, true)] {
                    if !seen {
                        continue;
                    }
                    self.yellow(area(x, top, LINE, CORNER), color, window);
                    if last {
                        self.yellow(area(x, foot + LINE - CORNER, LINE, CORNER), color, window);
                        self.yellow(area(if right { xb - CORNER } else { xa }, foot, CORNER, LINE), color, window);
                    }
                }
                if !std::mem::take(&mut first) {
                    continue;
                }
                let words = if paused { format!("{}, paused", a.first()) } else { a.tab(&self.s) };
                let colors = if paused { (t.pop, t.ai, Some(t.ai)) } else { self.own_colors() };
                let long = if endless { i64::MAX } else { part.1 - part.0 };
                let (whole, short) = (self.flag(words, xa, top, colors, window), self.flag(a.first().to_string(), xa, top, colors, window));
                tabs.push((long, self.clear(b, whole), self.clear(b, short)));
            }
        }
        let places: Vec<_> = tabs.iter().map(|(long, w, s)| (*long, f32::from(w.place.left()), f32::from(w.place.size.width), f32::from(s.place.size.width))).collect();
        let shows = give_way(&places);
        tabs.into_iter()
            .zip(shows)
            .filter_map(|((_, whole, mut short), shows)| {
                short.place.origin.x = whole.place.origin.x;
                shows.map(|all| if all { whole } else { short })
            })
            .collect()
    }

    /// The same tab where the head of the playhead covers none of its letters.
    fn clear(&self, b: Area, mut f: Flag) -> Flag {
        let x = self.v.at(self.frame as f64);
        if (0. ..=self.v.width).contains(&x) {
            let left = f32::from(b.left());
            f.place.origin.x = px(beside_head(f.place.left().into(), f.place.size.width.into(), left + x.round(), (left, left + self.v.width)));
        }
        f
    }

    fn own_colors(&self) -> (Hsla, Hsla, Option<Hsla>) {
        let t = &self.t;
        (t.ai_bg, t.on_ai, (!t.dark).then_some(t.ai_edge))
    }

    /// Where an AI edits at this moment (7.5), and with it where the person is.
    fn places(&self, b: Area, flags: &mut Vec<Flag>, window: &mut Window) {
        let (t, z, v) = (&self.t, &self.z, &self.v);
        let (left, top): (f32, f32) = (b.left().into(), f32::from(b.top() + z.h_ruler));
        let mut any = false;
        for a in self.ai.agents.iter().filter(|a| a.holds()) {
            let Some(now) = &a.now else { continue };
            let x = v.at(now.frame as f64);
            if x < 0. || x > v.width {
                continue;
            }
            any = true;
            let x = left + x.round();
            let color = if a.state == WorkState::Paused { t.ai_weak } else { t.ai_bg };
            let foot = (self.stack.height - v.y + 4.).clamp(0., v.height);
            self.yellow(area(x - 1., top, LINE, foot), color, window);
            if a.state == WorkState::Paused {
                continue;
            }
            // The tab of its part may say it already and stands first.
            let own = self.clear(b, self.beside(format!("{}, now", a.name), b, x, top, self.own_colors(), window));
            if !flags.iter().any(|f| f.place.dilate(px(4.)).intersects(&own.place)) {
                flags.push(own);
            }
        }
        let x = v.at(self.frame as f64);
        if any && (0. ..=v.width).contains(&x) {
            // Beside the tab of an AI, not over it: on the other side of the line, or not at all.
            let x = left + x.round();
            // As high as the head of the playhead, and never cut off at the top.
            let up = f32::from(self.z.h_ruler - self.z.h_tab).min(8.);
            let mut you = self.beside("You".into(), b, x, top - up, (t.hand, t.stage, None), window);
            let free = |f: &Flag| f.place.left() >= b.left() && !flags.iter().any(|o| o.place.dilate(px(2.)).intersects(&f.place));
            if !free(&you) {
                you.place.origin.x = px(x - BESIDE) - you.place.size.width;
            }
            if free(&you) {
                flags.push(you);
            }
        }
    }

    /// A tab at the right of a line, and at its left where the view ends.
    fn beside(&self, words: String, b: Area, x: f32, foot: f32, colors: (Hsla, Hsla, Option<Hsla>), window: &Window) -> Flag {
        let mut f = self.flag(words, x + BESIDE, foot, colors, window);
        if f32::from(f.place.right()) > f32::from(b.left()) + self.v.width {
            f.place.origin.x = px(x - BESIDE) - f.place.size.width;
        }
        f
    }

    /// Where the notes in sight stand, from the left upper corner of the lanes with their ruler.
    fn note_tabs(&self, window: &Window) -> Vec<Tab> {
        let (z, v) = (&self.z, &self.v);
        let tall = f32::from(z.h_note);
        let top = f32::from(z.h_ruler) + note_top(&self.stack, v, tall);
        let wide = |s: &str| width(s.to_string(), z.label, window) + BESIDE * 2.;
        // Of thousands of notes only those near the view are looked at.
        let (from, to) = v.range();
        let long = (600. / v.ppf) as i64;
        let first = self.pins.partition_point(|p| p.frame < from - long);
        let near = self.pins.iter().enumerate().skip(first).take_while(|(_, p)| p.frame <= to);
        // A tab near the right edge moves left as far as it must to be read. Its line stays at the frame.
        let place = |x: f32, whole: f32| if x < v.width { x.min((v.width - whole).max(0.)) } else { x };
        let mut tabs: Vec<Tab> = near
            .map(|(i, p)| {
                let line = v.at(p.frame as f64).round() - 1.;
                let answer = p.answer.as_ref().map(|a| (a.clone(), wide(a)));
                let mut tab = Tab { frame: p.frame, line, at: (line, top), tall, words: p.words.clone(), wide: wide(&p.words), answer, number: i + 1, tip: None };
                tab.at.0 = place(line, tab.whole());
                tab
            })
            .collect();
        let room = roomy(&tabs.iter().map(|t| (t.at.0, t.whole())).collect::<Vec<_>>());
        for (tab, _) in tabs.iter_mut().zip(room).filter(|(_, room)| !room) {
            let answer = tab.answer.take().map_or(String::new(), |a| format!(". {}", a.0));
            tab.tip = Some(format!("{}{answer}", tab.words).into());
            tab.words = tab.number.to_string();
            tab.wide = wide(&tab.words);
            tab.at.0 = tab.line;
        }
        tabs.retain(|t| t.at.0 + t.whole() > 0.);
        tabs
    }

    fn notes(&self, b: Area, tabs: &[Tab], window: &mut Window, cx: &mut App) {
        let (t, ty) = (&self.t, self.z.label);
        // Down to the frame it speaks about, a little into the pictures.
        let pictures = self.stack.block(TrackRole::Picture).map(|p| p.0.top + 6. - self.v.y + f32::from(self.z.h_ruler));
        for tab in tabs {
            let (x, top) = (f32::from(b.left()) + tab.at.0, f32::from(b.top()) + tab.at.1);
            let foot = pictures.unwrap_or(0.).max(tab.at.1 + tab.tall + 4.) - tab.at.1;
            quad(area(f32::from(b.left()) + tab.line, top, LINE, foot.min(f32::from(b.bottom()) - top)), t.hand, window);
            let line = f32::from(ty.line);
            let y = top + (tab.tall - line) / 2.;
            if tab.answer.is_some() {
                let whole = area(x, top, tab.whole(), tab.tall);
                window.paint_quad(fill(whole, t.pop).corner_radii(R_CLIP));
                window.paint_quad(outline(whole, t.line2, gpui::BorderStyle::Solid).corner_radii(R_CLIP).border_widths(BW));
            }
            let round = if tab.answer.is_some() { px(0.) } else { R_CLIP };
            let radii = gpui::Corners { top_left: R_CLIP, bottom_left: R_CLIP, top_right: round, bottom_right: round };
            window.paint_quad(fill(area(x, top, tab.wide, tab.tall), t.hand).corner_radii(radii));
            write(tab.words.clone(), ty, t.stage, (x + BESIDE, y), line, window, cx);
            if let Some((words, _)) = &tab.answer {
                write(words.clone(), ty, t.ai, (x + tab.wide + BESIDE, y), line, window, cx);
            }
        }
    }

    fn playhead(&self, b: Area, window: &mut Window) {
        let (t, z, v) = (&self.t, &self.z, &self.v);
        let x = v.at(self.frame as f64);
        if x < 0. || x > v.width {
            return;
        }
        let x = f32::from(b.left()) + x.round();
        let ruler = f32::from(b.top() + z.h_ruler);
        // The head stands clear of the ticks.
        let head = ruler - HEAD.1 - 12.;
        quad(area(x - 1., head + 2., LINE, f32::from(b.bottom()) - head - 2.), t.hand, window);
        let place = area(x - HEAD.0 / 2., head, HEAD.0, HEAD.1);
        window.paint_quad(fill(place, t.hand).corner_radii(gpui::Corners { top_left: px(2.), top_right: px(2.), bottom_left: px(5.), bottom_right: px(5.) }));
    }
}

impl Render for Marks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let ai = ai_state::current(cx);
        let l = self.lanes.read(cx);
        let (v, stack, s) = (l.view, l.stack.clone(), l.film.sequence.clone());
        let held = ai.agents.iter().filter(|a| a.holds()).filter_map(|a| if let Part::Tracks(t) = &a.gets { Some(t) } else { None }).flatten();
        let mut held: Vec<(f32, f32)> = held.filter_map(|id| stack.of_track(*id, &l.film.groups)).map(|l| (l.top, l.height)).collect();
        held.dedup();
        let d = Drawing {
            t,
            z,
            v,
            // While something is trimmed the picture shows the cut, so the playhead stands there too.
            frame: crate::trimming::now(cx).and_then(|t| t.cut(&s)).unwrap_or(transport(cx).read(cx).frame),
            pins: pins(&s, &ai, &ai_state::built_in_first(cx)),
            bar: l.scrolled.is_some_and(|at| at.elapsed() < BAR_STAYS) && stack.most(v.height) > 0.,
            stack,
            s,
            ai,
            held,
        };
        let head = f32::from(z.w_head);
        let margin = f32::from(z.margin);
        let tabs = d.note_tabs(window);
        // Notes are drawn on the canvas, and over each lies a place to click.
        let spots: Vec<_> = tabs
            .iter()
            .map(|tab| {
                let frame = tab.frame;
                div()
                    .id(nth("note", tab.number as u64))
                    .absolute()
                    .occlude()
                    .left(px(margin + head + tab.at.0.max(0.)))
                    .top(px(tab.at.1))
                    .w(px(tab.whole() + tab.at.0.min(0.)))
                    .h(px(tab.tall))
                    .when_some(tab.tip.clone(), |d, words| d.tooltip(tip(words, None)))
                    .on_click(move |_, _, cx| transport(cx).update(cx, |t, cx| t.seek(frame, cx)))
            })
            .collect();
        div()
            .size_full()
            .relative()
            .child(
                canvas(
                    |_, _, _| {},
                    move |whole, _, window, cx| {
                        let b = area(f32::from(whole.left()) + margin + head, whole.top().into(), v.width, whole.size.height.into());
                        for (y, tall) in &d.held {
                            let y = y - v.y;
                            if y + tall > 0. && y < v.height {
                                let top = f32::from(b.top() + z.h_ruler);
                                let color = if d.ai.agents.iter().any(|a| a.state == WorkState::Paused) { t.ai_weak } else { t.ai_bg };
                                d.yellow(area(f32::from(whole.left()) + margin - 8., (top + y).max(top), LINE, tall + y.min(0.)), color, window);
                            }
                        }
                        let mut flags = d.parts(b, window);
                        d.places(b, &mut flags, window);
                        window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| d.notes(b, &tabs, window, cx));
                        d.flags(b, &flags, window, cx);
                        d.playhead(b, window);
                        if d.bar {
                            let (from, long) = thumb(v.height - 4., v.height, d.stack.most(v.height), v.y);
                            let place = area(f32::from(whole.right()) - 8., f32::from(b.top() + z.h_ruler) + 2. + from, 4., long);
                            window.paint_quad(fill(place, t.line2).corner_radii(px(2.)));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(spots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::geometry::tests::sample;
    use crate::timeline::stack::{Group, blank};

    #[test]
    fn a_note_gives_way_to_the_next_one() {
        assert_eq!(roomy(&[(0., 100.), (90., 50.), (200., 300.)]), [false, true, true]);
        assert_eq!(roomy(&[]), Vec::<bool>::new());
    }

    #[test]
    fn notes_of_the_film_say_whose_they_are() {
        let mut s = sample();
        s.notes = vec![
            vv_core::model::Note { id: 1, frame: 50, text: "hold this one longer".into(), by: "user".into(), answers: vec![vv_core::model::NoteAnswer { by: "assistant".into(), text: "Done, +20 frames".into() }] },
            vv_core::model::Note { id: 2, frame: 10, text: "too loud here?".into(), by: "assistant".into(), answers: vec![] },
        ];
        let all = pins(&s, &AiView::default(), "The AI");
        assert_eq!(all.iter().map(|p| p.words.as_str()).collect::<Vec<_>>(), ["The AI: too loud here?", "You: hold this one longer"]);
        assert_eq!(all[1].answer.as_deref(), Some("Done, +20 frames"));
    }

    #[test]
    fn the_head_of_the_playhead_covers_no_tab() {
        let view = (0., 500.);
        assert_eq!(beside_head(100., 80., 60., view), 100., "far away it stays");
        assert_eq!(beside_head(100., 80., 100., view), 108.);
        assert_eq!(beside_head(100., 80., 170., view), 82., "the nearer side");
        assert_eq!(beside_head(0., 80., 70., view), 78., "there is no room before it");
        for x in 0..500 {
            let at = beside_head(410., 80., x as f32, view);
            assert!(at + 80. <= x as f32 - 6. || at >= x as f32 + 6., "{x}: {at}");
        }
    }

    #[test]
    fn the_tab_of_the_shorter_part_gives_way() {
        // Whole words are 100 wide, short ones 40.
        let tabs = |gap: f32| [(50, 0., 100., 40.), (400, gap, 100., 40.)];
        assert_eq!(give_way(&tabs(200.)), [Some(true), Some(true)]);
        assert_eq!(give_way(&tabs(60.)), [Some(false), Some(true)]);
        assert_eq!(give_way(&tabs(20.)), [None, Some(true)]);
        assert_eq!(give_way(&[(400, 0., 100., 40.), (50, 60., 100., 40.)]), [Some(true), None]);
        assert!(give_way(&[]).is_empty());
    }

    #[test]
    fn a_part_ends_where_the_view_does() {
        let v = View { ppf: 1., x: 100., y: 0., width: 500., height: 300. };
        assert_eq!(in_sight(&v, (150, 300), (false, false)), Some((50., 200., true, true)));
        assert_eq!(in_sight(&v, (0, 300), (false, false)), Some((0., 200., false, true)));
        assert_eq!(in_sight(&v, (0, 90), (false, false)), None);
        assert_eq!(in_sight(&v, (0, 90), (true, true)), Some((0., 500., false, false)), "open ends");
    }

    #[test]
    fn notes_stay_in_sight() {
        let z = &Sizes::NORMAL;
        let v = View { ppf: 1., x: 0., y: 0., width: 500., height: 220. };
        let st = blank(z);
        assert_eq!(note_top(&st, &v, 22.), 6., "over the first lane where there are no titles");
        assert_eq!(note_top(&st, &View { y: 100., ..v }, 22.), 3.);
        assert!(Group::of(&sample()).iter().all(|g| g.role != TrackRole::Title));
    }
}
