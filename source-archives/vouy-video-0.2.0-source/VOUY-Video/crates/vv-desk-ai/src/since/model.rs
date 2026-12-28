//! What Since shows, worked out from the history of the engine: the changes of one hand-over, their order, the counts
//! and the sentences.

use gpui::App;
use vv_core::Id;
use vv_core::control;
use vv_core::model::{Project, Sequence, Track, TrackKind};
use vv_core::query::merge_ranges;

use crate::ai_state::{self, Verdict};
use crate::control::live;
use crate::state::app;

/// Seconds of film before and after each change of "Play what changed".
const MARGIN: f64 = 2.;

/// One change in one scene, or outside all scenes.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u64,
    /// 0 when it has no place in a sequence, such as an import.
    pub sequence: Id,
    pub scene: Option<Id>,
    pub tracks: Vec<Id>,
    /// Where it lies now, in frames.
    pub spans: Vec<(i64, i64)>,
    pub what: String,
    pub why: String,
    pub unsure: bool,
    pub verdict: Verdict,
    /// The film was moved in time there since, so the older film has something else at these frames.
    pub moved: bool,
}

impl Row {
    /// The middle of its longest stretch: the frame that shows it.
    pub fn frame(&self) -> Option<i64> {
        let (a, b) = self.spans.iter().max_by_key(|(a, b)| (b - a, -a))?;
        Some(a + (b - a) / 2)
    }

    /// The frame that shows best what became of the film here: the middle of the longest stretch where other pictures lie
    /// now than before. Without one, such as for a colour, the middle of the change.
    pub fn telling(&self, old: &Project, now: &Project) -> Option<i64> {
        let (was, is) = (old.sequence(self.sequence)?, now.sequence(self.sequence)?);
        let mut best: Option<(i64, i64)> = None;
        for id in &self.tracks {
            let films = [was, is].map(|s| s.track(*id).map(|t| &**t));
            for &(from, to) in &self.spans {
                let mut cuts = vec![from, to];
                let clips = films.iter().flatten().flat_map(|t| t.clips.iter()).filter(|c| c.start < to && from < c.end());
                cuts.extend(clips.flat_map(|c| [c.start, c.end()]).filter(|f| (from..to).contains(f)));
                cuts.sort_unstable();
                let shows = |t: Option<&Track>, f: i64| t.and_then(|t| t.clips.iter().find(|c| c.start <= f && f < c.end())).map(|c| (c.id, c.start));
                for (a, b) in cuts.windows(2).map(|w| (w[0], w[1])).filter(|(a, b)| a < b) {
                    if shows(films[0], a) != shows(films[1], a) && best.is_none_or(|(x, y)| b - a > y - x) {
                        best = Some((a, b));
                    }
                }
            }
        }
        best.map(|(a, b)| a + (b - a) / 2).or_else(|| self.frame())
    }

    /// The name of the clip or of the whole track, when the change lies on one alone. Changes of one kind are told apart by it.
    pub fn subject<'a>(&self, p: &'a Project) -> Option<&'a str> {
        let s = p.sequence(self.sequence)?;
        if self.spans.is_empty() {
            let [one] = self.tracks[..] else { return None };
            return s.track(one).map(|t| t.name.as_str()).filter(|n| !n.is_empty());
        }
        let on = self.tracks.iter().filter_map(|id| s.track(*id)).flat_map(|t| t.clips.iter());
        let mut on = on.filter(|c| self.spans.iter().any(|(a, b)| c.start < *b && *a < c.end()));
        let one = on.next()?;
        (on.next().is_none() && !one.name.is_empty()).then_some(one.name.as_str())
    }

    /// Everything it touched is sound, so a picture would not show it.
    pub fn is_sound(&self, p: &Project) -> bool {
        let Some(s) = p.sequence(self.sequence) else { return false };
        !self.tracks.is_empty() && self.tracks.iter().all(|t| s.track(*t).is_some_and(|t| t.kind == TrackKind::Audio))
    }

    /// The scene and its number, or where it is when it lies in no scene.
    pub fn place(&self, p: &Project) -> String {
        let Some(s) = p.sequence(self.sequence) else { return "Not on the timeline".into() };
        let scene = self.scene.and_then(|id| numbered(s, id)).map(|(n, name)| format!("{n} {name}"));
        let here = scene.or_else(|| self.frame().map(|_| s.settings.rate.timecode(self.spans.iter().map(|x| x.0).min().unwrap_or(0))));
        match here {
            Some(at) if self.sequence == p.active_sequence => at,
            Some(at) => format!("{at}, in {}", s.name),
            None => s.name.clone(),
        }
    }
}

/// The number and the name of a scene.
pub fn numbered(s: &Sequence, scene: Id) -> Option<(usize, String)> {
    let i = s.scenes.iter().position(|x| x.id == scene)?;
    Some((i + 1, s.scenes[i].name.clone()))
}

/// Everything about one hand-over that Since shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    pub job: u64,
    /// The name that the person reads.
    pub who: String,
    /// Whether it is the built-in AI.
    pub built_in: bool,
    /// The name under which the engine knows it.
    pub agent: String,
    /// "14:06".
    pub from: String,
    pub seconds: u64,
    pub working: bool,
    pub rows: Vec<Row>,
    /// Older changes that are no longer listed. "Undo all" cannot take them back one by one.
    pub dropped: usize,
    /// Scenes the person edited in that time and the AI did not.
    pub untouched: Vec<Id>,
    pub version: Option<u64>,
}

/// The changes of a hand-over as they are now. `None` when the engine does not know it any more.
pub fn read(job: u64, cx: &App) -> Option<Changes> {
    let a = app(cx).read(cx);
    if ai_state::made_up(cx) {
        return ai_state::current(cx).since.as_ref().map(|x| made_up(x, a.project.active_sequence));
    }
    let x = a.session.since(job)?;
    Some(of(&x, &ai_state::built_in(cx)))
}

/// The hand-over that Since opens with: the one the person has not looked at, or else the last one with a change.
pub fn latest(cx: &App) -> Option<u64> {
    if let Some(x) = &ai_state::current(cx).since {
        return Some(x.job);
    }
    let session = &app(cx).read(cx).session;
    let mut jobs: Vec<u64> = session.versions().iter().filter_map(|v| v.job).collect();
    jobs.sort_unstable();
    jobs.dedup();
    jobs.into_iter().rev().find(|j| session.since(*j).is_some_and(|x| !x.changes.is_empty()))
}

fn verdict(v: control::Verdict) -> Verdict {
    match v {
        control::Verdict::Open => Verdict::Open,
        control::Verdict::Kept => Verdict::Kept,
        control::Verdict::Undone => Verdict::Undone,
        control::Verdict::Asked => Verdict::Asked,
    }
}

pub fn of(x: &control::Since, built_in: &str) -> Changes {
    Changes {
        job: x.job,
        who: live::shown_name(&x.who, built_in),
        built_in: x.who == control::ASSISTANT,
        agent: x.who.clone(),
        from: live::time_of_day(x.from),
        seconds: x.until.saturating_sub(x.from),
        working: x.working,
        rows: x
            .changes
            .iter()
            .map(|c| Row {
                id: c.id,
                sequence: c.sequence,
                scene: c.scene,
                tracks: c.tracks.clone(),
                spans: c.ranges.clone(),
                what: c.what.clone(),
                why: c.why.clone(),
                unsure: c.unsure,
                verdict: verdict(c.verdict),
                moved: c.moved,
            })
            .collect(),
        dropped: x.dropped,
        // Taking a change back is an edit of the person too, but the AI did touch that scene.
        untouched: x.untouched.iter().copied().filter(|id| !x.changes.iter().any(|c| c.scene == Some(*id))).collect(),
        version: x.version,
    }
}

/// The made-up state of the design pictures.
fn made_up(x: &ai_state::Since, sequence: Id) -> Changes {
    let row = |c: &ai_state::Change| Row {
        id: c.id,
        sequence: if c.end > c.start { sequence } else { 0 },
        scene: c.scene,
        tracks: vec![],
        spans: if c.end > c.start { vec![(c.start, c.end)] } else { vec![] },
        what: c.what.clone(),
        why: c.why.clone(),
        unsure: c.unsure,
        verdict: c.verdict,
        moved: false,
    };
    Changes {
        job: x.job,
        who: x.who.clone(),
        built_in: true,
        agent: control::ASSISTANT.into(),
        from: x.from.clone(),
        seconds: x.minutes as u64 * 60,
        working: x.working,
        rows: x.changes.iter().map(row).collect(),
        dropped: 0,
        untouched: x.untouched.clone(),
        version: None,
    }
}

/// A kind of change with the places of its changes in [`Changes::rows`].
#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    pub name: String,
    pub rows: Vec<usize>,
}

/// "1 change", "2 changes".
pub fn some(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// "7", "7 and 21", "7, 21 and 30".
pub fn listed(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// "less than a minute", "1 minute", "58 minutes", "2 hours 5 minutes".
fn lasted(seconds: u64) -> String {
    match (seconds + 30) / 60 {
        0 => "less than a minute".into(),
        m @ 1..60 => some(m as usize, "minute"),
        m if m % 60 == 0 => some(m as usize / 60, "hour"),
        m => format!("{} {}", some(m as usize / 60, "hour"), some(m as usize % 60, "minute")),
    }
}

impl Changes {
    pub fn count(&self) -> usize {
        self.rows.len() + self.dropped
    }

    /// The changes that are in the film now.
    pub fn standing(&self) -> usize {
        self.rows.iter().filter(|r| r.verdict != Verdict::Undone).count()
    }

    /// The choices that wait for a word of the person.
    pub fn open(&self) -> usize {
        self.rows.iter().filter(|r| r.unsure && r.verdict == Verdict::Open).count()
    }

    /// "Claude edited for 58 minutes. 143 changes in 11 scenes."
    pub fn sentence(&self, s: &Sequence) -> String {
        let who = live::first(&self.who);
        let begin = if self.working { format!("{who} has edited for {} and is not done.", lasted(self.seconds)) } else { format!("{who} edited for {}.", lasted(self.seconds)) };
        let mut scenes: Vec<Id> = self.rows.iter().filter(|r| r.sequence == s.id).filter_map(|r| r.scene).collect();
        scenes.sort_unstable();
        scenes.dedup();
        let places = if scenes.is_empty() { String::new() } else { format!(" in {}", some(scenes.len(), "scene")) };
        let gone = self.rows.len() - self.standing();
        let gone = if gone == 0 { String::new() } else { format!(" {gone}\u{a0}undone.") };
        format!("{begin} {}{places}.{gone}", some(self.count(), "change"))
    }

    /// The choices it was not sure about, in the order of the film.
    pub fn choices(&self) -> Vec<usize> {
        self.in_order(|r| r.unsure)
    }

    /// The changes it was sure about by kind, most first.
    pub fn kinds(&self) -> Vec<Kind> {
        let mut out: Vec<Kind> = vec![];
        let mut at: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for i in self.in_order(|r| !r.unsure) {
            let name = self.rows[i].what.as_str();
            let k = *at.entry(name).or_insert_with(|| {
                out.push(Kind { name: name.to_string(), rows: vec![] });
                out.len() - 1
            });
            out[k].rows.push(i);
        }
        out.sort_by(|a, b| b.rows.len().cmp(&a.rows.len()).then_with(|| a.name.cmp(&b.name)));
        out
    }

    fn in_order(&self, which: impl Fn(&Row) -> bool) -> Vec<usize> {
        let mut all: Vec<usize> = (0..self.rows.len()).filter(|i| which(&self.rows[*i])).collect();
        all.sort_by_key(|i| {
            let r = &self.rows[*i];
            (r.sequence, r.spans.iter().map(|x| x.0).min().unwrap_or(i64::MAX), r.id)
        });
        all
    }

    /// "It did not touch the scenes you edited: 7, 21 and 30."
    pub fn untouched(&self, s: &Sequence) -> Option<String> {
        let mut numbers: Vec<usize> = self.untouched.iter().filter_map(|id| numbered(s, *id)).map(|x| x.0).collect();
        numbers.sort_unstable();
        match numbers.as_slice() {
            [] => None,
            [one] => Some(format!("It did not touch the scene you edited: {one}.")),
            all => Some(format!("It did not touch the scenes you edited: {}.", listed(&all.iter().map(|n| n.to_string()).collect::<Vec<_>>()))),
        }
    }

    /// The stretches that changed and are in the film now, of these rows or of all.
    pub fn stretches(&self, sequence: Id, only: Option<&[usize]>) -> Vec<(i64, i64)> {
        let some = |i: usize| only.is_none_or(|o| o.contains(&i));
        let spans = self.rows.iter().enumerate().filter(|(i, r)| r.sequence == sequence && r.verdict != Verdict::Undone && some(*i)).flat_map(|(_, r)| r.spans.iter().copied());
        merge_ranges(spans.collect(), 0)
    }

    /// What "Play what changed" plays: every stretch with two seconds before and after it, joined where they meet.
    pub fn play(&self, s: &Sequence) -> Vec<(i64, i64)> {
        let margin = s.settings.rate.frames(MARGIN);
        let end = s.duration();
        let wide = self.stretches(s.id, None).into_iter().map(|(a, b)| ((a - margin).max(0), (b + margin).min(end)));
        merge_ranges(wide.filter(|(a, b)| a < b).collect(), 0)
    }

    /// The name on the picture while it plays: the scene of the change at this frame, or of the next one.
    pub fn label(&self, s: &Sequence, frame: i64) -> String {
        let last = |r: &&Row| r.spans.iter().map(|x| x.1).max().unwrap_or(0);
        let here = self.rows.iter().filter(|r| r.sequence == s.id && r.verdict != Verdict::Undone && !r.spans.is_empty());
        let next = here.clone().filter(|r| last(r) > frame).min_by_key(|r| (r.spans.iter().map(|x| x.0).filter(|a| *a > frame).min().unwrap_or(frame), r.id));
        let Some(r) = next.or_else(|| here.max_by_key(last)) else { return "Changed".into() };
        match r.scene.and_then(|id| numbered(s, id)) {
            Some((n, name)) => format!("Changed: scene {n}, {name}"),
            None => format!("Changed: {}", r.what),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::{Command, NewClip, Placement};
    use vv_core::model::Content;
    use vv_core::Editor;

    fn row(id: u64, what: &str, scene: Option<Id>, span: (i64, i64)) -> Row {
        Row { id, sequence: 1, scene, tracks: vec![], spans: vec![span], what: what.into(), why: String::new(), unsure: false, verdict: Verdict::Open, moved: false }
    }

    /// Scenes of a thousand frames, with a card over all of them or with nothing.
    fn film(scenes: i64, card: bool) -> Project {
        let mut e = Editor::new(Project::new("Film"));
        let s = e.project().active().clone();
        for i in 0..scenes {
            e.apply(Command::AddScene { sequence: s.id, start: i * 1000, duration: 1000, name: format!("Scene {}", i + 1), chapter: None }).unwrap();
        }
        if card {
            let track = s.tracks_of(TrackKind::Video).next().unwrap().id;
            let clip = NewClip { duration: Some(scenes * 1000), ..NewClip::new(Content::Generator { kind: "solid".into() }, 0) };
            e.apply(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
        }
        (**e.project()).clone()
    }

    fn some_changes(s: &Sequence) -> Changes {
        let at = |i: usize| Some(s.scenes[i].id);
        let mut rows = vec![row(1, "Trim", at(0), (100, 200)), row(2, "Trim", at(1), (1100, 1200)), row(3, "Volume", at(0), (150, 180)), row(4, "Move", at(2), (2100, 2200))];
        rows[3].unsure = true;
        rows.iter_mut().for_each(|r| r.sequence = s.id);
        Changes { job: 7, who: "Claude".into(), from: "14:06".into(), seconds: 58 * 60 + 4, rows, untouched: vec![s.scenes[4].id, s.scenes[3].id], ..Default::default() }
    }

    #[test]
    fn the_sentence_holds_the_true_numbers() {
        let p = film(6, false);
        let s = p.active();
        let mut c = some_changes(s);
        assert_eq!(c.sentence(s), "Claude edited for 58 minutes. 4 changes in 3 scenes.");
        c.rows[0].verdict = Verdict::Undone;
        c.dropped = 10;
        (c.working, c.seconds) = (true, 8);
        assert_eq!(c.sentence(s), "Claude has edited for less than a minute and is not done. 14 changes in 3 scenes. 1\u{a0}undone.");
        c.rows.truncate(1);
        (c.dropped, c.working, c.seconds, c.who) = (0, false, 7500, "the AI".into());
        c.rows[0].scene = None;
        assert_eq!(c.sentence(s), "The AI edited for 2 hours 5 minutes. 1 change. 1\u{a0}undone.");
    }

    #[test]
    fn choices_stand_apart_and_the_others_are_counted_by_kind() {
        let p = film(6, false);
        let c = some_changes(p.active());
        assert_eq!(c.choices(), [3]);
        assert_eq!(c.kinds(), [Kind { name: "Trim".into(), rows: vec![0, 1] }, Kind { name: "Volume".into(), rows: vec![2] }]);
        assert_eq!(c.untouched(p.active()).unwrap(), "It did not touch the scenes you edited: 4 and 5.");
    }

    #[test]
    fn only_what_changed_is_played_with_two_seconds_around_it() {
        let empty = film(6, false);
        assert_eq!(some_changes(empty.active()).play(empty.active()), [], "a film without a clip has nothing to play");
        let p = film(6, true);
        let two = p.active().settings.rate.frames(2.);
        let mut c = some_changes(p.active());
        assert_eq!(c.play(p.active()), [(100 - two, 200 + two), (1100 - two, 1200 + two), (2100 - two, 2200 + two)]);
        c.rows[1].verdict = Verdict::Undone;
        assert_eq!(c.play(p.active()), [(100 - two, 200 + two), (2100 - two, 2200 + two)]);
        assert_eq!(c.label(p.active(), 100 - two), "Changed: scene 1, Scene 1");
        assert_eq!(c.label(p.active(), 2100 - two), "Changed: scene 3, Scene 3");
        assert_eq!(c.label(p.active(), 2199 + two), "Changed: scene 3, Scene 3");
    }

    #[test]
    fn a_trim_is_named_by_its_clip_and_shown_where_the_films_differ() {
        let old = film(1, true);
        let track = old.active().tracks_of(TrackKind::Video).next().unwrap();
        let clip = track.clips[0].id;
        let mut e = Editor::new(old.clone());
        e.apply(Command::Trim { id: clip, edge: vv_core::edit::Edge::End, to: 800, ripple: false, linked: true }).unwrap();
        let mut r = row(1, "Trim", None, (0, 1000));
        (r.sequence, r.tracks) = (old.active().id, vec![track.id]);
        assert_eq!(r.telling(&old, e.project()), Some(900), "the picture that went");
        assert_eq!(r.telling(&old, &old), Some(500), "nothing else lies there");
        assert_eq!(r.subject(&old), Some(track.clips[0].name.as_str()));
        e.apply(Command::Split { sequence: r.sequence, frame: 400, ids: vec![clip] }).unwrap();
        assert_eq!(r.subject(e.project()), None, "two clips have no one name");
        r.spans.clear();
        assert_eq!(r.subject(&old), Some(track.name.as_str()), "the settings of a track");
    }

    #[test]
    fn a_change_is_shown_by_the_middle_of_its_longest_stretch() {
        let mut r = row(1, "Trim", None, (0, 10));
        r.spans.push((100, 200));
        assert_eq!(r.frame(), Some(150));
        r.spans.clear();
        assert_eq!(r.frame(), None);
    }
}
