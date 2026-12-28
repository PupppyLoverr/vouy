use super::buffer::{Buffer, Change, History, Kind, Sel, Splice, difference};
use super::highlight::{self, Line, State};
use super::layout::Shape;
use core_model::Id;
use std::ops::Range;
use std::sync::Arc;

/// A page that is being read or edited: its text, what every line is, the
/// selection and the steps back.
pub struct Doc {
    buffer: Buffer,
    lines: Vec<Line>,
    after: Vec<State>,
    history: History,
    pub sel: Sel,
    /// How each line was drawn last.
    pub shapes: Vec<Shape>,
    /// Goes up with every change of the text.
    pub version: u64,
}

/// From this many edits on, reading the whole text again is faster.
const MANY: usize = 24;

impl Doc {
    pub fn new(text: &str) -> Self {
        let buffer = Buffer::new(text);
        let mut doc = Self {
            lines: Vec::new(),
            after: Vec::new(),
            shapes: Vec::new(),
            history: History::default(),
            sel: Sel::default(),
            version: 0,
            buffer,
        };
        doc.read(Splice { at: 0, old: 0, new: doc.buffer.lines() });
        doc
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub fn line(&self, line: usize) -> &Line {
        &self.lines[line]
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// Where the words of a line start in the text.
    pub fn words(&self, line: usize) -> usize {
        self.buffer.start(line) + self.lines[line].prefix
    }

    /// The column where the words of a list item start.
    pub fn word_column(&self, line: usize) -> usize {
        self.after[line].column()
    }

    /// Whether a block of code starts with this line.
    pub fn opens_code(&self, line: usize) -> bool {
        self.lines[line].kind == highlight::Kind::Fence && self.after[line].in_code()
    }

    /// Whether the block of code that starts with this line has an end.
    pub fn closes_code(&self, line: usize) -> bool {
        self.lines[line + 1..].iter().any(|l| l.kind == highlight::Kind::Fence)
    }

    pub fn selected(&self) -> &str {
        &self.text()[self.sel.range()]
    }

    /// Reads the lines that a change touched, and those after it whose meaning
    /// it changed.
    fn read(&mut self, splice: Splice) {
        let Splice { at, old, new } = splice;
        let ended = (at + old).checked_sub(1).and_then(|last| self.after.get(last)).copied();
        let mut state = at.checked_sub(1).map_or_else(State::default, |above| self.after[above]);
        let (first, first_after) = highlight::read(self.buffer.line(at), state);
        let kept = self.shapes.get(at).map(|s| s.height).unwrap_or_default();
        self.lines.splice(at..at + old, std::iter::repeat_n(first, new));
        self.after.splice(at..at + old, std::iter::repeat_n(first_after, new));
        self.shapes.splice(at..at + old, std::iter::repeat_with(Shape::default).take(new));
        self.shapes[at].height = kept;
        let mut last = at;
        for i in at..self.buffer.lines() {
            last = i;
            let (line, next) = highlight::read(self.buffer.line(i), state);
            let before = if i + 1 == at + new { ended } else { Some(self.after[i]) };
            if self.lines[i] != line {
                self.lines[i] = line;
                self.shapes[i].forget();
            }
            self.after[i] = next;
            state = next;
            if i + 1 >= at + new && before == Some(next) {
                break;
            }
        }
        // The space of a line depends on the lines beside it.
        for near in [at.checked_sub(1), Some(last + 1)].into_iter().flatten() {
            if let Some(shape) = self.shapes.get_mut(near) {
                shape.forget();
            }
        }
        self.version += 1;
    }

    fn make(&mut self, edits: &[(Range<usize>, String)]) {
        if edits.len() > MANY {
            let splice = self.buffer.replace_many(edits);
            return self.read(splice);
        }
        for (range, with) in edits.iter().rev() {
            let splice = self.buffer.replace(range.clone(), with);
            self.read(splice);
        }
    }

    pub fn apply(&mut self, change: &Change, kind: Kind, now: f64) {
        if change.edits.is_empty() {
            self.sel = change.sel;
            return;
        }
        self.history.record(&self.buffer, self.sel, change, kind, now);
        self.make(&change.edits);
        self.sel = change.sel;
    }

    pub fn step(&mut self, redo: bool) -> bool {
        let Some(change) = self.history.step(redo) else { return false };
        self.make(&change.edits);
        self.sel = change.sel;
        true
    }

    pub fn pause(&mut self) {
        self.history.pause();
    }

    /// Takes over a text that was changed somewhere else. The selection and the
    /// steps back stay as far as they do not touch the change.
    pub fn take_over(&mut self, text: &str) -> bool {
        let Some((range, with)) = difference(self.text(), text) else { return false };
        self.history.rebase(range.clone(), with.len());
        let edits = [(range, with)];
        let place = |at: usize| super::buffer::carry(at, &edits, false);
        let sel = Sel { anchor: place(self.sel.anchor), head: place(self.sel.head) };
        self.make(&edits);
        self.sel = Sel { anchor: self.buffer.snap(sel.anchor), head: self.buffer.snap(sel.head) };
        true
    }

    /// Gives the steps back away, for the time when the page is closed.
    pub fn take_steps(&mut self) -> History {
        std::mem::take(&mut self.history)
    }

    /// Goes on with the steps of a page that was closed with the text `was`.
    pub fn go_on(&mut self, mut steps: History, was: &str) {
        if let Some((range, with)) = difference(was, self.text()) {
            steps.rebase(range, with.len());
        }
        steps.pause();
        self.history = steps;
    }

    #[cfg(test)]
    pub fn history(&self) -> &History {
        &self.history
    }
}

/// The steps of pages that were closed, with the text they belong to. The one
/// that was closed last stands at the end.
#[derive(Default)]
pub struct KeptSteps(Vec<(Id, History, Arc<str>)>);

/// More than one page can have, so the last one always stays.
const MOST_KEPT: usize = 32 * 1024 * 1024;
const MOST_PAGES: usize = 50;

impl KeptSteps {
    pub fn keep(&mut self, id: &Id, steps: History, text: Arc<str>) {
        self.0.retain(|kept| kept.0 != *id);
        self.0.push((id.clone(), steps, text));
        let mut bytes: usize = self.0.iter().map(|(_, steps, text)| steps.size() + text.len()).sum();
        while self.0.len() > 1 && (bytes > MOST_KEPT || self.0.len() > MOST_PAGES) {
            let (_, steps, text) = self.0.remove(0);
            bytes -= steps.size() + text.len();
        }
    }

    pub fn take(&mut self, id: &Id) -> Option<(History, Arc<str>)> {
        let at = self.0.iter().position(|kept| kept.0 == *id)?;
        let (_, steps, text) = self.0.remove(at);
        Some((steps, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::pages::highlight::Kind as Line;

    #[test]
    fn the_steps_of_closed_pages_are_bounded() {
        let mut kept = KeptSteps::default();
        let close = |kept: &mut KeptSteps, id: &str, len: usize| {
            let mut doc = Doc::new("");
            doc.apply(&Change::one(0..0, "x".repeat(len), Sel::at(0)), Kind::Other, 0.0);
            kept.keep(&Id::parse(id).unwrap(), doc.take_steps(), "x".repeat(len).into());
        };
        for i in 0..MOST_PAGES + 5 {
            close(&mut kept, &format!("n_{i}"), 10);
        }
        assert_eq!(kept.0.len(), MOST_PAGES);
        assert!(kept.take(&Id::parse("n_0").unwrap()).is_none());
        for i in 0..4 {
            close(&mut kept, &format!("l_{i}"), MOST_KEPT / 5);
        }
        assert_eq!(kept.0.len(), 2, "only what fits stays");
        assert!(kept.take(&Id::parse("l_3").unwrap()).is_some());
    }

    fn check(doc: &Doc) {
        let fresh = Doc::new(doc.text());
        assert_eq!(doc.lines, fresh.lines, "{:?}", doc.text());
        assert_eq!(doc.after, fresh.after);
        assert_eq!(doc.shapes.len(), doc.lines.len());
    }

    #[test]
    fn lines_are_read_again_only_as_far_as_a_change_reaches() {
        let mut doc = Doc::new("a\n```\n# b\n```\n# c\n- d\n  - e");
        assert_eq!(doc.line(4).kind, Line::Heading(1));
        doc.apply(&Change::one(2..3, "", Sel::at(2)), Kind::Erase, 0.0);
        check(&doc);
        assert_eq!(doc.line(4).kind, Line::Code);
        assert!(doc.step(false));
        check(&doc);
        let mut seed = 5u64;
        let bits = ["```\n", "- ", "\n", "  - x\n", "1. ", "> ", "a", "", "# ", "|a|b|\n"];
        for _ in 0..600 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let pick = |shift: u32, below: usize| (seed >> shift) as usize % below;
            let mut from = pick(40, doc.buffer().len() + 1);
            let mut edits = Vec::new();
            for i in 0..(1 + pick(50, 40) as u32 % 27) {
                let to = (from + pick(30, 12)).min(doc.buffer().len());
                edits.push((from..to, bits[pick(20 + i, bits.len())].to_string()));
                from = (to + pick(10 + i, 5)).min(doc.buffer().len());
            }
            doc.apply(&Change { edits, sel: Sel::at(0) }, Kind::Other, 0.0);
            check(&doc);
        }
        while doc.step(false) {}
        check(&doc);
        assert_eq!(doc.text(), "a\n```\n# b\n```\n# c\n- d\n  - e");
    }

    #[test]
    fn a_text_from_elsewhere_keeps_the_cursor_at_its_word() {
        let mut doc = Doc::new("one\ntwo\nthree");
        doc.sel = Sel::at(5);
        assert!(doc.take_over("zero\none\ntwo\nthree"));
        assert_eq!(doc.sel, Sel::at(10));
        assert!(doc.take_over(""));
        assert_eq!(doc.sel, Sel::at(0));
        assert!(!doc.take_over(""));
    }

    #[test]
    fn steps_back_in_a_large_page_keep_only_what_changed() {
        let text = "Some words that fill a line of a long page.\n".repeat(24_000);
        let mut doc = Doc::new(&text);
        doc.sel = Sel::at(doc.buffer().len());
        for i in 0..6_000 {
            let at = doc.sel.head;
            let letter = if i % 6 == 5 { " " } else { "a" };
            doc.apply(&Change::one(at..at, letter, Sel::at(at + 1)), Kind::Type, f64::from(i) * 0.1);
        }
        for line in 0..200 {
            doc.sel = Sel::of(doc.buffer().start(line)..doc.buffer().end(line));
            let change = crate::views::pages::actions::toggle(&doc, crate::views::pages::highlight::Look::Strong);
            doc.apply(&change, Kind::Other, 0.0);
        }
        let kept = doc.history().bytes();
        println!("undo keeps {kept} bytes for a page of {} bytes", doc.buffer().len());
        assert!(kept < doc.buffer().len() / 4, "{kept}");
        while doc.step(false) {}
        assert!(doc.text() == text);
    }
}
