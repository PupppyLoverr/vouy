//! From a script or an idea to a shot list, and from there to a first timeline.

use super::footage::{Index, Take, takes};
use super::kit::{Draft, clock, map, plural, whole};
use super::look::{Drift, drift, focus, upright};
use super::text::{capital, ends_sentence, group_of, is_stop, shorten, stem, words_of};
use crate::{Focus, Plan, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::LazyLock;
use vv_core::edit::NewClip;
use vv_core::papers::*;
use vv_core::*;

/// One shot of a storyboard.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardShot {
    pub scene: usize,
    pub text: String,
    /// wide, medium, close_up, detail, aerial.
    pub size: String,
    /// static, pan, tilt, push_in, pull_out, orbit, handheld.
    pub movement: String,
    pub seconds: f64,
    /// A prompt for a picture or video generator.
    pub prompt: String,
    /// Footage in the project that fits this shot: the media and the second it starts at. None leaves an empty card.
    pub suggestion: Option<(Id, f64)>,
    /// Why the suggested footage fits, for the person to judge.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

#[derive(Clone, Default)]
struct Scene {
    place: String,
    light: &'static str,
    lines: Vec<String>,
}

const LIGHTS: &[(&str, &str)] = &[
    ("golden hour", "warm low sun"),
    ("sunset", "sunset light"),
    ("sunrise", "soft sunrise light"),
    ("dawn", "soft dawn light"),
    ("dusk", "blue dusk light"),
    ("evening", "warm evening light"),
    ("night", "night, practical lights"),
    ("morning", "soft morning light"),
    ("rain", "overcast light, rain"),
    ("day", "natural daylight"),
];

fn light(text: &str) -> &'static str {
    let t = format!(" {} ", words_of(text).join(" "));
    LIGHTS.iter().find(|(k, _)| t.contains(&format!(" {k} "))).map_or("", |(_, l)| l)
}

/// The place and time of a scene heading such as `INT. KITCHEN - NIGHT`, `Scene 2: The market` or `# Arrival`.
fn heading(line: &str) -> Option<String> {
    let t = line.trim();
    let up = t.to_uppercase();
    if let Some(p) = ["INT./EXT.", "EXT./INT.", "INT/EXT.", "INT/EXT", "INT.", "EXT.", "I/E.", "INT ", "EXT "].iter().find(|p| up.starts_with(*p) && up.len() == t.len()) {
        return Some(t[p.len()..].trim_matches([' ', '-', '.', ':']).to_string());
    }
    if let Some(r) = t.strip_prefix('#') {
        return Some(r.trim_start_matches('#').trim().to_string());
    }
    let w: Vec<&str> = t.splitn(3, |c: char| c.is_whitespace()).collect();
    let numbered = w.len() >= 2 && w[1].trim_end_matches([':', '.', '-']).chars().all(|c| c.is_ascii_digit()) && w[1].starts_with(|c: char| c.is_ascii_digit());
    if numbered && matches!(w[0].to_lowercase().as_str(), "scene" | "act" | "chapter" | "part" | "shot") {
        return Some(w.get(2).map_or(String::new(), |r| r.trim_matches([' ', ':', '-', '.']).to_string()));
    }
    None
}

fn parse(script: &str) -> Vec<Scene> {
    let lines: Vec<&str> = script.lines().map(str::trim).collect();
    let marked = lines.iter().any(|l| heading(l).is_some());
    let mut out: Vec<Scene> = vec![];
    let mut cur = Scene::default();
    let mut speaker = String::new();
    let mut text = String::new();
    let flush = |text: &mut String, cur: &mut Scene| {
        let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
        text.clear();
        if !t.is_empty() {
            cur.lines.extend(split(&t));
        }
    };
    for l in lines {
        if let Some(h) = heading(l) {
            flush(&mut text, &mut cur);
            if !cur.lines.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            speaker.clear();
            cur = Scene { light: light(&h), place: h, lines: vec![] };
            continue;
        }
        if l.is_empty() {
            flush(&mut text, &mut cur);
            speaker.clear();
            if !marked && !cur.lines.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        // Bullets and numbers at the start of a line are not part of the shot.
        let l = l.trim_start_matches(['-', '*', '•']).trim_start();
        let l = match l.split_once(['.', ')']) {
            Some((n, r)) if !n.is_empty() && n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit()) => {
                flush(&mut text, &mut cur);
                r.trim_start()
            }
            _ => l,
        };
        let letters = l.chars().filter(|c| c.is_alphabetic()).count();
        if marked && letters > 1 && l.split_whitespace().count() <= 3 && !ends_sentence(l) && l.chars().all(|c| !c.is_lowercase()) {
            flush(&mut text, &mut cur);
            speaker = capital(&l.to_lowercase());
            continue;
        }
        if !speaker.is_empty() {
            cur.lines.extend(split(l).into_iter().map(|s| format!("{speaker} says: {s}")));
            continue;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(l);
    }
    flush(&mut text, &mut cur);
    if !cur.lines.is_empty() {
        out.push(cur);
    }
    out
}

/// Sentences, with very long ones cut at a comma or "and".
fn split(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut cur: Vec<&str> = vec![];
    for w in text.split_whitespace() {
        cur.push(w);
        let long = cur.len() >= 16 && (w.ends_with([',', ';', ':']) || matches!(w, "\u{2014}" | "\u{2013}"));
        let short = matches!(w.to_lowercase().as_str(), "mr." | "mrs." | "ms." | "dr." | "st." | "vs." | "e.g." | "i.e.");
        if long || ends_sentence(w) && !short || cur.len() >= 34 {
            out.push(cur.join(" ").trim_end_matches([',', ';', ':']).to_string());
            cur.clear();
        }
    }
    if !cur.is_empty() {
        // A few loose words belong to the shot before.
        match out.last_mut() {
            Some(l) if cur.len() <= 3 && !ends_sentence(l) => {
                l.push(' ');
                l.push_str(&cur.join(" "));
            }
            _ => out.push(cur.join(" ")),
        }
    }
    out
}

const SIZES: &[(&str, &str)] = &[
    ("aerial", "aerial drone overhead helicopter bird's-eye birds-eye above flying"),
    ("close_up", "close close-up closeup face faces eyes eye smile smiles smiling tears tear cries crying whispers looks stares laughs says"),
    ("detail", "detail macro hand hands finger fingers ring key keys letter screen button label watch pours pouring steam logo texture insert"),
    ("wide", "wide landscape establishing city skyline mountain mountains valley ocean sea beach desert forest street horizon crowd stadium village field sky exterior"),
    ("medium", "medium waist two-shot walks sits stands works talks"),
];

const MOVES: &[(&str, &str)] = &[
    ("orbit", "orbit orbits around circles circling rotates"),
    ("pull_out", "pull-out pulls away reveal reveals reveals back widens leaves"),
    ("push_in", "push-in push pushes closer approaches approaching zoom zooms towards toward slowly"),
    ("tilt", "tilt tilts tower rises climbs looks-up up tall"),
    ("pan", "pan pans across along sweeps panorama passes passing"),
    ("handheld", "handheld handheld-camera runs running run chase chases follows following walks walking dances dancing crowd fight busy"),
    ("static", "static still locked tripod stands sits"),
];

fn choose(text: &str, table: &[(&'static str, &str)]) -> Option<&'static str> {
    let w: Vec<String> = text.to_lowercase().split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect();
    table.iter().map(|(n, k)| (k.split(' ').filter(|k| w.iter().any(|x| x == k)).count(), *n)).rev().max_by_key(|x| x.0).filter(|x| x.0 > 0).map(|x| x.1)
}

pub(super) const SIZE_WORDS: &[(&str, &str)] = &[("wide", "Wide shot"), ("medium", "Medium shot"), ("close_up", "Close-up"), ("detail", "Extreme close-up"), ("aerial", "Aerial shot")];
const MOVE_WORDS: &[(&str, &str)] = &[
    ("static", "locked camera"),
    ("pan", "slow pan"),
    ("tilt", "slow tilt up"),
    ("push_in", "slow push in"),
    ("pull_out", "slow pull out"),
    ("orbit", "camera moves around the subject"),
    ("handheld", "handheld camera"),
];

pub(crate) fn words_for(table: &[(&str, &'static str)], key: &str) -> &'static str {
    table.iter().find(|x| x.0 == key).map_or("", |x| x.1)
}

/// Views that turn one idea into a short sequence.
const VIEWS: &[(&str, &str, &str)] = &[
    ("wide", "push_in", "The whole place"),
    ("medium", "static", "The main subject"),
    ("detail", "static", "A small detail"),
    ("close_up", "push_in", "A face or the most important part"),
    ("medium", "handheld", "Something happens"),
    ("wide", "pan", "The surroundings"),
    ("detail", "pan", "Texture and light"),
    ("close_up", "static", "A reaction"),
    ("wide", "pull_out", "A last look"),
];

/// One thought and no script.
fn is_idea(scenes: &[Scene]) -> bool {
    scenes.len() == 1 && scenes[0].lines.len() <= 2 && scenes[0].lines.iter().map(|l| l.split_whitespace().count()).sum::<usize>() <= 40 && scenes[0].place.is_empty()
}

/// Turns a script, an outline or a single idea into shots whose lengths add up to `seconds`. 0 keeps natural lengths.
pub fn storyboard(project: &Project, script: &str, seconds: f64) -> Vec<BoardShot> {
    let scenes = parse(script);
    let mut out: Vec<BoardShot> = vec![];
    let idea = is_idea(&scenes);
    let shot = |scene: usize, text: String, size: &str, movement: &str, subject: &str, s: &Scene| {
        let glow = if s.light.is_empty() { light(subject) } else { s.light };
        let place = if s.place.is_empty() || subject.to_lowercase().contains(&s.place.to_lowercase()) { String::new() } else { format!(", {}", s.place.to_lowercase()) };
        let what = subject.trim_end_matches(['.', '!', '?', ',']);
        let prompt = format!("{} of {what}{place}, {}, {}, realistic, sharp focus, no text", words_for(SIZE_WORDS, size), words_for(MOVE_WORDS, movement), if glow.is_empty() { "natural light" } else { glow });
        BoardShot { scene, text, size: size.into(), movement: movement.into(), seconds: 0.0, prompt, suggestion: None, reason: String::new() }
    };
    if idea {
        let s = &scenes[0];
        let line = s.lines.join(" ");
        let subject = first_low(&line);
        let n = if seconds > 0.0 { (seconds / 3.5).round().clamp(3.0, VIEWS.len() as f64) as usize } else { 6 };
        // The opening and the last look always stay.
        let views = VIEWS[..n - 1].iter().chain([&VIEWS[VIEWS.len() - 1]]);
        for (size, movement, what) in views {
            out.push(shot(1, format!("{what}: {}", line.trim_end_matches('.')), size, movement, &subject, s));
        }
    } else {
        for (i, s) in scenes.iter().enumerate() {
            for (k, l) in s.lines.iter().enumerate() {
                let speech = l.contains(" says: ");
                let mut size = choose(l, SIZES).unwrap_or(if k == 0 { "wide" } else if speech { "close_up" } else { "medium" });
                let last = out.last().filter(|_| k > 0);
                // The same size twice in a row looks like a mistake.
                if last.is_some_and(|o| o.size == size) && choose(l, SIZES).is_none() {
                    size = match size {
                        "medium" => "close_up",
                        "close_up" => "medium",
                        _ => "medium",
                    };
                }
                let movement = choose(l, MOVES).unwrap_or(match size {
                    "wide" => if i % 2 == 0 { "pan" } else { "push_in" },
                    "aerial" => "push_in",
                    "close_up" if k % 2 == 1 => "push_in",
                    _ => "static",
                });
                let subject = match l.split_once(" says: ") {
                    Some((who, _)) => format!("{who} talking"),
                    None => first_low(l),
                };
                out.push(shot(i + 1, l.clone(), size, movement, &subject, s));
            }
        }
    }
    if out.is_empty() {
        return out;
    }
    // Reading aloud takes about 2.6 words a second. Pictures without many words still need time.
    let natural: Vec<f64> = out
        .iter()
        .map(|b| {
            let words = if idea { 6 } else { b.text.split_whitespace().count() };
            (words as f64 / 2.6 + 0.6).clamp(2.0, 9.0) * if matches!(b.size.as_str(), "wide" | "aerial") { 1.15 } else if b.size == "detail" { 0.8 } else { 1.0 }
        })
        .collect();
    let sum: f64 = natural.iter().sum();
    let k = if seconds > 0.0 { seconds / sum } else { 1.0 };
    let mut at = 0.0;
    let mut said = 0.0;
    for (b, n) in out.iter_mut().zip(&natural) {
        at += n * k;
        // Rounding the running total keeps the sum right.
        let to = if seconds > 0.0 && (at - seconds).abs() < 1e-6 { seconds } else { (at * 10.0).round() / 10.0 };
        b.seconds = ((to - said) * 1000.0).round() / 1000.0;
        said = to;
    }
    let all = takes(project, &[]);
    if !all.is_empty() {
        let index = Index::new(&all);
        // A shot is shown once. Two cards in a row from one file need to be two shots that were told apart.
        let mut used: HashSet<usize> = HashSet::new();
        let mut before: Option<usize> = None;
        for b in &mut out {
            let line = words_of(&format!("{} {}", b.text, scenes.get(b.scene - 1).map_or("", |s| s.place.as_str())));
            let again = |t: usize| before.is_some_and(|p| all[p].media == all[t].media && !(all[p].known && all[t].known));
            let best = index
                .find(&all, &line)
                .into_iter()
                .take(300)
                .filter(|f| !used.contains(&f.take) && !again(f.take))
                .filter_map(|f| fit(&line, &all[f.take]).map(|(v, why)| (v + 0.15 * all[f.take].shot.score, f.take, why)))
                .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
            before = None;
            if let Some((_, take, why)) = best {
                used.insert(take);
                before = Some(take);
                b.suggestion = Some((all[take].media, if all[take].still { 0.0 } else { all[take].shot.start }));
                b.reason = why;
            }
        }
    }
    out
}

/// Words for light, colour, size and pace. Almost every picture has some of them, so they never show that a shot fits a line.
const LOOKS: &str = "warm cool cold orange blue green red yellow pink purple brown white black grey gray golden bright dark light day night evening morning dawn dusk sunrise sunset sunny sun \
    colourful colorful calm busy fast slow wide close medium detail still static soft sharp moving quiet big small long short";

static LOOK: LazyLock<HashSet<String>> = LazyLock::new(|| LOOKS.split_whitespace().map(stem).collect());

/// Whether a take shows what a line of the script describes, with the reason in words. A fit needs a thing the line names to be in the
/// shot: the same word once, or two related words. How bright or how wide a shot is only decides between shots that fit.
fn fit(line: &[String], take: &Take) -> Option<(f32, String)> {
    let things: Vec<&String> = take.words.iter().filter(|w| !LOOK.contains(*w)).collect();
    let (mut proof, mut looks) = (0.0f32, 0.0f32);
    let mut why: Vec<String> = vec![];
    let mut done: HashSet<String> = HashSet::new();
    for w in line.iter().filter(|w| !is_stop(w)) {
        let s = stem(w);
        if !done.insert(s.clone()) {
            continue;
        }
        if LOOK.contains(&s) {
            looks += if take.words.contains(&s) { 0.1 } else { 0.0 };
        } else if things.contains(&&s) {
            proof += 1.0;
            why.push(format!("'{w}'"));
        } else if let Some(seen) = things.iter().find(|x| group_of(x).iter().any(|g| group_of(&s).contains(g))) {
            proof += 0.5;
            why.push(format!("'{w}' ({seen})"));
        }
    }
    if proof < 1.0 {
        return None;
    }
    let list = match &why[..] {
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
        [] => return None,
    };
    Some((proof + looks.min(0.4), format!("It matches {list}.")))
}

fn first_low(text: &str) -> String {
    let mut w = text.split_whitespace();
    let Some(first) = w.next() else { return String::new() };
    // Names and short forms keep their capitals.
    let first = if ["The", "A", "An", "We", "He", "She", "They", "It", "In", "On", "At", "Our", "My", "His", "Her", "Their", "Two", "Some", "One"].contains(&first) { first.to_lowercase() } else { first.to_string() };
    std::iter::once(first.as_str()).chain(w).collect::<Vec<_>>().join(" ")
}

/// A clip that shows a file from second `t` on. Footage that is too short plays slower, down to 0.4. None when that is not enough.
pub(super) fn footage(m: &MediaItem, t: f64, settings: &SequenceSettings, at: i64, frames: i64, movement: &str, note: &str) -> Option<NewClip> {
    let need = settings.rate.seconds(frames);
    let still = m.kind == MediaKind::Image;
    let total = m.info.duration;
    let slow = if still || total >= need { 1.0 } else { total / need };
    if !still && slow < 0.4 {
        return None;
    }
    let src_in = if still || slow < 1.0 { 0.0 } else { t.clamp(0.0, total - need) };
    let shot = super::look::shot_at(m, src_in + 0.05);
    let way = match movement {
        "push_in" => Drift::In,
        "pull_out" => Drift::Out,
        "pan" | "tilt" if still => Drift::Across,
        _ if still => Drift::In,
        _ => Drift::None,
    };
    Some(NewClip {
        name: m.name.clone(),
        src_in,
        duration: Some(frames),
        speed: (slow != 1.0).then(|| Speed { rate: slow, ..Default::default() }),
        transform: if upright(m)[0] > 0.0 { drift(m, settings, focus(shot), way, 1.08, frames) } else { ParamMap::new() },
        note: note.into(),
        ..NewClip::new(Content::Media { media: m.id }, at)
    })
}

/// How the name of a card ends that only holds a place.
pub(super) const EMPTY: &str = "(empty)";

/// A dark card for a shot that is missing. Its note has the description and the prompt.
pub(super) fn stand_in(label: &str, text: &str, prompt: &str, scene: usize, at: i64, frames: i64) -> NewClip {
    let tone = if scene % 2 == 0 { ["#1d2430", "#10141b"] } else { ["#2a2420", "#16120f"] };
    NewClip {
        name: format!("{label} {EMPTY}"),
        duration: Some(frames),
        params: map([("color", tone[0].into()), ("color2", tone[1].into())]),
        note: if prompt.is_empty() { text.into() } else { format!("{text}\nPrompt: {prompt}") },
        ..NewClip::new(Content::Generator { kind: "gradient".into() }, at)
    }
}

/// Scene cards for a script: its scenes, their words and a shot for each line. Shots that nothing in the project fits stay empty.
/// In a screenplay, with INT. and EXT., what is not said is action, so no voice reads it. What somebody says is looked up in the
/// transcripts. Where nobody says it, it has no take.
pub fn script_cards(project: &Project, script: &str, seconds: f64) -> Vec<SceneCard> {
    let scenes = parse(script);
    let board = storyboard(project, script, seconds);
    let idea = is_idea(&scenes);
    let screenplay = script.lines().any(|l| ["INT.", "EXT.", "INT/", "EXT/", "INT ", "EXT ", "I/E."].iter().any(|p| l.trim().to_uppercase().starts_with(p)) && heading(l).is_some());
    let cast = project.papers.as_ref().map(|p| p.cast.clone()).unwrap_or_default();
    let mut out: Vec<SceneCard> = vec![];
    let mut now = 0;
    for b in board {
        if out.is_empty() || b.scene != now {
            now = b.scene;
            let place = scenes.get(b.scene - 1).map_or("", |s| s.place.trim());
            let name = if place.is_empty() { shorten(&b.text, 40) } else { shorten(place, 80) };
            out.push(SceneCard { name, ..Default::default() });
        }
        let card = out.last_mut().unwrap();
        let mut shot = ShotCard { text: b.text.clone(), size: b.size, movement: b.movement, seconds: b.seconds, prompt: b.prompt, from: b.suggestion.map(|(media, at)| Taken { media, at }), reason: b.reason, ..Default::default() };
        if let Some((name, line)) = b.text.split_once(" says: ") {
            let who = cast.iter().find(|c| std::iter::once(&c.name).chain(&c.also).any(|n| n.eq_ignore_ascii_case(name))).map(|c| c.id);
            let found = super::quotes::places(project, &[], line);
            shot.text = line.to_string();
            (shot.from, shot.reason) = match found.first() {
                Some(q) => (Some(Taken { media: q.media, at: q.from }), "The words are said here.".into()),
                None => (None, String::new()),
            };
            let why = match found.len() {
                0 => format!("{name}. Nobody says it in the footage yet."),
                1 => format!("{name}. The only take."),
                n => format!("{name}. The nearest to the script of {n} takes."),
            };
            card.words.push(Said { who, text: line.to_string(), how: How::Dialogue, takes: found, why });
        } else if !idea && !screenplay {
            card.words.push(Said { text: b.text, ..Default::default() });
        }
        card.seconds += shot.seconds;
        card.shots.push(shot);
    }
    out.iter_mut().for_each(|c| c.seconds = (c.seconds * 100.0).round() / 100.0);
    // A card holds only so many shots. The rest goes on the next one.
    let mut parts = vec![];
    for mut c in out {
        let mut n = 1;
        while c.shots.len() > MOST_SHOTS {
            let rest = c.shots.split_off(MOST_SHOTS);
            let has = |shots: &[ShotCard], w: &Said| shots.iter().any(|s| s.text == w.text);
            let (words, later): (Vec<_>, Vec<_>) = c.words.into_iter().partition(|w| has(&c.shots, w));
            n += 1;
            let next = SceneCard { name: format!("{} ({n})", c.name.trim_end_matches(&format!(" ({})", n - 1))), seconds: rest.iter().map(|s| s.seconds).sum(), words: later, shots: rest, ..Default::default() };
            c.words = words;
            c.seconds = c.shots.iter().map(|s| s.seconds).sum();
            parts.push(std::mem::replace(&mut c, next));
        }
        parts.push(c);
    }
    parts
}

/// A new sequence with the suggested footage, and cards where a shot is still missing.
pub fn storyboard_plan(project: &Project, focus_at: &Focus, board: &[BoardShot]) -> Result<Plan> {
    let from = super::kit::sequence(project, focus_at.sequence)?;
    let settings = from.settings.clone();
    let rate = settings.rate;
    let mut d = Draft::new(project, "Build the storyboard");
    let board: Vec<&BoardShot> = board.iter().filter(|b| b.seconds.is_finite() && b.seconds > 0.0).take(5000).collect();
    if board.is_empty() {
        return Ok(d.finish("The storyboard has no shots."));
    }
    d.step("Make a sequence for the storyboard", format!("{}, with the settings of '{}'.", plural(board.len(), "shot", "shots"), from.name), 1.0).required = true;
    let id = d.run(Command::AddSequence { name: "Storyboard".into(), settings: Some(settings.clone()) })?.first();
    let s = d.sequence(id)?;
    let v: Vec<Id> = s.tracks_of(TrackKind::Video).map(|t| t.id).collect();
    let (picture, over) = match v[..] {
        [a, b, ..] => (a, b),
        _ => {
            let mut make = |name: &str, role| d.run(Command::AddTrack { sequence: id, kind: TrackKind::Video, name: Some(name.into()), index: None, role: Some(role) }).map(|o| o.first());
            (make("Pictures", TrackRole::Picture)?, make("Text", TrackRole::Title)?)
        }
    };
    d.run(Command::SetActiveSequence { id })?;
    let (w, h, u) = (settings.width as f64, settings.height as f64, super::titles::unit(&settings));
    let (mut at, mut exact, mut filled) = (0i64, 0.0, 0);
    let mut scene = 0;
    for (i, b) in board.iter().enumerate() {
        exact += b.seconds;
        let end = rate.frames(exact).max(at + 1);
        let frames = end - at;
        let need = rate.seconds(frames);
        let label = format!("{}. {}", i + 1, words_for(SIZE_WORDS, &b.size));
        let media = b.suggestion.and_then(|(m, t)| project.media(m).map(|m| (m, t))).filter(|(m, _)| m.kind != MediaKind::Audio);
        let mut used = false;
        d.step(format!("Shot {}: {}", i + 1, shorten(&b.text, 48)), "", 0.7).at = Some([at, end]);
        if let Some((m, t)) = media {
            if let Some(clip) = footage(m, t, &settings, at, frames, &b.movement, &b.text) {
                used = d.attempt(Command::AddClip { track: picture, clip: Box::new(clip), placement: Placement::Overwrite }).is_some();
            }
        }
        if used {
            filled += 1;
            d.last().reason = format!("Uses '{}' from your footage. {}{} long.", media.map_or("", |m| m.0.name.as_str()), if b.reason.is_empty() { String::new() } else { format!("{} ", b.reason) }, whole(need));
        } else {
            let card = stand_in(&label, &b.text, &b.prompt, b.scene, at, frames);
            d.run(Command::AddClip { track: picture, clip: Box::new(card), placement: Placement::Overwrite })?;
            d.last().reason = format!("No footage fits, so an empty card holds the place for {}. Its note has the description and a prompt.", clock(need));
            d.last().confidence = 0.5;
        }
        let text = format!("{label}, {}\n{}", words_for(MOVE_WORDS, &b.movement), shorten(&b.text, 110));
        let size = (34.0 * u).round().max(10.0);
        let words = NewClip {
            name: label.clone(),
            duration: Some(frames),
            params: map([("text", text.into()), ("size", size.into()), ("weight", 500.0.into()), ("align", "left".into()), ("wrap", (w * 0.8).round().into()), ("line_height", 1.3.into()), ("shadow_blur", (14.0 * u).round().into())]),
            transform: map([("position", Value::from([(-w * 0.05).round(), (h * 0.36).round()]))]),
            ..NewClip::new(Content::Generator { kind: "title".into() }, at)
        };
        d.run(Command::AddClip { track: over, clip: Box::new(words), placement: Placement::Overwrite })?;
        if b.scene != scene {
            scene = b.scene;
            d.run(Command::AddMarker { sequence: id, frame: at, name: format!("Scene {scene}"), note: b.text.clone(), color: (scene % 8) as u8, duration: 0 })?;
        }
        at = end;
    }
    let left = board.len() - filled;
    if left > 0 {
        d.warn(format!("{left} of {} no footage that fits, so {} empty. Each empty card holds its description and a prompt for making the shot.", plural(board.len(), "shot has", "shots have"), if left == 1 { "it stays" } else { "they stay" }));
    }
    Ok(d.finish(format!("Lays out {} in {}: {} from your footage, {}.", plural(board.len(), "shot", "shots"), clock(exact), filled, plural(left, "empty card", "empty cards"))))
}

/// How many shots of a board have footage, and how many stay empty.
pub fn board_counts(board: &[BoardShot]) -> (usize, usize) {
    let filled = board.iter().filter(|b| b.suggestion.is_some()).count();
    (filled, board.len() - filled)
}
