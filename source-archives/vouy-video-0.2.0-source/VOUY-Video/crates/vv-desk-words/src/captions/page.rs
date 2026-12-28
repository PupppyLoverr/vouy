//! The tool Words: the words of the film in columns, to cut the film by them and to correct them (6.6).

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Render, ScrollHandle, SharedString, Subscription, TextAlign, TextRun, Window, canvas, div, fill, font, linear_color_stop, linear_gradient, point, prelude::*, px,
};
use vv_core::query::{self, SpokenWord};
use vv_core::{Command, Id, Project};

use super::acts::{self, Cut, tracks, undoable};
use super::clean::Clean;
use super::make::{Made, Making};
use super::publish::Publish;
use super::sheet::{self, Head, Measure, Sheet, Text};
use super::text::{READABLE, caption_text, find, is_filler, replace_text};
use crate::commands::{Do, advise};
use crate::draw::{watch, wide};
use crate::forms;
use crate::hand::place::{CHOSEN_WORDS, CORRECTING, WORDS};
use crate::names::length_name;
use crate::state::{AppEvent, app, transport};
use crate::theme::{R_BTN, SANS, Sizes, Theme, Type};
use crate::ui::{GRID, GridMove, GridOpen, InputEvent, Item, Phase, Place, TextInput, button, command_key, field, h, icon_button, item, open_menu, scrollbar, submenu, v};

/// Which words the page shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum From {
    /// The captions of this track.
    Track(Id),
    /// The speech as it was heard.
    Heard,
}

/// The line that is written in.
struct Fix {
    line: usize,
    /// The caption it is, or none for speech as it was heard.
    clip: Option<Id>,
    /// What the field was given by the program, so that this is not taken for typing.
    given: String,
    input: Entity<TextInput>,
    _subs: Vec<Subscription>,
}

pub struct Words {
    pub focus: FocusHandle,
    pub search: Entity<TextInput>,
    pub making: Entity<Making>,
    pub clean: Entity<Clean>,
    pub publish: Entity<Publish>,
    /// The form that writes down the speech stands in the place of the words.
    pub asking: bool,
    pub cleaning: bool,
    pub publishing: bool,
    /// Captions of a few large words, not of whole lines.
    pub social: bool,
    /// How many files of the film nobody listened to.
    pub unheard: usize,
    pub from: From,
    pub text: Rc<Text>,
    pub heard: Arc<Vec<SpokenWord>>,
    /// Correct the text, not Cut the film.
    pub correct: bool,
    pub hits: Vec<Range<usize>>,
    /// The field for the words that take the place of those that were found.
    replace: Option<Entity<TextInput>>,
    /// Where the selection began, and where it goes to.
    sel: Option<(usize, usize)>,
    /// Where the arrows go on from when nothing is selected.
    last: usize,
    dragging: bool,
    now: Option<usize>,
    /// How long the lines are together, in seconds.
    said: f64,
    fix: Option<Fix>,
    /// The caption to write in as soon as it is there.
    wanted: Option<Id>,
    sheet: Rc<Sheet>,
    measure: Option<Measure>,
    step: f32,
    widths: HashMap<SharedString, f32>,
    widths_for: Option<Pixels>,
    room: Rc<Cell<Bounds<Pixels>>>,
    page: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
    seen: Option<(Arc<Project>, From)>,
    /// Opened since it was drawn last.
    fresh: bool,
    open: bool,
    reading: bool,
    again: bool,
    _keys: Subscription,
}

/// Whether nothing that the words come from changed.
fn same(a: &Project, b: &Project) -> bool {
    if std::ptr::eq(a, b) {
        return true;
    }
    let (s, q) = (a.active(), b.active());
    let tracks = |p: &vv_core::model::Sequence| p.tracks.iter().filter(|track| track.kind != vv_core::model::TrackKind::Video || !track.muted).cloned().collect::<Vec<_>>();
    let heard = |p: &Project| p.media.iter().filter_map(|m| m.transcript.clone()).collect::<Vec<_>>();
    let all = |x: Vec<Arc<_>>, y: Vec<Arc<_>>| x.len() == y.len() && x.iter().zip(&y).all(|(a, b)| Arc::ptr_eq(a, b));
    let (x, y) = (heard(a), heard(b));
    s.id == q.id && s.scenes == q.scenes && all(tracks(s), tracks(q)) && x.len() == y.len() && x.iter().zip(&y).all(|(a, b)| Arc::ptr_eq(a, b))
}

impl Words {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        super::set_current(cx);
        let search = cx.new(|cx| TextInput::new("Search the words", cx));
        crate::shelf::search_of("words", &search, cx);
        cx.subscribe_in(&search, window, |w: &mut Self, i, e: &InputEvent, window, cx| match e {
            InputEvent::Changed => w.look_for(i.read(cx).text().to_string(), cx),
            InputEvent::Submit(_) => w.to_hit(true, cx),
            // The words take the keys back, or Delete would remove the clip that is selected behind them.
            InputEvent::Cancel => window.focus(&w.focus, cx),
        })
        .detach();
        // The field takes Shift Enter for a new line, which it cannot have.
        let (me, input, handle) = (cx.weak_entity(), search.downgrade(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |e, window, cx| {
            let k = &e.keystroke;
            // Tab goes from what is looked for to what takes its place.
            if window.window_handle() == handle && k.key == "tab" && !k.modifiers.modified() && input.upgrade().is_some_and(|i| i.focus_handle(cx).is_focused(window)) {
                let next = me.upgrade().and_then(|w| w.read(cx).replace.clone());
                if let Some(next) = next {
                    next.update(cx, |i, cx| i.focus_all(window, cx));
                    cx.stop_propagation();
                }
                return;
            }
            if window.window_handle() != handle || k.key != "enter" || !k.modifiers.shift || k.modifiers.number_of_modifiers() > 1 {
                return;
            }
            if input.upgrade().is_some_and(|i| i.focus_handle(cx).is_focused(window)) {
                me.update(cx, |w, cx| w.to_hit(false, cx)).ok();
                cx.stop_propagation();
            }
        });
        let making = cx.new(Making::new);
        cx.observe(&making, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&making, |w: &mut Self, _, made: &Made, cx| {
            w.asking = false;
            w.set_from(From::Track(made.0), cx);
        })
        .detach();
        let clean = cx.new(Clean::new);
        cx.observe(&clean, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&clean, |w: &mut Self, _, _: &super::clean::Done, cx| {
            w.cleaning = false;
            cx.notify();
        })
        .detach();
        let publish = cx.new(Publish::new);
        cx.observe(&publish, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&publish, |w: &mut Self, _, _: &super::publish::Done, cx| w.show_words(cx)).detach();
        cx.subscribe(&app(cx), |w: &mut Self, _, e: &AppEvent, cx| match e {
            AppEvent::Opened => {
                (w.sel, w.now, w.wanted, w.seen) = (None, None, None, None);
                (w.asking, w.cleaning) = (false, false);
                w.end_publish(cx);
                w.from = first(cx);
                w.read(cx);
            }
            AppEvent::Changed { .. } | AppEvent::Media(_) => {
                w.read(cx);
                if w.publishing {
                    w.publish.update(cx, |p, cx| p.read(cx));
                }
            }
            _ => {}
        })
        .detach();
        cx.observe(&transport(cx), |w: &mut Self, _, cx| w.follow(cx)).detach();
        let mut w = Self {
            focus: cx.focus_handle(),
            search,
            making,
            clean,
            publish,
            asking: false,
            cleaning: false,
            publishing: false,
            social: false,
            unheard: 0,
            from: first(cx),
            text: Rc::default(),
            heard: Arc::default(),
            correct: false,
            hits: vec![],
            replace: None,
            sel: None,
            last: 0,
            dragging: false,
            now: None,
            said: 0.,
            fix: None,
            wanted: None,
            sheet: Rc::default(),
            measure: None,
            step: 18.,
            widths: HashMap::new(),
            widths_for: None,
            room: Rc::default(),
            page: Rc::default(),
            scroll: ScrollHandle::new(),
            seen: None,
            fresh: true,
            open: true,
            reading: false,
            again: false,
            _keys: keys,
        };
        w.read(cx);
        cx.observe(&app(cx), |w: &mut Self, s, cx| {
            let open = s.read(cx).frame.tool.as_deref() == Some(super::TOOL);
            w.fresh |= open && !w.open;
            w.open = open;
        })
        .detach();
        w
    }

    /// The words stand on the page, and no form in their place.
    pub fn words_stand(&self) -> bool {
        !self.asking && !self.cleaning && !self.publishing && !self.text.lines.is_empty()
    }

    fn end_publish(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.publishing) {
            self.publish.update(cx, |p, cx| p.clear(cx));
        }
    }

    pub fn show_words(&mut self, cx: &mut Context<Self>) {
        (self.asking, self.cleaning) = (false, false);
        self.end_publish(cx);
        cx.notify();
    }

    /// Opens the form that writes down the speech.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        self.end_fix(cx);
        (self.asking, self.cleaning) = (true, false);
        self.end_publish(cx);
        cx.notify();
    }

    pub fn clean_up(&mut self, cx: &mut Context<Self>) {
        self.end_fix(cx);
        (self.asking, self.cleaning) = (false, true);
        self.end_publish(cx);
        self.clean.update(cx, |c, cx| c.look(cx));
        cx.notify();
    }

    /// Opens the page with what an upload needs.
    pub fn for_the_upload(&mut self, cx: &mut Context<Self>) {
        self.end_fix(cx);
        (self.asking, self.cleaning, self.publishing) = (false, false, true);
        self.publish.update(cx, |p, cx| p.read(cx));
        cx.notify();
    }

    pub fn copy_all(&self, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.text.written()));
    }

    /// Shows other words.
    pub fn set_from(&mut self, from: From, cx: &mut Context<Self>) {
        if self.from != from {
            self.end_fix(cx);
            self.from = from;
            self.sel = None;
            self.scroll.set_offset(point(px(0.), px(0.)));
            self.read(cx);
        }
        cx.notify();
    }

    /// Reads the words of the film anew, on another thread. A long film is read in some milliseconds, and a value that
    /// is dragged does not wait for that.
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading {
            self.again = true;
            return;
        }
        let project = app(cx).read(cx).project.clone();
        if let From::Track(id) = self.from
            && !tracks(project.active()).any(|t| t.id == id)
        {
            self.from = first(cx);
        }
        // Captions that arrive in a film that had none are what one wants to see.
        if self.from == From::Heard && self.seen.as_ref().is_some_and(|s| tracks(s.0.active()).next().is_none()) {
            self.from = first(cx);
        }
        let from = self.from;
        if self.seen.as_ref().is_some_and(|s| s.1 == from && same(&s.0, &project)) {
            return;
        }
        self.reading = true;
        let film = project.clone();
        let library = app(cx).read(cx).session.folders().library().display().to_string();
        let work = cx.background_executor().spawn(async move {
            let s = film.active();
            let heard = query::spoken_words(&film, s);
            let text = match from {
                From::Track(id) => tracks(s).find(|t| t.id == id).map(|t| sheet::of_captions(s, t, &heard)).unwrap_or_default(),
                From::Heard => sheet::of_speech(s, &heard),
            };
            (text, heard, super::make::unheard(&film, s, &library).len())
        });
        cx.spawn(async move |me, cx| {
            let (text, heard, unheard) = work.await;
            me.update(cx, |w, cx| {
                w.reading = false;
                w.seen = Some((project, from));
                w.unheard = unheard;
                w.arrived(text, heard, cx);
                if std::mem::take(&mut w.again) {
                    w.read(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn arrived(&mut self, text: Text, heard: Vec<SpokenWord>, cx: &mut Context<Self>) {
        self.heard = Arc::new(heard);
        if text != *self.text {
            let kept = |i: usize| self.text.words.get(i).zip(text.words.get(i)).is_some_and(|(a, b)| a.text == b.text && a.start == b.start);
            self.sel = self.sel.filter(|s| kept(s.0) && kept(s.1));
            self.last = self.last.min(text.words.len().saturating_sub(1));
            self.text = Rc::new(text);
            self.measure = None;
        }
        let s = app(cx).read(cx);
        self.said = s.sequence().settings.rate.seconds(self.text.lines.iter().map(|l| l.end - l.start).sum());
        self.now = self.text.word_at(s.playhead(), s.sequence().settings.rate.fps());
        // The caption that is written in may have another place now, or none.
        if let Some(f) = &mut self.fix
            && f.clip.is_some()
        {
            match self.text.lines.iter().position(|l| l.clip == f.clip) {
                Some(i) => f.line = i,
                None => self.fix = None,
            }
        }
        self.search_again(cx);
        cx.notify();
    }

    /// "37 lines, said in 1:55".
    pub fn about(&self) -> String {
        let n = self.text.lines.len();
        if n == 0 {
            return String::new();
        }
        let long = length_name(self.said);
        if n == 1 { format!("1 line, said in {long}") } else { format!("{n} lines, said in {long}") }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let frame = transport(cx).read(cx).frame;
        let now = self.text.word_at(frame, app(cx).read(cx).sequence().settings.rate.fps());
        if now != self.now {
            self.now = now;
            if let Some(i) = now {
                self.reveal(i);
            }
            cx.notify();
        } else if !self.hits.is_empty() {
            cx.notify();
        }
    }

    // Searching.

    fn look_for(&mut self, _: String, cx: &mut Context<Self>) {
        self.search_again(cx);
        // The first hit from the playhead on comes into sight. The playhead stays until Enter.
        let at = app(cx).read(cx).playhead();
        if let Some(r) = self.hits.iter().find(|r| self.text.words[r.start].start >= at).or(self.hits.first()) {
            self.reveal(r.start);
        }
        cx.notify();
    }

    fn search_again(&mut self, cx: &App) {
        let words = self.search.read(cx).text().to_string();
        // While words are replaced only whole ones are found, and none that go on in the next caption.
        let whole = self.replace.is_some();
        self.hits = find(self.text.words.iter().map(|w| w.text.as_ref()), &words, whole);
        if whole && matches!(self.from, From::Track(_)) {
            let text = &self.text;
            self.hits.retain(|r| text.line_of(r.start) == text.line_of(r.end - 1));
        }
    }

    pub fn starts(&self) -> Vec<i64> {
        self.hits.iter().map(|r| self.text.words[r.start].start).collect()
    }

    /// What stands at the end of the search field.
    pub fn count(&self, cx: &App) -> Option<String> {
        (!self.search.read(cx).text().trim().is_empty()).then(|| sheet::say_hits(&self.starts(), app(cx).read(cx).playhead()))
    }

    /// Goes to the next hit after the playhead, or to the one before it. After the last comes the first.
    pub fn to_hit(&mut self, next: bool, cx: &mut Context<Self>) {
        let (starts, at) = (self.starts(), app(cx).read(cx).playhead());
        let to = if next { starts.iter().position(|s| *s > at).or(Some(0)) } else { starts.iter().rposition(|s| *s < at).or(starts.len().checked_sub(1)) };
        let Some(r) = to.and_then(|i| self.hits.get(i)).cloned() else { return };
        self.sel = Some((r.start, r.end - 1));
        self.go_to(r.start, cx);
    }

    fn go_to(&mut self, word: usize, cx: &mut Context<Self>) {
        let Some(w) = self.text.words.get(word) else { return };
        let start = w.start;
        self.last = word;
        self.reveal(word);
        transport(cx).update(cx, |t, cx| t.seek(start, cx));
        if let Some(id) = self.text.line_of(word).and_then(|l| self.text.lines[l].clip) {
            app(cx).update(cx, |s, cx| {
                if s.selection.clips != [id] {
                    s.set_clips(vec![id], cx)
                }
            });
        }
        cx.notify();
    }

    /// Scrolls the column of a word into sight.
    fn reveal(&self, word: usize) {
        let Some(l) = self.text.line_of(word) else { return };
        let Some((spot, _)) = self.sheet.lines.get(l) else { return };
        let (view, now) = (f32::from(self.scroll.bounds().size.width), -f32::from(self.scroll.offset().x));
        if view > 0. && (spot.x < now - 1. || spot.x + spot.w > now + view + 1.) {
            let most = (self.sheet.width - view).max(0.);
            self.scroll.set_offset(point(px(-spot.x.min(most)), px(0.)));
        }
    }

    // Choosing.

    fn range(&self) -> Option<Range<usize>> {
        self.sel.map(|(a, b)| a.min(b)..a.max(b) + 1)
    }

    fn choose(&mut self, word: usize, grow: bool, cx: &mut Context<Self>) {
        self.sel = Some(match self.sel {
            Some((a, _)) if grow => (a, word),
            _ => (word, word),
        });
        if grow {
            self.last = word;
            self.reveal(word);
            cx.notify();
        } else {
            self.go_to(word, cx);
        }
    }

    fn arrow(&mut self, m: &GridMove, cx: &mut Context<Self>) {
        let n = self.text.words.len();
        if n == 0 {
            return;
        }
        let now = self.sel.map(|s| s.1).or(self.now).unwrap_or(self.last).min(n - 1);
        // In a line that is read from the right, Left is onward.
        let right = self.text.line_of(now).is_some_and(|l| sheet::is_from_the_right(self.text.words[self.text.lines[l].words.clone()].iter().map(|w| w.text.as_ref())));
        let to = if m.1 != 0 {
            self.sheet.step(&self.text, now, m.1 > 0)
        } else {
            now.checked_add_signed(if right { -m.0 } else { m.0 }).filter(|i| *i < n)
        };
        if let Some(to) = to.or(self.sel.is_none().then_some(now)) {
            self.choose(to, m.2, cx);
        }
    }

    // Cutting.

    fn cut(&mut self, close: bool, cx: &mut Context<Self>) {
        let Some(r) = self.range() else { return };
        let cut = self.cut_of(&r, close, cx);
        self.last = r.start;
        self.sel = None;
        cx.notify();
        acts::cut_words(cut, r.len(), cx);
    }

    /// The stretch of the film that goes with some words. The breath after them goes too, but not a long pause.
    fn cut_of(&self, r: &Range<usize>, close: bool, cx: &App) -> Cut {
        let w = &self.text.words;
        let rate = app(cx).read(cx).sequence().settings.rate;
        let (from, end) = (w[r.start].start, w[r.end - 1].end);
        let next = w.get(r.end).map(|n| n.start).filter(|n| *n >= end && *n - end < rate.frames(0.35)).unwrap_or(end);
        let heard = w[r.clone()].iter().map(|w| w.heard).collect::<Option<Vec<_>>>();
        let track = if let From::Track(id) = self.from { Some(id) } else { None };
        Cut { from, to: next.max(from + 1), heard, close, track, said: track.map(|_| r.clone()) }
    }

    fn new_caption(&mut self, word: usize, cx: &mut Context<Self>) {
        let line = self.text.line_of(word);
        match line.and_then(|l| self.text.lines[l].clip) {
            Some(id) => {
                if self.text.lines[line.unwrap()].words.start == word {
                    return advise("This word is the first of its caption already.", cx);
                }
                acts::split(id, self.text.words[word].start, cx);
            }
            None => advise("These words are not captions yet. Make captions first.", cx),
        }
    }

    /// Splits the caption at the chosen word, or the selected one at the playhead.
    pub fn split(&mut self, cx: &mut Context<Self>) {
        let s = app(cx).read(cx);
        let at = s.playhead();
        let word = self.sel.map(|x| x.0).or(self.text.word_at(at, s.sequence().settings.rate.fps()));
        let Some(word) = word else { return advise("Move the playhead over a caption first.", cx) };
        let first = self.text.line_of(word).is_some_and(|l| self.text.lines[l].words.start == word);
        match self.text.line_of(word).and_then(|l| self.text.lines[l].clip).filter(|_| first) {
            // From the first word on there is only the middle to split at.
            Some(id) => {
                let l = &self.text.lines[self.text.line_of(word).unwrap()];
                acts::split(id, (l.start + l.end) / 2, cx);
            }
            None => self.new_caption(word, cx),
        }
    }

    pub fn merge(&mut self, cx: &mut Context<Self>) {
        let word = self.sel.map(|x| x.0).or(self.now).unwrap_or(self.last);
        match self.text.line_of(word).and_then(|l| self.text.lines[l].clip) {
            Some(id) => acts::merge(id, cx),
            None => advise("Select a caption first.", cx),
        }
    }

    pub fn add(&mut self, cx: &mut Context<Self>) {
        let track = if let From::Track(id) = self.from { Some(id) } else { acts::shown(app(cx).read(cx).sequence()).map(|t| t.id) };
        self.wanted = acts::add(track, cx);
        self.asking = false;
        self.correct = true;
        if let Some(track) = track.or_else(|| acts::shown(app(cx).read(cx).sequence()).map(|t| t.id)) {
            self.set_from(From::Track(track), cx);
        }
    }

    /// How many captions are gone before most people have read them.
    pub fn too_fast(&self) -> usize {
        self.text.lines.iter().filter(|l| l.speed > READABLE).count()
    }

    pub fn next_fast(&mut self, cx: &mut Context<Self>) {
        let n = self.text.lines.len();
        let from = self.sel.and_then(|s| self.text.line_of(s.0)).map_or(0, |l| l + 1);
        if let Some(l) = (0..n).map(|k| (from + k) % n).find(|l| self.text.lines[*l].speed > READABLE) {
            let r = self.text.lines[l].words.clone();
            self.go_to(r.start, cx);
            self.sel = Some((r.start, r.end - 1));
        }
    }

    // Correcting.

    pub fn set_correct(&mut self, on: bool, cx: &mut Context<Self>) {
        self.end_fix(cx);
        self.correct = on;
        cx.notify();
    }

    /// Opens a line to write in it.
    fn open_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.end_fix(cx);
        let Some(l) = self.text.lines.get(line).cloned() else { return };
        let text = match l.clip.and_then(|id| app(cx).read(cx).sequence().find_clip(id).map(|c| caption_text(c.1))) {
            Some(t) => t.split_whitespace().collect::<Vec<_>>().join(" "),
            None => self.text.line_text(line),
        };
        let rows = self.rows_of(line);
        let input = cx.new(|cx| {
            let i = TextInput::new("Words", cx).with_text(text.clone());
            if rows > 1 { i.multiline().submit_on_enter().rows(rows) } else { i }
        });
        let typed = cx.subscribe_in(&input, window, |w: &mut Self, i, e: &InputEvent, window, cx| match e {
            InputEvent::Changed => {
                let text = i.read(cx).text().to_string();
                w.typed(text, cx);
            }
            InputEvent::Submit(_) => {
                let next = w.fix.as_ref().map(|f| f.line + 1);
                w.end_fix(cx);
                match next.filter(|n| *n < w.text.lines.len()) {
                    Some(n) => w.open_line(n, window, cx),
                    None => window.focus(&w.focus, cx),
                }
            }
            InputEvent::Cancel => {
                w.give_up(cx);
                window.focus(&w.focus, cx);
            }
        });
        let me = input.entity_id();
        let left = cx.on_blur(&input.focus_handle(cx), window, move |w, _, cx| {
            if w.fix.as_ref().is_some_and(|f| f.input.entity_id() == me) {
                w.end_fix(cx)
            }
        });
        input.update(cx, |i, cx| i.focus_over(window, cx));
        self.sel = None;
        self.go_to(l.words.start, cx);
        self.fix = Some(Fix { line, clip: l.clip, given: text, input, _subs: vec![typed, left] });
        cx.notify();
    }

    fn rows_of(&self, line: usize) -> usize {
        self.sheet.lines.get(line).map_or(1, |l| (l.1 / self.step).round().max(1.) as usize)
    }

    fn typed(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(f) = &mut self.fix else { return };
        if text == f.given {
            return;
        }
        f.given = text.clone();
        // An empty caption would vanish from the picture while it is written again, so it waits for the first letter.
        if let Some(clip) = f.clip.filter(|_| !text.trim().is_empty()) {
            app(cx).update(cx, |s, cx| _ = s.slide("Correct a caption", vec![Command::SetCaptionText { clip, text }], Phase::Live, cx));
        }
    }

    fn give_up(&mut self, cx: &mut Context<Self>) {
        if self.fix.take().is_some_and(|f| f.clip.is_some()) {
            app(cx).update(cx, |s, cx| _ = s.slide("Correct a caption", vec![], Phase::Cancel, cx));
        }
        cx.notify();
    }

    /// Keeps what was written as one step.
    pub fn end_fix(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.fix.take() else { return };
        cx.notify();
        if f.clip.is_some() {
            return app(cx).update(cx, |s, cx| s.end_slide(cx));
        }
        let Some(l) = self.text.lines.get(f.line).map(|l| l.words.clone()).filter(|r| r.end <= self.heard.len()) else { return };
        let list = acts::rewrite(&self.heard, l, f.input.read(cx).text(), &app(cx).read(cx).project);
        if !list.is_empty() {
            app(cx).update(cx, |s, cx| _ = s.edit_all("Correct the words", list, cx));
        }
    }

    // Finding and replacing.

    pub fn find_and_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.asking, self.cleaning) = (false, false);
        self.end_publish(cx);
        if self.replace.is_none() {
            let input = cx.new(|cx| TextInput::new("Replace with", cx));
            cx.subscribe(&input, |w: &mut Self, _, e: &InputEvent, cx| {
                if let InputEvent::Submit(_) = e {
                    w.put_in(false, cx)
                }
            })
            .detach();
            self.replace = Some(input);
            self.search_again(cx);
        }
        self.search.update(cx, |i, cx| i.focus_all(window, cx));
        cx.notify();
    }

    /// Replaces the hit at the playhead, or every hit.
    fn put_in(&mut self, all: bool, cx: &mut Context<Self>) {
        let Some(with) = self.replace.as_ref().map(|i| i.read(cx).text().to_string()) else { return };
        let looking = self.search.read(cx).text().trim().to_string();
        let one = sheet::place_of(&self.starts(), app(cx).read(cx).playhead()).unwrap_or(1) - 1;
        let hits: Vec<Range<usize>> = if all { self.hits.clone() } else { self.hits.get(one).cloned().into_iter().collect() };
        let s = app(cx);
        let list: Vec<Command> = match self.from {
            From::Heard => acts::write(&self.heard, &hits, &with, true, &s.read(cx).project),
            From::Track(_) => {
                let mut lines: Vec<usize> = hits.iter().filter_map(|r| self.text.line_of(r.start)).collect();
                lines.dedup();
                let q = s.read(cx).sequence();
                lines
                    .into_iter()
                    .filter_map(|l| {
                        let l = &self.text.lines[l];
                        // Of several places in one caption the one that is meant.
                        let nth = hits.first().filter(|_| !all).map(|h| self.hits.iter().filter(|r| r.start >= l.words.start && r.start < h.start).count());
                        let text = replace_text(&caption_text(q.find_clip(l.clip?)?.1), &looking, &with, nth)?;
                        (!text.trim().is_empty()).then_some(Command::SetCaptionText { clip: l.clip?, text })
                    })
                    .collect()
            }
        };
        let n = hits.len();
        if list.is_empty() {
            return;
        }
        if s.update(cx, |s, cx| s.edit_all("Replace words", list, cx)).is_none() {
            return;
        }
        if !all {
            // On to the next one, once the new text was read.
            let me = cx.entity();
            cx.defer(move |cx| me.update(cx, |w, cx| w.to_hit(true, cx)));
        } else {
            undoable(if n == 1 { "One place was changed.".to_string() } else { format!("{n} places were changed.") }, cx);
        }
    }

    // Speakers, copying, menus.

    fn speakers(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for l in &self.text.lines {
            if !l.speaker.is_empty() && !out.contains(&l.speaker) {
                out.push(l.speaker.clone());
            }
        }
        out
    }

    /// The lines around this one that one person says.
    fn turn_of(&self, line: usize) -> Range<usize> {
        let l = &self.text.lines;
        let same = |i: &usize| l[*i].speaker == l[line].speaker;
        let a = (0..line).rev().take_while(same).last().unwrap_or(line);
        let z = (line..l.len()).take_while(same).last().unwrap_or(line);
        l[a].words.start..l[z].words.end
    }

    fn name_speaker(&mut self, line: usize, name: &str, whole: bool, cx: &mut Context<Self>) {
        let old = self.text.lines[line].speaker.clone();
        let words = if whole { 0..self.heard.len() } else { self.turn_of(line) };
        let list = acts::name_speaker(&self.heard, words, name.trim(), whole.then_some(old.as_str()), &app(cx).read(cx).project);
        if !list.is_empty() {
            app(cx).update(cx, |s, cx| _ = s.edit_all("Name a speaker", list, cx));
        }
    }

    fn speaker_items(&self, line: usize, cx: &mut Context<Self>) -> Vec<Item> {
        let (me, now) = (cx.entity(), self.text.lines[line].speaker.clone());
        let ask = |whole: bool| {
            let (me, now) = (me.clone(), now.clone());
            move |window: &mut Window, cx: &mut App| {
                let me = me.clone();
                let title = if whole { "Rename the speaker" } else { "Name the speaker" };
                forms::ask(title, "Name", if whole { &now } else { "" }, "Save", window, cx, move |name, _, cx| me.update(cx, |w, cx| w.name_speaker(line, &name, whole, cx)))
            }
        };
        let mut items: Vec<Item> = vec![];
        for s in self.speakers() {
            let (me, name) = (me.clone(), s.clone());
            items.push(item(s.clone(), move |_, cx| me.update(cx, |w, cx| w.name_speaker(line, &name, false, cx))).checked(s == now).into());
        }
        if !items.is_empty() {
            items.push(Item::Line);
        }
        items.push(item("New name", ask(false)).into());
        if !now.is_empty() {
            items.push(item(format!("Rename {now} everywhere"), ask(true)).into());
        }
        items
    }

    fn copy(&self, r: Range<usize>, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.text.words_of(r)));
    }

    /// What can be done with the chosen words (picture 22).
    fn menu(&mut self, word: usize, at: Place, window: &mut Window, cx: &mut Context<Self>) {
        if !self.range().is_some_and(|r| r.contains(&word)) {
            self.sel = Some((word, word));
            self.last = word;
        }
        let Some(r) = self.range() else { return };
        let line = self.text.line_of(word).unwrap_or(0);
        let rate = app(cx).read(cx).sequence().settings.rate;
        let c = self.cut_of(&r, true, cx);
        let me = cx.entity();
        let act = |f: fn(&mut Self, usize, &mut Window, &mut Context<Self>), n: usize| {
            let me = me.clone();
            move |window: &mut Window, cx: &mut App| me.update(cx, |w, cx| f(w, n, window, cx))
        };
        let key = |id: &str, cx: &App| command_key(id, cx).unwrap_or_default();
        let is_caption = self.text.lines[line].clip.is_some();
        let not_yet = (!is_caption).then(|| SharedString::from("These words are not captions yet"));
        let first = (self.text.lines[line].words.start == r.start).then(|| SharedString::from("It is the first word of its caption"));
        let mut items: Vec<Item> = vec![
            item(format!("Cut {:.1} s, and close the gap", rate.seconds(c.to - c.from)), act(|w, _, _, cx| w.cut(true, cx), 0)).keys(key("edit.ripple_delete", cx)).into(),
            item("Cut, and leave the gap", act(|w, _, _, cx| w.cut(false, cx), 0)).keys(key("edit.delete", cx)).into(),
            item("Start a new caption here", act(|w, n, _, cx| w.new_caption(n, cx), r.start)).keys("Enter").off(not_yet.clone().or(first)).into(),
        ];
        if is_caption {
            items.push(item("Join it with the next caption", act(|w, _, _, cx| w.merge(cx), 0)).into());
        }
        items.push(Item::Line);
        items.push(item("Correct the text", act(|w, l, window, cx| {
            w.correct = true;
            w.open_line(l, window, cx)
        }, line)).into());
        items.push(item("Copy", act(|w, _, _, cx| if let Some(r) = w.range() { w.copy(r, cx) }, 0)).keys(key("edit.copy", cx)).into());
        if let Some(p) = r.start.checked_sub(1).filter(|p| self.text.words[*p].pause.is_some()) {
            items.push(item(format!("Cut the pause before it, {}", sheet::pause_mark(self.text.words[p].pause.unwrap_or(0.))), act(|w, p, _, cx| w.cut_pause(p, cx), p)).into());
        }
        if self.from == From::Heard {
            items.push(submenu("Who says this", None, self.speaker_items(line, cx)));
        }
        open_menu(at, items, window, cx);
        cx.notify();
    }

    /// Cuts the silence after a word.
    fn cut_pause(&mut self, word: usize, cx: &mut Context<Self>) {
        let w = &self.text.words;
        if let Some((a, b)) = w.get(word).zip(w.get(word + 1)) {
            acts::cut_pause(a.end, b.start, cx);
        }
    }

    fn act(&mut self, a: &Do, window: &mut Window, cx: &mut Context<Self>) {
        match (a.0, self.range()) {
            ("edit.delete", Some(_)) => self.cut(false, cx),
            ("edit.ripple_delete", Some(_)) => self.cut(true, cx),
            ("edit.cut", Some(r)) => {
                self.copy(r, cx);
                self.cut(true, cx);
            }
            ("edit.copy", Some(r)) => self.copy(r, cx),
            ("edit.select_all", _) if !self.text.words.is_empty() => {
                self.sel = Some((0, self.text.words.len() - 1));
                cx.notify();
            }
            ("edit.select_none" | "edit.deselect", Some(_)) => {
                self.sel = None;
                cx.notify();
            }
            // While the words hold the keys, a press without words must not remove the clip behind them.
            ("edit.delete" | "edit.ripple_delete", None) => advise("Select words first.", cx),
            _ => {
                let _ = window;
                cx.propagate()
            }
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.sel.map(|s| s.0.min(s.1)).or(self.now).unwrap_or(self.last);
        if self.correct {
            if let Some(l) = self.text.line_of(at) {
                self.open_line(l, window, cx);
            }
        } else if self.sel.is_some() || self.now.is_some() {
            self.new_caption(at, cx);
        }
    }

    // Drawing.

    fn point(&self, at: gpui::Point<Pixels>) -> (f32, f32) {
        let o = self.page.get().origin;
        ((at.x - o.x).into(), (at.y - o.y).into())
    }

    fn pressed(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.point(e.position);
        // The page would take the keys back from a field or a menu that this press opens.
        window.prevent_default();
        if self.correct {
            let line = self.sheet.line_near(x, y);
            return match line {
                Some(l) if self.fix.as_ref().is_none_or(|f| f.line != l) => {
                    self.open_line(l, window, cx);
                    // The field stands where the words stood, so the same press puts the caret between the letters.
                    let e = e.clone();
                    window.on_next_frame(move |window, _| {
                        window.on_next_frame(move |window, cx| {
                            window.dispatch_event(gpui::PlatformInput::MouseDown(e.clone()), cx);
                            let up = gpui::MouseUpEvent { button: e.button, position: e.position, modifiers: e.modifiers, click_count: 1 };
                            window.dispatch_event(gpui::PlatformInput::MouseUp(up), cx);
                        })
                    });
                }
                Some(_) => {}
                None => window.focus(&self.focus, cx),
            };
        }
        window.focus(&self.focus, cx);
        if let Some(p) = self.sheet.pauses.iter().find(|p| x >= p.1.x && x < p.1.x + p.1.w && y >= p.1.y && y < p.1.y + self.step).map(|p| p.0) {
            let (me, say) = (cx.entity(), sheet::pause_mark(self.text.words[p].pause.unwrap_or(0.)));
            let items = vec![item(format!("Cut this pause, {say}"), move |_, cx| me.update(cx, |w, cx| w.cut_pause(p, cx))).into()];
            return open_menu_at(e.position, items, window, cx);
        }
        if let Some((line, ..)) = self.sheet.heads.iter().find(|(_, head, s)| matches!(head, Head::Speaker(_)) && y >= s.y && y < s.y + self.step && x >= s.x && x < s.x + s.w) {
            let items = self.speaker_items(*line, cx);
            return open_menu_at(e.position, items, window, cx);
        }
        match self.sheet.word_near(&self.text, x, y, self.step) {
            Some((i, _)) if e.click_count == 2 => {
                // Two presses take the whole line.
                if let Some(l) = self.text.line_of(i) {
                    let r = self.text.lines[l].words.clone();
                    self.sel = Some((r.start, r.end - 1));
                    cx.notify();
                }
            }
            Some((i, _)) => {
                self.choose(i, e.modifiers.shift, cx);
                self.dragging = true;
            }
            None => {
                self.sel = None;
                cx.notify();
            }
        }
    }

    fn dragged(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.dragging || e.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let (x, y) = self.point(e.position);
        if let (Some((i, _)), Some((a, b))) = (self.sheet.word_near(&self.text, x, y, self.step), self.sel)
            && b != i
        {
            self.sel = Some((a, i));
            cx.notify();
        }
    }

    /// Sets the page again when the words or the room are others.
    fn lay_out(&mut self, z: &Sizes, window: &Window) {
        let room = self.room.get().size;
        let (kind, small) = (z.body, z.small);
        if self.widths_for != Some(kind.size) {
            self.widths.clear();
            self.widths_for = Some(kind.size);
        }
        self.step = f32::from(kind.line);
        let m = Measure {
            width: room.width.into(),
            height: (f32::from(room.height)).max(self.step * 2.),
            least: 330.,
            between: 28.,
            time: 44.,
            step: self.step,
            air: if small { 3. } else { 5. },
            above: if small { 10. } else { 14. },
            space: kind.size.as_f32() * 0.27,
            peek: 0.,
        };
        if self.measure == Some(m) || m.width < 50. {
            return;
        }
        let widths = &mut self.widths;
        let mut measure = |w: &str| {
            if let Some(n) = widths.get(w) {
                return *n;
            }
            let n = wide(w.to_string(), &kind, window);
            widths.insert(w.to_string().into(), n);
            n
        };
        let mut page = sheet::set(&self.text, &m, &mut measure);
        // More than fits: the beginning of the next column shows and fades out, so that one sees there is more.
        if page.columns.len() > m.across() {
            page = sheet::set(&self.text, &Measure { peek: m.between + m.time + PEEK, ..m }, &mut measure);
        }
        self.sheet = Rc::new(page);
        self.measure = Some(m);
    }

    fn columns(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        self.lay_out(&z, window);
        if let Some(id) = self.wanted
            && let Some(l) = self.text.lines.iter().position(|l| l.clip == Some(id))
        {
            self.wanted = None;
            let me = cx.entity();
            window.on_next_frame(move |window, cx| me.update(cx, |w, cx| w.open_line(l, window, cx)));
        }
        let (view, off) = (f32::from(self.room.get().size.width), -f32::from(self.scroll.offset().x));
        let picked = self.range();
        let inks = Inks { t, picked, step: self.step, hits: &self.hits, now: self.now, heard: self.from == From::Heard, open: self.fix.as_ref().map(|f| f.line) };
        let marks = marks(&self.text, &self.sheet, (off - 40., off + view + 40.), &inks, app(cx).read(cx).sequence().settings.rate);
        let (page, kind, step) = (self.page.clone(), z.body, self.step);
        let drawn = canvas(move |b, _, _| page.set(b), move |b, _, window, cx| paint(marks, b, &kind, step, window, cx)).absolute().size_full();
        let fix = self.fix.as_ref().and_then(|f| {
            let (s, tall) = *self.sheet.lines.get(f.line)?;
            let time = self.measure.map_or(0., |m| m.time);
            Some(div().absolute().left(px(s.x + time - 9.)).top(px(s.y - 6.)).w(px(s.w - time + 9.)).min_h(px(tall + 12.)).child(field(&f.input).side()))
        });
        let wide = self.sheet.width.max(1.);
        div()
            .size_full()
            .relative()
            .child(
                div().id("words").size_full().overflow_x_scroll().track_scroll(&self.scroll).child(
                    div()
                        .relative()
                        .h_full()
                        .w(px(wide))
                        .cursor(gpui::CursorStyle::IBeam)
                        .on_mouse_down(MouseButton::Left, cx.listener(|w, e: &MouseDownEvent, window, cx| w.pressed(e, window, cx)))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|w, e: &MouseDownEvent, window, cx| {
                                let (x, y) = w.point(e.position);
                                window.prevent_default();
                                window.focus(&w.focus, cx);
                                if let Some((i, _)) = w.sheet.word_near(&w.text, x, y, w.step) {
                                    w.menu(i, Place::At(e.position), window, cx);
                                }
                            }),
                        )
                        .on_mouse_move(cx.listener(|w, e: &MouseMoveEvent, _, cx| w.dragged(e, cx)))
                        .child(drawn)
                        .children(fix),
                ),
            )
            .when(wide - off - view > 1., |d| {
                let clear = Hsla { a: 0., ..t.bg };
                let fade = linear_gradient(270., linear_color_stop(t.bg, 0.), linear_color_stop(clear, 1.));
                d.child(div().absolute().top_0().right_0().h_full().w(px(PEEK)).bg(fade))
            })
            .child(scrollbar("words-bar", &self.scroll, true))
            .into_any_element()
    }

    /// The row that puts other words in the place of those that were found.
    fn replacing(&self, input: &Entity<TextInput>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let none = self.hits.is_empty().then(|| SharedString::from("Search for the words to replace first"));
        h().flex_none()
            .pb(px(10.))
            .gap(px(6.))
            .child(div().w(px(260.)).child(field(input)))
            .child(button("one", "Replace").off(none.clone()).on_click(cx.listener(|w, _, _, cx| w.put_in(false, cx))))
            .child(button("all", "Replace all").ghost().off(none).on_click(cx.listener(|w, _, _, cx| w.put_in(true, cx))))
            .child(icon_button("close", "x").tip("Close").on_click(cx.listener(|w, _, _, cx| {
                w.replace = None;
                w.search_again(cx);
                cx.notify();
            })))
    }
}

/// How much of the words of the next column is seen.
const PEEK: f32 = 64.;

fn open_menu_at(at: gpui::Point<Pixels>, items: Vec<Item>, window: &mut Window, cx: &mut App) {
    open_menu(Place::At(at), items, window, cx);
}

/// What the page begins with: the captions that are seen, or the speech when there are none.
fn first(cx: &App) -> From {
    acts::shown(app(cx).read(cx).sequence()).map_or(From::Heard, |t| From::Track(t.id))
}

/// One thing to draw.
enum Mark {
    Ground { x: f32, y: f32, w: f32, color: Hsla },
    Under { x: f32, y: f32, w: f32, color: Hsla },
    Words { x: f32, y: f32, text: SharedString, weight: FontWeight, color: Hsla, number: bool },
}

struct Inks<'a> {
    t: Theme,
    picked: Option<Range<usize>>,
    step: f32,
    hits: &'a [Range<usize>],
    now: Option<usize>,
    heard: bool,
    /// The line that is written in is drawn by its field.
    open: Option<usize>,
}

fn marks(text: &Text, sheet: &Sheet, (from, to): (f32, f32), k: &Inks, rate: vv_core::Rate) -> Vec<Mark> {
    let t = &k.t;
    let normal = FontWeight::NORMAL;
    let mut under = vec![];
    let mut out = vec![];
    let near = k.now.and_then(|n| text.line_of(n));
    let there = |x: f32, w: f32| x + w >= from && x <= to;
    for (_, h, s) in sheet.heads.iter().filter(|h| there(h.2.x, h.2.w)) {
        let (name, weight, color) = match h {
            Head::Scene(n) => (n, FontWeight::MEDIUM, t.text),
            Head::Speaker(n) => (n, FontWeight::MEDIUM, t.dim),
        };
        out.push(Mark::Words { x: s.x, y: s.y, text: name.clone(), weight, color, number: false });
    }
    for (i, s) in sheet.pauses.iter().filter(|p| there(p.1.x, p.1.w)) {
        out.push(Mark::Words { x: s.x, y: s.y, text: sheet::pause_mark(text.words[*i].pause.unwrap_or(0.)).into(), weight: normal, color: t.faint, number: false });
    }
    for c in &sheet.columns {
        let x = sheet.lines[c.start].0;
        if !there(x.x, x.w) {
            continue;
        }
        for l in c.clone() {
            let (line, spot) = (&text.lines[l], sheet.lines[l].0);
            out.push(Mark::Words { x: spot.x, y: spot.y, text: length_name(rate.seconds(line.start).floor()).into(), weight: normal, color: t.faint, number: true });
            if k.open == Some(l) {
                continue;
            }
            for i in line.words.clone() {
                let (w, s) = (&text.words[i], sheet.words[i]);
                let on = k.picked.as_ref().is_some_and(|r| r.contains(&i));
                let hit = k.hits.partition_point(|r| r.end <= i);
                let hit = k.hits.get(hit).is_some_and(|r| r.contains(&i));
                let now = k.now == Some(i);
                if on || hit || now {
                    // Neighbours on a row have one ground.
                    let joins = i + 1 < line.words.end && sheet.words[i + 1].y == s.y && if on { k.picked.as_ref().is_some_and(|r| r.contains(&(i + 1))) } else { false };
                    let n = sheet.words.get(i + 1).copied().unwrap_or(s);
                    let (a, b) = if joins { (s.x.min(n.x), (s.x + s.w).max(n.x + n.w)) } else { (s.x, s.x + s.w) };
                    under.push(Mark::Ground { x: a - 3., y: s.y, w: b - a + 6., color: if on { t.hand } else { t.raise } });
                }
                let filler = k.heard && is_filler(&w.text);
                let color = if on { t.on_solid } else if hit || Some(l) == near { t.text } else if filler { t.faint } else { t.dim };
                out.push(Mark::Words { x: s.x, y: s.y, text: w.text.clone(), weight: if now || on { FontWeight::MEDIUM } else { normal }, color, number: false });
                // A word the machine was not sure of has a line under it, so that the eye finds what to check.
                if k.heard && w.sure > 0. && w.sure < 0.45 && !on {
                    out.push(Mark::Under { x: s.x, y: s.y + k.step - 1., w: s.w, color: t.line2 });
                }
            }
        }
    }
    under.extend(out);
    under
}

fn paint(marks: Vec<Mark>, b: Bounds<Pixels>, kind: &Type, step: f32, window: &mut Window, cx: &mut App) {
    let at = |x: f32, y: f32| b.origin + point(px(x), px(y));
    for m in marks {
        match m {
            Mark::Ground { x, y, w, color } => window.paint_quad(fill(Bounds::new(at(x, y), gpui::size(px(w), px(step))), color).corner_radii(R_BTN.min(px(4.)))),
            Mark::Under { x, y, w, color } => window.paint_quad(fill(Bounds::new(at(x, y), gpui::size(px(w), px(1.))), color)),
            Mark::Words { x, y, text, weight, color, number } => {
                let big = if number { Type::LABEL.size } else { kind.size };
                let mut f = font(if number { kind.number().family() } else { SANS });
                f.weight = weight;
                let run = TextRun { len: text.len(), font: f, color, background_color: None, underline: None, strikethrough: None };
                let line = window.text_system().shape_line(text, big, &[run], None);
                line.paint(at(x, y), px(step), TextAlign::Left, None, window, cx).ok();
            }
        }
    }
}

impl Focusable for Words {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Words {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let z = *Sizes::get(cx);
        let t = *Theme::get(cx);
        let empty = self.text.lines.is_empty();
        let busy = self.making.read(cx).busy();
        // Before the words were read once, nothing is said about them.
        let form = self.asking || (empty && self.seen.is_some());
        let body: AnyElement = if self.cleaning {
            self.clean.clone().into_any_element()
        } else if self.publishing {
            self.publish.clone().into_any_element()
        } else if form || (busy && empty) {
            super::form::form(self, cx)
        } else {
            v().size_full()
                .children(self.replace.clone().map(|i| self.replacing(&i, cx)))
                .children(super::form::left_out(self, cx))
                .child(div().relative().flex_1().min_h_0().child(watch(self.room.clone())).child(self.columns(window, cx)))
                .into_any_element()
        };
        // Opened with its key, the words take the keys that follow, and not the list that came with them.
        if std::mem::take(&mut self.fresh) && window.last_input_was_keyboard() {
            let focus = self.focus.clone();
            window.on_next_frame(move |window, cx| {
                if window.focused(cx).is_none_or(|f| !focus.contains(&f, window)) {
                    window.focus(&focus, cx);
                }
            });
        }
        // While a line is written in, the arrows are those of its field.
        let mut context = gpui::KeyContext::default();
        if self.fix.is_none() {
            context.add(GRID);
        }
        // The bottom line knows it also while something else has the keys, such as a menu of the head.
        crate::registry::set_count(CORRECTING, self.correct as usize, cx);
        crate::registry::set_count(WORDS, if self.cleaning || self.asking || self.publishing { 0 } else { self.text.words.len() }, cx);
        crate::registry::set_count(CHOSEN_WORDS, self.range().map_or(0, |r| r.len()), cx);
        if self.correct {
            context.add(CORRECTING);
        }
        div()
            .id("words-tool")
            .size_full()
            .bg(t.bg)
            .px(z.margin)
            .pt(px(8.))
            .pb(px(10.))
            .track_focus(&self.focus)
            .key_context(context)
            .on_action(cx.listener(|w, a: &Do, window, cx| w.act(a, window, cx)))
            .on_action(cx.listener(|w, m: &GridMove, _, cx| w.arrow(m, cx)))
            .on_action(cx.listener(|w, _: &GridOpen, window, cx| w.enter(window, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|w, _, _, _| w.dragging = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|w, _, _, _| w.dragging = false))
            .child(body)
    }
}
