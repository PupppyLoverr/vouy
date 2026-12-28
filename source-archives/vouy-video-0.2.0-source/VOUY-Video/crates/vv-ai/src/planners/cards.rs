//! Films without footage: scene cards become drawn scenes.
//!
//! A script is cut up into scene cards, every shot of a card is drawn from titles and shapes, and the voice leads the timing.

mod board;
mod draw;
pub(crate) mod measure;
mod theme;
mod write;

use super::kit::{Draft, Rng, clock, map, place, plural};
use super::listen::{self, Grid};
use super::music::{curve_at, duck_curve};
use super::rough::loudness_gain;
use super::rough::voice::{reading, speak};
use super::sound::{Shelf, Use, cue, place_cues, whoosh_for};
use super::text::{shorten, words_of};
use crate::{AiError, AssetRequest, Later, Plan, Result, Toolbox};
use board::{Board, PUSH};
use draw::{Around, designs, draw, graphic};
use std::collections::HashMap;
use vv_audio::synth::{Mood, MusicSpec};
use vv_core::edit::{NewClip, Target, TitleLayer, TrackPatch};
use vv_core::papers::*;
use vv_core::*;

/// Seconds a new ground takes to come in.
const TURN: f64 = 0.7;
/// Seconds of silence before and after the words of a card.
const LEAD: f64 = 0.22;
const HOLD: f64 = 0.38;
/// How much faster a voice may talk and still sound natural.
const FASTER: f64 = 1.1;

/// What a film of cards is made from.
#[derive(Clone, Debug)]
pub struct CardBrief {
    pub title: String,
    /// The recipe the film follows, kept in the treatment.
    pub recipe: String,
    /// A code or an English name. Empty means it is seen from the words.
    pub language: String,
    pub scenes: Vec<SceneCard>,
    /// None takes as long as the words need.
    pub seconds: Option<f64>,
    /// How long such a film usually is. A film that is much shorter says so.
    pub usual: Option<f64>,
    pub voice: String,
    /// Speak the words. Without it they are only shown.
    pub speak: bool,
    pub add_music: bool,
    pub sound_design: bool,
    pub mood: Option<Mood>,
    /// Width and height of every film to make from the same words, sound and timing. Empty takes the shape of the open sequence.
    pub shapes: Vec<[u32; 2]>,
    pub seed: u64,
    /// The music is composed and the loudness measured by `vv_ai::finish`.
    pub sketch: bool,
}

impl Default for CardBrief {
    fn default() -> Self {
        CardBrief {
            title: String::new(),
            recipe: String::new(),
            language: String::new(),
            scenes: vec![],
            seconds: None,
            usual: None,
            voice: String::new(),
            speak: true,
            add_music: true,
            sound_design: true,
            mood: None,
            shapes: vec![],
            seed: 1,
            sketch: false,
        }
    }
}

/// Scene cards from what somebody wrote, and what there is to say about it. Nothing is added and nothing is left out.
pub fn write_cards(project: &Project, title: &str, script: &str) -> Result<(Vec<SceneCard>, Vec<String>)> {
    let w = write::write(project, script);
    let count = script.split_whitespace().count();
    if w.scenes.is_empty() || count < 6 && w.scenes.iter().map(|s| s.shots.len()).sum::<usize>() < 2 {
        return Err(AiError::Invalid("I need the words. Paste a script or a few points, or connect an AI that can write them.".into()));
    }
    let mut scenes = w.scenes;
    let title = title.trim();
    let first = scenes[0].shots[0].text.clone();
    if !title.is_empty() && words_of(title) != words_of(&first) {
        let shot = ShotCard { text: title.into(), body: Some(Body::Statement), ..Default::default() };
        scenes.insert(0, SceneCard { name: "Opening".into(), words: vec![Said { text: title.into(), how: How::OnScreen, ..Default::default() }], shots: vec![shot], ..Default::default() });
    }
    let mut notes = vec![];
    if w.split > 0 {
        notes.push(format!("{} longer than {} words, so {} over two cards or more.", plural(w.split, "sentence is", "sentences are"), write::MOST_WORDS, if w.split == 1 { "it goes" } else { "they go" }));
    }
    if w.missing > 0 {
        notes.push(format!("{} not in the project. Empty cards hold the place.", plural(w.missing, "picture is", "pictures are")));
    }
    if scenes.iter().any(|s| s.shots.iter().any(|x| matches!(x.body, Some(Body::Map { .. })))) {
        notes.push("Places are shown as stops on a line, because there is no map data yet.".into());
    }
    Ok((scenes, notes))
}

/// One card of the film, with its time and its look.
#[derive(Clone, Debug)]
struct Card {
    scene: usize,
    shot: ShotCard,
    say: String,
    item: Option<MediaItem>,
    /// Frames.
    from: i64,
    len: i64,
    /// Frames from the start of the card to the voice.
    lead: i64,
    design: &'static str,
    tone: usize,
    enter: &'static str,
    /// The ground changes at the start of this card.
    turn: Option<&'static str>,
    step_of: u32,
}

struct Song {
    item: MediaItem,
    grid: Grid,
    frames: i64,
}

/// The language of some words, for the few that a stop word gives away. None when nobody can tell.
pub(crate) fn language_of(text: &str) -> Option<&'static str> {
    const TELL: &[(&str, &str)] = &[
        ("English", "the and is are of to in that it for with was you this on as not we your"),
        ("Spanish", "el la los las de que y en un una es por con para se no su más del como"),
        ("French", "le la les des et est une un dans que qui pour pas sur avec vous nous du au ce"),
        ("German", "der die das und ist ein eine nicht mit auf für von den zu im sich wir ihr auch es"),
        ("Italian", "il lo gli di che e è un una per con non sono del della nel più come si le"),
        ("Portuguese", "o os as de que e em um uma é por com para não se do da mais como dos"),
        ("Dutch", "de het een en van is dat niet met op voor zijn aan er ook bij we je naar maar"),
    ];
    let letters = text.chars().filter(|c| c.is_alphabetic()).count().max(1);
    let share = |a: u32, z: u32| text.chars().filter(|c| (a..=z).contains(&(*c as u32))).count() * 2 > letters;
    for (a, z, name) in [(0x400, 0x4ff, "Russian"), (0x600, 0x6ff, "Arabic"), (0x590, 0x5ff, "Hebrew"), (0x370, 0x3ff, "Greek"), (0xac00, 0xd7af, "Korean"), (0x3040, 0x30ff, "Japanese"), (0x4e00, 0x9fff, "Chinese"), (0x900, 0x97f, "Hindi"), (0xe00, 0xe7f, "Thai")] {
        if share(a, z) {
            return Some(name);
        }
    }
    let words = words_of(text);
    let (n, name) = TELL.iter().map(|(name, t)| (words.iter().filter(|w| t.split(' ').any(|s| s == w.as_str())).count(), *name)).rev().max_by_key(|c| c.0)?;
    (n >= 2 && n * 12 >= words.len()).then_some(name)
}

/// "es", "es-MX" or "spanish" as "Spanish".
pub(crate) fn language_name(text: &str) -> String {
    let t = text.trim().to_lowercase();
    let short = t.split(['-', '_']).next().unwrap_or_default();
    crate::speech::LANGUAGES.iter().find(|(c, n)| *c == short || n.to_lowercase() == t).map_or_else(|| super::text::capital(text.trim()), |(_, n)| n.to_string())
}

/// Draws one shot of a scene card as the layers of a title, for a frame of this size. `turn` picks among the drawings.
pub fn draw_shot(project: &Project, shot: &ShotCard, settings: &SequenceSettings, frames: i64, seed: u64, turn: usize) -> Vec<TitleLayer> {
    let t = theme::theme(project, seed);
    let all = designs(shot, false);
    let fps = settings.rate.fps();
    let mut b = Board::new([settings.width as f64, settings.height as f64], fps, frames.max(12), 0, false, 0.15, t.enter[turn % 2], &t, t.tone(turn), &[]);
    draw(&mut b, shot, all[turn % all.len()], &Around { project, steps: 0, turn, quiet: true });
    b.layers
}

/// Makes a film of drawn cards: writes the papers, speaks the words, sets every card and lays music and sound under them.
pub fn card_film(project: &Project, brief: &CardBrief, tools: &dyn Toolbox) -> Result<Plan> {
    let base = project.active().settings.clone();
    let rate = base.rate;
    let title = brief.title.trim().to_string();
    let mut d = Draft::new(project, format!("Make {} from cards", if title.is_empty() { "a film".into() } else { format!("'{}'", shorten(&title, 50)) }));

    let mut cards: Vec<Card> = vec![];
    for (scene, c) in brief.scenes.iter().enumerate() {
        let steps = c.shots.iter().filter(|s| matches!(s.body, Some(Body::Step { .. }))).count() as u32;
        for (shot, say) in c.shots.iter().zip(write::lines(c)) {
            cards.push(Card { scene, shot: shot.clone(), say, item: None, from: 0, len: 0, lead: 0, design: "", tone: 0, enter: "rise", turn: None, step_of: steps });
        }
    }
    if cards.is_empty() {
        return Err(AiError::Invalid("I need the words. Paste a script or a few points, or connect an AI that can write them.".into()));
    }
    if cards.len() > 3000 {
        return Err(AiError::Invalid(format!("This film has {} cards. Up to 3000 can be made at once.", cards.len())));
    }

    // Who speaks.
    let all: String = cards.iter().map(|c| c.say.as_str()).collect::<Vec<_>>().join(" ");
    let language = if brief.language.trim().is_empty() { language_of(&all).unwrap_or("English").to_string() } else { language_name(&brief.language) };
    if brief.speak && language != "English" {
        d.warn(format!("There is no voice for {language} on this computer. The words are shown."));
    } else if brief.speak {
        let lines: Vec<String> = cards.iter().map(|c| c.say.clone()).collect();
        let (items, note) = speak(&lines, &brief.voice, "on the cards", tools);
        d.warn(note.unwrap_or_default());
        cards.iter_mut().zip(items).for_each(|(c, i)| c.item = i);
    }
    let spoken = cards.iter().any(|c| c.item.is_some());

    looks(&mut cards, &theme::theme(project, brief.seed), brief.seed);
    let speed = time(&mut cards, brief.seconds, brief.usual, spoken, rate, &mut d)?;
    let mut total = cards.last().map_or(0, |c| c.from + c.len);
    let song = if brief.add_music { compose(brief, &cards, total, rate, tools, &mut d) } else { None };
    if let Some(s) = &song {
        to_beats(&mut cards, &s.grid, rate);
        total = cards.last().map_or(0, |c| c.from + c.len);
    }
    let film = rate.seconds(total);
    // A window may show one note only, and this one matters most.
    if let Some(i) = d.plan.warnings.iter().position(|w| w.starts_with(LENGTH)) {
        d.plan.warnings[..=i].rotate_right(1);
    }

    // The papers come first, and the film is laid from them.
    let free = match &project.papers {
        // Cards of another film stay as they are.
        Some(p) => project.sequence(p.sequence).is_some_and(|s| s.duration() == 0 && s.scenes.is_empty()),
        None => true,
    };
    let known: Vec<Id> = project.papers.as_ref().map(|p| p.scenes.iter().map(|s| s.id).collect()).unwrap_or_default();
    let mine = !brief.scenes.is_empty() && brief.scenes.iter().all(|s| s.id != 0 && known.contains(&s.id));
    let on_paper = free && (known.is_empty() || mine);
    if !on_paper {
        d.warn("The papers belong to another film, so the cards of this one are not kept in them.");
    }
    let spare = if on_paper { project.papers.as_ref().map(|p| p.sequence) } else { None };

    let mut shapes = if brief.shapes.is_empty() { vec![[base.width, base.height]] } else { brief.shapes.clone() };
    shapes.dedup();

    let name = if title.is_empty() { "Film of cards".to_string() } else { title.clone() };
    let mut bin = 0;
    let mut sounds: HashMap<String, Id> = HashMap::new();
    let mut films = vec![];
    for (k, [w, h]) in shapes.iter().enumerate() {
        let settings = SequenceSettings { width: *w, height: *h, ..base.clone() };
        d.step(format!("Make a sequence of {}", clock(film)), format!("{w} by {h}, {}.", plural(cards.len(), "card", "cards")), 1.0).required = true;
        let label = if shapes.len() > 1 { format!("{name}, {}", ratio(*w, *h)) } else { name.clone() };
        let seq = match spare.filter(|_| k == 0) {
            Some(id) => {
                d.run(Command::SetSequenceSettings { id, settings: settings.clone() })?;
                id
            }
            None => d.run(Command::AddSequence { name: label, settings: Some(settings.clone()) })?.first(),
        };
        let tracks = tracks(&mut d, seq)?;
        if k == 0 {
            bin = d.run(Command::AddBin { name: format!("Sounds for {}", shorten(&name, 40)), parent: None })?.first();
            // New papers belong to the open sequence.
            d.run(Command::SetActiveSequence { id: seq })?;
        }
        let papers = if k == 0 && on_paper { papers(&mut d, brief, &cards, &language, film, mine)? } else { vec![] };
        let clips = lay(&mut d, project, &cards, seq, tracks[0], &settings, brief.seed, speed)?;
        let scenes = scenes(&mut d, brief, &cards, seq)?;
        if !papers.is_empty() {
            join(&mut d, &papers, &cards, &scenes, &clips, rate)?;
        }
        voices(&mut d, &cards, tracks[1], bin, speed, rate, &mut sounds)?;
        if let Some(s) = &song {
            d.step(format!("Add the music '{}'", shorten(&s.item.name, 40)), "Original music that is free to use. It steps back while the voice speaks.", 0.8).at = Some([0, total]);
            let media = match sounds.get(&s.item.path) {
                Some(m) => *m,
                None => d.add_media(&s.item, Some(bin))?,
            };
            sounds.insert(s.item.path.clone(), media);
            // The file is needed by every film, so it cannot hang on a step that may be off.
            d.last().required = true;
            let clip = NewClip { name: s.item.name.clone(), duration: Some(s.frames.min(total)), ..NewClip::new(Content::Media { media }, 0) };
            let id = d.run(Command::AddClip { track: tracks[2], clip: Box::new(clip), placement: Placement::Overwrite })?.first();
            d.run(Command::SetParam { clip: id, path: "audio.fade_out".into(), value: Value::Num(rate.frames(2.2).min(total / 3) as f64) })?;
        }
        if brief.sound_design {
            effects(&mut d, &cards, seq, bin, total, rate, tools)?;
        }
        mix(&mut d, &cards, seq, tracks[2], song.is_some(), speed, total, rate, brief.sketch, tools)?;
        films.push(seq);
    }
    if films.len() > 1 {
        d.run(Command::SetActiveSequence { id: films[0] })?;
    }
    let drawn = cards.iter().filter(|c| graphic(c.design)).count();
    let mut parts = vec![format!("{} in {}", plural(cards.len(), "card", "cards"), plural(brief.scenes.len(), "scene", "scenes"))];
    if drawn > 0 {
        parts.push(format!("{drawn} with a picture, a number or a shape"));
    }
    parts.push(if spoken { "your words spoken" } else { "your words on the screen" }.into());
    if song.is_some() {
        parts.push("music".into());
    }
    let kinds = if shapes.len() > 1 { format!(" It is made {} times: {}.", shapes.len(), shapes.iter().map(|[w, h]| ratio(*w, *h)).collect::<Vec<_>>().join(", ")) } else { String::new() };
    Ok(d.finish(format!("A film of {}: {}.{kinds} Everything stays editable.", clock(film), super::talk::list(&parts))))
}

fn ratio(w: u32, h: u32) -> String {
    let (mut a, mut b) = (w.max(1), h.max(1));
    while b > 0 {
        (a, b) = (b, a % b);
    }
    format!("{}:{}", w.max(1) / a, h.max(1) / a)
}

/// Tracks for cards, voice and music, from the ones a new sequence has.
fn tracks(d: &mut Draft, seq: Id) -> Result<[Id; 3]> {
    let s = d.sequence(seq)?;
    let mut spare: HashMap<bool, Vec<Id>> = HashMap::from([(true, s.tracks_of(TrackKind::Video).map(|t| t.id).rev().collect()), (false, s.tracks_of(TrackKind::Audio).map(|t| t.id).rev().collect())]);
    let mut out = [0; 3];
    for (i, (name, role)) in [("Cards", TrackRole::Title), ("Voice", TrackRole::Voice), ("Music", TrackRole::Music)].into_iter().enumerate() {
        out[i] = match spare.get_mut(&(role.kind() == TrackKind::Video)).and_then(Vec::pop) {
            Some(id) => {
                d.run(Command::UpdateTrack { id, patch: TrackPatch { name: Some(name.into()), role: Some(Some(role)), ..Default::default() } })?;
                id
            }
            None => d.run(Command::AddTrack { sequence: seq, kind: role.kind(), name: Some(name.into()), index: None, role: Some(role) })?.first(),
        };
    }
    Ok(out)
}

/// Gives every card its drawing, ground and movement.
fn looks(cards: &mut [Card], t: &theme::Theme, seed: u64) {
    let mut rng = Rng::new(seed);
    let mut used: HashMap<&'static str, usize> = HashMap::new();
    let (mut part, mut in_part, mut turns) = (0usize, 0usize, 0usize);
    let mut plain = 0;
    let n = cards.len();
    for i in 0..n {
        let opener = i == 0 && cards[0].say.is_empty() && matches!(cards[0].shot.body, None | Some(Body::Statement));
        let fresh = i > 0 && cards[i].scene != cards[i - 1].scene;
        // Three cards on one ground are enough.
        if fresh || in_part == 3 && i + 1 < n || i + 1 == n && n > 1 && matches!(cards[i].shot.body, Some(Body::End { .. })) {
            part += 1;
            in_part = 0;
            cards[i].turn = Some(t.turns[turns % 2]);
            turns += 1;
        }
        in_part += 1;
        // Ground, turned around, ground, accent.
        let last = i + 1 == n && matches!(cards[i].shot.body, Some(Body::End { .. }));
        let mut tone = [0, 1, 0, 2][part % 4];
        if last && cards[i].turn.is_some() && i > 0 && cards[i - 1].tone != 2 {
            tone = 2;
        }
        if cards[i].turn.is_none() && i > 0 {
            tone = cards[i - 1].tone;
        }
        cards[i].tone = tone;
        cards[i].enter = t.enter[part % 2];
        let before = if i > 0 { cards[i - 1].design } else { "" };
        let wanted = cards[i].shot.movement.trim().to_lowercase();
        let all = designs(&cards[i].shot, opener);
        let statement = matches!(cards[i].shot.body, None | Some(Body::Statement)) && !opener;
        let mut best = (f64::MIN, all[0]);
        for d in all.iter().copied().filter(|d| *d != before || all.len() == 1) {
            let mut score = rng.next() * 0.9 - used.get(d).copied().unwrap_or(0) as f64;
            if d == wanted {
                score += 100.0;
            }
            // After three cards of plain type something else has to be seen.
            if statement && graphic(d) {
                score += if plain >= 3 { 20.0 } else { -0.4 };
            }
            if score > best.0 {
                best = (score, d);
            }
        }
        let pick = best.1;
        *used.entry(pick).or_default() += 1;
        plain = if graphic(pick) { 0 } else { plain + 1 };
        cards[i].design = pick;
    }
}

/// How the note begins that says why the film is shorter than expected.
pub(crate) const LENGTH: &str = "The words take ";

/// How long every card stands. The voice leads, and a card is never shorter than it takes to read. Gives back the speed of the voice.
fn time(cards: &mut [Card], asked: Option<f64>, usual: Option<f64>, spoken: bool, rate: Rate, d: &mut Draft) -> Result<f64> {
    let n = cards.len();
    let need_with = |c: &Card, last: bool, speed: f64, wish: bool| {
        let lead = if c.turn.is_some() { TURN * 0.6 } else { LEAD };
        let voice = c.item.as_ref().map_or(0.0, |m| m.info.duration / speed + lead + HOLD);
        // Without a voice people read what is said as well as what is shown.
        let shown = write::shown(&c.shot);
        let text = if c.item.is_none() && c.say.split_whitespace().count() > shown.split_whitespace().count() { &c.say } else { &shown };
        let read = reading(text).max(if text.trim().is_empty() { 2.5 } else { 1.4 }) + if c.item.is_none() { lead } else { 0.0 };
        let read = if wish { read.max(c.shot.seconds) } else { read };
        let grace = if last { 0.9 } else if c.say.is_empty() && !matches!(c.shot.body, Some(Body::Picture { .. })) { 0.7 } else { 0.0 };
        (lead, voice.max(read) + grace)
    };
    // Cards stand as long as was asked for each, unless the film has to be shorter than that.
    let wish = asked.is_none_or(|want| cards.iter().enumerate().map(|(i, c)| need_with(c, i + 1 == n, 1.0, true).1).sum::<f64>() <= want);
    let need = |c: &Card, last: bool, speed: f64| need_with(c, last, speed, wish);
    let sum = |speed: f64| cards.iter().enumerate().map(|(i, c)| need(c, i + 1 == n, speed).1).sum::<f64>();
    let whole = sum(1.0);
    let mut speed = 1.0;
    let mut extra = 0.0;
    if let Some(want) = asked {
        if sum(if spoken { FASTER } else { 1.0 }) > want + 0.05 {
            return Err(AiError::Invalid(format!("The script takes {} to {}. The film is {}. Make the film longer, or shorten the text.", minutes(whole), if spoken { "say" } else { "read" }, minutes(want))));
        }
        while speed < FASTER && sum(speed) > want {
            speed += 0.005;
        }
        extra = (want - sum(speed)).max(0.0);
    }
    // What is left over goes to the cards, but none stands around for too long.
    let lens: Vec<(f64, f64)> = cards.iter().enumerate().map(|(i, c)| need(c, i + 1 == n, speed)).collect();
    let room: Vec<f64> = lens.iter().map(|l| l.1 * 0.4 + 0.5).collect();
    let share = (extra / room.iter().sum::<f64>().max(0.01)).min(1.0);
    let mut at = 0.0;
    for (i, c) in cards.iter_mut().enumerate() {
        let len = lens[i].1 + room[i] * share;
        c.from = rate.frames(at);
        at += len;
        c.len = (rate.frames(at) - c.from).max(2);
        c.lead = rate.frames(lens[i].0);
    }
    if let Some(want) = asked
        && at < want - 1.0
    {
        d.warn(format!("{LENGTH}{} to {}, so the film is {} long and not {}. Write more words to fill it.", minutes(whole), if spoken { "say" } else { "read" }, minutes(at), minutes(want)));
    } else if let Some(usual) = usual.filter(|u| asked.is_none() && at < u * 0.75) {
        d.warn(format!("{LENGTH}{} to {}, so the film is {} long. A film of this kind is usually {}. Write more words for a longer one.", minutes(whole), if spoken { "say" } else { "read" }, minutes(at), minutes(usual)));
    }
    Ok(speed)
}

/// Always as minutes and seconds.
fn minutes(s: f64) -> String {
    let r = s.round() as i64;
    format!("{}:{:02}", r / 60, r % 60)
}

fn compose(brief: &CardBrief, cards: &[Card], total: i64, rate: Rate, tools: &dyn Toolbox, d: &mut Draft) -> Option<Song> {
    let film = rate.seconds(total);
    let energy: Vec<f32> = (0..32)
        .map(|i| {
            let f = (i as f64 + 0.5) / 32.0 * total as f64;
            let k = cards.partition_point(|c| c.from as f64 <= f).max(1) - 1;
            // Quiet under the first words, fuller towards the end.
            (0.42 + 0.3 * f / total.max(1) as f64 + if cards[k].tone == 2 { 0.1 } else { 0.0 }) as f32
        })
        .collect();
    let spec = MusicSpec { mood: brief.mood.unwrap_or(Mood::Corporate), seconds: film, seed: brief.seed, energy: energy.clone(), ..Default::default() };
    let request = AssetRequest::Music { spec };
    let sketched = if brief.sketch { tools.outline(&request).filter(|m| m.info.has_audio && m.info.duration > 0.5) } else { None };
    let (item, grid) = match sketched {
        Some(m) => {
            d.plan.later.push(Later::Asset { path: m.path.clone(), request });
            let g = listen::grid_of_score(&m, &energy);
            (m, g)
        }
        None => match tools.asset(&request) {
            Ok(m) if m.info.has_audio && m.info.duration > 0.5 => {
                let g = listen::grid(&m, tools);
                (m, g)
            }
            Ok(_) => {
                d.warn("No music could be made, so the film has none. Add your own.");
                return None;
            }
            Err(e) => {
                d.warn(format!("No music could be made, so the film has none. {e}"));
                return None;
            }
        },
    };
    let frames = rate.frames_floor(item.info.duration).max(1);
    Some(Song { item, grid, frames })
}

/// Moves every cut to a beat that is less than 0.2 seconds away. Cards only give away the air after their words.
fn to_beats(cards: &mut [Card], grid: &Grid, rate: Rate) {
    if !grid.steady || grid.beats.is_empty() {
        return;
    }
    let end = cards.last().map_or(0, |c| c.from + c.len);
    for i in 1..cards.len() {
        let cut = cards[i].from;
        let t = rate.seconds(cut);
        let Some(beat) = grid.beats.iter().copied().min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).filter(|b| (b - t).abs() <= 0.2) else { continue };
        let to = rate.frames(beat);
        let (a, z) = (&cards[i - 1], &cards[i]);
        let least = |c: &Card| {
            let read = rate.frames(reading(&write::shown(&c.shot)));
            let voice = c.item.as_ref().map_or(0, |m| c.lead + rate.frames(m.info.duration + 0.12));
            read.max(voice).min(c.len)
        };
        if to - a.from < least(a) || z.from + z.len - to < least(z) {
            continue;
        }
        let stop = z.from + z.len;
        cards[i - 1].len = to - cards[i - 1].from;
        cards[i].from = to;
        cards[i].len = stop - to;
    }
    debug_assert_eq!(end, cards.last().map_or(0, |c| c.from + c.len));
}

/// Writes the treatment and the scene cards. Gives back the ids of the cards.
fn papers(d: &mut Draft, brief: &CardBrief, cards: &[Card], language: &str, film: f64, there: bool) -> Result<Vec<Id>> {
    d.step(format!("Write {}", plural(brief.scenes.len(), "scene card", "scene cards")), "What every scene says and shows. The film is laid from these cards.", 1.0).required = true;
    if there {
        return Ok(brief.scenes.iter().map(|s| s.id).collect());
    }
    let seen = d.project.papers.as_ref().map_or(0, |p| p.treatment.mark.rev);
    let patch = TreatmentPatch { recipe: (!brief.recipe.trim().is_empty()).then(|| brief.recipe.trim().to_string()), language: Some(language.into()), seconds: Some((film * 100.0).round() / 100.0), ..Default::default() };
    d.run(Command::treatment(patch, seen))?;
    let mut out = vec![];
    for (i, s) in brief.scenes.iter().enumerate() {
        let shots: Vec<ShotCard> = cards.iter().filter(|c| c.scene == i).map(|c| ShotCard { id: 0, clip: None, movement: c.design.into(), ..c.shot.clone() }).collect();
        // A card holds sixty shots, and more go on another card of the same scene. The film needs one card for a scene.
        if shots.len() > 60 {
            return Err(AiError::Invalid(format!("The scene '{}' has {} cards. A scene holds up to 60. Put a heading in between.", s.name, shots.len())));
        }
        let patch = SceneCardPatch { name: Some(s.name.clone()), chapter: Some(s.chapter.clone()), purpose: Some(s.purpose.clone()), words: Some(s.words.clone()), shots: Some(shots), ..Default::default() };
        out.push(d.run(Command::card(CardPatch::Scene(patch), 0))?.first());
    }
    Ok(out)
}

/// Draws every card and lays it on the track, then joins the grounds.
#[allow(clippy::too_many_arguments)]
fn lay(d: &mut Draft, project: &Project, cards: &[Card], seq: Id, track: Id, settings: &SequenceSettings, seed: u64, speed: f64) -> Result<Vec<Id>> {
    let t = theme::theme(project, seed);
    let rate = settings.rate;
    let fps = rate.fps();
    let turn = rate.frames(TURN).max(2);
    d.step(format!("Draw {}", plural(cards.len(), "card", "cards")), "Type and shapes, each card in time with its words. Two typefaces and three colours for the whole film.", 0.85).required = true;
    let mut ids = vec![];
    let mut spans: Vec<(i64, i64)> = vec![];
    for (i, c) in cards.iter().enumerate() {
        let next = cards.get(i + 1);
        let tail = next.filter(|n| n.turn.is_some()).map_or(0, |n| turn.min(n.len / 2) + 1);
        let heard: Vec<(String, f64)> = c
            .item
            .as_ref()
            .and_then(|m| m.transcript.as_ref())
            .map(|t| t.words.iter().map(|w| (w.text.clone(), rate.seconds(c.lead) + w.start / speed)).collect())
            .unwrap_or_default();
        let open = if c.turn.is_some() { TURN * 0.45 } else { 0.06 };
        let mut b = Board::new([settings.width as f64, settings.height as f64], fps, c.len, tail, next.is_some_and(|n| n.turn.is_none()), open, c.enter, &t, t.tone(c.tone), &heard);
        draw(&mut b, &c.shot, c.design, &Around { project, steps: c.step_of, turn: i, quiet: heard.is_empty() });
        // From the bottom up, because the cards lie on one track and each covers the tail of the one before.
        let name = shorten(&if c.shot.text.trim().is_empty() { c.design.to_string() } else { c.shot.text.clone() }, 40);
        let made = d.run(Command::AddTitle { track, start: c.from, name, layers: b.layers, placement: Placement::Overwrite })?;
        let id = made.first();
        spans.push((c.from, c.len));
        if rate.seconds(c.len) > 3.0 {
            // The camera is never quite still on a card that stands for longer.
            let (a, z) = if i % 2 == 0 { (100.0, PUSH * 100.0) } else { (PUSH * 100.0, 100.0) };
            for (f, v) in [(0, a), (c.len + tail, z)] {
                d.run(Command::SetKey { clip: id, path: "transform.scale".into(), frame: f, value: Value::from([v, v]), ease: Some(Ease::Linear) })?;
            }
        }
        d.run(Command::UpdateClips { ids: vec![id], patch: Box::new(vv_core::edit::ClipPatch { note: Some(c.design.into()), ..Default::default() }) })?;
        ids.push(id);
    }
    let s = d.sequence(seq)?;
    for (i, c) in cards.iter().enumerate().skip(1) {
        let Some(kind) = c.turn else { continue };
        let dir = ["left", "up", "right", "down"][(i + seed as usize) % 4];
        let params = match kind {
            "push" => map([("direction", dir.into()), ("blur", 0.35.into())]),
            // Flat colour casts no shadow.
            "slide" => map([("direction", dir.into()), ("shadow", 0.0.into())]),
            "wipe" => map([("angle", [0.0, 90.0, 24.0, -90.0][(i + seed as usize) % 4].into()), ("softness", 0.0.into())]),
            "circle" => map([("softness", 0.0.into())]),
            _ => map([("direction", if s.settings.height > s.settings.width { "vertical" } else { "horizontal" }.into()), ("softness", 0.0.into())]),
        };
        let ease = Some(Ease::Bezier([0.65, 0.0, 0.2, 1.0]));
        d.run(Command::AddTransition { track, kind: kind.into(), left: Some(ids[i - 1]), right: Some(ids[i]), duration: turn.min(c.len / 2), align: Align::Start, ease, params })?;
    }
    Ok(ids)
}

/// A scene in the film for every scene card, so that each can be found by its name.
fn scenes(d: &mut Draft, brief: &CardBrief, cards: &[Card], seq: Id) -> Result<Vec<Id>> {
    d.step("Name the scenes", "Each scene card has its scene in the film.", 1.0).required = true;
    let mut out = vec![];
    for (i, s) in brief.scenes.iter().enumerate() {
        let mine: Vec<&Card> = cards.iter().filter(|c| c.scene == i).collect();
        let (Some(a), Some(z)) = (mine.first(), mine.last()) else {
            out.push(0);
            continue;
        };
        out.push(d.run(Command::AddScene { sequence: seq, start: a.from, duration: z.from + z.len - a.from, name: s.name.clone(), chapter: None })?.first());
    }
    Ok(out)
}

/// Tells the scene cards which scene and which clips they became.
fn join(d: &mut Draft, papers: &[Id], cards: &[Card], scenes: &[Id], clips: &[Id], rate: Rate) -> Result<()> {
    for (i, id) in papers.iter().enumerate() {
        let Some(card) = d.project.papers.as_ref().and_then(|p| p.scenes.iter().find(|s| s.id == *id)).cloned() else { continue };
        let mine: Vec<(usize, &Card)> = cards.iter().enumerate().filter(|(_, c)| c.scene == i).collect();
        let mut shots = card.shots.clone();
        for (s, (k, c)) in shots.iter_mut().zip(&mine) {
            s.clip = Some(clips[*k]);
            s.seconds = (rate.seconds(c.len) * 100.0).round() / 100.0;
            s.movement = c.design.into();
        }
        let long: f64 = mine.iter().map(|(_, c)| rate.seconds(c.len)).sum();
        let patch = SceneCardPatch { id: *id, scene: (scenes[i] > 0).then_some(Some(scenes[i])), seconds: Some((long * 100.0).round() / 100.0), shots: Some(shots), state: (scenes[i] > 0).then_some(SceneState::Laid), ..Default::default() };
        d.run(Command::card(CardPatch::Scene(patch), card.mark.rev))?;
    }
    Ok(())
}

fn voices(d: &mut Draft, cards: &[Card], track: Id, bin: Id, speed: f64, rate: Rate, sounds: &mut HashMap<String, Id>) -> Result<()> {
    if cards.iter().all(|c| c.item.is_none()) {
        return Ok(());
    }
    d.step("Speak the words", "One piece of narration for each card.", 0.85).required = true;
    let fade = rate.frames(0.03).max(1);
    for c in cards {
        let Some(m) = &c.item else { continue };
        let media = match sounds.get(&m.path) {
            Some(id) => *id,
            None => d.add_media(m, Some(bin))?,
        };
        sounds.insert(m.path.clone(), media);
        let frames = rate.frames_floor(m.info.duration / speed).min(c.len - c.lead).max(1);
        let speed = (speed != 1.0).then(|| Speed { rate: speed, ..Default::default() });
        let clip = NewClip { name: "Narration".into(), duration: Some(frames), speed, note: c.say.clone(), ..NewClip::new(Content::Media { media }, c.from + c.lead) };
        let id = d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
        for key in ["audio.fade_in", "audio.fade_out"] {
            d.run(Command::SetParam { clip: id, path: key.into(), value: Value::Num(fade as f64) })?;
        }
    }
    Ok(())
}

/// Soft air where the ground changes, and one low hit under the title.
fn effects(d: &mut Draft, cards: &[Card], seq: Id, bin: Id, total: i64, rate: Rate, tools: &dyn Toolbox) -> Result<()> {
    let mut shelf = Shelf::new(tools);
    let mut cues = vec![];
    if cards[0].say.is_empty()
        && let Some(s) = shelf.get("low boom|deep impact", 0)
    {
        cues.extend(cue(s, rate.frames(0.35).min(total - 1), total, rate, Use::Hit, "Hit under the title".into(), "The title lands with weight.".into()));
    }
    for (i, c) in cards.iter().enumerate() {
        let Some(kind) = c.turn else { continue };
        let search = if matches!(kind, "push" | "slide") { whoosh_for("slide").unwrap_or("light swish") } else { "soft whoosh|light swish" };
        if let Some(s) = shelf.get(search, i) {
            cues.extend(cue(s, c.from + rate.frames(TURN * 0.4), total, rate, Use::Whoosh, format!("Air at {}", place(rate, c.from)), "The ground changes here.".into()));
        }
    }
    if shelf.missing > 0 {
        d.warn("Some sounds are not in the library, so a few changes are silent.");
    }
    if cues.is_empty() { Ok(()) } else { place_cues(d, seq, Some(bin), cues) }
}

#[allow(clippy::too_many_arguments)]
fn mix(d: &mut Draft, cards: &[Card], seq: Id, track: Id, music: bool, speed: f64, total: i64, rate: Rate, sketch: bool, tools: &dyn Toolbox) -> Result<()> {
    let spoken: Vec<(i64, i64)> = cards.iter().filter_map(|c| c.item.as_ref().map(|m| (c.from + c.lead, c.from + (c.lead + rate.frames(m.info.duration / speed)).min(c.len)))).collect();
    if music && !spoken.is_empty() {
        let curve = duck_curve(&spoken, rate, -13.0);
        d.step("Lower the music by 13 dB while the voice speaks", "Volume keyframes on the music track.", 0.9).at = Some([0, total]);
        let frames: Vec<i64> = std::iter::once(0).chain(curve.iter().map(|c| c.0).filter(|f| *f > 0 && *f < total)).collect();
        for f in frames {
            let v = ((curve_at(&curve, f) - 3.0) * 100.0).round() / 100.0;
            d.run(Command::SetStripParam { target: Target::Track { id: track }, path: "volume".into(), value: Value::Num(v), frame: Some(f), ease: Some(Ease::Linear) })?;
        }
    }
    let s = d.sequence(seq)?;
    if s.audible_tracks().all(|t| t.clips.is_empty()) {
        return Ok(());
    }
    let target = super::check::TARGET;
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
