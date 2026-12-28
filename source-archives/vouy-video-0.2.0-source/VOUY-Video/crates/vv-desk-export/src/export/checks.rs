//! What is wrong with the film, found before anything is written.

use std::time::Instant;

use gpui::{AnyElement, App, Context, Global, IntoElement, Window, div, prelude::*, px};
use vv_core::Rate;
use vv_core::model::{Sequence, TrackKind};
use vv_engine::ai::planners::Issue;

use super::{Export, count};
use crate::files;
use crate::registry::{MarkKind, StripMark};
use crate::state::{AppEvent, app, transport};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{button, control_context, h, icon, key_focus, nth, outline, presses, v};

/// The rows of the column.
pub const KINDS: usize = 5;
const TITLES: [&str; KINDS] = ["Loudness", "Black frames", "Missing files", "Captions", "Everything else"];

fn kind(issue: &str) -> usize {
    match issue {
        "loudness" | "clipping" => 0,
        "flash_frame" | "gap" | "black" => 1,
        "missing_media" => 2,
        k if k.starts_with("caption") => 3,
        _ => 4,
    }
}

#[derive(Default)]
pub struct Checks {
    pub(super) issues: Vec<Issue>,
    /// The film changed since the last look.
    pub stale: bool,
    pub running: bool,
    pub done: Option<Instant>,
    pub error: Option<String>,
    /// How long one full frame takes to draw.
    pub frame_seconds: Option<f64>,
    /// The place that "Show" goes to next, for each row.
    pub next: [usize; KINDS],
    /// The row whose findings are listed one by one.
    pub(super) open: Option<usize>,
}

/// One row: its sentence, the findings, and whether they need a look before the film is written.
#[derive(Debug, PartialEq)]
struct Found {
    line: String,
    frames: Vec<i64>,
    messages: Vec<String>,
    look: bool,
}

/// What the rows say about the film itself.
pub struct Facts {
    rate: Rate,
    files: usize,
    captions: usize,
    sound: bool,
}

impl Facts {
    pub fn of(q: &Sequence, files: usize) -> Self {
        let of = |kind| q.tracks.iter().filter(move |t| t.kind == kind).map(|t| t.clips.len()).sum::<usize>();
        Facts { rate: q.settings.rate, files, captions: of(TrackKind::Caption), sound: crate::edits::has_sound(q) }
    }
}

/// The check also speaks to agents. Here the row has a button for what its last sentence asks.
fn said(i: &Issue) -> String {
    let text = i.message.as_str();
    [" Find it again in Footage.", " Cut to another camera there."].iter().find_map(|end| text.strip_suffix(end)).unwrap_or(text).to_string()
}

impl Checks {
    pub fn set(&mut self, issues: Vec<Issue>) {
        (self.issues, self.error) = (issues, None);
        if self.open.is_some_and(|k| !self.issues.iter().any(|i| kind(&i.kind) == k)) {
            self.open = None;
        }
    }

    /// `target` is the loudness the file is brought to. The film needs no look for that.
    fn found(&self, row: usize, facts: &Facts, target: Option<f64>) -> Found {
        let mine: Vec<&Issue> = self.issues.iter().filter(|i| kind(&i.kind) == row && !(i.kind == "loudness" && target.is_some())).collect();
        let mut frames: Vec<i64> = mine.iter().map(|i| i.frame).collect();
        frames.sort_unstable();
        frames.dedup();
        let line = match (mine.as_slice(), row) {
            ([], 0) if !facts.sound => format!("{}.", crate::edits::NO_SOUND),
            ([], 0) => match target {
                Some(t) => format!("Brought to {} when it is written. Nothing clips.", lufs(t)),
                // The check says nothing of a silent film either, so no loudness is claimed here.
                None => "No fault found. Nothing clips.".into(),
            },
            ([], 1) => "None, and no gaps.".into(),
            ([], 2) => match facts.files {
                0 => "None. The film uses no files.".into(),
                1 => "None. The one file is where the film expects it.".into(),
                2 => "None. Both files are where the film expects them.".into(),
                n => format!("None. All {n} files are where the film expects them."),
            },
            ([], 3) if facts.captions == 0 => "The film has none.".into(),
            ([], 3) => format!("{}, none past the edge, none too fast to read.", count(facts.captions, "line")),
            ([], _) => "No jumps, nothing out of step.".into(),
            ([one], _) => said(one),
            (many, _) => {
                let what = match row {
                    1 => "places".to_string(),
                    2 => "files".into(),
                    3 => format!("things in {}", count(facts.captions, "line")),
                    _ if mine.iter().any(|i| i.serious) => "things".into(),
                    // What the sum under the rows does not count is not called a thing to look at either.
                    _ => "hints".into(),
                };
                format!("{} {what}. The first is at {}.", many.len(), facts.rate.timecode(frames[0]))
            }
        };
        Found { line, frames, messages: mine.iter().map(|i| said(i)).collect(), look: mine.iter().any(|i| i.serious) }
    }

    /// How many rows need a look before the film is written.
    pub fn to_look_at(&self, facts: &Facts, target: Option<f64>) -> usize {
        (0..KINDS).filter(|r| self.found(*r, facts, target).look).count()
    }

    /// The line above the buttons.
    pub fn sum(&self, facts: &Facts, target: Option<f64>) -> String {
        if self.error.is_some() {
            return "The film was not checked".into();
        }
        if self.done.is_none() {
            return "Looking through the film".into();
        }
        match self.to_look_at(facts, target) {
            0 => match (0..KINDS).map(|r| self.found(r, facts, target).messages.len()).sum() {
                0 => "Nothing to look at first".into(),
                n => format!("Nothing to look at first, {}", count(n, "hint")),
            },
            n => format!("{} to look at first", count(n, "thing")),
        }
    }

    pub fn when(&self) -> String {
        match self.done {
            // The line above the buttons says that it runs.
            _ if self.running => String::new(),
            Some(at) if at.elapsed().as_secs() < 90 => "a moment ago".into(),
            Some(at) if at.elapsed().as_secs() < 5400 => format!("{} min ago", (at.elapsed().as_secs() + 30) / 60),
            Some(at) => format!("{} h ago", (at.elapsed().as_secs() + 1800) / 3600),
            None => String::new(),
        }
    }
}

pub fn lufs(l: f64) -> String {
    format!("\u{2212}{} LUFS", crate::ui::show_number(l.abs(), 1))
}

/// The places that "Show" marks on the strip.
struct Marked(Vec<i64>);

impl Global for Marked {}

pub fn mark(frames: Option<Vec<i64>>, cx: &mut App) {
    cx.set_global(Marked(frames.unwrap_or_default()));
    app(cx).update(cx, |_, cx| cx.notify());
}

pub fn marks(cx: &App) -> Vec<StripMark> {
    if app(cx).read(cx).frame.tool.as_deref() != Some("export") {
        return vec![];
    }
    cx.try_global::<Marked>().map_or(vec![], |m| m.0.iter().map(|f| StripMark { from: *f, to: *f, kind: MarkKind::Point }).collect())
}

/// Goes to a frame and shows it.
fn seek(frame: i64, cx: &mut App) {
    transport(cx).update(cx, |t, cx| t.seek(frame, cx));
    app(cx).update(cx, |_, cx| cx.emit(AppEvent::Reveal(frame)));
}

impl Export {
    /// Marks the places of a row on the strip and goes to the next of them.
    fn show_place(&mut self, row: usize, frames: &[i64], cx: &mut Context<Self>) {
        let Some(frame) = frames.get(self.checks.next[row] % frames.len().max(1)).copied() else { return };
        self.checks.next[row] += 1;
        mark(Some(frames.to_vec()), cx);
        seek(frame, cx);
        cx.notify();
    }

    pub(super) fn checks_part(&self, facts: &Facts, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let c = &self.checks;
        if let Some(e) = &c.error {
            return s.body.on(div()).text_color(t.dim).child(e.clone()).into_any_element();
        }
        // The line above the buttons says that it is looking.
        if c.done.is_none() {
            return div().into_any_element();
        }
        let rows: Vec<AnyElement> = (0..KINDS).map(|row| self.check_row(row, c.found(row, facts, self.loudness), window, cx)).collect();
        v().gap(px(2.)).children(rows).into_any_element()
    }

    fn check_row(&self, row: usize, f: Found, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let any = !f.messages.is_empty();
        let open = any && self.checks.open == Some(row);
        let id = nth("check", row as u64);
        let (focus, by_key) = key_focus(&id, window, cx);
        let fix = match row {
            0 if self.loudness.is_none() && self.checks.issues.iter().any(|i| i.kind == "loudness") => Some(
                button("set-level", format!("Bring to {}", lufs(-14.)))
                    .tip("The film stays as it is. The file is written at this loudness.")
                    .on_click(cx.listener(|e, _, _, cx| e.change(cx, |e| e.loudness = Some(-14.)))),
            ),
            2 if any => Some(button("find", "Find files").on_click(|_, window, cx| files::relink_folder(window, cx))),
            3 if any => Some(button("words", "Words").command("open.words")),
            _ => None,
        };
        let frames = f.frames.clone();
        // A file that is missing has no place of its own to show before it is found.
        let show = any.then(|| button("show", "Show").tip("Marks the places on the strip").on_click(cx.listener(move |e, _, _, cx| e.show_place(row, &frames, cx))));
        let words = v()
            .flex_1()
            .min_w_0()
            .child(s.body.on(div()).truncate().text_color(t.text).child(TITLES[row]))
            .child(s.label.on(div()).text_color(if f.look { t.text } else { t.dim }).when(!open && !f.look, |d| d.line_clamp(2)).child(f.line));
        let head = h()
            .id(id)
            .relative()
            .w_full()
            .items_start()
            .gap(px(8.))
            .px(px(8.))
            .py(px(4.))
            .rounded(R_BTN)
            .when(any, |d| {
                d.key_context(control_context())
                    .track_focus(&focus)
                    .hover(|s| s.bg(t.raise))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |e, ev, _, cx| {
                        if presses(ev) {
                            e.checks.open = (e.checks.open != Some(row)).then_some(row);
                            cx.notify();
                        }
                    }))
            })
            .when(any && by_key, |d| d.child(outline(R_BTN, window, cx)))
            .child(div().flex_none().pt(px(2.)).child(icon(if f.look { "alert-circle" } else if any { "info" } else { "check" }, 16., if f.look { t.text } else { t.dim })))
            .child(words)
            // A press on a button is not a press on the row.
            .child(h().flex_none().gap(px(4.)).on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()).children(fix).children(show));
        if !open || f.messages.len() < 2 {
            return head.into_any_element();
        }
        const MOST: usize = 40;
        let rest = f.messages.len().saturating_sub(MOST);
        let list = f.messages.into_iter().take(MOST).map(|m| s.label.on(div()).text_color(t.dim).child(m));
        v().child(head)
            .child(v().pl(px(32.)).pr(px(8.)).pb(px(6.)).gap(px(4.)).children(list).when(rest > 0, |d| d.child(s.label.on(div()).text_color(t.faint).child(format!("and {rest} more")))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(kind: &str, frame: i64, serious: bool) -> Issue {
        Issue { frame, kind: kind.into(), message: format!("{kind} at {frame}"), serious }
    }

    const FACTS: Facts = Facts { rate: Rate::new(25, 1), files: 100, captions: 37, sound: true };

    #[test]
    fn findings_come_together_in_rows() {
        let mut c = Checks { done: Some(Instant::now()), ..Default::default() };
        c.set(vec![issue("flash_frame", 500, true), issue("black", 25, true), issue("caption_long", 3, false)]);
        let black = c.found(1, &FACTS, None);
        assert_eq!((black.line.as_str(), black.frames.as_slice(), black.look), ("2 places. The first is at 00:00:01:00.", &[25, 500][..], true));
        // One finding says itself what it is, and a hint does not count.
        assert_eq!(c.found(3, &FACTS, None).line, "caption_long at 3");
        assert_eq!(c.sum(&FACTS, None), "1 thing to look at first");
        c.set(vec![issue("jump", 10, false), issue("jump", 30, false)]);
        assert_eq!(c.found(4, &FACTS, None).line, "2 hints. The first is at 00:00:00:10.");
        assert_eq!(c.sum(&FACTS, None), "Nothing to look at first, 2 hints");
        assert_eq!(c.found(2, &FACTS, None).line, "None. All 100 files are where the film expects them.");
    }

    #[test]
    fn a_film_that_is_brought_to_a_loudness_needs_no_look_for_it() {
        let mut c = Checks { done: Some(Instant::now()), ..Default::default() };
        c.set(vec![issue("loudness", 0, true)]);
        assert_eq!(c.to_look_at(&FACTS, None), 1);
        assert_eq!(c.sum(&FACTS, Some(-14.)), "Nothing to look at first");
        c.set(vec![]);
        assert_eq!(c.found(0, &FACTS, None).line, "No fault found. Nothing clips.");
        c.set(vec![issue("loudness", 0, true)]);
        assert_eq!(c.found(0, &FACTS, Some(-14.)).line, "Brought to \u{2212}14 LUFS when it is written. Nothing clips.");
    }
}
