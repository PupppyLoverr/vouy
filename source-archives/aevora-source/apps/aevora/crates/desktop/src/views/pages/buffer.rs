use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// The text of a page, cut into lines. Every position is a byte offset on the
/// border of a character.
pub struct Buffer {
    text: String,
    /// Where each line starts. Never empty.
    starts: Vec<usize>,
}

/// The lines an edit took out, and how many came in their place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Splice {
    pub at: usize,
    pub old: usize,
    pub new: usize,
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
        Self { text: text.into(), starts }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn lines(&self) -> usize {
        self.starts.len()
    }

    pub fn start(&self, line: usize) -> usize {
        self.starts.get(line).copied().unwrap_or(self.text.len())
    }

    /// The end of a line, before its line break.
    pub fn end(&self, line: usize) -> usize {
        self.starts.get(line + 1).map_or(self.text.len(), |next| next - 1)
    }

    pub fn line(&self, line: usize) -> &str {
        &self.text[self.start(line)..self.end(line)]
    }

    pub fn line_at(&self, at: usize) -> usize {
        self.starts.partition_point(|start| *start <= at).saturating_sub(1)
    }

    /// The lines that a range touches. A range that ends at the start of a line
    /// does not touch that line.
    pub fn lines_of(&self, range: &Range<usize>) -> Range<usize> {
        let first = self.line_at(range.start);
        let last = self.line_at(range.end);
        let last = if last > first && self.start(last) == range.end { last - 1 } else { last };
        first..last + 1
    }

    pub fn replace(&mut self, range: Range<usize>, with: &str) -> Splice {
        let (first, last) = (self.line_at(range.start), self.line_at(range.end));
        self.text.replace_range(range.clone(), with);
        for start in &mut self.starts[last + 1..] {
            *start = *start - range.len() + with.len();
        }
        let new: Vec<usize> = with.match_indices('\n').map(|(at, _)| range.start + at + 1).collect();
        let splice = Splice { at: first, old: last - first + 1, new: new.len() + 1 };
        self.starts.splice(first + 1..last + 1, new);
        splice
    }

    /// Makes many edits at once. They are in order and do not overlap.
    pub fn replace_many(&mut self, edits: &[(Range<usize>, String)]) -> Splice {
        let old = self.lines();
        let mut text = String::with_capacity(self.text.len() + edits.iter().map(|e| e.1.len()).sum::<usize>());
        let mut from = 0;
        for (range, with) in edits {
            text.push_str(&self.text[from..range.start]);
            text.push_str(with);
            from = range.end;
        }
        text.push_str(&self.text[from..]);
        *self = Self::new(&text);
        Splice { at: 0, old, new: self.lines() }
    }

    /// The nearest place at or before `at` where the cursor can stand.
    pub fn snap(&self, at: usize) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        let line = self.line_at(at);
        let (start, text) = (self.start(line), self.line(line));
        let col = at - start;
        let mut cursor = GraphemeCursor::new(col, text.len(), true);
        match cursor.is_boundary(text, 0) {
            Ok(true) | Err(_) => at,
            Ok(false) => start + cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0),
        }
    }

    pub fn left(&self, at: usize) -> usize {
        let start = self.start(self.line_at(at));
        match self.text[start..at].graphemes(true).next_back() {
            Some(last) => at - last.len(),
            None => at.saturating_sub(1),
        }
    }

    pub fn right(&self, at: usize) -> usize {
        let end = self.end(self.line_at(at));
        match self.text[at..end].graphemes(true).next() {
            Some(next) => at + next.len(),
            None => (at + 1).min(self.text.len()),
        }
    }

    pub fn word_left(&self, mut at: usize) -> usize {
        loop {
            let start = self.start(self.line_at(at));
            for word in self.text[start..at].split_word_bounds().rev() {
                at -= word.len();
                if is_word(word) {
                    return at;
                }
            }
            if at == 0 {
                return 0;
            }
            at -= 1;
        }
    }

    pub fn word_right(&self, mut at: usize) -> usize {
        loop {
            let end = self.end(self.line_at(at));
            for word in self.text[at..end].split_word_bounds() {
                at += word.len();
                if is_word(word) {
                    return at;
                }
            }
            if at == self.text.len() {
                return at;
            }
            at += 1;
        }
    }

    /// The word around a place, or the run of spaces or signs that is there.
    pub fn word_at(&self, at: usize) -> Range<usize> {
        let line = self.line_at(at);
        let mut start = self.start(line);
        let mut before = start..start;
        for word in self.line(line).split_word_bounds() {
            let here = start..start + word.len();
            if here.contains(&at) {
                let after_word = here.start == at && !is_word(word) && is_word(&self.text[before.clone()]);
                return if after_word { before } else { here };
            }
            start = here.end;
            before = here;
        }
        before
    }
}

fn is_word(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// What is selected. The cursor stands at `head`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
}

impl Sel {
    pub fn at(at: usize) -> Self {
        Self { anchor: at, head: at }
    }

    pub fn of(range: Range<usize>) -> Self {
        Self { anchor: range.start, head: range.end }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

/// Edits to one text, in order and without overlap, with places in the text
/// before any of them, and the selection after all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub edits: Vec<(Range<usize>, String)>,
    pub sel: Sel,
}

impl Change {
    pub fn one(range: Range<usize>, with: impl Into<String>, sel: Sel) -> Self {
        Self { edits: vec![(range, with.into())], sel }
    }
}

/// How far `at` moves when `range` becomes `len` bytes long. Text put in right
/// at `at` comes before it when `after` is set.
fn shift(at: usize, range: &Range<usize>, len: usize, after: bool) -> isize {
    if range.end < at || (range.end == at && (after || !range.is_empty())) {
        len as isize - range.len() as isize
    } else if range.start < at {
        len.min(at - range.start) as isize - (at - range.start) as isize
    } else {
        0
    }
}

/// Where `at` is after `edits`.
pub fn carry(at: usize, edits: &[(Range<usize>, String)], after: bool) -> usize {
    let moved: isize = edits.iter().map(|(range, with)| shift(at, range, with.len(), after)).sum();
    at.saturating_add_signed(moved)
}

impl Sel {
    fn shifted(self, range: &Range<usize>, len: usize) -> Self {
        let place = |at: usize| at.saturating_add_signed(shift(at, range, len, true));
        Self { anchor: place(self.anchor), head: place(self.head) }
    }
}

/// Which edits are taken back together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Type,
    Erase,
    Other,
}

#[derive(Clone)]
struct Edit {
    /// Where it was in the text before the step.
    at: usize,
    old: String,
    new: String,
}

struct Step {
    edits: Vec<Edit>,
    before: Sel,
    after: Sel,
    kind: Kind,
    time: f64,
}

impl Step {
    fn bytes(&self) -> usize {
        self.edits.iter().map(|e| e.old.len() + e.new.len() + 64).sum()
    }

    fn forward(&self) -> Vec<(Range<usize>, String)> {
        self.edits.iter().map(|e| (e.at..e.at + e.old.len(), e.new.clone())).collect()
    }

    fn back(&self) -> Vec<(Range<usize>, String)> {
        let (mut grown, mut shrunk) = (0, 0);
        self.edits
            .iter()
            .map(|e| {
                let at = e.at + grown - shrunk;
                grown += e.new.len();
                shrunk += e.old.len();
                (at..at + e.new.len(), e.old.clone())
            })
            .collect()
    }

    /// Moves the step to a text in which `range` became `len` bytes long, and
    /// `range` to the text before the step. Returns false when they touch.
    fn rebase(&mut self, range: &mut Range<usize>, len: usize) -> bool {
        let back = self.back();
        if back.iter().any(|(here, _)| here.start <= range.end && range.start <= here.end) {
            return false;
        }
        self.after = self.after.shifted(range, len);
        let ahead = self.edits.iter().zip(&back).filter(|(_, (here, _))| here.end < range.start);
        let (old, new) = ahead.fold((0, 0), |sum, (e, _)| (sum.0 + e.old.len(), sum.1 + e.new.len()));
        for (edit, (here, _)) in self.edits.iter_mut().zip(&back) {
            if here.start > range.end {
                edit.at = edit.at + len - range.len();
            }
        }
        *range = range.start + old - new..range.end + old - new;
        self.before = self.before.shifted(range, len);
        true
    }
}

/// Every step back and forward, kept as the parts that changed.
#[derive(Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    bytes: usize,
}

const MOST_BYTES: usize = 24 * 1024 * 1024;
const MOST_STEPS: usize = 2000;
const PAUSE: f64 = 2.0;

impl History {
    fn joins(&self, edit: &Edit, before: Sel, kind: Kind, now: f64) -> bool {
        let Some(last) = self.undo.last().filter(|s| s.kind == kind && s.after == before && now - s.time < PAUSE)
        else {
            return false;
        };
        let [done] = last.edits.as_slice() else { return false };
        match kind {
            Kind::Type => {
                let new_word = done.new.ends_with(char::is_whitespace) && !edit.new.starts_with(char::is_whitespace);
                edit.old.is_empty() && edit.at == done.at + done.new.len() && !new_word && !edit.new.contains('\n')
            }
            Kind::Erase => edit.at + edit.old.len() == done.at && !edit.old.contains('\n') && done.new.is_empty(),
            Kind::Other => false,
        }
    }

    /// Remembers a change that is about to be made to `buffer`.
    pub fn record(&mut self, buffer: &Buffer, before: Sel, change: &Change, kind: Kind, now: f64) {
        self.redo.clear();
        let edits: Vec<Edit> = change
            .edits
            .iter()
            .map(|(range, new)| Edit { at: range.start, old: buffer.text[range.clone()].into(), new: new.clone() })
            .collect();
        if let [edit] = edits.as_slice()
            && self.joins(edit, before, kind, now)
            && let Some(last) = self.undo.last_mut()
            && let Some(done) = last.edits.first_mut()
        {
            self.bytes += edit.old.len() + edit.new.len();
            if kind == Kind::Type {
                done.new.push_str(&edit.new);
            } else {
                done.old.insert_str(0, &edit.old);
                done.at = edit.at;
            }
            (last.after, last.time) = (change.sel, now);
            return;
        }
        let step = Step { edits, before, after: change.sel, kind, time: now };
        self.bytes += step.bytes();
        self.undo.push(step);
        while self.undo.len() > 1 && (self.bytes > MOST_BYTES || self.undo.len() > MOST_STEPS) {
            self.bytes -= self.undo.remove(0).bytes();
        }
    }

    /// Makes the next edit a step of its own.
    pub fn pause(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.kind = Kind::Other;
        }
    }

    /// The change that takes the last step back, or makes it again.
    pub fn step(&mut self, redo: bool) -> Option<Change> {
        let mut step = if redo { self.redo.pop()? } else { self.undo.pop()? };
        let change = if redo {
            Change { edits: step.forward(), sel: step.after }
        } else {
            Change { edits: step.back(), sel: step.before }
        };
        step.kind = Kind::Other;
        if redo {
            self.bytes += step.bytes();
            self.undo.push(step);
        } else {
            self.bytes = self.bytes.saturating_sub(step.bytes());
            self.redo.push(step);
        }
        Some(change)
    }

    /// Fits the steps to a text that something else changed at `range`, and
    /// forgets those that touch it, so that no step can take that change back.
    pub fn rebase(&mut self, mut range: Range<usize>, len: usize) {
        self.redo.clear();
        let mut kept = self.undo.len();
        while kept > 0 && self.undo[kept - 1].rebase(&mut range, len) {
            kept -= 1;
        }
        self.undo.drain(..kept);
        self.bytes = self.undo.iter().map(Step::bytes).sum();
    }

    /// How much memory all steps take, also those forward.
    pub fn size(&self) -> usize {
        self.undo.iter().chain(&self.redo).map(Step::bytes).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.undo.is_empty() && self.redo.is_empty()
    }

    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

/// The one edit that turns `old` into `new`, as small as it can be.
pub fn difference(old: &str, new: &str) -> Option<(Range<usize>, String)> {
    if old == new {
        return None;
    }
    let mut head = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(head) || !new.is_char_boundary(head) {
        head -= 1;
    }
    let most = old.len().min(new.len()) - head;
    let mut tail = old.bytes().rev().zip(new.bytes().rev()).take(most).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    Some((head..old.len() - tail, new[head..new.len() - tail].to_string()))
}

/// Puts two changes of the same text together, unless they touch.
pub fn merge(base: &str, mine: &str, theirs: &str) -> Option<String> {
    let (Some(a), Some(b)) = (difference(base, mine), difference(base, theirs)) else {
        return Some(if base == mine { theirs } else { mine }.to_string());
    };
    let (first, second) = if a.0.start <= b.0.start { (a, b) } else { (b, a) };
    if first == second {
        return Some(mine.to_string());
    }
    if first.0.end >= second.0.start {
        return None;
    }
    Some(
        [&base[..first.0.start], &first.1, &base[first.0.end..second.0.start], &second.1, &base[second.0.end..]]
            .concat(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random(seed: &mut u64, below: usize) -> usize {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed % below.max(1) as u64) as usize
    }

    fn replace_all(buffer: &mut Buffer, edits: &[(Range<usize>, String)]) {
        let mut lines = buffer.lines();
        let splices: Vec<Splice> = if edits.len() > 20 {
            vec![buffer.replace_many(edits)]
        } else {
            edits.iter().rev().map(|(range, with)| buffer.replace(range.clone(), with)).collect()
        };
        for splice in splices {
            lines = lines - splice.old + splice.new;
        }
        assert_eq!(buffer.lines(), lines);
    }

    fn make(buffer: &mut Buffer, history: &mut History, change: &Change, kind: Kind, now: f64) {
        let before = Sel::at(change.edits[0].0.end);
        history.record(buffer, before, change, kind, now);
        replace_all(buffer, &change.edits);
    }

    fn back(buffer: &mut Buffer, history: &mut History, redo: bool) -> bool {
        history.step(redo).map(|change| replace_all(buffer, &change.edits)).is_some()
    }

    #[test]
    fn lines_stay_right_through_many_random_edits_and_all_come_back() {
        let mut seed = 0x9e37_79b9_7f4a_7c15;
        let bits = ["a", "\n", "é", "\n\n", "👩‍👩‍👧 x", "- [ ] b\n", "", "z\u{301}"];
        let mut buffer = Buffer::new("one\ntwo\n\nthree");
        let mut history = History::default();
        let mut texts = vec![buffer.text().to_string()];
        for round in 0..400 {
            let mut edits = Vec::new();
            let mut at = 0;
            for _ in 0..=random(&mut seed, if round % 50 == 0 { 60 } else { 3 }) {
                let start = buffer.snap(at + random(&mut seed, 9)).max(at);
                let end = buffer.snap(start + random(&mut seed, 6)).max(start);
                edits.push((start..end, bits[random(&mut seed, bits.len())].to_string()));
                at = end;
            }
            let change = Change { edits, sel: Sel::default() };
            make(&mut buffer, &mut history, &change, Kind::Other, f64::from(round));
            let plain: Vec<usize> =
                std::iter::once(0).chain(buffer.text().match_indices('\n').map(|(i, _)| i + 1)).collect();
            assert_eq!(buffer.starts, plain);
            texts.push(buffer.text().to_string());
        }
        for text in texts.iter().rev().skip(1) {
            assert!(back(&mut buffer, &mut history, false));
            assert_eq!(buffer.text(), text);
        }
        assert!(!back(&mut buffer, &mut history, false));
        for text in texts.iter().skip(1) {
            assert!(back(&mut buffer, &mut history, true));
            assert_eq!(buffer.text(), text);
        }
    }

    #[test]
    fn a_change_from_elsewhere_stays_when_steps_are_taken_back() {
        let mut buffer = Buffer::new("one two three four");
        let mut history = History::default();
        make(&mut buffer, &mut history, &Change::one(8..13, "3", Sel::at(9)), Kind::Other, 0.0);
        let both = Change { edits: vec![(0..3, "1".into()), (4..7, "zwei".into())], sel: Sel::at(8) };
        make(&mut buffer, &mut history, &both, Kind::Other, 1.0);
        assert_eq!(buffer.text(), "1 zwei 3 four");
        let end = buffer.len();
        buffer.replace(end - 4..end, "vier!");
        history.rebase(end - 4..end, 5);
        buffer.replace(0..0, "> ");
        history.rebase(0..0, 2);
        assert_eq!(buffer.text(), "> 1 zwei 3 vier!");
        assert!(!back(&mut buffer, &mut history, false), "the first word touches the new mark");
        let mut history = History::default();
        make(&mut buffer, &mut history, &Change::one(9..10, "drei", Sel::at(13)), Kind::Other, 0.0);
        make(&mut buffer, &mut history, &Change::one(2..3, "eins", Sel::at(6)), Kind::Other, 0.0);
        let at = buffer.text().find("vier").unwrap();
        buffer.replace(at..at + 4, "4");
        history.rebase(at..at + 4, 1);
        assert_eq!(buffer.text(), "> eins zwei drei 4!");
        assert!(back(&mut buffer, &mut history, false) && back(&mut buffer, &mut history, false));
        assert_eq!(buffer.text(), "> 1 zwei 3 4!");
    }

    #[test]
    fn the_cursor_steps_over_whole_signs() {
        let buffer = Buffer::new("a👩‍👩‍👧e\u{301}\n🇫🇷b");
        let mut stops = vec![0];
        while *stops.last().unwrap() < buffer.len() {
            stops.push(buffer.right(*stops.last().unwrap()));
        }
        assert_eq!(stops.len(), 7);
        let mut back = vec![buffer.len()];
        while *back.last().unwrap() > 0 {
            back.push(buffer.left(*back.last().unwrap()));
        }
        back.reverse();
        assert_eq!(stops, back);
        for at in 0..=buffer.len() {
            assert!(stops.contains(&buffer.snap(at)), "{at}");
        }
    }

    #[test]
    fn words_are_found_across_lines_and_accents() {
        let buffer = Buffer::new("Zu\u{308}rich, don't\n\n  stop");
        assert_eq!(buffer.word_right(0), "Zu\u{308}rich".len());
        assert_eq!(&buffer.text()[buffer.word_at(3)], "Zu\u{308}rich");
        let end = buffer.word_right(buffer.word_right(0));
        assert!(buffer.text()[..end].ends_with("don't"));
        assert_eq!(buffer.word_right(end), buffer.len());
        assert_eq!(buffer.word_left(buffer.len() - 4), end - "don't".len());
    }

    #[test]
    fn typing_is_taken_back_word_by_word() {
        let mut buffer = Buffer::new("");
        let mut history = History::default();
        for (i, c) in "one two".chars().enumerate() {
            let at = buffer.len();
            make(&mut buffer, &mut history, &Change::one(at..at, c, Sel::at(at + 1)), Kind::Type, i as f64 * 0.1);
        }
        assert!(back(&mut buffer, &mut history, false));
        assert_eq!(buffer.text(), "one ");
        assert!(back(&mut buffer, &mut history, false));
        assert_eq!(buffer.text(), "");
        assert!(history.bytes() < 1000);
    }

    #[test]
    fn two_changes_of_one_text_come_together_when_they_do_not_touch() {
        let base = "one\ntwo\nthree";
        assert_eq!(merge(base, "ONE\ntwo\nthree", "one\ntwo\nthree\nfour").unwrap(), "ONE\ntwo\nthree\nfour");
        assert_eq!(merge(base, "one\n2\nthree", "one\n3\nthree"), None);
        assert_eq!(merge(base, base, "x").unwrap(), "x");
        assert_eq!(difference("aé", "aè").unwrap(), (1..3, "è".into()));
        assert_eq!(difference("aa", "aaa").unwrap(), (2..2, "a".into()));
    }

    #[test]
    fn places_follow_edits() {
        let edits = [(2..2, "**".to_string()), (5..5, "**".to_string())];
        assert_eq!((carry(2, &edits, true), carry(2, &edits, false)), (4, 2));
        assert_eq!((carry(5, &edits, false), carry(5, &edits, true)), (7, 9));
        assert_eq!(carry(6, &[(4..8, "x".into())], true), 5);
    }
}
