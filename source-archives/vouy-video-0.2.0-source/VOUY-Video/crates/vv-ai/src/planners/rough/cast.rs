//! Chooses which shot goes where.

use super::super::footage::Take;
use super::super::kit::Rng;
use super::super::look::luma;
use super::super::text::{group_of, stem};
use super::glance::Course;
use super::pace::Slot;
use super::style::{Part, Style};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use vv_core::*;

/// A shot in its place.
#[derive(Clone, Debug)]
pub(crate) struct Pick {
    pub slot: Slot,
    pub take: usize,
    pub src_in: f64,
    /// 1 is normal, 0.5 is half speed.
    pub rate: f64,
    /// Source seconds left before and after inside the same shot.
    pub before: f64,
    pub after: f64,
    pub why: String,
    pub again: bool,
    /// Slowed down because the shot is too short.
    pub stretched: bool,
}

/// Words that a line of narration shares with shots: take, score and word.
pub(crate) type Match = HashMap<usize, (f32, String)>;

/// A sentence that is heard, and the shots that fit it.
#[derive(Clone, Debug)]
pub(crate) struct Said {
    pub from: i64,
    pub to: i64,
    pub text: String,
    pub fits: Match,
    /// Narration. Its picture has to fit, because nobody is seen who says it.
    pub told: bool,
    /// Names nothing that can be seen, so the picture before it may stay.
    pub plain: bool,
}

/// How much a picture may be enlarged before it looks soft.
pub(crate) const SOFT: f64 = 2.0;

/// How much a file is enlarged to fill the frame.
pub(crate) fn enlarged(m: &MediaItem, s: &SequenceSettings) -> f64 {
    let [w, h] = super::super::look::upright(m);
    if w == 0.0 { 1.0 } else { (s.width as f64 / w).max(s.height as f64 / h) }
}

/// How often a shot can be seen without showing the same moment twice.
pub(crate) fn holds(t: &Take) -> usize {
    if t.still { 1 } else { ((t.seconds() / 12.0) as usize).clamp(1, 3) }
}

/// What the choice comes to.
#[derive(Default)]
pub(crate) struct Chosen {
    pub picks: Vec<Pick>,
    /// Places where no picture fits what is said, with the sentence.
    pub bare: Vec<(Slot, usize)>,
    /// Places with a picture whose name says nothing, under words that no other picture fits.
    pub unsure: usize,
}

pub(crate) struct Cast<'a, 'b> {
    pub takes: &'b [Take<'a>],
    pub project: &'a Project,
    pub style: &'a Style,
    pub rate: Rate,
    pub total: i64,
    pub settings: &'a SequenceSettings,
    pub lines: &'b [Said],
    /// Shots that show the place or the thing that was named with the task.
    pub about: &'b Match,
    /// Where something happens inside long shots.
    pub courses: &'b HashMap<usize, Arc<Course>>,
    /// The takes of every slot, when the order of the files decides.
    pub row: Option<Vec<std::ops::Range<usize>>>,
    /// Media with people talking to the camera. Their picture looks odd without their sound.
    pub talkers: &'b HashSet<Id>,
    pub seed: u64,
}

struct State {
    /// The best free part of each take.
    free: Vec<[f64; 2]>,
    used: Vec<Vec<[f64; 2]>>,
    /// Where each take is already seen.
    at: Vec<Vec<i64>>,
}

fn part_words(p: Part) -> &'static [&'static str] {
    match p {
        Part::Open => &["wide", "aerial", "landscape", "establishing", "sky", "city", "sunrise", "morning", "drone", "skyline", "mountain", "sea", "horizon"],
        Part::Title => &["sky", "dark", "landscape", "wide", "aerial", "calm", "silhouette", "cloud", "blur"],
        Part::Build => &["person", "people", "hand", "detail", "work", "street", "face", "close", "medium", "walk"],
        Part::Climax => &["action", "run", "jump", "crowd", "dance", "fast", "fire", "sport", "wave", "drive", "face", "smile"],
        Part::Close => &["sunset", "night", "wide", "aerial", "dusk", "calm", "sky", "sea", "horizon", "silhouette", "golden"],
    }
}

/// Which way the picture moves: right, down and in are positive.
fn heading(camera: &str) -> Option<(char, i8)> {
    let c = camera.to_lowercase();
    let has = |w: &str| c.split(|c: char| !c.is_alphanumeric()).any(|x| x == w);
    if has("left") {
        Some(('x', -1))
    } else if has("right") {
        Some(('x', 1))
    } else if has("up") {
        Some(('y', -1))
    } else if has("down") {
        Some(('y', 1))
    } else if has("in") || has("push") {
        Some(('z', 1))
    } else if has("out") || has("pull") {
        Some(('z', -1))
    } else {
        None
    }
}

pub(crate) fn whip_way(camera: &str) -> Option<&'static str> {
    match heading(camera)? {
        ('x', d) => Some(if d < 0 { "right" } else { "left" }),
        ('y', d) => Some(if d < 0 { "down" } else { "up" }),
        _ => None,
    }
}

impl Cast<'_, '_> {
    /// The sentence that is heard for most of a slot.
    fn line(&self, slot: &Slot) -> Option<usize> {
        let over = |l: &Said| l.to.min(slot.to) - l.from.max(slot.from);
        let i = (0..self.lines.len()).filter(|i| over(&self.lines[*i]) > 0).max_by_key(|i| (over(&self.lines[*i]), std::cmp::Reverse(*i)))?;
        let l = &self.lines[i];
        // A word that hangs over the cut does not decide.
        (!l.told || over(l) * 3 >= slot.frames().min(l.to - l.from)).then_some(i)
    }

    /// How spent a take is. The lowest are used first, so nothing comes back while something is left.
    fn spent(&self, t: usize, st: &State) -> usize {
        let (n, holds) = (st.at[t].len(), holds(&self.takes[t]));
        let soft = self.project.media(self.takes[t].media).is_some_and(|m| enlarged(m, self.settings) > SOFT);
        (if n < holds { n } else { 3 + 4 * (n / holds) }) + if soft { 3 } else { 0 }
    }

    /// The takes that may stand in a slot. None when nothing fits the narration.
    fn allowed(&self, pool: &[usize], slot: &Slot, need: f64, line: Option<usize>, near: [Option<usize>; 2], st: &State) -> Option<Vec<usize>> {
        let left = |t: &usize| st.at[*t].len() < holds(&self.takes[*t]) && !near.contains(&Some(*t));
        // The film ends on a picture, whatever is said last.
        if let Some(l) = line.map(|l| &self.lines[l]).filter(|l| l.told && slot.to < self.total) {
            let fit: Vec<usize> = pool.iter().copied().filter(|t| l.fits.get(t).is_some_and(|f| f.0 > 0.4) && left(t)).collect();
            if !fit.is_empty() {
                return Some(fit);
            }
            let place: Vec<usize> = pool.iter().copied().filter(|t| self.shows_it(*t) && left(t)).collect();
            if !place.is_empty() {
                return Some(place);
            }
            // Files without a telling name may fit. Only a person can know.
            let blank: Vec<usize> = if l.fits.is_empty() { pool.iter().copied().filter(|t| !self.takes[*t].named && left(t)).collect() } else { vec![] };
            let blank = if blank.is_empty() && self.takes.iter().all(|t| !t.named) { pool.iter().copied().filter(|t| !near.contains(&Some(*t))).collect() } else { blank };
            return (!blank.is_empty()).then_some(blank);
        }
        let good = |t: &usize| {
            let x = &self.takes[*t];
            (self.talkers.is_empty() || !self.talkers.contains(&x.media)) && x.seconds() * 2.0 >= need && (x.still || !x.known || x.shot.sharpness > 0.12) && !near.contains(&Some(*t))
        };
        let least = pool.iter().filter(|t| good(t)).map(|t| self.spent(*t, st)).min();
        // A film that tells something ends on a picture of it, even one that was seen, and not on anything that happens to be left.
        if slot.to >= self.total && self.lines.iter().any(|l| l.told) && self.takes.iter().all(|t| t.named) {
            let told = |t: &usize| self.shows_it(*t) || self.lines.iter().any(|l| l.fits.get(t).is_some_and(|f| f.0 > 0.4));
            let fit = |t: &usize| good(t) && told(t);
            if let Some(n) = pool.iter().filter(|t| fit(t)).map(|t| self.spent(*t, st)).min() {
                return Some(pool.iter().copied().filter(|t| fit(t) && self.spent(*t, st) == n).collect());
            }
            // The picture before it stays, or the last words stand on a card.
            if line.is_some() && near[0].is_some_and(|t| told(&t)) {
                return None;
            }
        }
        Some(match least {
            Some(n) => pool.iter().copied().filter(|t| good(t) && self.spent(*t, st) == n).collect(),
            None => pool.to_vec(),
        })
    }

    fn shows_it(&self, t: usize) -> bool {
        let best = self.about.values().map(|m| m.0).fold(0.0, f32::max);
        self.about.get(&t).is_some_and(|m| m.0 > 0.4 && m.0 > best * 0.8)
    }

    /// Where a stretch of a long shot begins so that something happens in it, away from what was seen already.
    fn moment(&self, t: usize, span: f64, used: &[[f64; 2]]) -> Option<(f64, f32)> {
        let (c, s) = (self.courses.get(&t)?, &self.takes[t].shot);
        let last = s.end.min(c.end()) - span - 0.1;
        let steps = ((last - s.start - 0.1) / 0.25).floor();
        if steps < 1.0 {
            return None;
        }
        (0..=steps as usize)
            .map(|i| s.start + 0.1 + i as f64 * 0.25)
            .filter(|a| used.iter().all(|u| a + span + 1.0 < u[0] || *a > u[1] + 1.0))
            .map(|a| (a, c.over(a, a + span)))
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.total_cmp(&a.0)))
    }

    /// Fills every slot. Slots that no shot can cover even in slow motion are split.
    pub fn choose(&self, slots: Vec<Slot>) -> Chosen {
        let n = self.takes.len();
        let mut st = State { free: self.takes.iter().map(|t| if t.still { [0.0, f64::INFINITY] } else { [t.shot.start, t.shot.end] }).collect(), used: vec![vec![]; n], at: vec![vec![]; n] };
        // Shots that are worth looking at. The rest only helps when there is not much.
        let usable = |t: &Take| t.shot.brightness > 0.02 || !t.known;
        let mut order: Vec<usize> = (0..n).filter(|i| usable(&self.takes[*i])).collect();
        if order.is_empty() {
            order = (0..n).collect();
        }
        order.sort_by(|a, b| self.takes[*b].shot.score.total_cmp(&self.takes[*a].shot.score).then(a.cmp(b)));
        let mut pool: Vec<usize> = order.iter().copied().take((slots.len() * 3).clamp(400, 3000)).collect();
        // Shots that fit the narration stay in, whatever their score.
        let mut inside: HashSet<usize> = pool.iter().copied().collect();
        for (t, _) in self.lines.iter().flat_map(|l| l.fits.iter()) {
            if pool.len() < 5000 && usable(&self.takes[*t]) && inside.insert(*t) {
                pool.push(*t);
            }
        }
        pool.sort_unstable();
        let unit: Vec<Vec<f32>> = self
            .takes
            .iter()
            .map(|t| {
                let l = t.shot.descriptor.iter().map(|v| v * v).sum::<f32>().sqrt();
                if l > 1e-6 && l.is_finite() { t.shot.descriptor.iter().map(|v| v / l).collect() } else { vec![] }
            })
            .collect();
        let usual: Vec<(HashSet<String>, Part)> = [Part::Open, Part::Title, Part::Build, Part::Climax, Part::Close].iter().map(|p| (part_words(*p).iter().map(|w| stem(w)).collect(), *p)).collect();
        // What the recipe looks for comes before what suits the place in the story.
        let wanted: Vec<HashSet<String>> = self.style.look_for.iter().map(|w| w.iter().cloned().collect()).collect();
        // Most important places first: they get the best shots.
        let rank = |p: Part| match p {
            Part::Open => 0,
            Part::Climax => 1,
            Part::Close => 2,
            Part::Title => 3,
            Part::Build => 4,
        };
        let mut todo: Vec<Slot> = slots.into_iter().filter(|s| s.bite.is_none()).collect();
        let row: Option<Vec<(i64, std::ops::Range<usize>)>> = self.row.as_ref().filter(|r| r.len() == todo.len()).map(|r| todo.iter().map(|s| s.from).zip(r.iter().cloned()).collect());
        // Sentences come first, the one with the clearest picture before the others.
        let sure = |s: &Slot| self.line(s).map(|l| &self.lines[l]).filter(|l| l.told).map(|l| (l.fits.values().map(|f| f.0).fold(0.0, f32::max) * 100.0) as i64);
        todo.sort_by_cached_key(|s| std::cmp::Reverse((sure(s).map_or(1000, |k| 100 - k), rank(s.part), s.from)));
        let mut done: BTreeMap<i64, Pick> = BTreeMap::new();
        let mut out = Chosen::default();
        while let Some(slot) = todo.pop() {
            let own = wanted.get(slot.nth).filter(|w| !w.is_empty());
            let words = own.unwrap_or_else(|| &usual.iter().find(|f| f.1 == slot.part).unwrap().0);
            let left = done.range(..slot.from).next_back().map(|x| x.1).filter(|p| p.slot.to == slot.from);
            let right = done.range(slot.to..).next().map(|x| x.1).filter(|p| p.slot.from == slot.to);
            let need = self.rate.seconds(slot.frames());
            let line = self.line(&slot);
            let near = [left.map(|p| p.take), right.map(|p| p.take)];
            // Where nobody speaks in a told film, the picture that belongs to the words stays.
            if line.is_none() && row.is_none() && self.lines.iter().any(|l| l.told) {
                let stays = |p: &&Pick| self.takes[p.take].still && self.rate.seconds(p.slot.frames() + slot.frames()) <= if slot.to >= self.total { 12.0 } else { 9.0 };
                if let Some(k) = left.filter(stays).map(|p| p.slot.from) {
                    done.get_mut(&k).unwrap().slot.to = slot.to;
                    continue;
                }
                if let Some(k) = right.filter(stays).map(|p| p.slot.from) {
                    let mut p = done.remove(&k).unwrap();
                    p.slot.from = slot.from;
                    done.insert(slot.from, p);
                    continue;
                }
            }
            let open = match &row {
                Some(r) => r.iter().rev().find(|x| x.0 <= slot.from).map(|x| x.1.clone().collect()),
                None => self.allowed(&pool, &slot, need, line, near, &st),
            };
            let Some(open) = open else {
                // The picture beside it stays when it fits these words too.
                let l = line.unwrap_or(0);
                let fits = |p: &&Pick| self.takes[p.take].still && (self.lines[l].plain || self.lines[l].fits.contains_key(&p.take) || self.shows_it(p.take)) && self.rate.seconds(p.slot.frames() + slot.frames()) <= 10.0;
                match (left.filter(fits).map(|p| p.slot.from), right.filter(fits).map(|p| p.slot.from)) {
                    (Some(k), _) => done.get_mut(&k).unwrap().slot.to = slot.to,
                    (_, Some(k)) => {
                        let mut p = done.remove(&k).unwrap();
                        p.slot.from = slot.from;
                        done.insert(slot.from, p);
                    }
                    _ => out.bare.push((slot, l)),
                }
                continue;
            };
            let fit = line.map(|l| &self.lines[l].fits);
            let best = open
                .iter()
                .map(|t| (self.value(*t, &slot, need, left, right, fit, words, &unit, &st), *t))
                .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
            let Some((_, t)) = best else { return Chosen::default() };
            let take = &self.takes[t];
            let mut win = st.free[t];
            let again = !st.at[t].is_empty();
            if !take.still && win[1] - win[0] < need.min(take.seconds()) * 0.6 {
                win = [take.shot.start, take.shot.end];
            }
            let have = win[1] - win[0];
            // Half speed is the slowest that still looks right.
            if have * 2.0 < need - 1e-9 {
                let part = ((have * 2.0 * self.rate.fps()).floor() as i64).clamp(1, slot.frames() - 1);
                todo.push(Slot { from: slot.from + part, ..slot });
                todo.push(Slot { to: slot.from + part, ..slot });
                continue;
            }
            if line.is_some_and(|l| self.lines[l].told && !self.lines[l].fits.contains_key(&t) && !self.shows_it(t)) {
                out.unsure += 1;
            }
            let calm = matches!(slot.part, Part::Open | Part::Title | Part::Close);
            let quick = self.project.media(take.media).is_some_and(|m| m.info.rate.fps() >= self.rate.fps() * 1.9);
            let rate = if take.still {
                1.0
            } else if have < need {
                have / need
            } else if quick && calm && take.shot.motion > 0.25 && have > need * 0.7 {
                0.5
            } else {
                1.0
            };
            let span = need * rate;
            let src_in = if take.still { 0.0 } else { (win[0] + (have - span) / 2.0).clamp(take.shot.start, (take.shot.end - span).max(take.shot.start)) };
            let lively = if have < need { None } else { self.moment(t, span, &st.used[t]) };
            let src_in = lively.map_or(src_in, |m| m.0);
            let named = fit.is_some_and(|f| f.contains_key(&t));
            let mut why = if self.shows_it(t) && !named { format!("Shows '{}', which was given with the task.", self.about[&t].1) } else { self.why(t, &slot, fit, words) };
            if lively.is_some_and(|m| m.1 > 0.4) {
                why.push_str(" Taken from where something happens in it.");
            }
            let pick = Pick {
                slot,
                take: t,
                src_in,
                rate,
                before: if take.still { f64::INFINITY } else { (src_in - take.shot.start).max(0.0) },
                after: if take.still { f64::INFINITY } else { (take.shot.end - src_in - span).max(0.0) },
                why,
                again,
                stretched: !take.still && have < need,
            };
            st.at[t].push(slot.from);
            if !take.still {
                st.used[t].push([src_in, src_in + span]);
                st.free[t] = widest(take.shot.start, take.shot.end, &mut st.used[t]);
            }
            done.insert(slot.from, pick);
        }
        out.picks = done.into_values().collect();
        if row.is_none() {
            self.first_things_first(&mut out.picks);
        }
        out.bare.sort_by_key(|b| b.0.from);
        out
    }

    /// The best places were filled first, so a picture can come back before another was seen at all. Those two change places.
    fn first_things_first(&self, picks: &mut [Pick]) {
        let free = |p: &Pick| self.takes[p.take].still && !self.line(&p.slot).is_some_and(|l| self.lines[l].told);
        let mut seen: HashSet<usize> = HashSet::new();
        for i in 0..picks.len() {
            if seen.contains(&picks[i].take) && free(&picks[i]) {
                let mine = picks[i].take;
                let beside = |k: usize| [k.checked_sub(1), Some(k + 1)].into_iter().flatten().filter_map(|n| picks.get(n)).map(|p| p.take);
                let next = (i + 1..picks.len()).find(|j| {
                    let new = picks[*j].take;
                    !seen.contains(&new) && free(&picks[*j]) && !beside(i).any(|t| t == new) && !beside(*j).any(|t| t == mine)
                });
                if let Some(j) = next {
                    let (a, b) = picks.split_at_mut(j);
                    let (a, b) = (&mut a[i], &mut b[0]);
                    std::mem::swap(&mut a.take, &mut b.take);
                    (a.again, b.again) = (false, true);
                    for p in [a, b] {
                        p.why = "Adds variety: every picture is seen before one comes back.".into();
                    }
                }
            }
            seen.insert(picks[i].take);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn value(&self, t: usize, slot: &Slot, need: f64, left: Option<&Pick>, right: Option<&Pick>, line: Option<&Match>, words: &HashSet<String>, unit: &[Vec<f32>], st: &State) -> f32 {
        let take = &self.takes[t];
        let s = &*take.shot;
        let mut v = s.score + 0.12 * (s.sharpness - 0.5);
        let hits = take.words.iter().filter(|w| words.contains(*w)).count();
        if hits > 0 {
            v += 0.16 + 0.05 * (hits.min(3) - 1) as f32;
        } else if take.words.iter().any(|w| words.iter().any(|x| group_of(x).iter().any(|g| group_of(w).contains(g)))) {
            v += 0.07;
        }
        // Words over a crowded picture are hard to read.
        if slot.part == Part::Title {
            let has = |w: &str| s.tags.iter().any(|t| t == w);
            v += if has("busy") || has("group") { -0.4 } else if has("calm") { 0.2 } else { 0.0 };
        }
        if let Some(m) = self.project.media(take.media) {
            v -= 0.35 * (enlarged(m, self.settings) - 1.25).clamp(0.0, 1.0) as f32;
        }
        if let Some((_, k)) = self.moment(t, need, &st.used[t]) {
            v += 0.3 * (k - 0.5);
        }
        if slot.part == Part::Open && !s.faces.is_empty() && s.motion < 0.4 {
            v -= 0.05;
        }
        // Movement follows the energy of the part.
        v += 0.35 * (1.0 - (s.motion.clamp(0.0, 1.0) - (0.1 + 0.75 * slot.energy)).abs());
        if let Some((k, _)) = line.and_then(|m| m.get(&t)) {
            v += 0.95 * k;
        }
        if self.shows_it(t) {
            v += 0.5;
        }
        if self.talkers.contains(&take.media) {
            v -= 0.55;
        }
        // Shots keep some of the order they were recorded in.
        let place = (slot.from as f32 + slot.frames() as f32 / 2.0) / self.total.max(1) as f32;
        let mine = (t as f32 + 0.5) / self.takes.len() as f32;
        v -= self.style.order * 0.7 * (place - mine).abs();
        let have = (st.free[t][1] - st.free[t][0]) as f32;
        let need = need as f32;
        if have < need {
            v -= 0.3 + 0.45 * ((need / have.max(0.05)).min(4.0) - 1.0);
        } else if have < need + 0.5 && self.style.every < 1e8 {
            // Room at both ends lets transitions breathe.
            v -= 0.05;
        }
        let used = &st.at[t];
        if !used.is_empty() {
            let far = used.iter().map(|a| (a - slot.from).abs()).min().unwrap_or(0) as f32 / self.rate.fps() as f32;
            v -= (if take.seconds() > 20.0 { 0.35 } else { 0.7 }) * used.len() as f32 + 0.6 * (1.0 - (far / 15.0).min(1.0));
        }
        for (n, before) in [(left, true), (right, false)] {
            let Some(n) = n else { continue };
            if n.take == t {
                v -= 4.0;
                continue;
            }
            let o = &self.takes[n.take];
            let u = &*o.shot;
            let same = o.media == take.media;
            if same {
                v -= 0.3;
            }
            let (a, b) = (&unit[t], &unit[n.take]);
            if !a.is_empty() && a.len() == b.len() {
                let like: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
                v += 0.3 * (1.0 - like).clamp(0.0, 1.0) - 1.6 * (like - 0.9).max(0.0) * 10.0 * 0.3;
            } else {
                let far = (0..3).map(|i| (s.color[i] - u.color[i]).abs()).sum::<f32>();
                v += 0.15 * far.min(1.0);
            }
            for w in ["wide", "medium", "detail", "aerial"] {
                if s.tags.iter().any(|t| t == w) && u.tags.iter().any(|t| t == w) {
                    v -= 0.07;
                }
            }
            let jump = (s.brightness - u.brightness).abs();
            v -= 0.25 * (jump - 0.3).max(0.0);
            let (from, to) = if before { (u, s) } else { (s, u) };
            if let (Some(p), Some(q)) = (heading(&from.camera), heading(&to.camera))
                && p.0 == q.0
            {
                v += if p.1 == q.1 { 0.08 } else { -0.16 };
            }
        }
        let mut r = Rng::new(self.seed ^ (t as u64).wrapping_mul(0x9e37_79b9) ^ ((slot.from as u64) << 24));
        v + 0.05 * r.next() as f32
    }

    fn why(&self, t: usize, slot: &Slot, line: Option<&Match>, words: &HashSet<String>) -> String {
        let take = &self.takes[t];
        let s = &*take.shot;
        if let Some((_, w)) = line.and_then(|m| m.get(&t)).filter(|m| m.0 > 0.4) {
            return format!("Fits '{w}' in the text.");
        }
        let what = if !s.faces.is_empty() {
            "A shot with people"
        } else if s.motion > 0.5 {
            "A shot with a lot of movement"
        } else if let Some(w) = take.words.iter().find(|w| words.contains(*w)) {
            return format!("'{w}' suits the {}.", slot.part.label().to_lowercase());
        } else if s.score > 0.7 {
            "One of the best shots"
        } else if s.motion < 0.15 && take.known {
            "A calm shot"
        } else {
            "Adds variety"
        };
        format!("{what} for the {}.", slot.part.label().to_lowercase())
    }
}

/// The longest part of a shot that is not used yet.
fn widest(a: f64, b: f64, used: &mut [[f64; 2]]) -> [f64; 2] {
    used.sort_by(|x, y| x[0].total_cmp(&y[0]));
    let (mut at, mut best) = (a, [a, a]);
    for u in used.iter().map(|u| *u).chain([[b, b]]) {
        if u[0] - at > best[1] - best[0] {
            best = [at, u[0]];
        }
        at = at.max(u[1]);
    }
    best
}

/// Speed keys that rush in, slow down on the action and rush out. Returns the speed and the source seconds it uses.
pub(crate) fn ramp(frames: i64, rate: Rate, room: f64) -> Option<(Speed, f64)> {
    let f = frames as f64;
    for peak in [2.6, 2.0, 1.6] {
        let mut p = Param::from(1.0);
        for (at, v) in [(0.0, peak), (0.28, peak * 0.9), (0.45, 0.45), (0.68, 0.5), (1.0, peak * 0.8)] {
            p.set_key((at * (f - 1.0)).round() as i64, Value::Num(v), Some(Ease::EaseInOut));
        }
        let mut c = Clip::new(0, "", Content::Null, 0, frames);
        c.speed = Speed { ramp: Some(p), fill: FrameFill::OpticalFlow, ..Default::default() };
        let span = c.source_span(rate);
        if span <= room {
            // The plain rate is what length checks look at.
            c.speed.rate = (span / rate.seconds(frames)).clamp(0.05, 20.0);
            return Some((c.speed, span));
        }
    }
    None
}

/// Mean colour that most shots of the film are near to, a little toward a well exposed picture.
pub(crate) fn goal(tones: &[([f64; 3], f64)]) -> Option<([f64; 3], f64)> {
    let mid = |f: &dyn Fn(&([f64; 3], f64)) -> f64| super::super::listen::median(tones.iter().map(f).collect());
    if tones.len() < 2 {
        return None;
    }
    let l = mid(&|t| luma(t.0));
    let want = (l * 0.6 + 0.42 * 0.4).clamp(0.25, 0.6);
    // Colour is kept as the ratio to brightness, so one red shot does not turn the film red.
    let ratio = [0, 1, 2].map(|i| mid(&|t| t.0[i] / luma(t.0).max(0.02)));
    Some((ratio.map(|r| (1.0 + (r - 1.0) * 0.7) * want), mid(&|t| t.1)))
}
