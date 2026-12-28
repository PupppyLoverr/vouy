//! The flagship: from footage to a finished first cut.

mod cast;
mod glance;
mod pace;
mod style;
pub(crate) mod voice;

pub(crate) use cast::{goal, ramp};
pub(crate) use style::find as find_style;

use super::Brief;
use super::footage::{Index, Take, takes};
use super::kit::{Draft, Rng, clock, keyed, map, place, plural, whole};
use super::listen::{self, Grid, has_words};
use super::look::{self, Drift, Tone, centre_on, drift, focus, layer, tone_of, transfer};
use super::music::{curve_at, duck_curve};
use super::sound::{Cue, Shelf, Use, air_for, bed, cue, place_cues, whoosh_for};
use super::text::{shorten, words_of};
use super::titles::{self, Card};
use crate::{AiError, AssetRequest, Later, Plan, Result, Toolbox};
use cast::{Cast, Pick, Said, enlarged};
use pace::{Act, Pace, Slot, acts};
use std::collections::{HashMap, HashSet};
use style::{Part, Style};
use voice::{Bite, Line};
use vv_audio::synth::MusicSpec;
use vv_core::edit::{CaptionLine, NewClip, Target, TrackPatch};
use vv_core::*;
use vv_library::recipes::{Captions, Ending, Recipe};

/// Longest film a plan is made for.
const LONGEST: f64 = 4.0 * 3600.0;

/// Names a project has before anybody names it.
const PLAIN: &[&str] = &["untitled", "new", "project", "my", "film", "video", "movie", "test", "demo", "sequence", "timeline", "edit", "draft"];

struct Music {
    item: MediaItem,
    /// Already in the project.
    id: Option<Id>,
    /// Start frame, source seconds and frames.
    pieces: Vec<(i64, f64, i64)>,
    grid: Grid,
    reason: String,
}

/// A shot ready to be placed.
struct Shown<'a> {
    from: i64,
    to: i64,
    media: &'a MediaItem,
    take: Option<usize>,
    shot: Option<Shot>,
    src_in: f64,
    speed: Speed,
    before: f64,
    after: f64,
    slot: Slot,
    note: String,
}

fn has_picture(m: &MediaItem) -> bool {
    m.kind != MediaKind::Audio && (m.kind == MediaKind::Image || m.info.duration > 0.0)
}

/// Says so when there is less footage than film, before any long work starts. None when there is enough.
pub fn footage_note(project: &Project, brief: &Brief) -> Option<String> {
    let chosen: Vec<Id> = brief.media.iter().copied().filter(|id| project.media(*id).is_some_and(|m| has_picture(m))).collect();
    short_of(&takes(project, &chosen), brief.seconds)
}

fn short_of(all: &[Take], seconds: f64) -> Option<String> {
    let stills = all.iter().filter(|t| t.still).count();
    let moving: f64 = all.iter().filter(|t| !t.still).map(|t| t.seconds()).sum();
    // A picture holds for about four seconds.
    let have = moving + stills as f64 * 4.0;
    if all.is_empty() || !seconds.is_finite() || have >= seconds {
        return None;
    }
    let what = if moving > 0.0 { format!("is {} of footage", clock(have)) } else if stills == 1 { "is 1 picture".into() } else { format!("are {stills} pictures") };
    Some(format!("There {what} for {} of film, so shots are seen several times or play slowly. A film of up to {} needs no repeats.", clock(seconds), clock((have * 0.8).max(1.0))))
}

/// Builds a finished first cut in a new sequence.
pub fn rough_cut(project: &Project, brief: &Brief, tools: &dyn Toolbox) -> Result<Plan> {
    let (style, known) = style::named(&brief.style);
    cut_like(project, &style, known, brief, tools)
}

/// The same with a recipe, which may be somebody's own. The style of the brief does not count.
pub(crate) fn cut_from(project: &Project, recipe: &Recipe, brief: &Brief, tools: &dyn Toolbox) -> Result<Plan> {
    cut_like(project, &Style::of(recipe), true, brief, tools)
}

fn cut_like(project: &Project, style: &Style, known: bool, brief: &Brief, tools: &dyn Toolbox) -> Result<Plan> {
    let settings = project.active().settings.clone();
    let rate = settings.rate;
    if !brief.seconds.is_finite() || brief.seconds < 1.0 {
        return Err(AiError::Invalid("Choose a length of at least 1 second.".into()));
    }
    if brief.seconds > LONGEST {
        return Err(AiError::Invalid("Choose a length of up to 4 hours.".into()));
    }
    let total = rate.frames(brief.seconds).max(1);
    let mut media: Vec<Id> = brief.media.iter().copied().filter(|id| project.media(*id).is_some_and(|m| has_picture(m))).collect();
    if brief.media.is_empty() {
        media = project.media.iter().filter(|m| has_picture(m)).map(|m| m.id).collect();
    } else if media.is_empty() {
        return Err(AiError::Invalid("None of the chosen files has a picture. Choose some video or pictures.".into()));
    }
    let all = takes(project, &media);
    if all.is_empty() {
        return Err(AiError::Invalid("There is no footage to cut yet. Import some video or pictures first.".into()));
    }
    let title = film_title(project, brief);
    let mut d = Draft::new(project, format!("Cut {} of {}", style.called, clock(brief.seconds)));
    // Too little footage is known before any work is done, so it is said first.
    let short = short_of(&all, brief.seconds);
    d.warn(short.clone().unwrap_or_default());
    if !known && !brief.style.trim().is_empty() {
        d.warn(format!("'{}' is not a style, so this is cut as a montage.", shorten(&brief.style, 30)));
    }
    if all.iter().all(|t| !t.known) {
        d.warn("The footage has not been analysed, so shots are chosen blindly. Analyse it for a better cut.");
    }

    // The music comes first, because everything is cut to it.
    let titled = brief.titles && !title.is_empty();
    let plain = acts(style, total, rate, None, titled);
    let music = if brief.add_music || brief.music.is_some() { score(project, brief, style, &plain, total, rate, tools, &mut d) } else { None };
    let grid = music.as_ref().map(|m| &m.grid).filter(|g| !g.beats.is_empty());
    if music.as_ref().is_some_and(|m| !m.grid.steady) {
        d.warn("The music has no steady beat, so cuts follow the length of the shots instead.");
    }
    let acts = acts(style, total, rate, grid, titled);

    // Who talks, and when.
    let (lines, notes) = if brief.script.trim().is_empty() { (vec![], vec![]) } else { voice::narrate(&brief.script, &acts, total, rate, tools) };
    notes.into_iter().for_each(|n| d.warn(n));
    // People may only be heard, while pictures show what they talk about.
    let heard_only = project.media.iter().filter(|m| m.kind == MediaKind::Audio && has_words(m) && brief.music != Some(m.id) && brief.media.contains(&m.id)).map(|m| m.id);
    let speakers: Vec<Id> = heard_only.chain(media.iter().copied()).collect();
    let bites = if brief.script.trim().is_empty() { voice::bites(project, &speakers, style, &acts, total, rate, tools) } else { vec![] };
    let spoken: Vec<(i64, i64)> = lines.iter().filter(|l| l.item.is_some()).map(|l| (l.from, l.from + l.frames)).chain(bites.iter().map(|b| (b.from, b.from + b.frames))).collect();

    // Places for shots, then the shots.
    let talking: HashSet<Id> = media.iter().copied().filter(|m| project.media(*m).is_some_and(|m| has_words(m))).collect();
    let cutaways = all.iter().any(|t| !talking.contains(&t.media));
    let mut pace = Pace::new(style, rate, grid, total, brief.seed);
    let heard: Vec<Bite> = bites.iter().filter(|b| project.media(b.media).is_some_and(|m| has_picture(m))).cloned().collect();
    let slots = plan_slots(&mut pace, &acts, &heard, total, rate, style, cutaways);
    let room = all.iter().filter(|t| !talking.contains(&t.media) || !cutaways).map(cast::holds).sum();
    let slots = gather(slots, room, style, rate);
    let slots = if style.order >= 10.0 && bites.is_empty() && lines.is_empty() && all.iter().all(|t| t.still) { every_one(slots, all.len(), style, grid, rate) } else { slots };
    let index = Index::new(&all);
    let said: Vec<Said> = lines
        .iter()
        .map(|l| (l.from, l.frames, l.text.as_str(), true))
        .chain(bites.iter().map(|b| (b.from, b.frames, b.text.as_str(), false)))
        .flat_map(|(from, frames, text, told)| spread(text, from, frames).into_iter().map(move |s| (s, told)))
        .map(|((from, to, text), told)| {
            // "The third day" is no wish for a picture by day.
            let words: Vec<String> = text.split_whitespace().map(super::text::norm).filter(|w| !told || !matches!(w.as_str(), "day" | "days" | "today")).collect();
            let plain = !words.iter().any(|w| !super::text::is_stop(w) && !super::text::group_of(&super::text::stem(w)).is_empty());
            Said { from, to, fits: index.find(&all, &words).into_iter().take(200).map(|f| (f.take, (f.score, f.said))).collect(), text, told, plain }
        })
        .collect();
    let told = Facts::of(&brief.facts);
    let given: Vec<String> = told.under.split_whitespace().chain(told.head.split_whitespace()).map(super::text::norm).filter(|w| !super::text::is_stop(w)).collect();
    let about = if given.is_empty() { Default::default() } else { index.find(&all, &given).into_iter().take(50).map(|f| (f.take, (f.score, f.said))).collect() };
    let slots = on_sentences(slots, &said, &acts, pace.least.max(rate.frames(1.0)));
    let none = HashSet::new();
    let courses = glance::courses(project, &all, tools);
    let row = (style.order >= 10.0 && slots.iter().all(|s| s.bite.is_none()) && lines.is_empty()).then(|| {
        let at = |i: usize| i * all.len() / slots.len();
        (0..slots.len()).map(|i| at(i)..at(i + 1).max(at(i) + 1)).collect()
    });
    let cast = Cast { takes: &all, project, style, rate, total, settings: &settings, lines: &said, about: &about, courses: &courses, row, talkers: if cutaways { &talking } else { &none }, seed: brief.seed };
    let fixed: Vec<Slot> = slots.iter().copied().filter(|s| s.bite.is_some()).collect();
    let mut chosen = cast.choose(slots);
    let (bare, on_cards) = whole_cards(&mut chosen, &said, total, rate);
    if !bare.is_empty() {
        d.warn(format!("No footage fits {}, so {} on a plain card: {}. Add a picture of it to replace the card.", plural(bare.len(), "sentence", "sentences"), if bare.len() == 1 { "it stands" } else { "they stand" }, super::talk::list(&bare.iter().take(3).map(|b| format!("'{}'", shorten(&b.2, 40))).collect::<Vec<_>>())));
    }
    if chosen.unsure > 0 {
        d.warn(format!("The names of the files do not say what they show, so nobody checked whether {} what is said. Give the files telling names or tags for a better match.", plural(chosen.unsure, "shot fits", "shots fit")));
    }
    let shown = show(project, &all, chosen.picks, &fixed, &heard, style, rate);
    let (repeats, slow) = (shown.iter().filter(|s| s.2).count(), shown.iter().filter(|s| s.3).count());
    let shown: Vec<Shown> = shown.into_iter().map(|s| s.0).collect();
    if repeats * 5 > shown.len() && short.is_none() {
        let have: f64 = all.iter().filter(|t| !t.still).map(|t| t.seconds()).sum();
        d.warn(format!("There {} {} for {} of film, so {} more than once. More footage gives a better film.", if have > 0.0 || all.len() == 1 { "is" } else { "are" }, if have > 0.0 { format!("{} of shots", clock(have)) } else { plural(all.len(), "picture", "pictures") }, clock(brief.seconds), plural(repeats, "shot is seen", "shots are seen")));
    }
    let mut small: Vec<&str> = shown.iter().filter(|s| enlarged(s.media, &settings) > cast::SOFT).map(|s| s.media.name.as_str()).collect();
    small.sort_unstable();
    small.dedup();
    if let Some(first) = small.first() {
        d.warn(format!("{} {} small for this frame and may look soft.", if small.len() == 1 { format!("'{}'", shorten(first, 40)) } else { format!("'{}' and {} more", shorten(first, 40), plural(small.len() - 1, "file", "files")) }, if small.len() == 1 { "is" } else { "are" }));
    }
    if slow * 4 > shown.len() {
        d.warn("Many shots are short, so they play in slow motion.");
    }

    // Everything the other steps build on.
    d.step(format!("Make a sequence of {}", clock(brief.seconds)), format!("{} by {} at {:.3} frames a second, like the open one.", settings.width, settings.height, rate.fps()).replace(".000 ", " "), 1.0).required = true;
    let label = if title.is_empty() { format!("{} cut", style.name) } else { title.clone() };
    let seq = d.run(Command::AddSequence { name: label, settings: Some(settings.clone()) })?.first();
    let s = d.sequence(seq)?;
    let mut tracks: HashMap<&str, Id> = HashMap::new();
    let mut spare: HashMap<bool, Vec<Id>> = HashMap::from([(true, s.tracks_of(TrackKind::Video).map(|t| t.id).rev().collect()), (false, s.tracks_of(TrackKind::Audio).map(|t| t.id).rev().collect())]);
    use TrackRole::*;
    for (name, role) in [("Film", Picture), ("Look", Look), ("Titles", Title), ("Titles 2", Title), ("Titles 3", Title), ("Titles 4", Title), ("Titles 5", Title), ("Titles 6", Title), ("Voice", Voice), ("Music", Music), ("Natural sound", Sound)] {
        let video = role.kind() == TrackKind::Video;
        let id = match spare.get_mut(&video).and_then(|v| v.pop()) {
            Some(id) => {
                d.run(Command::UpdateTrack { id, patch: TrackPatch { name: Some(name.into()), role: Some(Some(role)), ..Default::default() } })?;
                id
            }
            None => d.run(Command::AddTrack { sequence: seq, kind: role.kind(), name: Some(name.into()), index: None, role: Some(role) })?.first(),
        };
        tracks.insert(name, id);
    }
    let bin = d.run(Command::AddBin { name: format!("Sounds for {}", if title.is_empty() { "the film" } else { &title }), parent: None })?.first();
    d.run(Command::SetActiveSequence { id: seq })?;

    let film = tracks["Film"];
    let files: HashSet<Id> = shown.iter().map(|s| s.media.id).collect();
    let on_beat = grid.filter(|g| g.steady).map(|g| {
        let beats: HashSet<i64> = g.beats.iter().map(|b| rate.frames_floor(*b)).collect();
        shown.iter().skip(1).filter(|s| beats.contains(&s.from)).count()
    });
    d.step(
        format!("Place {} from {}", plural(shown.len(), "shot", "shots"), plural(files.len(), "file", "files")),
        match on_beat {
            Some(n) if n > 0 => format!("{n} of {} cuts are on the beat at {:.0} beats per minute. Each clip has a note that says why it was chosen.", shown.len() - 1, grid.map_or(0.0, |g| g.bpm)),
            _ => "Each clip has a note that says why it was chosen.".into(),
        },
        0.8,
    )
    .required = true;
    d.last().at = Some([0, total]);
    let mut ids: Vec<Id> = vec![];
    let mut punched = false;
    for (i, x) in shown.iter().enumerate() {
        let near = i > 0 && x.take.is_some() && shown[i - 1].take == x.take && enlarged(x.media, &settings) * 1.25 <= SHARP;
        punched = near && !punched;
        let id = add_shot(&mut d, film, x, i, shown.len(), punched, &settings, style)?;
        ids.push(id);
    }

    if !bare.is_empty() {
        let ground = ground(&shown);
        for (a, b, text) in &bare {
            d.step(format!("Card '{}'", shorten(text, 40)), "No footage fits these words, so they are shown.", 0.8).at = Some([*a, *b]);
            let clip = NewClip { name: "Ground".into(), duration: Some(b - a), params: map([("color", ground.as_str().into())]), note: "No footage fits what is said here.".into(), ..NewClip::new(Content::Generator { kind: "solid".into() }, *a) };
            d.run(Command::AddClip { track: film, clip: Box::new(clip), placement: Placement::Strict })?;
            for (_, mut clip) in titles::card(Card::Say, &style.titles, text, "", &settings, b - a) {
                clip.start += a;
                d.run(Command::AddClip { track: tracks["Titles"], clip: Box::new(clip), placement: Placement::Overwrite })?;
            }
        }
    }

    if brief.grade {
        grade(&mut d, &shown, &ids, style, tracks["Look"], total, tools)?;
    }
    if let Some(m) = &music {
        lay_music(&mut d, m, tracks["Music"], bin, total, rate)?;
    }
    lay_voice(&mut d, project, &lines, &bites, tracks["Voice"], bin, rate)?;
    if let Some(db) = style.natural {
        natural(&mut d, project, &shown, &ids, &spoken, tracks["Natural sound"], db, rate)?;
    }
    if brief.titles {
        let taken = bare.iter().map(|b| (b.0, b.1)).collect();
        cards(&mut d, seq, &title, &brief.facts, &lines, &bites, &acts, taken, total, style, &settings, &tracks, tools)?;
    }
    let silent = !lines.is_empty() && lines.iter().all(|l| l.item.is_none());
    if brief.captions || silent {
        captions(&mut d, project, seq, &lines, &bites, &on_cards, style, &settings)?;
    }
    // After everything else that changes clips, because each command checks all transitions again.
    if brief.transitions {
        join_shots(&mut d, film, &shown, &ids, &acts, style, rate)?;
    }
    if brief.sound_design {
        effects(&mut d, seq, bin, film, &shown, &all, &acts, titled, total, style, tools)?;
    }
    mix(&mut d, seq, tracks["Music"], &spoken, &music, style, total, rate, brief.sketch, tools)?;
    d.step("Mark the parts of the film", "Markers show where each part begins.", 1.0);
    let names = style::act_names(style, &acts.iter().map(|a| a.part).collect::<Vec<_>>());
    for (i, a) in acts.iter().enumerate() {
        d.run(Command::AddMarker { sequence: seq, frame: a.from, name: names[i].clone(), note: format!("{} long.", whole(rate.seconds(a.to - a.from))), color: (i % 8) as u8, duration: 0 })?;
    }
    // Rows that nothing was put on only get in the way.
    for t in d.sequence(seq)?.tracks.iter().filter(|t| t.clips.is_empty()) {
        d.run(Command::RemoveTrack { id: t.id })?;
    }
    if d.sequence(seq)?.duration() != total {
        return Err(AiError::Failed("The cut did not come out at the right length. Please report this with your project.".into()));
    }
    let mut parts = vec![format!("{} in {}", plural(shown.len(), "shot", "shots"), plural(acts.len(), "part", "parts"))];
    if let Some(m) = &music {
        parts.push(format!("music at {:.0} beats per minute", m.grid.bpm).replace("music at 0 beats per minute", "music"));
    }
    if !lines.is_empty() {
        parts.push(if silent { "your script as subtitles" } else { "your script as narration" }.into());
    }
    if !bites.is_empty() {
        parts.push(plural(bites.len(), "part where people talk", "parts where people talk"));
    }
    Ok(d.finish(format!("{} of {}: {}. Everything stays editable.", super::text::capital(&style.called), clock(rate.seconds(total)), super::talk::list(&parts))))
}

fn film_title(p: &Project, brief: &Brief) -> String {
    let t = brief.title.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    let words = words_of(&p.name);
    if words.iter().all(|w| PLAIN.contains(&w.as_str()) || w.chars().all(|c| c.is_ascii_digit())) { String::new() } else { p.name.trim().to_string() }
}

/// How much a picture may be enlarged when there is a choice.
const SHARP: f64 = 1.3;

/// Joins neighbouring places while there are more of them than pictures to see, so that pictures stay longer and do not come back.
fn gather(mut slots: Vec<Slot>, room: usize, style: &Style, rate: Rate) -> Vec<Slot> {
    let usual = ((style.slow + style.fast) * 0.8).clamp(2.5, 6.0);
    // A film with a hard beat may show a picture twice rather than hold it for long.
    let limits: &[f64] = if style.order >= 10.0 { &[9.0] } else if style.hard { &[usual] } else { &[usual, 5.0, 6.0, 7.5] };
    for most in limits.iter().map(|m| rate.frames(*m)) {
        while slots.iter().filter(|s| s.bite.is_none()).count() > room.max(1) {
            let joined = |i: usize| slots[i + 1].to - slots[i].from;
            let next = (0..slots.len().saturating_sub(1))
                .filter(|i| slots[*i].bite.is_none() && slots[i + 1].bite.is_none() && slots[*i].nth == slots[i + 1].nth && joined(*i) <= most)
                .min_by_key(|i| (joined(*i), *i));
            let Some(i) = next else { break };
            slots[i].to = slots[i + 1].to;
            slots.remove(i + 1);
        }
    }
    slots
}

/// A tour shows every photo it was given, so long places are divided until each has one.
fn every_one(mut slots: Vec<Slot>, pictures: usize, style: &Style, grid: Option<&Grid>, rate: Rate) -> Vec<Slot> {
    let least = rate.frames((style.slow * 0.4).max(2.0)).max(1);
    while slots.len() < pictures {
        let long = |s: &Slot| if s.part == Part::Title { 0 } else { s.to - s.from };
        let Some(i) = (0..slots.len()).max_by_key(|i| (long(&slots[*i]), std::cmp::Reverse(*i))).filter(|i| long(&slots[*i]) >= least * 2) else { break };
        let (s, middle) = (slots[i], (slots[i].from + slots[i].to) / 2);
        let beat = grid.and_then(|g| g.beats.iter().map(|b| rate.frames(*b)).min_by_key(|b| (b - middle).abs())).filter(|b| b - s.from >= least && s.to - b >= least);
        let at = beat.unwrap_or(middle);
        slots[i].to = at;
        slots.insert(i + 1, Slot { from: at, ..s });
    }
    slots
}

/// Moves cuts to where a sentence begins, or makes one there, so that a picture never belongs to two sentences.
fn on_sentences(mut slots: Vec<Slot>, said: &[Said], acts: &[Act], least: i64) -> Vec<Slot> {
    for at in said.iter().filter(|l| l.told).flat_map(|l| [l.from, l.to]) {
        let Some(i) = slots.iter().position(|s| s.from < at && at < s.to && s.bite.is_none()) else { continue };
        let s = slots[i];
        let fixed = |f: i64| acts.iter().any(|a| a.from == f);
        let (before, after) = (at - s.from, s.to - at);
        if before >= least && after >= least {
            slots[i].to = at;
            slots.insert(i + 1, Slot { from: at, ..s });
        } else if before < least && i > 0 && slots[i - 1].bite.is_none() && slots[i - 1].to == s.from && !fixed(s.from) {
            (slots[i - 1].to, slots[i].from) = (at, at);
        } else if after < least && i + 1 < slots.len() && slots[i + 1].bite.is_none() && slots[i + 1].from == s.to && !fixed(s.to) {
            (slots[i].to, slots[i + 1].from) = (at, at);
        }
    }
    slots
}

/// The cards for sentences that some place has no picture for, and where those sentences begin. A sentence is on its card
/// from its first word to its last and long enough to read, so the shots beside it give way.
fn whole_cards(chosen: &mut cast::Chosen, said: &[Said], total: i64, rate: Rate) -> (Vec<(i64, i64, String)>, HashSet<i64>) {
    let mut out: Vec<(i64, i64, usize)> = vec![];
    for (s, l) in &chosen.bare {
        let x = &said[*l];
        match out.iter_mut().find(|o| o.2 == *l) {
            Some(o) => (o.0, o.1) = (o.0.min(s.from), o.1.max(s.to)),
            None => out.push((s.from.min(x.from), s.to.max(x.to), *l)),
        }
    }
    for o in &mut out {
        o.1 = o.1.max(o.0 + rate.frames(voice::reading(&said[o.2].text) / 1.25)).min(total);
    }
    out.sort_unstable();
    for i in 1..out.len() {
        if out[i - 1].1 > out[i].0 {
            let at = said[out[i].2].from.max(out[i - 1].0 + 1);
            (out[i - 1].1, out[i].0) = (at, at);
        }
    }
    let least = rate.frames(0.5).max(1);
    for mut p in std::mem::take(&mut chosen.picks) {
        let (from, to) = (p.slot.from, p.slot.to);
        let a = out.iter().fold(from, |a, o| if o.0 <= a && o.1 > a { o.1 } else { a });
        let b = out.iter().rev().fold(to, |b, o| if o.1 >= b && o.0 < b { o.0 } else { b });
        if b <= a {
            continue;
        }
        if b - a < least && (a, b) != (from, to) {
            // What is left of the shot would only flash up.
            match out.iter().position(|o| o.1 == a) {
                Some(i) => out[i].1 = b,
                None => out.iter_mut().filter(|o| o.0 == b).for_each(|o| o.0 = a),
            }
            continue;
        }
        if p.before.is_finite() {
            let cut = rate.seconds(a - from) * p.rate;
            (p.src_in, p.before, p.after) = (p.src_in + cut, p.before + cut, p.after + rate.seconds(to - b) * p.rate);
        }
        (p.slot.from, p.slot.to) = (a, b);
        chosen.picks.push(p);
    }
    (out.iter().map(|o| (o.0, o.1, said[o.2].text.clone())).collect(), out.iter().map(|o| said[o.2].from).collect())
}

/// A dark ground in the colours of the film.
fn ground(shown: &[Shown]) -> String {
    let c: Vec<[f32; 3]> = shown.iter().filter_map(|s| s.shot.as_ref()).map(|s| s.color).collect();
    let mean = [0, 1, 2].map(|i| c.iter().map(|c| c[i]).sum::<f32>() / c.len().max(1) as f32);
    let top = mean.iter().copied().fold(0.05, f32::max);
    let [r, g, b] = mean.map(|v| (22.0 + 26.0 * v / top) as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Splits a text into sentences and gives each its share of the time.
fn spread(text: &str, from: i64, frames: i64) -> Vec<(i64, i64, String)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let all = words.len().max(1) as i64;
    let mut out = vec![];
    let mut first = 0;
    for (i, w) in words.iter().enumerate() {
        if super::text::ends_sentence(w) || i + 1 == words.len() || i - first >= 24 {
            out.push((from + frames * first as i64 / all, from + frames * (i as i64 + 1) / all, words[first..=i].join(" ")));
            first = i + 1;
        }
    }
    out
}

/// Finds or makes the music and lines it up with the film.
#[allow(clippy::too_many_arguments)]
fn score(p: &Project, brief: &Brief, style: &Style, acts: &[Act], total: i64, rate: Rate, tools: &dyn Toolbox, d: &mut Draft) -> Option<Music> {
    let film = rate.seconds(total);
    let climax = acts.iter().find(|a| a.part == Part::Climax).map(|a| rate.seconds(a.from));
    let own = brief.music.and_then(|id| p.media(id));
    if brief.music.is_some() && own.is_none_or(|m| !m.info.has_audio) {
        d.warn("The chosen music cannot be used because it has no sound. New music was made instead.");
    }
    if let Some(m) = own.filter(|m| m.info.has_audio && m.info.duration >= 1.0) {
        let g = listen::grid(m, tools);
        let len = m.info.duration;
        let mut pieces = vec![];
        let mut reason = format!("Uses '{}'.", m.name);
        if len >= film {
            let mut from = match (g.lift(), climax) {
                (Some(l), Some(c)) => (l - c).clamp(0.0, len - film),
                _ => 0.0,
            };
            if from > 0.0 {
                // Starting on a bar keeps the count right.
                from = g.downbeats.iter().copied().filter(|b| *b <= from + 0.05).next_back().unwrap_or(0.0);
                reason = format!("Uses '{}' from {}, so that it lifts at the climax.", m.name, clock(from));
            }
            pieces.push((0, from, total));
        } else {
            // Repeats whole bars.
            let (a, b) = match (g.downbeats.first(), g.downbeats.last()) {
                (Some(a), Some(b)) if g.steady && b - a >= 4.0 => (*a, *b),
                _ => (0.0, len),
            };
            let (mut at, mut src) = (0.0, 0.0);
            while at < film - 0.02 && pieces.len() < 2000 {
                let start = rate.frames(at);
                let n = (rate.frames(at + b - src).min(total) - start).min(((len - src) * rate.fps()).floor() as i64);
                if n < 1 {
                    break;
                }
                pieces.push((start, src, n));
                at += b - src;
                src = a;
            }
            reason = format!("'{}' is shorter than the film, so it repeats.", m.name);
        }
        let placed: Vec<Grid> = pieces.iter().map(|(at, src, n)| g.placed(*src, rate.seconds(*at), rate.seconds(*n))).collect();
        let grid = merge(placed, &g, film);
        return Some(Music { item: MediaItem::clone(m), id: Some(m.id), pieces, grid, reason });
    }
    if !brief.add_music {
        return None;
    }
    let energy: Vec<f32> = (0..32)
        .map(|i| {
            let f = (i as f64 + 0.5) / 32.0 * total as f64;
            acts.iter().find(|a| (a.from as f64) <= f && f < a.to as f64).map_or(0.5, |a| a.energy)
        })
        .collect();
    let mood = brief.mood.unwrap_or(style.mood);
    let request = AssetRequest::Music { spec: MusicSpec { mood, seconds: film, seed: brief.seed, energy: energy.clone(), ..Default::default() } };
    // A sketch knows the beats from the score and leaves the sound for later.
    let sketched = if brief.sketch { tools.outline(&request).filter(|m| m.info.has_audio && m.info.duration > 0.5) } else { None };
    let (item, g) = match sketched {
        Some(m) => {
            let g = listen::grid_of_score(&m, &energy);
            d.plan.later.push(Later::Asset { path: m.path.clone(), request });
            (m, g)
        }
        None => {
            let item = match tools.asset(&request) {
                Ok(m) if m.info.has_audio && m.info.duration > 0.5 => m,
                Ok(_) => {
                    d.warn("No music could be made, so the film has none. Add your own.");
                    return None;
                }
                Err(e) => {
                    d.warn(format!("No music could be made, so the film has none. {e}"));
                    return None;
                }
            };
            let g = listen::grid(&item, tools);
            (item, g)
        }
    };
    let n = total.min((item.info.duration * rate.fps() + 0.01).floor() as i64).max(1);
    let grid = g.placed(0.0, 0.0, film);
    let word = serde_json::to_value(mood).ok().and_then(|v| v.as_str().map(|s| s.replace('_', " "))).unwrap_or_default();
    Some(Music { item, id: None, pieces: vec![(0, 0.0, n)], grid, reason: format!("Original {word} music that grows with the film. Free to use.") })
}

fn merge(parts: Vec<Grid>, like: &Grid, seconds: f64) -> Grid {
    let mut out = Grid { bpm: like.bpm, steady: like.steady, seconds, ..Default::default() };
    for g in parts {
        out.beats.extend(g.beats);
        out.downbeats.extend(g.downbeats);
        out.sections.extend(g.sections);
        out.energy.extend(g.energy);
    }
    for v in [&mut out.beats, &mut out.downbeats, &mut out.sections] {
        v.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    }
    out
}

/// Cuts the film into places for shots. Speakers get theirs first.
fn plan_slots(pace: &mut Pace, acts: &[Act], bites: &[Bite], total: i64, rate: Rate, style: &Style, cutaways: bool) -> Vec<Slot> {
    let act_at = |f: i64| acts.iter().rev().find(|a| a.from <= f).unwrap_or(&acts[0]);
    let least = pace.least;
    let mut fixed: Vec<Slot> = vec![];
    for (i, b) in bites.iter().enumerate() {
        let (lead, tail) = if b.frames > rate.frames(3.0) && cutaways { (rate.frames(0.35), rate.frames(0.3)) } else { (0, 0) };
        let end = b.from + b.frames - tail;
        let mut at = b.from + lead;
        let (hold, away) = (rate.frames(style.hold).max(least), rate.frames((style.hold * 0.7).clamp(2.0, 4.0)).max(least));
        loop {
            let left = end - at;
            let stop = if !cutaways || left <= hold + away { end } else { at + hold };
            // Long statements end on a cutaway, so the next cut has a reason.
            let a = act_at(at);
            fixed.push(Slot { from: at, to: stop, part: a.part, nth: a.nth, energy: a.energy, bite: Some(i) });
            at = stop + away;
            if stop == end || end - at < least {
                break;
            }
        }
    }
    // A sliver before or after a speaker would flash, so speakers give or take a few frames.
    let mut at = 0;
    for i in 0..fixed.len() {
        let gap = fixed[i].from - at;
        if gap > 0 && gap < least {
            let b = &bites[fixed[i].bite.unwrap()];
            let early = b.src - rate.seconds(b.from - at);
            if early >= 0.0 {
                fixed[i].from = at;
            } else {
                fixed[i].from = at + least;
            }
        }
        at = fixed[i].to;
    }
    fixed.retain(|f| f.to - f.from >= 2);
    if let Some(l) = fixed.last_mut().filter(|l| total - l.to < least) {
        l.to = l.to.min(total - least).max(l.from + 1);
    }
    let mut out = vec![];
    let mut free: Vec<(i64, i64)> = vec![];
    let mut at = 0;
    for f in &fixed {
        free.push((at, f.from));
        at = f.to;
    }
    free.push((at, total));
    for (a, b) in free.into_iter().filter(|(a, b)| b > a) {
        let mut from = a;
        for act in acts.iter().filter(|x| x.from < b && x.to > a) {
            let to = act.to.min(b);
            if to <= from {
                continue;
            }
            // A part that starts or ends too near to a speaker joins its neighbour.
            if to < b && (to - from < least || b - to < least) {
                continue;
            }
            pace.fill(act, from, to, &mut out);
            from = to;
        }
        if from < b {
            pace.fill(act_at(from), from, b, &mut out);
        }
    }
    out.extend(fixed);
    out.sort_by_key(|s| s.from);
    out
}

/// Turns picks and speakers into shots in order, with speeds. Also says which are repeats and which are slowed down.
fn show<'a>(p: &'a Project, all: &[Take<'a>], picks: Vec<Pick>, fixed: &[Slot], bites: &[Bite], style: &Style, rate: Rate) -> Vec<(Shown<'a>, bool, bool, bool)> {
    let mut out: Vec<(Shown, bool, bool, bool)> = vec![];
    let mut last_ramp = f64::MIN;
    for k in picks {
        let t = &all[k.take];
        let Some(m) = p.media(t.media) else { continue };
        let n = k.slot.frames();
        let need = rate.seconds(n);
        let (mut src_in, mut before, mut after) = (k.src_in, k.before, k.after);
        let mut speed = Speed { rate: k.rate, ..Default::default() };
        let busy = k.slot.part == Part::Climax || k.slot.part == Part::Build && k.slot.energy > 0.75;
        let mut ramped = false;
        if style.ramps && busy && !t.still && t.known && k.rate == 1.0 && need >= 1.3 && need < 6.0 && t.shot.motion > 0.45 && rate.seconds(k.slot.from) - last_ramp > 8.0 {
            let room = t.shot.end - t.shot.start - 0.1;
            if let Some((s, span)) = cast::ramp(n, rate, room) {
                let mid = k.src_in + need / 2.0;
                src_in = (mid - span / 2.0).clamp(t.shot.start + 0.05, t.shot.end - span - 0.05);
                (before, after) = (src_in - t.shot.start, t.shot.end - src_in - span);
                speed = s;
                ramped = true;
                last_ramp = rate.seconds(k.slot.from);
            }
        }
        if !t.still && !ramped {
            if k.rate < 1.0 && m.info.rate.fps() * k.rate < rate.fps() * 0.95 {
                speed.fill = FrameFill::OpticalFlow;
            }
            // The end of a file is not always where its length says.
            let mut most = m.info.duration - src_in;
            if speed.rate < 1.0 {
                // Between two pictures the next one is mixed in, and after the last of a shot that is another shot.
                let end = t.shot.end - 1.0 / m.info.rate.fps().max(1.0) - src_in;
                if end > need * speed.rate * 0.5 {
                    most = most.min(end);
                }
            }
            if need * speed.rate > most {
                speed.rate = (most / need).max(0.05);
            }
        }
        let slowed = !t.still && !ramped && k.stretched;
        let note = if ramped { format!("{} The speed follows the action.", k.why) } else { k.why };
        out.push((Shown { from: k.slot.from, to: k.slot.to, media: m, take: Some(k.take), shot: Some(t.shot.clone().into_owned()), src_in, speed, before, after, slot: k.slot, note }, k.slot.bite.is_some(), k.again, slowed));
    }
    for s in fixed {
        let b = &bites[s.bite.unwrap()];
        let Some(m) = p.media(b.media) else { continue };
        let src_in = (b.src + rate.seconds(s.from - b.from)).max(0.0);
        let shot = look::shot_at(m, src_in + 0.1).cloned();
        let note = format!("Shows who says \"{}\"", shorten(&b.text, 60));
        out.push((Shown { from: s.from, to: s.to, media: m, take: None, shot, src_in, speed: Speed::default(), before: 0.0, after: 0.0, slot: *s, note }, true, false, false));
    }
    out.sort_by_key(|s| s.0.from);
    out
}

#[allow(clippy::too_many_arguments)]
fn add_shot(d: &mut Draft, track: Id, x: &Shown, i: usize, count: usize, punched: bool, settings: &SequenceSettings, style: &Style) -> Result<Id> {
    let rate = settings.rate;
    let n = x.to - x.from;
    let secs = rate.seconds(n);
    let still = x.media.kind == MediaKind::Image;
    let point = focus(x.shot.as_ref());
    let calm = x.shot.as_ref().is_some_and(|s| s.motion < 0.12 && (s.camera.is_empty() || s.camera.to_lowercase().contains("static")));
    let shape = {
        let u = look::upright(x.media);
        if u[0] > 0.0 { (u[0] / u[1]) / (settings.width as f64 / settings.height as f64) } else { 1.0 }
    };
    let (way, zoom) = if still {
        let way = match i % 3 {
            _ if !(0.6..=1.7).contains(&shape) && i % 2 == 0 => Drift::Across,
            0 => Drift::In,
            1 => Drift::Out,
            _ => Drift::In,
        };
        (way, (1.05 + 0.014 * secs).min(1.18))
    } else if calm && x.slot.bite.is_none() && secs >= 1.5 {
        (Drift::In, (1.02 + 0.01 * secs).min(1.07))
    } else {
        (Drift::None, 1.0)
    };
    let mut t = drift(x.media, settings, point, way, zoom, n);
    if punched {
        // The same shot twice in a row needs a clear change of size.
        let k = if way == Drift::None { 1.2 } else { 1.25 };
        t.insert("scale".into(), Value::from([k * 100.0; 2]).into());
        t.insert("position".into(), Value::from(centre_on(layer(x.media, settings, true), k, settings, point)).into());
    }
    let soft = style.soft;
    let fade = |s: f64| rate.frames(s).min(n / 2).max(1);
    let first = if soft { fade(1.0) } else { fade(0.25) };
    let last = if soft { fade(1.4) } else { fade(0.5) };
    let mut keys = vec![];
    if i == 0 && n > 6 {
        keys.extend([(0, 0.0.into(), Ease::EaseOut), (first, 100.0.into(), Ease::Linear)]);
    }
    if i + 1 == count && n > 6 {
        keys.extend([(n - 1 - last, 100.0.into(), Ease::EaseIn), (n - 1, 0.0.into(), Ease::Linear)]);
    }
    if !keys.is_empty() {
        t.insert("opacity".into(), keyed(keys));
    }
    let clip = NewClip {
        name: x.media.name.clone(),
        duration: Some(n),
        src_in: x.src_in,
        speed: (!x.speed.is_normal()).then(|| x.speed.clone()),
        transform: t,
        note: x.note.clone(),
        ..NewClip::new(Content::Media { media: x.media.id }, x.from)
    };
    Ok(d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Strict })?.created.last().copied().unwrap_or(0))
}

/// A transition chosen for a cut: index of the shot after it, kind, frames and reason.
fn transitions<'a>(shown: &[Shown], acts: &[Act], style: &'a Style, rate: Rate) -> Vec<(usize, &'a str, i64, String, bool)> {
    let mut out: Vec<(usize, &'a str, i64, String, bool)> = vec![];
    let mut last = f64::MIN;
    let (mut sections, mut accents) = (0, 0);
    let limit = (shown.len() / 5).max(2);
    let names = style::act_names(style, &acts.iter().map(|a| a.part).collect::<Vec<_>>());
    for i in 1..shown.len() {
        let (a, b) = (&shown[i - 1], &shown[i]);
        // A card may stand between them.
        if a.to != b.from || a.slot.bite.is_some() && b.slot.bite.is_some() || out.len() >= limit {
            continue;
        }
        let at = rate.seconds(b.from);
        let act = acts.iter().enumerate().skip(1).find(|x| x.1.from == b.from);
        let speed = |s: &Shown| if s.speed.ramp.is_some() { 2.6 } else { s.speed.rate };
        let fits = |secs: f64| {
            // Both shots have to go on under the transition without reaching another shot.
            let room = (a.after / speed(a)).min(b.before / speed(b)) * 2.0;
            let short = (a.to - a.from).min(b.to - b.from);
            let n = rate.frames(secs.min(room - 0.02)).min(short * 2 / 5);
            (n >= rate.frames(0.2).max(4)).then_some(n)
        };
        if let Some((k, act)) = act {
            // A climax starts hard, on the beat, in films that are calm before it.
            if act.part == Part::Climax && style.hard || style.section.is_empty() {
                last = at;
                continue;
            }
            let (kind, secs) = &style.section[sections % style.section.len()];
            sections += 1;
            let kind = if act.part == Part::Close && style.natural.is_some() { ("cross_dissolve", secs.max(0.8)) } else { (kind.as_str(), *secs) };
            if let Some(n) = fits(kind.1) {
                out.push((i, kind.0, n, format!("Leads into the {}.", names[k].to_lowercase()), true));
                last = at;
            }
            continue;
        }
        if style.accent.is_empty() || a.slot.bite.is_some() || b.slot.bite.is_some() || at - last < style.every {
            continue;
        }
        let quiet = style.calm_accents;
        if quiet == (b.slot.energy > 0.55) {
            continue;
        }
        let (kind, secs) = &style.accent[accents % style.accent.len()];
        if let Some(n) = fits(*secs) {
            accents += 1;
            last = at;
            out.push((i, kind, n, if quiet { "Time passes between these shots.".into() } else { "Adds energy between two busy shots.".into() }, false));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn join_shots(d: &mut Draft, track: Id, shown: &[Shown], ids: &[Id], acts: &[Act], style: &Style, rate: Rate) -> Result<()> {
    for (i, kind, n, why, section) in transitions(shown, acts, style, rate) {
        let name = registry::transition(kind).map_or(kind, |t| t.name);
        let at = shown[i].from;
        let way = shown[i].shot.as_ref().and_then(|s| cast::whip_way(&s.camera));
        let mut params = ParamMap::new();
        let mut why = why;
        if let Some(w) = way.filter(|_| matches!(kind, "whip" | "push" | "slide" | "roll")) {
            params.insert("direction".into(), w.into());
            why = "It follows the movement of the camera.".into();
        }
        // At full strength it is a white frame between two pictures.
        if kind == "light_leak" {
            params.insert("intensity".into(), 0.3.into());
        }
        d.step(format!("{name} at {}", place(rate, at)), why, if section { 0.85 } else { 0.7 }).at = Some([at - n / 2, at + n - n / 2]);
        d.run(Command::AddTransition { track, kind: kind.into(), left: Some(ids[i - 1]), right: Some(ids[i]), duration: n, align: Align::Center, ease: None, params })?;
    }
    Ok(())
}

fn grade(d: &mut Draft, shown: &[Shown], ids: &[Id], style: &Style, track: Id, total: i64, tools: &dyn Toolbox) -> Result<()> {
    let tones: Vec<Option<Tone>> = shown.iter().map(|s| s.shot.as_ref().filter(|s| s.brightness > 0.03).and_then(tone_of)).collect();
    let known: Vec<([f64; 3], f64)> = tones.iter().flatten().map(|t| (t.color, t.colorful)).collect();
    if let Some((color, colorful)) = cast::goal(&known) {
        d.step("Balance the colour of the shots", "Light and colour of each shot move toward the rest of the film.", 0.75).at = Some([0, total]);
        let mut n = 0;
        for (t, id) in tones.iter().zip(ids) {
            let Some(t) = t else { continue };
            for (kind, mut params) in transfer(*t, Tone { color, colorful }, 0.55) {
                // Green hills are green because of the hills and a night is dark: only a small move is a repair, more tints white skies.
                for (key, least, most) in [("exposure", -0.5, 0.45), ("saturation", -12.0, 12.0)] {
                    if let Some(v) = params.get_mut(key) {
                        *v = v.value.num().clamp(least, most).into();
                    }
                }
                if let Some(v) = params.get_mut("gain") {
                    let list: Vec<f64> = v.value.list().iter().map(|g| g.clamp(-0.07, 0.07)).collect();
                    *v = Value::from([list[0], list[1], list[2], 0.0]).into();
                }
                d.run(Command::AddEffect { target: Target::Clip { id: *id }, kind: kind.into(), params, index: None })?;
                n += 1;
            }
        }
        if n > 0 {
            d.last().title = "Balance the colour between shots".into();
        }
    }
    let Some((name, fx)) = look::find_look(&style.look, tools) else { return Ok(()) };
    d.step(format!("Add the look '{name}'"), "One adjustment clip over the whole film. Change or remove it in one place.", 0.8).at = Some([0, total]);
    let clip = NewClip { name: format!("Look: {name}"), duration: Some(total), ..NewClip::new(Content::Adjustment, 0) };
    let id = d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
    for (kind, params) in fx {
        d.run(Command::AddEffect { target: Target::Clip { id }, kind, params, index: None })?;
    }
    Ok(())
}

fn lay_music(d: &mut Draft, m: &Music, track: Id, bin: Id, total: i64, rate: Rate) -> Result<()> {
    d.step(format!("Add the music '{}'", shorten(&m.item.name, 40)), m.reason.clone(), 0.85).at = Some([0, total]);
    let media = match m.id {
        Some(id) => id,
        None => d.add_media(&m.item, Some(bin))?,
    };
    let count = m.pieces.len();
    for (i, (from, src, n)) in m.pieces.iter().enumerate() {
        let clip = NewClip { name: m.item.name.clone(), src_in: *src, duration: Some(*n), ..NewClip::new(Content::Media { media }, *from) };
        let id = d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.created.last().copied().unwrap_or(0);
        let fades = [("fade_in", i == 0 && *src > 0.1, 0.8), ("fade_out", i + 1 == count, 2.5)];
        for (key, _, secs) in fades.into_iter().filter(|f| f.1) {
            let f = rate.frames(secs).min(n / 3);
            if f > 0 {
                d.run(Command::SetParam { clip: id, path: format!("audio.{key}"), value: Value::Num(f as f64) })?;
            }
        }
    }
    Ok(())
}

fn lay_voice(d: &mut Draft, p: &Project, lines: &[Line], bites: &[Bite], track: Id, bin: Id, rate: Rate) -> Result<()> {
    let fade = rate.frames(0.06).max(1);
    let soft = |d: &mut Draft, id: Id| -> Result<()> {
        for key in ["audio.fade_in", "audio.fade_out"] {
            d.run(Command::SetParam { clip: id, path: key.into(), value: Value::Num(fade as f64) })?;
        }
        Ok(())
    };
    for l in lines {
        let Some(m) = &l.item else { continue };
        d.step(format!("Speak '{}'", shorten(&l.text, 44)), format!("Narration at {}.", place(rate, l.from)), 0.85).at = Some([l.from, l.from + l.frames]);
        let media = d.add_media(m, Some(bin))?;
        let speed = (l.rate != 1.0).then(|| Speed { rate: l.rate, ..Default::default() });
        let clip = NewClip { name: "Narration".into(), duration: Some(l.frames), speed, note: l.text.clone(), ..NewClip::new(Content::Media { media }, l.from) };
        let id = d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
        soft(d, id)?;
    }
    for b in bites {
        let name = p.media(b.media).map_or("", |m| m.name.as_str());
        d.step(format!("Let '{}' be heard", shorten(&b.text, 44)), format!("One of the strongest statements in '{name}'. The sound starts a moment before the picture."), 0.75).at = Some([b.from, b.from + b.frames]);
        let clip = NewClip { name: name.into(), src_in: b.src, duration: Some(b.frames), note: b.text.clone(), ..NewClip::new(Content::Media { media: b.media }, b.from) };
        let id = d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
        soft(d, id)?;
    }
    Ok(())
}

/// The sound recorded with the pictures, where nobody talks.
#[allow(clippy::too_many_arguments)]
fn natural(d: &mut Draft, p: &Project, shown: &[Shown], ids: &[Id], spoken: &[(i64, i64)], track: Id, db: f64, rate: Rate) -> Result<()> {
    let fade = rate.frames(0.15).max(1);
    let list: Vec<(&Shown, Id)> = shown
        .iter()
        .zip(ids.iter().copied())
        .filter(|(s, _)| {
            let span = rate.seconds(s.to - s.from) * s.speed.rate;
            // Loose words from another conversation would confuse.
            let talks = s.media.transcript.as_ref().is_some_and(|t| t.words.iter().any(|w| w.start < s.src_in + span && w.end > s.src_in));
            s.media.info.has_audio && s.slot.bite.is_none() && s.speed.is_normal() && s.to - s.from >= fade * 4 && !talks && !spoken.iter().any(|x| x.0 < s.to && x.1 > s.from) && p.media(s.media.id).is_some()
        })
        .collect();
    if list.is_empty() {
        return Ok(());
    }
    d.step("Add the sound of the footage", format!("Quiet, under the music, for {}.", plural(list.len(), "shot", "shots")), 0.7);
    d.run(Command::SetStripParam { target: Target::Track { id: track }, path: "volume".into(), value: Value::Num(db), frame: None, ease: None })?;
    for (s, picture) in list {
        let clip = NewClip { name: s.media.name.clone(), src_in: s.src_in, duration: Some(s.to - s.from), ..NewClip::new(Content::Media { media: s.media.id }, s.from) };
        let id = d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
        for key in ["audio.fade_in", "audio.fade_out"] {
            d.run(Command::SetParam { clip: id, path: key.into(), value: Value::Num(fade as f64) })?;
        }
        d.run(Command::Link { ids: vec![picture, id] })?;
    }
    Ok(())
}

/// What the task gives about the film, sorted by where it is shown.
#[derive(Default)]
struct Facts {
    /// The headline of a report, on a band of its own.
    head: String,
    /// Place and date, under the title.
    under: String,
    /// Who reports, with the role.
    person: Option<(String, String)>,
    rest: Vec<(String, String)>,
}

impl Facts {
    fn of(list: &[(String, String)]) -> Facts {
        let mut f = Facts::default();
        let mut under = vec![];
        let role = list.iter().find(|f| f.0.eq_ignore_ascii_case("role")).map(|f| f.1.clone());
        for (name, value) in list {
            match name.to_lowercase().as_str() {
                "headline" => f.head = value.clone(),
                "role" | "title" | "tag" | "color" => {}
                "detail" => under.push(value.clone()),
                "name" => f.person = Some((value.clone(), role.clone().unwrap_or_default())),
                "place" | "location" | "venue" | "address" | "city" | "where" | "date" | "day" | "when" => under.push(value.clone()),
                "reporter" | "presenter" | "host" | "author" => f.person = Some((value.clone(), role.clone().unwrap_or_else(|| name.clone()))),
                _ => f.rest.push((name.clone(), value.clone())),
            }
        }
        f.under = under.join(", ");
        f
    }
}

/// When the title has gone.
fn busy_until(acts: &[Act], rate: Rate) -> i64 {
    acts.iter().find(|a| a.part == Part::Title).map_or(rate.frames(3.4), |a| a.to)
}

/// Title, chapter, name and end cards.
#[allow(clippy::too_many_arguments)]
fn cards(d: &mut Draft, seq: Id, title: &str, facts: &[(String, String)], lines: &[Line], bites: &[Bite], acts: &[Act], taken: Vec<(i64, i64)>, total: i64, style: &Style, settings: &SequenceSettings, tracks: &HashMap<&str, Id>, tools: &dyn Toolbox) -> Result<()> {
    let rate = settings.rate;
    let on = ["Titles", "Titles 2", "Titles 3", "Titles 4", "Titles 5", "Titles 6"].map(|t| tracks[t]);
    // Sentences stand in the middle, so names and bands have room below them.
    let mut busy: Vec<(i64, i64, bool)> = taken.into_iter().map(|t| (t.0, t.1, true)).collect();
    let facts = Facts::of(facts);
    let mut put = |d: &mut Draft, kind: Card, text: &str, sub: &str, from: i64, to: i64, step: (String, String, f32)| -> Result<bool> {
        let (from, to) = (from.max(0), to.min(total));
        let low = matches!(kind, Card::LowerThird | Card::Band);
        if to - from < rate.frames(1.0).max(6) || busy.iter().any(|b| b.0 < to && b.1 > from && !(b.2 && low)) {
            return Ok(false);
        }
        let project = d.project.clone();
        let (preset, mut layers) = titles::make(kind, &style.titles, text, sub, &project, seq, settings, to - from, tools);
        if kind == Card::End && layers.first().is_some_and(|l| l.1.name != "Shade") {
            layers = titles::on_shade(layers, settings, to - from);
        }
        // The sentence keeps its own row.
        if low && busy.iter().any(|b| b.0 < to && b.1 > from) {
            layers.iter_mut().for_each(|l| l.0 += 1);
        }
        if layers.iter().any(|(t, _)| *t >= on.len()) {
            return Ok(false);
        }
        let reason = if preset.is_empty() { step.1 } else { format!("{} Uses the title '{preset}'.", step.1) };
        d.step(step.0, reason, step.2).at = Some([from, to]);
        for (t, mut clip) in layers {
            clip.start += from;
            let most = to - clip.start;
            clip.duration = Some(clip.duration.unwrap_or(most).min(most));
            if clip.duration >= Some(1) {
                d.run(Command::AddClip { track: on[t], clip: Box::new(clip), placement: Placement::Overwrite })?;
            }
        }
        busy.push((from, to, false));
        Ok(true)
    };
    if !facts.head.is_empty() {
        let from = acts.iter().find(|a| a.part == Part::Title).map_or(rate.frames(0.5), |a| a.from.min(rate.frames(3.0)));
        put(d, Card::Band, &facts.head, &facts.under, from, from + rate.frames(6.0), (format!("Headline '{}'", shorten(&facts.head, 40)), "Given with the task.".into(), 0.9))?;
    } else if title.is_empty() {
        d.warn("The film has no name yet, so there is no title card.");
    } else {
        let (from, to) = match acts.iter().find(|a| a.part == Part::Title) {
            Some(a) => (a.from, a.to),
            None => (rate.frames(0.3), rate.frames(3.3).min(total * 2 / 3)),
        };
        put(d, Card::Title, title, &facts.under, from, to, (format!("Title '{}'", shorten(title, 40)), "Shown over a calm shot.".into(), 0.9))?;
    }
    if let Some((name, role)) = &facts.person {
        let from = busy_until(acts, rate) + rate.frames(0.4);
        for at in 0..12 {
            let from = from + rate.frames(at as f64 * 1.5);
            if put(d, Card::LowerThird, name, role, from, from + rate.frames(4.0), (format!("Name '{}'", shorten(name, 40)), "Given with the task.".into(), 0.85))? {
                break;
            }
        }
    }
    for l in lines {
        if let Some(c) = &l.chapter {
            put(d, Card::Chapter, c, "", l.from - rate.frames(0.4), l.from + rate.frames(2.8), (format!("Chapter '{}'", shorten(c, 40)), "From a heading in your script.".into(), 0.85))?;
        }
    }
    let mut named: HashSet<&str> = HashSet::new();
    for b in bites {
        let s = b.speaker.trim();
        let real = !s.is_empty() && !s.to_lowercase().starts_with("speaker") && !s.chars().all(|c| c.is_ascii_digit()) && s.chars().count() > 1;
        if real && named.insert(s) {
            let from = b.from + rate.frames(0.9);
            put(d, Card::LowerThird, s, "", from, (from + rate.frames(3.6)).min(b.from + b.frames), (format!("Name '{}'", shorten(s, 40)), "Shown the first time this person talks.".into(), 0.8))?;
        }
    }
    // What was given is spread over the story, one thing at a time.
    let from = busy_until(acts, rate) + rate.frames(0.5);
    let to = total - rate.frames(if rate.seconds(total) >= 15.0 { 4.0 } else { 0.5 });
    let (long, each) = (rate.frames(4.0), (to - from) / facts.rest.len().max(1) as i64);
    let mut left = vec![];
    for (i, (name, value)) in facts.rest.iter().enumerate() {
        let first = from + each * i as i64 + ((each - long) / 3).max(0);
        let step = rate.frames(0.5).max(1);
        let mut done = false;
        // First where no sentence of the script is on the screen, then anywhere.
        let places = ((to - first) / step).clamp(0, 400);
        for (alone, k) in (0..places).map(|k| (true, k)).chain((0..places).map(|k| (false, k))) {
            let at = first + k * step;
            if at + long > to || alone && lines.iter().any(|l| l.from < at + long && l.from + l.frames > at) {
                continue;
            }
            if put(d, Card::LowerThird, value, name, at, at + long, (format!("{name} '{}'", shorten(value, 40)), "Given with the task.".into(), 0.85))? {
                done = true;
                break;
            }
        }
        if !done {
            left.push(name.clone());
        }
    }
    if !left.is_empty() {
        d.warn(format!("The film is too short to show {}. A longer film has room.", super::talk::list(&left)));
    }
    if !title.is_empty() && rate.seconds(total) >= 15.0 && style.ending != Ending::None {
        let text = if let Ending::Text(t) = &style.ending { t.as_str() } else { title };
        let under = facts.rest.iter().take(3).map(|(n, v)| format!("{n} {v}")).chain((!facts.under.is_empty() && !facts.rest.is_empty()).then(|| facts.under.clone())).collect::<Vec<_>>().join("\n");
        put(d, Card::End, text, &under, total - rate.frames(3.4), total, (format!("End card '{}'", shorten(text, 40)), "Closes the film.".into(), 0.7))?;
    }
    Ok(())
}

fn captions(d: &mut Draft, p: &Project, seq: Id, lines: &[Line], bites: &[Bite], on_cards: &HashSet<i64>, style: &Style, settings: &SequenceSettings) -> Result<()> {
    let rate = settings.rate;
    let tall = settings.height > settings.width;
    let punchy = style.captions == Captions::Bold || tall && style.captions == Captions::ByShape;
    let spoken = lines.iter().all(|l| l.item.is_some());
    let rules = if punchy && spoken { vv_core::captions::LineRules::social() } else { Default::default() };
    let mut words: Vec<Word> = vec![];
    for l in lines {
        let at = rate.seconds(l.from);
        let end = at + rate.seconds(l.frames);
        let found = match l.item.as_ref().and_then(|m| m.transcript.as_ref()).filter(|t| !t.words.is_empty()) {
            Some(t) => t.words.clone(),
            None => vv_core::captions::fit_words(&l.text, rate.seconds(l.frames) * l.rate),
        };
        // A card shows its sentence already.
        let shown: Vec<bool> = spread(&l.text, l.from, l.frames).iter().flat_map(|s| s.2.split_whitespace().map(|_| on_cards.contains(&s.0))).collect();
        let n = found.len();
        let rest = found.into_iter().enumerate().filter(|(i, _)| shown.get(i * shown.len() / n) != Some(&true)).map(|x| x.1);
        words.extend(rest.map(|w| Word { start: at + w.start / l.rate, end: at + w.end / l.rate, ..w }).filter(|w| w.start < end));
    }
    for b in bites {
        let Some(t) = p.media(b.media).and_then(|m| m.transcript.as_ref()) else { continue };
        let at = rate.seconds(b.from);
        words.extend(t.words.iter().filter(|w| w.start >= b.src - 0.02 && w.end <= b.src + b.seconds + 0.02).map(|w| Word { start: at + w.start - b.src, end: at + w.end - b.src, ..w.clone() }));
    }
    words.sort_by(|a, b| a.start.total_cmp(&b.start));
    let made = caption_lines(&words, &rules, rate);
    if made.is_empty() {
        return Ok(());
    }
    let why = if spoken { "Made from what is said." } else { "Your script, at reading speed." };
    d.step(format!("Add {}", plural(made.len(), "caption", "captions")), why, 0.9);
    d.run(Command::SetCaptions { sequence: seq, track: None, name: Some("Captions".into()), lines: made, style: caption_style(if punchy { "bold" } else { "plain" }, settings) })?;
    Ok(())
}

pub(crate) fn caption_lines(words: &[Word], rules: &vv_core::captions::LineRules, rate: Rate) -> Vec<CaptionLine> {
    vv_core::captions::lines(words, rules)
        .iter()
        .map(|l| {
            let start = rate.frames(l.start);
            CaptionLine { start, duration: rate.frames(l.end) - start, text: l.text(), words: l.words.iter().map(|w| Word { start: w.start - l.start, end: w.end - l.start, ..w.clone() }).collect() }
        })
        .filter(|l| l.duration > 0)
        .collect()
}

/// Looks for captions, by name. Sizes follow the frame.
pub(crate) fn caption_style(name: &str, s: &SequenceSettings) -> ParamMap {
    let u = titles::unit(s);
    let tall = s.height > s.width;
    let wrap = Value::from((s.width as f64 * 0.84).round());
    let size = |v: f64| Value::from((v * u * if tall { 1.35 } else { 1.0 }).round().max(8.0));
    match name {
        "bold" => map([("font", "Anton".into()), ("weight", 700.0.into()), ("size", size(74.0)), ("case", "upper".into()), ("stroke", (7.0 * u).round().into()), ("stroke_color", "#000000".into()), ("highlight", "word".into()), ("place", Value::from([0.5, if tall { 0.7 } else { 0.82 }])), ("wrap", wrap)]),
        "karaoke" => map([("font", "Geist".into()), ("weight", 800.0.into()), ("size", size(62.0)), ("highlight", "karaoke".into()), ("shadow_blur", (18.0 * u).round().into()), ("place", Value::from([0.5, if tall { 0.72 } else { 0.84 }])), ("wrap", wrap)]),
        "box" => map([("font", "Geist".into()), ("weight", 600.0.into()), ("size", size(48.0)), ("box_color", "#000000b8".into()), ("box_padding", (16.0 * u).round().into()), ("box_radius", (10.0 * u).round().into()), ("place", Value::from([0.5, if tall { 0.78 } else { 0.87 }])), ("wrap", wrap)]),
        "pop" => map([("font", "Syne".into()), ("weight", 800.0.into()), ("size", size(70.0)), ("highlight", "pop".into()), ("highlight_color", "#ffd60a".into()), ("stroke", (6.0 * u).round().into()), ("place", Value::from([0.5, if tall { 0.68 } else { 0.8 }])), ("wrap", wrap)]),
        _ => map([("font", "Geist".into()), ("weight", 600.0.into()), ("size", size(50.0)), ("shadow_blur", (16.0 * u).round().into()), ("shadow_color", "#000000d0".into()), ("place", Value::from([0.5, if tall { 0.78 } else { 0.88 }])), ("wrap", wrap)]),
    }
}

/// Whooshes on moving transitions, hits on the title and the climax, a riser before it and beds of air.
#[allow(clippy::too_many_arguments)]
fn effects(d: &mut Draft, seq: Id, bin: Id, film: Id, shown: &[Shown], all: &[Take], acts: &[Act], titled: bool, total: i64, style: &Style, tools: &dyn Toolbox) -> Result<()> {
    let s = d.sequence(seq)?;
    let rate = s.settings.rate;
    let mut shelf = Shelf::new(tools);
    let mut cues: Vec<Cue> = vec![];
    if let Some(t) = s.track(film) {
        for (i, x) in t.transitions.iter().enumerate() {
            let (Some(words), Some((a, b))) = (whoosh_for(&x.kind), t.transition_span(x)) else { continue };
            let mid = (a + b) / 2;
            if let Some(sfx) = shelf.get(words, i) {
                let name = registry::transition(&x.kind).map_or("transition", |d| d.name).to_lowercase();
                cues.extend(cue(sfx, mid, total, rate, Use::Whoosh, format!("Whoosh at {}", place(rate, mid)), format!("It peaks in the middle of the {name}.")));
            }
        }
    }
    let big = style.big;
    if titled
        && let Some(a) = acts.iter().find(|a| a.part == Part::Title)
        && let Some(sfx) = shelf.get(if big { "cinematic impact|trailer hit" } else { "low boom|distant boom|deep impact" }, 0)
    {
        cues.extend(cue(sfx, a.from + rate.frames(0.12), total, rate, Use::Hit, "Hit on the title".into(), "The title lands with a sound.".into()));
    }
    if let Some(a) = acts.iter().find(|a| a.part == Part::Climax && rate.seconds(a.from) > 5.0) {
        if let Some(sfx) = shelf.get(if big { "noise riser|synth riser|tension riser" } else { "reverse cymbal|tension riser" }, 0) {
            cues.extend(cue(sfx, a.from, total, rate, Use::Riser, "Riser before the climax".into(), format!("It ends exactly where the climax begins, at {}.", place(rate, a.from))));
        }
        if let Some(sfx) = shelf.get(if big { "deep impact|trailer hit|cinematic impact" } else { "low boom|distant boom" }, 0) {
            cues.extend(cue(sfx, a.from, total, rate, Use::Hit, "Hit at the climax".into(), "Marks the strongest moment of the film.".into()));
        }
    }
    let mut runs: Vec<(i64, i64, &'static str)> = vec![];
    for x in shown {
        let Some(air) = x.take.and_then(|t| air_for(&all[t].words)) else { continue };
        match runs.last_mut() {
            Some(r) if r.2 == air && x.from - r.1 < rate.frames(8.0) => r.1 = x.to,
            Some(r) if x.from < r.1 => {}
            _ => runs.push((x.from, x.to, air)),
        }
    }
    // Beds that change with every shot tire the ear, so only longer stretches get one.
    let least = rate.frames(if big { 5.0 } else { 3.5 });
    for (a, b, words) in runs.into_iter().filter(|r| r.1 - r.0 >= least).take(60) {
        if let Some(sfx) = shelf.get(words, 0) {
            cues.extend(bed(&sfx, a, b, rate, &format!("Quiet bed of {words} from {}", place(rate, a)), "It fits what these shots show."));
        }
    }
    if cues.is_empty() {
        if shelf.missing > 0 {
            d.warn("The sound library is empty, so there is no sound design.");
        }
        return Ok(());
    }
    place_cues(d, seq, Some(bin), cues)
}

/// Lowers the music under speech and sets the loudness of the film.
#[allow(clippy::too_many_arguments)]
fn mix(d: &mut Draft, seq: Id, track: Id, spoken: &[(i64, i64)], music: &Option<Music>, style: &Style, total: i64, rate: Rate, sketch: bool, tools: &dyn Toolbox) -> Result<()> {
    if music.is_some() && !spoken.is_empty() {
        let base = style.music;
        let curve = duck_curve(spoken, rate, style.under);
        d.step(format!("Lower the music by {:.0} dB while people talk", -style.under), "Volume keyframes on the music track.", 0.9).at = Some([0, total]);
        let frames: Vec<i64> = std::iter::once(0).chain(curve.iter().map(|c| c.0).filter(|f| *f > 0 && *f < total)).collect();
        for f in frames {
            let v = ((base + curve_at(&curve, f)) * 100.0).round() / 100.0;
            d.run(Command::SetStripParam { target: Target::Track { id: track }, path: "volume".into(), value: Value::Num(v), frame: Some(f), ease: Some(Ease::Linear) })?;
        }
    }
    let s = d.sequence(seq)?;
    if s.audible_tracks().all(|t| t.clips.is_empty()) {
        return Ok(());
    }
    let target = super::check::TARGET;
    // Listening to a whole film takes long, so a sketch leaves it for later.
    let gain = if sketch {
        d.plan.later.push(Later::Loudness { sequence: seq });
        0.0
    } else {
        loudness_gain(&d.project, &s, tools)
    };
    d.step(format!("Set the loudness to {target:.0} LUFS"), "The level web players expect, with a limiter against peaks. Export measures it exactly.", 0.85).at = Some([0, total]);
    for (kind, params) in [("loudness", map([("target", target.into()), ("gain", gain.into())])), ("limiter", map([("ceiling", (-1.0).into())]))] {
        d.run(Command::AddEffect { target: Target::Master { id: seq }, kind: kind.into(), params, index: None })?;
    }
    Ok(())
}

/// How many dB the mix of a sequence is away from the level web players expect.
pub(crate) fn loudness_gain(p: &Project, s: &Sequence, tools: &dyn Toolbox) -> f64 {
    listen::mix(p, s, tools).lufs.map_or(0.0, |l| ((super::check::TARGET - l) * 10.0).round() / 10.0).clamp(-12.0, 12.0)
}

/// A number that differs from edit to edit but stays the same for the same project.
pub(crate) fn seed_for(p: &Project, extra: u64) -> u64 {
    (Rng::new(p.next_id ^ extra).next() * 1e9) as u64 + 1
}
