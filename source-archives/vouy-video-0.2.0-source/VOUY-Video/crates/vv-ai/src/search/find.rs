//! Weighs every sentence, shot, name and note against a query and returns the best as moments.

use super::ask::{Ask, Want};
use super::index::{File, Index, Line, Paged, What};
use super::looks::{self, Look};
use super::{Found, Moment, MomentKind, Place, capital, join, text};
use rayon::prelude::*;
use vv_core::{MediaItem, MediaKind, Shot, Word};

/// Longest moment put together from several sentences, in seconds.
const REACH: f64 = 12.0;
/// A shot that is much longer is shown by a stretch of this length around its middle, in seconds.
const ENOUGH: f64 = 20.0;

/// A moment before its words are written. `a` and `b` are parts of the transcript, shots, or a line of the film.
#[derive(Clone, Copy)]
struct Candidate {
    kind: MomentKind,
    file: u32,
    a: u32,
    b: u32,
    /// Share of the query that it answers.
    share: f32,
    /// How near the words stand to each other and in which order, 0 to 1.
    order: f32,
    quality: f32,
    /// The parts of the query that are heard or seen here.
    met: u32,
}

impl Candidate {
    fn worth(&self) -> f32 {
        self.share * 0.9 + self.order * 0.06 + self.quality * 0.03
    }
}

/// A wanted word at a place of a transcript.
#[derive(Clone, Copy)]
struct Heard {
    part: u32,
    want: u32,
    place: u32,
    mark: f32,
}

/// What holds for a whole file: how well its name, tags, folder and kind answer each want.
fn general(f: &File, wants: &[Want]) -> Vec<(f32, Whole)> {
    wants
        .iter()
        .map(|w| {
            let all = |have: &[u32]| -> f32 {
                if have.is_empty() {
                    return 0.0;
                }
                if w.tight {
                    let at = |i: usize| w.words.iter().enumerate().map(|(k, l)| have.get(i + k).map_or(0.0, |h| agrees(l, *h))).fold(1.0, f32::min);
                    return (0..have.len()).map(at).fold(0.0, f32::max);
                }
                w.words.iter().map(|l| have.iter().map(|h| agrees(l, *h)).fold(0.0, f32::max)).fold(1.0, f32::min)
            };
            let kind = w.look.map_or(0.0, |l| looks::fits_file(&f.item, l).0);
            [(all(&f.names) * 0.85, Whole::Name), (all(&f.tags) * 0.9, Whole::Tag), (all(&f.bin) * 0.75, Whole::Folder), (kind, Whole::Kind)]
                .into_iter()
                .fold((0.0, Whole::Name), |a, b| if b.0 > a.0 { b } else { a })
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Whole {
    Name,
    Tag,
    Folder,
    Kind,
}

fn agrees(like: &[(u32, f32)], id: u32) -> f32 {
    like.binary_search_by_key(&id, |l| l.0).map_or(0.0, |i| like[i].1)
}

/// The words of the query that a page knows, under its own numbers. None when it knows none that could answer a want.
fn known(p: &Paged, wants: &[Want]) -> Option<Vec<Vec<Vec<(u32, f32)>>>> {
    let own: Vec<Vec<Vec<(u32, f32)>>> =
        wants.iter().map(|w| w.words.iter().map(|l| p.meet(l)).collect()).collect();
    own.iter().any(|w| w.iter().all(|l: &Vec<_>| !l.is_empty())).then_some(own)
}

/// Puts every place where want `k` is said into `out`.
fn listen(p: &Paged, k: u32, want: &Want, own: &[Vec<(u32, f32)>], out: &mut Vec<Heard>) {
    let heard = |place: u32, mark: f32| Heard { part: p.page.part_of(p.page.word(place)), want: k, place, mark };
    if let [one] = own {
        for (term, mark) in one {
            out.extend(p.page.places(*term).iter().map(|at| heard(*at, *mark)));
        }
        return;
    }
    if own.iter().any(Vec::is_empty) {
        return;
    }
    let at = |word: usize, place: u32| own[word].iter().filter(|(t, _)| p.page.places(*t).binary_search(&place).is_ok()).map(|(_, m)| *m).fold(0.0, f32::max);
    for (term, mark) in &own[0] {
        for from in p.page.places(*term) {
            // One other word may stand in between when the words are not in quotes.
            let (mut place, mut sum, mut slack) = (*from, *mark, !want.tight);
            for k in 1..own.len() {
                place += 1;
                let mut m = at(k, place);
                if m == 0.0 && slack {
                    (place, slack) = (place + 1, false);
                    m = at(k, place);
                }
                if m == 0.0 {
                    sum = 0.0;
                    break;
                }
                sum += m;
            }
            if sum > 0.0 {
                out.push(heard(*from, sum / own.len() as f32));
            }
        }
    }
}

fn shot_at(shots: &[Shot], seconds: f64) -> Option<usize> {
    let i = shots.partition_point(|s| s.start <= seconds);
    (i > 0 && (shots[i - 1].end > seconds || i == shots.len())).then(|| i - 1)
}

fn shots(item: &MediaItem) -> &[Shot] {
    item.analysis.as_ref().map_or(&[], |a| &a.shots)
}

fn spoken(item: &MediaItem) -> &[Word] {
    item.transcript.as_ref().map_or(&[], |t| &t.words)
}

/// How well a shot fits a look, from its table.
fn seen(f: &File, shot: usize, look: Look) -> f32 {
    f.shots.as_ref().and_then(|t| t.get(shot)).map_or(0.0, |t| t[looks::slot(look)] as f32 / 255.0)
}

/// Whether someone speaks for a good part of a shot.
fn speaks(item: &MediaItem, s: &Shot) -> bool {
    let words = spoken(item);
    let (a, b) = (words.partition_point(|w| w.end <= s.start), words.partition_point(|w| w.start < s.end));
    b > a && (words[b - 1].end.min(s.end) - words[a].start.max(s.start)) > 0.4 * (s.end - s.start).min(10.0)
}

struct Search<'a> {
    index: &'a Index,
    ask: &'a Ask,
    total: f32,
    looks: bool,
}

impl Search<'_> {
    fn share(&self, mark: impl Fn(usize) -> f32) -> f32 {
        self.ask.wants.iter().enumerate().map(|(i, w)| mark(i) * w.weight).sum::<f32>() / self.total
    }

    fn file(&self, i: usize, general: &[(f32, Whole)], out: &mut Vec<Candidate>, heard: &mut Vec<Heard>) {
        let f = &self.index.files[i];
        let first = out.len();
        if let Some(p) = &f.page
            && let Some(own) = known(p, &self.ask.wants)
        {
            heard.clear();
            for (k, w) in self.ask.wants.iter().enumerate() {
                listen(p, k as u32, w, &own[k], heard);
            }
            // The places of each word are in order already, which this sort makes use of.
            heard.sort_by_key(|h| (h.part, h.want, h.place));
            self.said(i, f, p, general, heard, out);
        }
        if self.looks && f.shots.is_some() {
            self.seen(i, f, general, first, out);
        }
        let share = self.share(|k| general[k].0);
        if share > 0.0 {
            let quality = shots(&f.item).iter().map(|s| s.score).fold(0.0, f32::max);
            out.push(Candidate { kind: MomentKind::Named, file: i as u32, a: 0, b: 0, share, order: 0.0, quality, met: 0 });
        }
    }

    fn said(&self, i: usize, f: &File, p: &Paged, general: &[(f32, Whole)], heard: &[Heard], out: &mut Vec<Candidate>) {
        let (words, shots, n) = (spoken(&f.item), shots(&f.item), self.ask.wants.len());
        let first = out.len();
        let time = |part: u32| {
            let (a, b) = p.page.span(part);
            (words[a].start, words[b].end)
        };
        // The first place with the best mark, for every want.
        let gather = |group: &[Heard], best: &mut [(f32, u32)]| {
            for h in group {
                let b = &mut best[h.want as usize];
                if h.mark > b.0 {
                    *b = (h.mark, h.place);
                }
            }
        };
        let end_of = |from: usize| from + heard[from..].iter().take_while(|h| h.part == heard[from].part).count();
        let mut best = vec![(0.0f32, 0u32); n];
        let mut at = 0;
        while at < heard.len() {
            let (a, mut b) = (heard[at].part, heard[at].part);
            let next = end_of(at);
            best.fill((0.0, 0));
            gather(&heard[at..next], &mut best);
            // What is still missing may be said in the next sentence.
            let mut far = next;
            while n > 1 && far < heard.len() && heard[far].part <= b + 2 && best.iter().any(|x| x.0 == 0.0) && time(heard[far].part).1 - time(a).0 <= REACH {
                let stop = end_of(far);
                if heard[far..stop].iter().any(|h| best[h.want as usize].0 == 0.0) {
                    gather(&heard[far..stop], &mut best);
                    b = heard[far].part;
                }
                far = stop;
            }
            at = next;
            let middle = { (time(a).0 + time(b).1) / 2.0 };
            let shot = if self.looks || !shots.is_empty() { shot_at(shots, middle) } else { None };
            let mut met = 0;
            let share = self.share(|k| {
                let look = self.ask.wants[k].look;
                let looked = look.zip(shot).map_or(0.0, |(l, s)| seen(f, s, l));
                // Words that name a look are first about the picture, and then the shot itself is the better answer.
                let mark = if look.is_some() { (best[k].0 * 0.7).max(looked * 0.85) } else { best[k].0 };
                mark.max(general[k].0)
            });
            for (k, x) in best.iter().enumerate() {
                met |= u32::from(x.0 > 0.0) << k;
            }
            let (mut steps, mut last_place, mut words_met) = (0f32, None, 0);
            for x in best.iter().filter(|x| x.0 > 0.0) {
                if let Some(p) = last_place {
                    steps += if x.1 > p { (x.1 - p - 1) as f32 } else { 12.0 };
                }
                (last_place, words_met) = (Some(x.1), words_met + 1);
            }
            let order = if words_met < 2 { 0.5 } else { (-steps / 8.0).exp() };
            let c = Candidate {
                kind: MomentKind::Said,
                file: i as u32,
                a,
                b,
                share: share - 0.04 * (b - a) as f32,
                order,
                quality: shot.map_or(0.0, |s| shots[s].score),
                met,
            };
            let Some(last) = out[first..].last_mut() else {
                out.push(c);
                continue;
            };
            if c.a <= last.b {
                // Two readings of the same sentence.
                if c.share > last.share {
                    *last = c;
                }
                continue;
            }
            let (from, before, (after, to)) = (time(last.a).0, time(last.b).1, time(c.b));
            let one_shot = shots.is_empty() || shot_at(shots, from) == shot_at(shots, to - 0.05);
            if c.a == last.b + 1 && c.met == last.met && after - before < 1.0 && to - from <= REACH && one_shot {
                (last.b, last.share) = (c.b, last.share.max(c.share));
            } else {
                out.push(c);
            }
        }
    }

    fn seen(&self, i: usize, f: &File, general: &[(f32, Whole)], first: usize, out: &mut Vec<Candidate>) {
        let shots = shots(&f.item);
        let spoken_to = out.len();
        let mut last: Option<(usize, usize)> = None;
        for (s, shot) in shots.iter().enumerate() {
            let mut met = 0;
            let mark = |k: usize| {
                let Some(l) = self.ask.wants[k].look else { return 0.0 };
                let m = seen(f, s, l);
                if l == Look::Talk && m > 0.0 && !speaks(&f.item, shot) { 0.0 } else { m }
            };
            for k in 0..self.ask.wants.len() {
                let m = mark(k);
                met |= u32::from(m >= 0.3 && m >= general[k].0) << k;
            }
            if met == 0 {
                continue;
            }
            let share = self.share(|k| mark(k).max(general[k].0));
            let c = Candidate { kind: MomentKind::Seen, file: i as u32, a: s as u32, b: s as u32, share, order: 0.0, quality: shot.score, met };
            // A shot that was taken for two, because something flashed or jumped in it, is one moment.
            if let Some((at, before)) = last
                && before + 1 == s
                && out[at].met == met
                && alike(&shots[before], shot)
                && shot.end - shots[out[at].a as usize].start <= ENOUGH
            {
                let l = &mut out[at];
                (l.b, l.share, l.quality) = (s as u32, l.share.max(share), l.quality.max(shot.score));
                last = Some((at, s));
                continue;
            }
            last = Some((out.len(), s));
            out.push(c);
        }
        // A sentence that fills its shot is told once.
        let Some(p) = &f.page else { return };
        let words = spoken(&f.item);
        let mut gone = vec![];
        for a in first..spoken_to {
            let (from, to) = (words[p.page.span(out[a].a).0].start, words[p.page.span(out[a].b).1].end);
            let near = out[spoken_to..].partition_point(|c| shots[c.b as usize].end <= from) + spoken_to;
            let Some(c) = out.get(near) else { continue };
            let (x, y) = (shots[c.a as usize].start, shots[c.b as usize].end);
            let (shared, all) = (to.min(y) - from.max(x), to.max(y) - from.min(x));
            if shared > 0.6 * all {
                gone.push(if c.share > out[a].share { a } else { near });
            }
        }
        gone.sort_unstable();
        gone.dedup();
        for g in gone.into_iter().rev() {
            out.remove(g);
        }
    }
}

/// Whether two neighbouring shots show the same.
fn alike(a: &Shot, b: &Shot) -> bool {
    a.camera == b.camera && a.faces.len() == b.faces.len() && b.start - a.end < 0.1 && super::cosine(&a.descriptor, &b.descriptor) > 0.985
}

impl Index {
    /// The best moments for a query, at most `limit` of each kind, best first.
    ///
    /// Words are looked for in what is said, in names, tags and folders, and in the titles, captions, clips, markers, notes and
    /// scenes of the film. Words for looks, such as "faces at night", are looked for in the shots. Words in quotes must be said as
    /// they stand. The last word may be unfinished, and small faults are forgiven when nothing is written like the word.
    pub fn find(&self, query: &str, limit: usize) -> Found {
        let mut ask = Ask::read(query, &self.words);
        if ask.wants.is_empty() || limit == 0 {
            return Found::default();
        }
        self.weigh(&mut ask);
        let ask = ask;
        let total = ask.wants.iter().map(|w| w.weight).sum::<f32>();
        let search = Search { index: self, ask: &ask, total, looks: ask.wants.iter().any(|w| w.look.is_some()) };
        let whole: Vec<Vec<(f32, Whole)>> = self.files.iter().map(|f| general(f, &ask.wants)).collect();
        let one = |heard: &mut Vec<Heard>, i: usize| {
            let mut out = vec![];
            search.file(i, &whole[i], &mut out, heard);
            out
        };
        let mut all: Vec<Candidate> = (0..self.files.len()).into_par_iter().map_init(Vec::new, one).flatten_iter().collect();
        let lines: Vec<(u32, &Line)> = self.film.iter().enumerate().flat_map(|(i, r)| r.lines().map(move |l| (i as u32, l))).collect();
        for (i, (_, l)) in lines.iter().enumerate() {
            let share = search.share(|k| ask.wants[k].words.iter().map(|w| l.ids.iter().map(|id| agrees(w, *id)).fold(0.0, f32::max)).fold(1.0, f32::min));
            if share > 0.0 {
                all.push(Candidate { kind: MomentKind::Film, file: u32::MAX, a: i as u32, b: i as u32, share, order: 0.0, quality: 0.0, met: 0 });
            }
        }
        // When something answers the whole query, halves of it are noise.
        let best = all.iter().map(|c| c.share).fold(0.0, f32::max);
        let floor = if best >= 0.9 { 0.62 } else { (best * 0.75).max(0.3f32.min(1.6 / ask.wants.len() as f32)) };
        all.retain(|c| c.share >= floor);

        let mut found = Found::default();
        let mut said: Vec<Moment> = vec![];
        for kind in [MomentKind::Said, MomentKind::Seen, MomentKind::Named, MomentKind::Film] {
            let mut own: Vec<Candidate> = all.iter().filter(|c| c.kind == kind).copied().collect();
            let mut count = own.len();
            let keep = limit.saturating_mul(4).max(80);
            if own.len() > keep {
                own.select_nth_unstable_by(keep, |a, b| b.worth().total_cmp(&a.worth()).then((a.file, a.a).cmp(&(b.file, b.a))));
                own.truncate(keep);
            }
            let mut list: Vec<Moment> = own
                .iter()
                .map(|c| match kind {
                    MomentKind::Said => search.tell_said(c, &whole[c.file as usize]),
                    MomentKind::Seen => search.tell_seen(c, &whole[c.file as usize]),
                    MomentKind::Named => search.tell_named(c, &whole[c.file as usize]),
                    MomentKind::Film => search.tell_line(c, &lines),
                })
                .collect();
            sort(&mut list);
            let before = list.len();
            list.retain(|m| !said.iter().any(|s| repeats(m, s)));
            count -= before - list.len();
            spread(&mut list);
            if kind == MomentKind::Said {
                said = list.clone();
            }
            list.truncate(limit);
            found.moments.extend(list);
            match kind {
                MomentKind::Said => found.counts.said = count,
                MomentKind::Seen => found.counts.seen = count,
                MomentKind::Named => found.counts.named = count,
                MomentKind::Film => found.counts.film = count,
            }
        }
        sort(&mut found.moments);
        found
    }

    /// Rare words count more, so that "the harbour in winter" is first about the harbour.
    fn weigh(&self, ask: &mut Ask) {
        let pages: Vec<&Paged> = self.files.iter().filter_map(|f| f.page.as_ref()).collect();
        let total: usize = pages.iter().map(|p| p.page.len()).sum();
        let only = ask.wants.len() == 1;
        for w in &mut ask.wants {
            let often = |l: &Vec<(u32, f32)>| pages.iter().flat_map(|p| p.meet(l).into_iter().map(|t| p.page.places(t.0).len())).sum::<usize>();
            let n = if only || w.look.is_some() { 0 } else { w.words.iter().map(often).min().unwrap_or(0) };
            let rare = (1.0 - (1.0 + n as f32).ln() / (2.0 + total as f32).ln()).clamp(0.0, 1.0);
            w.weight = if w.exact { 2.0 } else if w.look.is_some() { 1.0 } else { 0.6 + 0.8 * rare };
        }
    }
}

/// Whether a moment only tells once more what is said there: a caption, or a short recording or its clip that is named after its
/// only sentence.
fn repeats(m: &Moment, said: &Moment) -> bool {
    let together = |a: &Place, b: &Place| a.sequence == b.sequence && a.end.min(b.end) - a.start.max(b.start) > (a.end - a.start) / 2;
    match (m.kind, m.why.as_str()) {
        (MomentKind::Named, _) => m.media == said.media && said.to - said.from > 0.4 * (m.to - m.from),
        (MomentKind::Film, why @ ("Caption" | "Name of a clip")) => {
            (why == "Caption" || m.media == said.media) && m.place.as_ref().zip(said.place.as_ref()).is_some_and(|(a, b)| together(a, b))
        }
        _ => false,
    }
}

fn sort(list: &mut [Moment]) {
    list.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.media.cmp(&b.media)).then(a.from.total_cmp(&b.from)));
}

/// Lets other files come forward when one has many answers that are as good.
fn spread(list: &mut Vec<Moment>) {
    let mut seen: std::collections::HashMap<Option<vv_core::Id>, usize> = Default::default();
    let mut ranked: Vec<(f32, Moment)> = list
        .drain(..)
        .map(|m| {
            let n = seen.entry(m.media).or_default();
            *n += 1;
            (m.score - 0.004 * (*n - 1).min(20) as f32, m)
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    list.extend(ranked.into_iter().map(|r| r.1));
}

/// Where words of the query stand in a line: the first and the last word of each place, and the want.
fn spots(ids: &[(usize, Option<u32>)], wants: &[Want]) -> Vec<(usize, usize, usize)> {
    let mark = |l: &[(u32, f32)], i: usize| ids.get(i).and_then(|x| x.1).map_or(0.0, |id| agrees(l, id));
    let mut out = vec![];
    for (k, w) in wants.iter().enumerate() {
        for i in 0..ids.len() {
            let (mut at, mut slack) = (i, !w.tight);
            let fits = w.words.iter().enumerate().all(|(n, l)| {
                if n == 0 {
                    return mark(l, i) > 0.0;
                }
                at += 1;
                if mark(l, at) == 0.0 && slack {
                    (at, slack) = (at + 1, false);
                }
                mark(l, at) > 0.0
            });
            if fits && !w.words.is_empty() {
                out.push((ids[i].0, ids[at].0, k));
            }
        }
    }
    out.sort_unstable();
    out
}

impl Search<'_> {
    /// Longest run of the typed words that stands in a line as it was typed: its share of all typed words, its first word and its last.
    fn run(&self, ids: &[(usize, Option<u32>)]) -> (f32, usize, usize) {
        let typed = &self.ask.typed;
        let mut best = (0, 0);
        for i in 0..ids.len() {
            for j in 0..typed.len() {
                let n = ids[i..].iter().zip(&typed[j..]).take_while(|(a, b)| a.1.is_some() && a.1 == **b).count();
                if n > best.0 {
                    best = (n, i);
                }
            }
        }
        let (n, i) = best;
        if n == 0 { (0.0, 0, 0) } else { (n as f32 / typed.len() as f32, ids[i].0, ids[i + n - 1].0) }
    }

    fn ids<'t>(&self, words: impl Iterator<Item = &'t str>) -> Vec<(usize, Option<u32>)> {
        words.enumerate().flat_map(|(i, w)| text::split(w).map(move |t| (i, self.index.words.id(&text::stem(t)))).collect::<Vec<_>>()).collect()
    }

    /// The looks and names that answer a want better than words that are heard, in plain words.
    fn reasons(&self, item: &MediaItem, shot: Option<&Shot>, general: &[(f32, Whole)], heard: u32) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for (k, w) in self.ask.wants.iter().enumerate() {
            let (mark, why) = match (w.look, shot) {
                (Some(l), Some(s)) if l != Look::Talk || speaks(item, s) => looks::fits(s, l),
                _ => (0.0, String::new()),
            };
            let (whole, kind) = general[k];
            if heard & 1 << k != 0 && mark < 0.3 {
                continue;
            }
            let said = if mark >= 0.3 && mark >= whole {
                why
            } else if whole >= 0.3 {
                match kind {
                    Whole::Name => format!("named \"{}\"", item.name),
                    Whole::Tag => format!("tagged \"{}\"", w.shown),
                    Whole::Folder => format!("in the folder \"{}\"", w.shown),
                    Whole::Kind => w.look.map_or(String::new(), |l| looks::fits_file(item, l).1),
                }
            } else {
                continue;
            };
            if !out.contains(&said) {
                out.push(said);
            }
        }
        out
    }

    fn place(&self, item: &MediaItem, from: f64, to: f64) -> Option<Place> {
        self.index.film.iter().find_map(|r| r.shows(item.id, from, to).map(|(clip, start, end)| Place { sequence: r.sequence.id, clip: Some(clip), start, end }))
    }

    fn tell_said(&self, c: &Candidate, general: &[(f32, Whole)]) -> Moment {
        let f = &self.index.files[c.file as usize];
        let (item, words) = (&f.item, spoken(&f.item));
        let page = &f.page.as_ref().expect("a candidate comes from a page").page;
        let (a, b) = (page.span(c.a).0, page.span(c.b).1);
        let own = &words[a..=b];
        let ids = self.ids(own.iter().map(|w| w.text.as_str()));
        let mut spots = spots(&ids, &self.ask.wants);
        // Small words count where the sentence was typed as it was said.
        let (run, x, y) = self.run(&ids);
        if y > x {
            spots.push((x, y, 0));
            spots.sort_unstable();
        }
        let (text, at) = join(own.iter().map(|w| w.text.as_str()));
        let mut found: Vec<[usize; 2]> = vec![];
        for (x, y, _) in &spots {
            let (from, to) = (at[*x][0], at[*y][1]);
            match found.last_mut() {
                Some(l) if l[1] >= from => l[1] = l[1].max(to),
                _ => found.push([from, to]),
            }
        }
        let (from, to) = stretch(item, a, b);
        let first = spots.first().map_or(own[0].start, |s| own[s.0].start);
        let still = steady(shots(item), first, from, to);
        let shot = shot_at(shots(item), still).map(|i| &shots(item)[i]);
        let mut why = vec![];
        let mut quotes: Vec<&str> = found.iter().map(|r| text[r[0]..r[1]].trim_matches(|c: char| !c.is_alphanumeric())).collect();
        quotes.dedup();
        quotes.truncate(4);
        if !quotes.is_empty() {
            why.push(format!("says \"{}\"", quotes.join("\", \"")));
        }
        why.extend(self.reasons(item, shot, general, c.met));
        let share = if run >= 1.0 && self.ask.typed.len() > 1 { 1.0 } else { c.share };
        let score = (share * 0.9 + run * 0.06 + c.order * 0.015 + c.quality * 0.02).min(1.0);
        Moment {
            kind: MomentKind::Said,
            media: Some(item.id),
            from,
            to,
            score,
            why: capital(&why.join(", ")),
            text,
            found,
            still,
            place: self.place(item, from, to),
        }
    }

    fn tell_seen(&self, c: &Candidate, general: &[(f32, Whole)]) -> Moment {
        let item = &self.index.files[c.file as usize].item;
        let own = &shots(item)[c.a as usize..=c.b as usize];
        let best = own.iter().max_by(|a, b| a.score.total_cmp(&b.score)).expect("a candidate has a shot");
        let (start, end) = (own[0].start, own[own.len() - 1].end);
        let still = (best.start + best.end) / 2.0;
        let (mut from, mut to) = (start, end);
        if end - start > ENOUGH * 1.5 {
            from = (still - ENOUGH / 2.0).clamp(start, end - ENOUGH);
            to = from + ENOUGH;
        }
        Moment {
            kind: MomentKind::Seen,
            media: Some(item.id),
            from,
            to,
            score: (c.share * 0.92 + c.quality * 0.05).min(1.0),
            why: capital(&self.reasons(item, Some(best), general, 0).join(", ")),
            text: String::new(),
            found: vec![],
            still,
            place: self.place(item, from, to),
        }
    }

    fn tell_named(&self, c: &Candidate, general: &[(f32, Whole)]) -> Moment {
        let item = &self.index.files[c.file as usize].item;
        let long = item.info.duration.max(0.0);
        let best = shots(item).iter().max_by(|a, b| a.score.total_cmp(&b.score));
        let still = if item.kind == MediaKind::Image { 0.0 } else { best.map_or((long * 0.1).min(5.0), |s| (s.start + s.end) / 2.0) };
        let parts: Vec<&str> = item.name.split_inclusive(['_', '-', '.', ':', ' ']).collect();
        let ids = self.ids(parts.iter().copied());
        let mut ends: Vec<usize> = vec![];
        for p in &parts {
            ends.push(ends.last().unwrap_or(&0) + p.len());
        }
        let own = |i: usize| [ends[i] - parts[i].len(), ends[i] - parts[i].len() + parts[i].trim_end_matches(['_', '-', '.', ':', ' ']).len()];
        let found = spots(&ids, &self.ask.wants).iter().map(|(a, b, _)| [own(*a)[0], own(*b)[1]]).collect();
        Moment {
            kind: MomentKind::Named,
            media: Some(item.id),
            from: 0.0,
            to: long,
            score: (c.share * 0.95 + c.quality * 0.03).min(1.0),
            why: capital(&self.reasons(item, None, general, 0).join(", ")),
            text: item.name.clone(),
            found,
            still,
            place: self.place(item, 0.0, long),
        }
    }

    fn tell_line(&self, c: &Candidate, lines: &[(u32, &Line)]) -> Moment {
        let (reel, l) = lines[c.a as usize];
        let reel = &self.index.film[reel as usize];
        let rate = reel.sequence.settings.rate;
        let words: Vec<&str> = l.text.split_whitespace().collect();
        let ids = self.ids(words.iter().copied());
        let (text, at) = join(words.iter().copied());
        let found = spots(&ids, &self.ask.wants).iter().map(|(a, b, _)| [at[*a][0], at[*b][1]]).collect();
        let what = match l.what {
            What::Clip => "Name of a clip",
            What::ClipNote => "Note of a clip",
            What::Title => "Title",
            What::Caption => "Caption",
            What::Marker => "Marker",
            What::Note => "Note",
            What::Scene => "Scene",
            What::Chapter => "Chapter",
        };
        let own = l.clip.and_then(|id| reel.used(id));
        let (from, to) = own.map_or((rate.seconds(l.start), rate.seconds(l.end)), |u| (u.from.max(0.0), u.to));
        Moment {
            kind: MomentKind::Film,
            media: own.map(|u| u.media),
            from,
            to,
            score: (c.share * 0.92 + self.run(&ids).0 * 0.05).min(1.0),
            why: what.into(),
            text,
            found,
            still: own.map_or(from, |u| (u.from.max(0.0) + u.to) / 2.0),
            place: Some(Place { sequence: reel.sequence.id, clip: l.clip, start: l.start, end: l.end }),
        }
    }
}

/// From the first to the last word with half of the pauses around them, so that no word is clipped, but never over a cut.
fn stretch(item: &MediaItem, a: usize, b: usize) -> (f64, f64) {
    let words = spoken(item);
    let (start, end) = (words[a].start.max(0.0), words[b].end.max(words[a].start));
    let long = if item.info.duration > 0.0 { item.info.duration } else { f64::MAX };
    let before = if a > 0 { words[a - 1].end } else { 0.0 };
    let after = words.get(b + 1).map_or(long, |w| w.start);
    let (mut from, mut to) = (start - ((start - before) / 2.0).clamp(0.0, 0.15), end + ((after - end) / 2.0).clamp(0.0, 0.3));
    let list = shots(item);
    let near = list.partition_point(|s| s.end < from);
    for s in &list[near..] {
        if s.start >= to {
            break;
        }
        if s.start > from && s.start <= start {
            from = s.start;
        }
        if s.start >= end {
            to = s.start;
        }
    }
    (from, to.min(long).max(from))
}

/// The time nearest to `seconds` that is not within a few pictures of a cut.
fn steady(shots: &[Shot], seconds: f64, from: f64, to: f64) -> f64 {
    let Some(i) = shot_at(shots, seconds) else { return seconds.clamp(from, to) };
    let (a, b) = (shots[i].start.max(from), shots[i].end.min(to));
    let edge = ((b - a) / 2.0).clamp(0.0, 0.2);
    seconds.clamp(a + edge, (b - edge).max(a + edge))
}
