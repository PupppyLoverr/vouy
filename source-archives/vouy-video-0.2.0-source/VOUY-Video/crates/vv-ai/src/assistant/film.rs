//! Whole films, speech, captions, music, titles, narration and the shape of the picture.

use super::edits::{ask, need, say};
use super::kinds;
use super::names;
use super::scope::{Did, Talk, Want, is_text};
use super::words::{Kind, Phrase, Tok, length, raw};
use crate::planners::footage::name_words;
use crate::planners::kit::{Draft, clock, place, plural};
use crate::planners::listen::{Role, has_words, role_of};
use crate::planners::look::{centre_on, focus, layer, shot_at};
use crate::planners::rough::{caption_style, find_style, seed_for};
use crate::planners::text::{capital, is_stop, shorten, stem, words_of};
use crate::planners::titles::{self, Card};
use crate::planners::{self, Brief, CleanSpeech};
use crate::{AssetRequest, Plan, Result};
use std::collections::HashSet;
use vv_audio::synth::MusicSpec;
use vv_core::captions::LineRules;
use vv_core::edit::{ClipPatch, NewClip, TrackPatch};
use vv_core::*;
use vv_library::recipes::{Book, Way};

const MAKERS: &str = "make|create|build|edit|produce|generate|assemble|turn|cut|give|want|need|compile|put together|convert|transform|do|craft|design|prepare|draft|start|get|throw together|whip up";
const STRONG: &str = "documentary|trailer|teaser|vlog|montage|rough cut|first cut|first draft|recap|slideshow|music video|commercial|advert|aftermovie|short film|sizzle reel|highlight reel|highlights reel|highlight video|story film|travel film|wedding film|product video|promo|promo video|showreel|mini documentary|launch video|launch film";
const WEAK: &str = "film|movie|video|edit|story|reel|short|tiktok|clip";
const ABOUT: &str = "about|on the topic of|on the subject of";

impl Talk<'_> {
    /// Adds the steps of a planner. Its title and summary go into the reply.
    fn plan(&mut self, plan: Plan) -> Result<Option<Did>> {
        if plan.steps.is_empty() {
            let mut text = plan.summary.clone();
            for w in &plan.warnings {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(w);
            }
            return Ok(say(if text.is_empty() { "Nothing needs to change.".into() } else { text }));
        }
        self.d.absorb(plan)?;
        self.last.clear();
        Ok(Some(Did::Edit))
    }

    /// Files in the project whose names share words with the request.
    pub fn files(&self, p: &Phrase, audio: bool) -> Vec<Id> {
        let words: Vec<String> = p.toks.iter().filter(|t| matches!(t.kind, Kind::Word | Kind::Quote)).flat_map(|t| if t.kind == Kind::Quote { name_words(&t.raw) } else { name_words(&t.low) }).filter(|w| !is_stop(w) && !matches!(w.as_str(), "video" | "clip" | "music" | "song" | "film" | "movie" | "footage" | "photo" | "sound" | "make" | "add" | "title" | "cut" | "mp3" | "mp4" | "wav" | "mov")).map(|w| stem(&w)).collect();
        let mut best = 1;
        let mut v = vec![];
        for m in self.d.project.media.iter().filter(|m| (m.kind == MediaKind::Audio) == audio) {
            let names: Vec<String> = name_words(&m.name).iter().map(|w| stem(w)).collect();
            let n = names.iter().filter(|w| words.contains(w)).count();
            if n > best {
                v.clear();
                best = n;
            }
            if n == best {
                v.push(m.id);
            }
        }
        v
    }

    /// "Calm music" is a mood, also when a song is called "calm song". Without a sign that a file is meant, another word of its name must be there.
    fn not_moods(&self, p: &Phrase, files: Vec<Id>, exact: bool) -> Vec<Id> {
        let mood = |k: &Tok| names::mood(&Phrase { toks: vec![k.clone()], inherited: false }).is_some();
        let words: HashSet<&str> = p.toks.iter().filter(|k| k.kind == Kind::Word && !(mood(k) || k.is("music|song|sound|audio|track"))).map(|k| k.w.as_str()).collect();
        files.into_iter().filter(|m| exact || self.d.project.media(*m).is_some_and(|m| name_words(&m.name).iter().any(|w| words.contains(stem(w).as_str())))).collect()
    }
}

impl Talk<'_> {
    /// Lowers music under speech. With `only`, other music stays as it is.
    fn duck(&mut self, sequence: Id, only: Option<&[Id]>) -> Result<()> {
        let Ok(mut plan) = planners::duck_music(&self.d.project, sequence, 12.0, self.tools) else { return Ok(()) };
        if let Some(ids) = only {
            plan.steps.retain(|s| s.commands.iter().any(|c| matches!(c, Command::SetKey { clip, .. } | Command::SetParam { clip, .. } if ids.contains(clip))));
        }
        if !plan.steps.is_empty() {
            self.d.absorb(plan)?;
        }
        Ok(())
    }
}

/// Whether a request is for a whole new film.
pub(super) fn wants_film(p: &Phrase, empty: bool) -> bool {
    let noun = p.find(&format!("{STRONG}|{WEAK}")).map_or(0, |r| r.start);
    // "Beautiful transitions" are a wish for the film, but "add a transition to the trailer" is not.
    if p.has("storyboard|shot list|vertical version|captions file|subtitle file") || p.find("transition|transitions|effect|effects").is_some_and(|r| r.start <= noun) {
        return false;
    }
    let determiner = |i: usize| p.toks[..i].iter().rev().take(9).find(|t| matches!(t.low.as_str(), "a" | "an" | "one" | "some" | "into" | "the" | "this" | "that" | "these" | "my" | "our" | "your" | "it" | "his" | "her")).map(|t| t.low.as_str());
    let maker = p.find(MAKERS);
    let many = p.toks.iter().any(|t| matches!(t.kind, Kind::Num(n) if n > 1.0)) && p.has("shorts|reels|tiktoks|clips|videos|highlights");
    if many {
        return false;
    }
    if let Some(r) = p.find(STRONG) {
        let d = determiner(r.start);
        // "Make the trailer warmer" speaks of a film that is there.
        let new = !matches!(d, Some("the" | "this" | "that" | "it" | "his" | "her"));
        if (maker.as_ref().is_some_and(|m| m.start < r.start) || r.start <= 5 && maker.is_none() && !p.has("add|remove|delete|like|look")) && new && !p.has("look like|feel like|like a|captions to|music to") {
            return true;
        }
    }
    if let Some(r) = p.find(WEAK) {
        let made = maker.as_ref().is_some_and(|m| m.start < r.start);
        let new = matches!(determiner(r.start), Some("a" | "an" | "one" | "into"));
        let shaped = p.has("vertical|square|portrait|horizontal|landscape|black and white|widescreen|gif") && !p.has("from|out of|with|about") && p.length(25.0).is_none();
        let styled = find_style(&p.raw()).1;
        let rich = p.length(25.0).is_some() || p.has("from|out of|with|using|about|of my|of our") || names::mood(p).is_some() || styled && !p.has("title|text");
        // "A 30 second film, cut to the music"
        if maker.as_ref().is_none_or(|m| m.start > r.start) && r.start <= 5 && new && p.length(25.0).is_some() && !p.has("add|remove|delete|like|look|is|was") {
            return true;
        }
        if made && new && !shaped && rich && !p.has("text|title saying|look like|like a|like an|add a|end of|start of|clip of") {
            return true;
        }
    }
    empty && p.has("edit my footage|edit this footage|edit the footage|edit my clips|edit my videos|edit everything|edit this for me|edit my video|cut my footage together|put it together|put everything together|make something|do the edit|edit it for me|auto edit|automatic edit|surprise me|make it a film|edit for me")
}

/// "Make the video 30 seconds long", "it is too long". There are several ways to do that, so it asks.
pub(super) fn total(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let len = p.length(t.fps());
    let film = p.has("video|film|movie|edit|sequence|timeline|whole thing|episode");
    let it = p.has("it|this|that|everything") && !p.inherited && t.focus.clips.is_empty() && t.last.is_empty() && t.main().len() > 1;
    let wish = p.has("too long|shorter|shorten|longer|too short|lengthen|cut down|trim down|condense|down to|long|under|at most|no more than|exactly") || len.is_some() && p.has("make|get|cut|trim|bring|reduce|should be|has to be|must be|needs to be|last") && p.toks.len() < 9;
    if !(film || it) || !wish || len.is_none() && !p.has("too long|shorter|shorten|longer|too short|lengthen|condense|cut down|trim down") {
        return Ok(None);
    }
    if p.has("clip|clips|shot|shots|scene|scenes|photo|photos|title|text|music|song|voice|intro|outro|transition|transitions|silence|silences|pause|pauses|word|words|caption|captions|fade|slow|fast|faster|slower|speed|zoom|freeze|first|the last|start|end|beginning|from|at|after|before|between|add|split|loop|render|export|how long|vertical|interview")
        || p.toks.iter().any(|k| matches!(k.kind, Kind::Clock(_) | Kind::Factor(_) | Kind::Percent(_)))
    {
        return Ok(None);
    }
    let s = t.seq()?;
    let now = s.settings.rate.seconds(s.duration());
    if now <= 0.0 {
        return Ok(None);
    }
    let longer = p.has("longer|too short|lengthen|extend") || len.is_some_and(|l| l > now + 0.5);
    if len.is_some_and(|l| (l - now).abs() < 0.5) {
        return Ok(say(format!("The film is {} long already.", long(t))));
    }
    if longer {
        return Ok(ask(format!("The film is {} long. What should make it longer?", long(t)), &["Put all my footage on the timeline", "Play this clip at half speed", "Make this clip longer"]));
    }
    let n = len.unwrap_or((now / 2.0).max(5.0)).round().max(1.0) as i64;
    let words = if n >= 60 && n % 60 == 0 { format!("{} minute", n / 60) } else { format!("{n} second") };
    let mut options = vec![format!("Make a new {words} film from my footage"), format!("Keep only the first {n} seconds")];
    if !query::spoken_words(&t.d.project, &s).is_empty() {
        options.push("Remove the silences and filler words".into());
    }
    options.push("Make this clip shorter".into());
    Ok(Some(Did::Ask(format!("The film is {} long. How should it get shorter?", long(t)), options)))
}

/// Extra wishes that belong to a new film rather than to an edit of their own.
pub(super) fn film_detail(p: &Phrase) -> bool {
    // "In 16:9 and 9:16"
    if p.toks.iter().any(|t| matches!(t.kind, Kind::Ratio(..))) && p.toks.iter().all(|t| matches!(t.kind, Kind::Ratio(..) | Kind::Sep(_)) || matches!(t.low.as_str(), "in" | "and" | "also" | "both" | "as" | "for" | "make" | "create" | "a" | "one" | "version" | "versions" | "shape" | "shapes" | "with" | "from" | "this" | "these" | "the" | "my" | "text" | "script" | "words" | "lines")) {
        return true;
    }
    let noun = p.has("music|transitions|transition|title|titles|color|grading|grade|sound design|sound effects|captions|subtitles|narration|end card|fades|cuts|pacing|beat|look|footage|shots|sfx|sound|mood|slow motion|speed ramps|ending|intro");
    let edits = p.has("clip|clips|every cut|at the end|at the start|first|last|remove the|replace|delete") || p.toks.iter().any(|t| matches!(t.kind, Kind::Clock(_)));
    // "Documentary, 90 seconds, calm, for YouTube"
    // "Make a montage, 24 seconds": the verb was handed on and says nothing here.
    let bare = if p.inherited { p.skip("make|create|build|edit|cut|give|produce|want|need|me|i") } else { p.clone() };
    let wish = bare.toks.len() <= 4 && !bare.has("add|cut|split|trim|move|make|speed|zoom|to|at|here|now") && (p.length(25.0).is_some() || names::mood(p).is_some() || shape(p, 16, 9).is_some() || find_style(&p.raw()).1);
    wish && !edits || p.inherited && noun && !edits || noun && !edits && p.has("with|use|using|include|add|no|without|dont|do not|and|keep") || p.has("about|called|titled|named|for youtube|for instagram|for tiktok|on the beat|to the beat|to the music|to music|long|epic|fast|slow") && !edits && p.toks.len() < 9 && !p.has("make it|speed")
}

/// Reads what the film should be like.
pub(super) fn film(t: &mut Talk, whole: &[Phrase], given: &str, book: &Book) -> Result<Option<Did>> {
    let toks: Vec<Tok> = whole.iter().flat_map(|c| c.toks.iter().cloned().chain([Tok { w: ".".into(), low: ".".into(), raw: ".".into(), kind: Kind::Sep('.') }])).collect();
    let p = Phrase { toks, inherited: false };
    let raw_text = p.raw();
    // A name such as "Fresh every day" does not say what kind of film it is.
    let bare: String = raw_text.split('"').step_by(2).collect::<Vec<_>>().join(" ");
    let (style, known) = find_style(&bare.replace("from my", "").replace('\'', ""));
    let mut style = style.id.as_str();
    // "Video" alone matches nothing but the plain style, so other signs decide.
    if !known || p.has("video|film|movie|edit") && !p.has(&style.replace('_', " ")) && p.has("tiktok|reel|reels|shorts|instagram") {
        style = if p.has("tiktok|reel|reels|shorts|short|instagram") { "social" } else { style };
    }
    // Weddings, matches and the other kinds have a recipe of their own. One that somebody wrote may also stand in for a style.
    let recipe = kinds::meant(&p, book).or_else(|| book.get(style).filter(|r| r.is_own() || !given.is_empty())).cloned();
    if let Some(r) = &recipe {
        style = r.id.as_str();
    }
    let fps = t.fps();
    // "Two minutes", but not "three second clips".
    let seconds = p.toks.iter().enumerate().filter(|(i, k)| !p.toks.get(i + 1).is_some_and(|n| n.is("clip|shot|cut|transition|fade|intro|title")) && length(k.kind, fps).is_some()).find_map(|(_, k)| length(k.kind, fps));
    let footage: f64 = t.d.project.media.iter().filter(|m| m.kind != MediaKind::Audio).map(|m| if m.kind == MediaKind::Image { 4.0 } else { m.info.duration }).sum();
    let usual: f64 = match style {
        "documentary" => 120.0,
        "trailer" => 60.0,
        "vlog" | "interview" => 180.0,
        "music_video" => 90.0,
        "social" => 30.0,
        "product" => 45.0,
        _ => recipe.as_ref().map_or(60.0, |r| r.seconds[1]),
    };
    let mut media = vec![];
    if p.has("selected|these|chosen|the ones i picked") && !t.focus.media.is_empty() {
        media = t.focus.media.clone();
    } else if let Some(r) = p.find("from|using|out of|only|with")
        && p.toks[r.end..].iter().any(|k| k.is("clip|footage|shot|video|photo|picture|file"))
    {
        let end = p.toks[r.end..].iter().position(|k| k.is("clip|footage|shot|video|photo|picture|file")).map_or(p.toks.len(), |i| r.end + i + 1);
        let part = Phrase { toks: p.toks[r.end..end].to_vec(), inherited: false };
        if part.has("photo|photos|pictures|images") && !part.has("video|videos") {
            media = t.d.project.media.iter().filter(|m| m.kind == MediaKind::Image).map(|m| m.id).collect();
        } else {
            media = t.files(&part, false);
        }
    }
    // Photos stay for four seconds each, so their number decides.
    let pictures: Vec<Id> = if media.is_empty() { t.d.project.media.iter().filter(|m| m.kind != MediaKind::Audio).map(|m| m.id).collect() } else { media.clone() };
    let slides = !pictures.is_empty() && pictures.iter().all(|i| t.d.project.media(*i).is_some_and(|m| m.kind == MediaKind::Image));
    let usual = if slides { usual.min((pictures.len() as f64 * 4.0).max(6.0)) } else { usual };
    let asked = seconds;
    let seconds = seconds.unwrap_or(if p.has("short") { usual * 0.5 } else if p.has("long") { usual * 2.0 } else { usual }.min((footage * 0.8).max(6.0)).round());
    let mut quotes = p.quotes();
    let script = quotes.iter().position(|q| q.split_whitespace().count() > 9).map(|i| quotes.remove(i).to_string()).unwrap_or_default();
    let mut title = quotes.first().map(|q| q.to_string()).unwrap_or_default();
    for (words, lead) in [("called|titled|named|title it|call it|with the title|name it", true), (ABOUT, false)] {
        if title.is_empty()
            && let Some(r) = p.find(words)
        {
            let stop = |k: &Tok| matches!(k.kind, Kind::Sep(_) | Kind::Time(_)) || matches!(k.low.as_str(), "with" | "using" | "from" | "for" | "that" | "and" | "in" | "music" | "lasting" | "make" | "add" | "at");
            let words: Vec<Tok> = p.toks[r.end..].iter().take_while(|k| !stop(k)).cloned().collect();
            let words: &[Tok] = if lead || words.len() < 2 || !matches!(words[0].low.as_str(), "the" | "our" | "my" | "a" | "this") { &words } else { &words[1..] };
            if !words.is_empty() && words.len() < 9 {
                title = raw(words).split(' ').map(capital).collect::<Vec<_>>().join(" ");
            }
        }
    }
    // "How to bake bread" is a name for a film of cards as well as its subject.
    if let Some(r) = recipe.as_ref().filter(|r| title.is_empty() && r.way() == Way::Cards) {
        title = Some(kinds::subject(&p, &r.words.join("|"))).filter(|s| s.starts_with("How ") && s.split_whitespace().count() < 9).unwrap_or_default();
    }
    let without = |what: &str| what.split('|').any(|w| p.has(&format!("no {w}|without {w}|without any {w}|no {w} please|skip the {w}|leave out the {w}|not {w}|do not add {w}")));
    // A song in the project is used when it is asked for.
    let songs: Vec<Id> = t.d.project.media.iter().filter(|m| m.kind == MediaKind::Audio && role_of(m, "", "") == Role::Music).map(|m| m.id).collect();
    let named = t.not_moods(&p, t.files(&p, true), p.has("called|named|file|song|track") || !p.quotes().is_empty() || p.toks.iter().any(|k| [".mp3", ".wav", ".m4a", ".flac", ".ogg", ".aac"].iter().any(|e| k.raw.to_lowercase().ends_with(e))));
    let music = named.iter().copied().find(|m| songs.contains(m)).or_else(|| if p.has("my song|the song|my music|this song|my track|this music|own music|the music i|to the music") { songs.first().copied() } else { None });
    // The mood is read next to the word music first.
    let plain = |toks: &[Tok]| Phrase { toks: toks.iter().filter(|k| !k.is("documentary|trailer|vlog|corporate|product|slow|big|movie|professional|beautiful|wedding")).cloned().collect(), inherited: false };
    let mood = p.find("music|soundtrack|song|score|tune").and_then(|r| {
        let near = plain(&p.toks[r.start.saturating_sub(4)..(r.end + 1).min(p.toks.len())]);
        (0..near.toks.len()).rev().find_map(|i| names::mood(&Phrase { toks: near.toks[i..(i + 2).min(near.toks.len())].to_vec(), inherited: false }))
    });
    let mood = mood.or_else(|| names::mood(&plain(&p.toks).skip("cinematic")));
    let brief = Brief {
        style: style.into(),
        seconds,
        title,
        mood,
        media,
        music,
        add_music: !without("music|soundtrack|song"),
        sound_design: !without("sound effects|sound design|sounds|sfx|sound"),
        grade: !without("color grading|grading|grade|color|colors|color grade|look|filter|filters"),
        titles: !without("titles|title|text|cards|title card"),
        transitions: !without("transitions|transition|effects") && !p.has("only cuts|just cuts|hard cuts only|only hard cuts"),
        captions: p.has("captions|subtitles|caption") && !without("captions|subtitles"),
        script,
        facts: vec![],
        seed: seed_for(&t.d.project, 7),
        sketch: t.sketch,
    };
    let mut project = t.d.project.clone();
    // The new sequence takes its shape from the open one, so the wish is written there. Only the copy changes.
    let wish = shape(&p, project.active().settings.width, project.active().settings.height).or_else(|| if style == "social" { Some((9.0, 16.0)) } else { None });
    let active = project.active().id;
    if let Some((x, y)) = wish
        && let Some(s) = project.sequences.iter_mut().find(|s| s.id == active)
    {
        let s = std::sync::Arc::make_mut(s);
        (s.settings.width, s.settings.height) = sized(x, y, s.settings.width.min(s.settings.height));
    }
    // "In 16:9 and 9:16"
    let short = project.active().settings.width.min(project.active().settings.height);
    let mut shapes: Vec<[u32; 2]> = vec![];
    for k in &p.toks {
        if let Kind::Ratio(x, y) = k.kind {
            let (w, h) = sized(x, y, short);
            if !shapes.contains(&[w, h]) {
                shapes.push([w, h]);
            }
        }
    }
    let one_shape = shapes.len() > 1 && !recipe.as_ref().is_some_and(|r| r.way() == Way::Cards);
    let plan = match &recipe {
        Some(r) => {
            let words = if given.is_empty() { kinds::words_for(&p, "", book) } else { given.to_string() };
            // Cards and templates find their own length when nobody asked for one.
            kinds::make(&project, r, &if r.way() == Way::Cut && !(asked.is_none() && (kinds::heard_alone(r) || !given.is_empty() || r.needs.iter().any(|n| n == "words"))) { brief } else { Brief { seconds: asked.unwrap_or(0.0), ..brief } }, &words, if shapes.len() > 1 { &shapes } else { &[] }, t.tools)?
        }
        None => planners::rough_cut(&project, &brief, t.tools)?,
    };
    let title = plan.title.clone();
    let summary = plan.summary.clone();
    t.plan(plan)?;
    t.d.plan.title = title;
    t.d.plan.summary = summary;
    if one_shape {
        t.d.warn("This kind of film is made in one shape at a time. Ask for the other shape when this one is as you want it.");
    }
    // What follows is about the new film.
    t.focus.sequence = t.d.project.active().id;
    t.focus.clips.clear();
    t.focus.range = None;
    t.focus.playhead = 0;
    Ok(Some(Did::Edit))
}

/// Shape in words: "vertical", "for TikTok", "4:5".
fn shape(p: &Phrase, w: u32, h: u32) -> Option<(f64, f64)> {
    if let Some(r) = p.first(|k| if let Kind::Ratio(a, b) = k { Some((a, b)) } else { None }) {
        return Some(r);
    }
    if p.has("square|for facebook feed") {
        return Some((1.0, 1.0));
    }
    if p.has("vertical|vertically|portrait|tiktok|reel|reels|shorts|story format|upright|instagram story|snapchat|for phones|for mobile|phone screen") || p.word("stories") {
        return Some((9.0, 16.0));
    }
    if p.has("instagram post|instagram feed|for instagram|for the feed") {
        return Some((4.0, 5.0));
    }
    if p.has("landscape|horizontal|widescreen|for youtube|for tv|for television|youtube format") && h > w || p.has("landscape|horizontal|widescreen") {
        return Some((16.0, 9.0));
    }
    if p.has("cinemascope|ultra wide|ultrawide|anamorphic|scope format") {
        return Some((21.0, 9.0));
    }
    None
}

/// A frame of a shape whose short side stays the same, with even numbers.
fn sized(x: f64, y: f64, short: u32) -> (u32, u32) {
    let even = |v: f64| ((v / 2.0).round() as u32 * 2).clamp(16, 16384);
    let s = short as f64;
    if x >= y { (even(s * x / y), even(s)) } else { (even(s), even(s * y / x)) }
}

pub(super) fn aspect(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let s = t.seq()?;
    let set = &s.settings;
    let size = p.first(|k| if let Kind::Size(a, b) = k { Some((a, b)) } else { None });
    let bars = p.has("letterbox|black bars|bars");
    let asked = p.has("make|convert|change|turn|set|reframe|resize|switch|format|fit|crop|adapt|version|for tiktok|for reels|for shorts|for youtube shorts|for instagram|aspect|ratio|resolution|create|go|need|want|export|vertical|square") && !p.has("blur|text|title|caption|captions|flip|photo|split screen|cut to|circle|clip|shape|add|scroll");
    let wish = shape(p, set.width, set.height).filter(|_| asked && !bars && (p.has("vertical|vertically|portrait|landscape|horizontal|widescreen|square|format|version|reframe|resize|aspect|ratio|convert|cinemascope|crop|adapt|upright") || p.has("for|into|to|it") || p.first(|k| if let Kind::Ratio(..) = k { Some(()) } else { None }).is_some()));
    if wish.is_none() && (size.is_none() || !asked) {
        if p.has("reframe|aspect ratio|change the format|change the aspect") {
            return Ok(ask("Which shape should the video have?", &["Make it vertical for TikTok", "Make it square", "Make it 4:5 for Instagram", "Make it 16:9"]));
        }
        return Ok(None);
    }
    let (w, h) = match (wish, size) {
        (Some((x, y)), None) => sized(x, y, set.width.min(set.height)),
        // "4K" keeps the shape.
        (w, Some((a, b))) => {
            let (x, y) = w.unwrap_or((set.width as f64, set.height as f64));
            if w.is_none() && p.toks.iter().any(|k| matches!(k.kind, Kind::Size(..)) && k.low.contains('x')) { (a.max(16), b.max(16)) } else { sized(x, y, a.min(b)) }
        }
        _ => return Ok(None),
    };
    // "9:16, 1:1 and 16:9": a copy of the main film for each.
    let mut sizes = vec![[w, h]];
    for k in &p.toks {
        if let Kind::Ratio(a, b) = k.kind {
            let (a, b) = sized(a, b, set.width.min(set.height).min(w.min(h)));
            if !sizes.contains(&[a, b]) {
                sizes.push([a, b]);
            }
        }
    }
    let from = crate::reframe::source(&t.d.project, s.id);
    let film = t.d.sequence(from)?;
    if sizes.len() == 1 && from != s.id && [film.settings.width, film.settings.height] == [w, h] {
        t.d.step(format!("Open the main film \"{}\"", film.name), format!("It is {w} by {h} already."), 1.0).required = true;
        t.d.run(Command::SetActiveSequence { id: from })?;
        t.focus.sequence = from;
        t.focus.clips.clear();
        return Ok(Some(Did::Edit));
    }
    if sizes.len() == 1 && (w, h) == (set.width, set.height) {
        return Ok(say(format!("The video is {w} by {h} already.")));
    }
    let same = (w as f64 / h as f64 - set.width as f64 / set.height as f64).abs() < 0.01;
    if (!same || sizes.len() > 1) && s.clips().next().is_some() {
        let plan = crate::reframe::plan_shapes(&t.d.project, s.id, &sizes, t.tools, &|_, _| true)?;
        if !plan.steps.is_empty() {
            let title = plan.title.clone();
            t.plan(plan)?;
            if t.d.plan.title.is_empty() {
                t.d.plan.title = title;
            }
            t.focus.sequence = t.d.project.active().id;
            t.focus.clips.clear();
            return Ok(Some(Did::Edit));
        }
    }
    refit(t, w, h, same)?;
    t.done(&[])
}

/// Changes the frame in place. Pictures fill it around their most important part, text is scaled.
fn refit(t: &mut Talk, w: u32, h: u32, same: bool) -> Result<()> {
    let s = t.seq()?;
    let (w0, h0) = (s.settings.width as f64, s.settings.height as f64);
    let settings = SequenceSettings { width: w, height: h, ..s.settings.clone() };
    let title = if same { format!("Change the size to {w} by {h}") } else { format!("Change the frame to {w} by {h}") };
    t.d.step(title, if same { "The shape stays the same." } else { "Pictures fill the new frame around the most important part." }, 0.92).required = true;
    t.d.run(Command::SetSequenceSettings { id: s.id, settings: settings.clone() })?;
    let k = titles::unit(&settings) / titles::unit(&s.settings);
    let (kx, ky) = (w as f64 / w0, h as f64 / h0);
    let set = |t: &mut Talk, c: Id, path: String, v: Value| t.d.run(Command::SetParam { clip: c, path, value: v }).map(|_| ());
    let mut moving = 0;
    for (_, c) in s.clips().filter(|(t, _)| t.kind == TrackKind::Video && !t.locked) {
        let scaled = |v: &Value, kx: f64, ky: f64| {
            let p = v.point();
            Value::from([(p[0] * kx).round(), (p[1] * ky).round()])
        };
        if let Some(pos) = c.transform.get("position") {
            if pos.keys.is_empty() {
                set(t, c.id, "transform.position".into(), scaled(&pos.value, kx, ky))?;
            } else {
                for q in &pos.keys {
                    t.d.run(Command::SetKey { clip: c.id, path: "transform.position".into(), frame: q.t, value: scaled(&q.v, kx, ky), ease: Some(q.ease) })?;
                }
            }
        }
        if let Content::Generator { kind } = &c.content {
            let Some(def) = registry::generator(kind) else { continue };
            for d in &def.params {
                let Some(v) = c.params.get(d.key).filter(|v| v.keys.is_empty()) else { continue };
                match (d.key, &v.value) {
                    ("wrap", Value::Num(n)) if *n > 0.0 => set(t, c.id, "content.wrap".into(), (n * kx).round().into())?,
                    ("size" | "stroke" | "shadow_blur" | "box_padding" | "box_radius", Value::Num(n)) => set(t, c.id, format!("content.{}", d.key), (n * k).round().max(if d.key == "size" { 4.0 } else { 0.0 }).into())?,
                    ("size", Value::Vec(_)) => set(t, c.id, "content.size".into(), scaled(&v.value, kx, ky))?,
                    _ => {}
                }
            }
            continue;
        }
        if same {
            continue;
        }
        let Content::Media { media } = &c.content else { continue };
        let Some(m) = t.d.project.media(*media).cloned() else { continue };
        let small = c.transform.get("scale").is_some_and(|v| v.at(0.0, 25.0).point()[0] < 80.0);
        if small {
            continue;
        }
        set(t, c.id, "transform.fit".into(), "fill".into())?;
        if c.transform.get("position").is_some_and(|p| p.animated()) {
            moving += 1;
            continue;
        }
        let zoom = c.transform.get("scale").map_or(1.0, |v| v.value.point()[0] / 100.0).max(1.0);
        let at = centre_on(layer(&m, &settings, true), zoom, &settings, focus(shot_at(&m, c.src_in + 0.1)));
        set(t, c.id, "transform.position".into(), Value::from(at))?;
    }
    if !same {
        t.d.warn("The picture is placed once per clip. When a person walks through the frame, add position keyframes.");
    }
    if moving > 0 {
        t.d.warn(format!("{} with movement kept their keyframes. Look at them once.", plural(moving, "clip", "clips")));
    }
    Ok(())
}

pub(super) fn frame_rate(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let given = p.first(|k| if let Kind::Fps(n) = k { Some(n) } else { None }).or_else(|| if p.has("frame rate|framerate") { p.number() } else { None });
    let Some(fps) = given else {
        if p.has("frame rate|framerate") && p.has("change|set|make") {
            return Ok(ask("Which frame rate?", &["Change the frame rate to 24 fps", "Change the frame rate to 25 fps", "Change the frame rate to 30 fps", "Change the frame rate to 60 fps"]));
        }
        return Ok(None);
    };
    if p.has("export|render|echo|stutter|posterize|step") {
        return Ok(None);
    }
    let s = t.seq()?;
    let Some((_, rate)) = vv_core::edit::COMMON_RATES.iter().min_by(|a, b| (a.1.fps() - fps).abs().total_cmp(&(b.1.fps() - fps).abs())).filter(|r| (r.1.fps() - fps).abs() < 0.6) else {
        return Ok(ask(format!("{fps} frames a second is not a usual rate."), &["Change the frame rate to 24 fps", "Change the frame rate to 30 fps", "Change the frame rate to 60 fps"]));
    };
    if *rate == s.settings.rate {
        return Ok(say(format!("The film runs at {} frames a second already.", rate_name(*rate))));
    }
    t.d.step(format!("Change the frame rate to {}", rate_name(*rate)), "Cuts stay at the same moments, to the nearest frame.", 0.95).required = true;
    t.d.run(Command::SetSequenceSettings { id: s.id, settings: SequenceSettings { rate: *rate, ..s.settings.clone() } })?;
    t.done(&[])
}

pub(super) fn rate_name(r: Rate) -> String {
    let f = r.fps();
    if (f - f.round()).abs() < 1e-6 { format!("{f:.0}") } else { format!("{f:.3}").trim_end_matches('0').to_string() }
}

pub(super) fn speech(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let silences = p.has("silence|silences|pause|pauses|dead air|dead space|quiet parts|gaps in speech|empty parts|silent parts|awkward pauses|breaks in speech");
    let fillers = p.has("filler|fillers|um|uh|uhm|umm|hmm|filler word|filler words|stutter|stutters|stammering|hesitation|hesitations|likes and ums");
    let retakes = p.has("retake|retakes|repeated takes|bad takes|bad take|repeated sentences|repetitions|repeats|double takes|failed takes|false starts|duplicate takes|repeated lines|mistakes i made");
    let tidy = p.has("clean up the speech|clean the speech|clean up speech|clean the interview|clean up the interview|clean up the talking|clean up the dialogue|tighten|tighten up|clean up my speech|clean up the podcast|clean up the recording|clean up this recording|clean up what i say|clean up the talk|remove the boring parts|cut the boring parts|boring parts|boring bits|trim the fat|cut the fat|fluff|rambling|waffle|snappy|snappier|less slow|pick up the pace|faster paced|tighter pacing|jump cut|jump cuts|jumpcut") && !p.has("hide|smooth|cover|colors|color|audio|sound|font");
    let act = p.has("remove|cut|cut out|delete|clean|clean up|get rid of|tighten|trim|shorten|strip|take out|no more|without|edit out|reduce|find|skip|drop|kill|eliminate|make|add|do");
    if !((silences || fillers || retakes) && act || tidy) || p.has("add silence|add a pause|mute|pause here") {
        return Ok(None);
    }
    let any = silences || fillers || retakes;
    let mut o = CleanSpeech { silences: silences || !any, fillers: fillers || !any && !p.has("jump cut|jump cuts"), retakes: retakes || !any && p.has("interview|podcast|recording"), ..Default::default() };
    let s = t.seq()?;
    if silences && let Some(n) = p.length(s.settings.rate.fps()).filter(|n| (0.05..60.0).contains(n)) {
        // "Shorten pauses to half a second" keeps that much, "longer than" sets the limit.
        if p.has("to") && !p.has("longer than|over|more than|above") { (o.rules.padding, o.rules.min_silence) = (n / 2.0, n + 0.05) } else { o.rules.min_silence = n }
    } else if p.has("tight|very tight|aggressive|aggressively|every single|all pauses|even short") {
        (o.rules.min_silence, o.rules.padding) = (0.25, 0.06);
    } else if p.has("long pauses|long silences|long|longer|gently|only long|loosely") {
        o.rules.min_silence = 1.0;
    }
    let plan = planners::clean_speech(&t.d.project, s.id, &o, t.tools)?;
    t.plan(plan)
}

/// Runs of spoken words that match some text.
pub(super) fn said(all: &[query::SpokenWord], text: &str) -> Vec<std::ops::Range<usize>> {
    let want = words_of(text);
    if want.is_empty() {
        return vec![];
    }
    // One transcript word can hold several, such as "two-minute".
    let have: Vec<(usize, String)> = all.iter().enumerate().flat_map(|(i, w)| words_of(&w.text).into_iter().map(move |x| (i, x))).collect();
    let mut out = vec![];
    let mut i = 0;
    while i + want.len() <= have.len() {
        if want.iter().enumerate().all(|(k, w)| have[i + k].1 == *w) {
            out.push(have[i].0..have[i + want.len() - 1].0 + 1);
            i += want.len();
        } else {
            i += 1;
        }
    }
    out
}

/// "Cut the part where I say ...", "delete the word actually", "move the sentence ... to the start".
pub(super) fn words(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let hint = p.has("say|says|said|saying|word|words|sentence|sentences|phrase|mention|mentions|talk about|talks about|talking about|where he|where she|where i|where they|where we|speak about|speaks about|every time") && !p.has("add|title|text|caption|captions|voiceover|write|filler|word by word|per line");
    let remove = p.has("cut|remove|delete|take out|cut out|get rid of|erase|drop|bleep");
    let shift = p.has("move|put|bring");
    let keep = p.has("keep only|only keep|keep just");
    // "Cut out "we talk about the sea"" and "the part about the coast".
    let quoted = (remove && !p.has("with") || shift && p.has("to|before|after") && !p.has("put|screen")) && !p.has("add|title|text|caption|captions|write|saying") && t.seq().is_ok_and(|s| p.quotes().iter().any(|q| !said(&query::spoken_words(&t.d.project, &s), q).is_empty()));
    let hint = hint || quoted || p.has("part about|parts about|bit about|bits about|section about|sentence about|story about") && !p.has("title|caption|captions|voiceover|write|make a|add");
    if !(hint && (remove || shift || keep)) {
        return Ok(None);
    }
    let s = t.seq()?;
    let all = query::spoken_words(&t.d.project, &s);
    if all.is_empty() {
        return Ok(say("There are no words on this timeline yet. Transcribe the clips first, then ask again."));
    }
    let topic = p.has("about|mention|mentions|where i talk|talks about|talk about");
    let mut texts: Vec<String> = p.quotes().iter().map(|q| q.to_string()).collect();
    if texts.is_empty()
        && let Some(r) = p.find("about|mention|mentions|say|says|said|saying|word|words|sentence|phrase")
    {
        // The last of these words stands right before the text.
        let mut at = r.end;
        while let Some(n) = p.find_from("about|mention|mentions|say|says|said|saying|word|words|sentence|phrase|where|when|that|the", at).filter(|n| n.start == at) {
            at = n.end;
        }
        let end = p.toks[at..].iter().position(|k| shift && matches!(k.low.as_str(), "to" | "before" | "after")).map_or(p.toks.len(), |i| at + i);
        texts.push(raw(&p.toks[at..end]));
    }
    texts.retain(|x| !x.trim().is_empty());
    let Some(text) = texts.first().cloned() else { return Ok(ask("Which words? Put them in quotation marks.", &["Remove silences", "Remove filler words"])) };
    let mut found = if topic { vec![] } else { said(&all, &text) };
    if found.is_empty() {
        // Whole sentences that hold most of the words.
        let want: Vec<String> = words_of(&text).iter().filter(|w| !is_stop(w)).map(|w| stem(w)).collect();
        let lines = planners::text::sentences(&all.iter().map(|w| (w.start_seconds, w.end_seconds, w.text.as_str(), w.speaker.as_str())).collect::<Vec<_>>(), 0.7);
        let hits = |r: &std::ops::Range<usize>| {
            let have: Vec<String> = all[r.clone()].iter().flat_map(|w| words_of(&w.text)).map(|w| stem(&w)).collect();
            want.iter().filter(|w| have.contains(w)).count()
        };
        let least = want.len().div_ceil(2).max(1);
        found = lines.into_iter().filter(|r| !want.is_empty() && hits(r) >= least).collect();
    } else if p.has("sentence|sentences|part|parts|where|bit") && words_of(&text).len() < 4 {
        let lines = planners::text::sentences(&all.iter().map(|w| (w.start_seconds, w.end_seconds, w.text.as_str(), w.speaker.as_str())).collect::<Vec<_>>(), 0.7);
        found = lines.into_iter().filter(|r| found.iter().any(|f| f.start < r.end && f.end > r.start)).collect();
    }
    if found.is_empty() {
        return Ok(say(format!("Nobody says '{}' on this timeline.", shorten(&text, 50))));
    }
    if p.has("first") {
        found.truncate(1);
    } else if p.has("last") {
        found.drain(..found.len() - 1);
    }
    if shift && !remove {
        let r = found[0].clone();
        let to = if p.has("to the end|at the end") {
            all.len()
        } else if p.has("to the start|to the beginning|at the start|at the beginning|to the front") {
            0
        } else if let Some(other) = texts.get(1).map(|x| said(&all, x)).and_then(|v| v.into_iter().next()) {
            if p.has("after|behind") { other.end } else { other.start }
        } else {
            return Ok(ask("Where should these words go?", &[&format!("Move the sentence \"{}\" to the start", shorten(&text, 60)), &format!("Move the sentence \"{}\" to the end", shorten(&text, 60))]));
        };
        let plan = planners::move_words(&t.d.project, s.id, r, to)?;
        return t.plan(plan);
    }
    let mut ids: Vec<usize> = found.iter().cloned().flatten().collect();
    if keep {
        ids = (0..all.len()).filter(|i| !ids.contains(i)).collect();
        if ids.is_empty() {
            return Ok(say("Everything that is said is about this already."));
        }
    }
    let plan = planners::delete_words(&t.d.project, s.id, &ids)?;
    t.plan(plan)
}

/// Requests that a planner answers on its own.
pub(super) fn planner(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let id = t.seq()?.id;
    if p.has("hide jump cuts|hide the jump cuts|smooth jump cuts|smooth the jump cuts|smooth out the jump cuts|cover jump cuts with zooms|disguise the jump cuts|fix the jump cuts|fix jump cuts") {
        let plan = planners::hide_jump_cuts(&t.d.project, id)?;
        return t.plan(plan);
    }
    if p.has("to the beat|on the beat|on beat|to the music|to the rhythm|beat sync|with the beat|with the music|beats|to the song|on every beat|with the rhythm|match the beat") && p.has("cut|cuts|sync|match|edit|align|snap|cutting|time|line up|lined up|move|beat sync|clips") && !p.has("add|zoom|flash|marker|markers|turn|volume|louder|remove|delete") {
        let plan = planners::cut_to_beat(&t.d.project, id, t.tools)?;
        return t.plan(plan);
    }
    let music = p.has("music|song|background music|background|soundtrack");
    let voice = p.has("voice|voices|speech|speaker|dialogue|narration|voiceover|talking|people|anyone|her|him|them|me|words|what");
    let drowned = p.has("hear|understand|drown|drowns|drowned|drowning|overpower|overpowers|louder than|over") && voice && (music || p.has("not hear|not understand|hard to hear") && !crate::planners::listen::music_clips(&t.d.project, &*t.seq()?).is_empty()) && !p.has("add|put|fade|remove|delete");
    if p.has("duck|ducking|auto duck") || drowned || music && p.has("lower|quieter|down|reduce|softer|soft|dip|fade down|less|turn off|mute|stop|silence|off|no music") && p.has("speech|talk|talks|talking|speak|speaks|speaking|voice|voices|voiceover|dialogue|narration|someone|people") && p.has("when|while|under|during|whenever|behind|below|for") {
        let db = p.first(|k| if let Kind::Decibel(n) = k { Some(n.abs()) } else { None }).unwrap_or(if p.has("turn off|mute|stop|silence|off|no music") { 40.0 } else if p.has("a lot|much|really|very") { 18.0 } else if p.has("slightly|a bit|a little") { 7.0 } else { 12.0 });
        let plan = planners::duck_music(&t.d.project, id, db, t.tools)?;
        return t.plan(plan);
    }
    if p.has("sound design|sound designs|foley|sound effects|soundscape|ambience|ambient sound|ambient sounds|atmosphere sounds") && p.has("add|do|create|make|give|professional|design|with|put|generate|improve") && !p.has("remove|delete|louder|quieter|at|here|volume|rain|wind|city|forest|ocean|crowd|cafe") {
        let plan = planners::sound_design(&t.d.project, id, t.tools)?;
        return t.plan(plan);
    }
    if p.has("broll|cutaway|cutaways|supporting footage|illustrate|overlay footage|matching footage|cover footage|relevant footage|cover the jump cuts|cover jump cuts") && !p.has("remove|delete|mute") {
        let plan = planners::b_roll(&t.d.project, id, t.tools)?;
        return t.plan(plan);
    }
    if p.has("switch speakers|switch speaker|switch between speakers|switch between the speakers|switch to whoever|whoever is talking|whoever is speaking|who is talking|who is speaking|active speaker|the person talking|switch cameras|switch angles|switch camera|switch between cameras|switch the cameras|switch the angles|switch between the cameras|multicam|cut between the cameras|cut between cameras|cut between speakers|cut between the speakers|camera switching|auto switch") {
        let s = t.seq()?;
        let is = |t: &Talk, i: Id| t.clip(i).is_some_and(|c| matches!(c.content, Content::Multicam { .. }));
        let clip = t.focus.clips.iter().copied().find(|c| is(t, *c)).or_else(|| t.here().filter(|c| is(t, *c))).or_else(|| s.clips().find(|(_, c)| matches!(c.content, Content::Multicam { .. })).map(|c| c.1.id));
        let Some(clip) = clip else { return Ok(say("There is no multicam clip on this timeline. Select the cameras in the browser and sync them into one first.")) };
        let plan = planners::switch_speakers(&t.d.project, clip, t.tools)?;
        return t.plan(plan);
    }
    if p.has("check|proofread|review|anything wrong|find problems|find mistakes|find errors|any problems|any issues|any mistakes|what is wrong|whats wrong|quality control|ready to export|ready to publish|problems|issues|flash frames|black frames") && !p.has("add|remove|marker|preview|cut|make") {
        let v = planners::check_film(&t.d.project, id, t.tools)?;
        if v.is_empty() {
            return Ok(say("No problems found. The film is ready to export."));
        }
        let serious = v.iter().filter(|i| i.serious).count();
        let mut text = format!("Found {}{}.", plural(v.len(), "problem", "problems"), if serious == 0 { ", none of them serious".into() } else { format!(", {serious} of them easy to notice") });
        let mut order: Vec<_> = v.iter().collect();
        order.sort_by_key(|i| (!i.serious, i.frame));
        for i in order.iter().take(8) {
            text.push_str(&format!("\n{}: {}", place(t.rate(), i.frame), i.message));
        }
        if v.len() > 8 {
            text.push_str(&format!("\nAnd {} more in the Check panel.", v.len() - 8));
        }
        return Ok(say(text));
    }
    if p.has("storyboard|shot list|shotlist") && p.has("make|create|write|build|for|from|storyboard|plan|turn|draw|generate") {
        let text = p.quotes().first().map(|q| q.to_string()).or_else(|| p.find("about|script|storyboard for|storyboard from|shot list for|storyboard of|this|from|for").map(|r| raw(&p.toks[r.end..]))).unwrap_or_default();
        if words_of(&text).len() < 2 {
            return Ok(ask("What is the storyboard about? Write the idea or paste the script.", &["Storyboard \"A morning at the harbour. Boats leave. Gulls circle over the market.\""]));
        }
        let board = planners::storyboard(&t.d.project, &text, p.length(t.fps()).unwrap_or(0.0));
        let plan = planners::storyboard_plan(&t.d.project, &t.focus, &board)?;
        t.plan(plan)?;
        t.focus.sequence = t.d.project.active().id;
        t.focus.clips.clear();
        return Ok(Some(Did::Edit));
    }
    Ok(None)
}

pub(super) fn highlights(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let best = p.has("highlight|highlights|best moments|best parts|best bits|best part|best scenes|best clips|best moment|key moments|viral|most interesting|most exciting|funniest|good parts|interesting parts|exciting parts|teaser clips|soundbites|sound bites");
    let count = p.toks.iter().enumerate().find_map(|(i, k)| match k.kind {
        Kind::Num(n) if (1.0..=50.0).contains(&n) && !p.toks.get(i + 1).is_some_and(|t| t.is("second|word|time")) => Some(n as usize),
        _ => None,
    });
    let shorts = p.has("shorts|reels|tiktoks|vertical clips|vertical videos|short clips|clips for tiktok|clips for reels|clips for social|social clips|clips for shorts|short videos") && p.has("make|create|find|cut|turn|get|extract|generate|pull|give|split") && !p.has("add|remove|delete|captions");
    let tones = !p.has("best|reel|moments|find") && p.length(t.fps()).is_none() && p.has("down|up|lift|pull|push|less|more|increase|darker|brighter|protect|blown|clipped|tame|set") || p.has("highlight the word|highlight the words|highlight the text");
    if tones && !shorts {
        return Ok(None);
    }
    if !(best || shorts) || p.has("color|shadows|whites|exposure|recover|bring down|raise|lower|reduce|reel with|darken|brighten") {
        return Ok(None);
    }
    let fps = t.fps();
    let lens: Vec<f64> = p.toks.iter().filter_map(|k| length(k.kind, fps)).collect();
    let range = match lens[..] {
        [a, b, ..] => [a.min(b), a.max(b)],
        [a] if p.has("under|up to|at most|max|maximum|less than|no longer than|shorter than") => [(a * 0.4).max(2.0), a],
        [a] => [a * 0.75, a * 1.15],
        _ if p.has("tiktok|tiktoks|reels|shorts|viral|social|podcast|interview") => [15.0, 60.0],
        _ => [5.0, 25.0],
    };
    // Something named or chosen, what is on the timeline, or the longest recording.
    let of_clip = |t: &Talk, c: Id| t.clip(c).and_then(|c| if let Content::Media { media } = c.content { Some(media) } else { None });
    let named = t.files(p, false).first().copied();
    let s = t.seq()?;
    let source = named
        .or_else(|| t.focus.media.first().copied())
        .or_else(|| t.focus.clips.first().and_then(|c| of_clip(t, *c)))
        .or_else(|| if s.duration() > 0 { Some(s.id) } else { None })
        .or_else(|| t.d.project.media.iter().filter(|m| m.kind != MediaKind::Image).max_by(|a, b| (has_words(a), a.info.duration).partial_cmp(&(has_words(b), b.info.duration)).unwrap_or(std::cmp::Ordering::Equal)).map(|m| m.id));
    let Some(source) = source else { return Ok(say("There is no footage to look through yet. Import a video first.")) };
    let count = count.unwrap_or(if p.has("the best part|best part|best moment|the highlight|a highlight") { 1 } else if shorts { 3 } else { 5 });
    let upright = p.has("shorts|reels|tiktok|tiktoks|vertical|portrait|instagram|snapchat|9:16") && s.settings.width >= s.settings.height;
    if !upright {
        let plan = planners::highlights(&t.d.project, source, count, range, t.tools)?;
        return t.plan(plan);
    }
    // The same edit on an upright copy of the settings, then each picture is placed around its subject.
    let mut tall = t.d.project.clone();
    if let Some(x) = tall.sequences.iter_mut().find(|x| x.id == tall.active_sequence) {
        let short = s.settings.width.min(s.settings.height);
        let x = std::sync::Arc::make_mut(x);
        (x.settings.width, x.settings.height) = (short, (short as u64 * 16 / 9) as u32 / 2 * 2);
    }
    let mut plan = planners::highlights(&tall, source, count, range, t.tools)?;
    let old: Vec<Id> = t.d.project.sequences.iter().map(|x| x.id).collect();
    let mut after = Draft::new(&t.d.project, "");
    for step in &mut plan.steps {
        after.step("", "", 1.0);
        for c in &step.commands {
            after.run(c.clone())?;
        }
        let new: Vec<_> = after.project.sequences.iter().filter(|x| !old.contains(&x.id)).cloned().collect();
        for x in new {
            for c in x.visible_tracks().flat_map(|k| k.clips.iter()).filter(|c| !c.transform.contains_key("fit")) {
                let mut set = vec![Command::SetParam { clip: c.id, path: "transform.fit".into(), value: "fill".into() }];
                if let Content::Media { media } = &c.content
                    && let Some(m) = after.project.media(*media)
                {
                    let at = centre_on(layer(m, &x.settings, true), 1.0, &x.settings, focus(shot_at(m, c.src_in + 0.1)));
                    set.push(Command::SetParam { clip: c.id, path: "transform.position".into(), value: Value::from(at) });
                }
                for c in set {
                    after.run(c.clone())?;
                    step.commands.push(c);
                }
            }
        }
    }
    plan.summary.push_str(" The clips are upright, with the picture placed around the subject.");
    t.plan(plan)
}

pub(super) fn matching(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let color = p.has("color|colors|look|looks|grade|grading|tone|exposure|lighting|brightness|white balance|style");
    // "Match the holiday clip to the interview"
    let pair = p.has("match") && p.has("to|with") && !p.has("speed|length|loudness|level|size") && { let f = t.clips(p, Want::Picture); f.named && f.ids.len() >= 2 };
    let color = color || pair;
    let same = p.has("match|matches|matching|same as|consistent|like the|the same|uniform|as the|copy the look|copy the color|copy the grade|copy the colors|from the");
    if !(color && same) || !p.has("clip|clips|shot|shots|all|scene|scenes|everything|this|it|footage|second|first|last") || p.has("beat|music|like a|like an|title|titles|font|sound|audio|volume|transition") {
        return Ok(None);
    }
    // "Look like the matrix" names no clip.
    if let Some(r) = p.find("like the|as the").filter(|_| !p.has("match|same|consistent|copy")) {
        let right = Phrase { toks: p.toks[r.end - 1..].to_vec(), inherited: false };
        if !t.clips(&right, Want::Picture).named && !right.has("clip|shot|scene|others|other|rest|first|last|one") {
            return Ok(None);
        }
    }
    let main = t.main_ids();
    if main.len() < 2 {
        return Ok(say("Matching colour needs at least two clips on the timeline."));
    }
    // "Match the first clip to the third" and "make the second clip look like the first".
    let cut = p.find("to|like|as|with|from|of").filter(|r| r.start > 0 && p.toks.len() > r.end);
    let both = |a: std::ops::Range<usize>| Phrase { toks: p.toks[a].to_vec(), inherited: false };
    let (mut change, mut reference) = (vec![], None);
    if let Some(r) = cut {
        let (left, right) = (t.clips(&both(0..r.start), Want::Picture), t.clips(&both(r.end..p.toks.len()), Want::Picture));
        if let Some(m) = right.missing.or(left.missing) {
            return Ok(Some(Did::Say(m)));
        }
        if right.named && !right.ids.is_empty() {
            reference = right.ids.first().copied();
        }
        change = left.ids;
    }
    let f = t.clips(p, Want::Picture);
    let reference = reference.or_else(|| if f.ids.len() == 1 && f.named { f.ids.first().copied() } else { t.focus.clips.iter().copied().find(|c| main.contains(c)) }).or_else(|| t.here().filter(|h| main.contains(h))).unwrap_or(main[0]);
    change.retain(|c| *c != reference);
    if change.is_empty() {
        change = main.iter().copied().filter(|c| *c != reference).collect();
    }
    let reference = t.picture_of(&[reference]).first().copied().unwrap_or(reference);
    let change = t.picture_of(&change);
    let plan = planners::match_color(&t.d.project, reference, &change)?;
    t.plan(plan)
}

const CAPTION: &str = "caption|captions|subtitle|subtitles|transcript text";

fn caption_look(p: &Phrase) -> Option<&'static str> {
    [
        ("karaoke|sing along", "karaoke"),
        ("pop|popping|bouncy|playful|animated|fun|colorful|mrbeast|viral|hormozi", "pop"),
        ("box|boxed|with a background|with background|black background|dark background|netflix background", "box"),
        ("bold|tiktok|reels|shorts|big|word by word|one word|heavy|social|instagram|impact|loud|thick", "bold"),
        ("plain|simple|minimal|clean|classic|normal|regular|netflix|subtle|small|elegant|cinematic|standard|professional", "plain"),
    ]
    .iter()
    .find(|s| p.has(s.0))
    .map(|s| s.1)
}

pub(super) fn captions(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if p.has("transcribe|transcript|transcription|speech to text") && !p.has(CAPTION) {
        return Ok(say("Select the clips and choose Transcribe. The speech is turned into text on this computer. After that you can ask for captions or cut by words."));
    }
    // "Add captions and make them yellow"
    let just = t.d.plan.steps.last().is_some_and(|s| s.commands.iter().any(|c| matches!(c, Command::SetCaptions { .. } | Command::UpdateTrack { patch: TrackPatch { style: Some(_), .. }, .. })));
    let same = just && p.has("them|they|these|those") && !p.has(CAPTION) && (names::color(p).is_some() || caption_look(p).is_some() || p.has("bigger|smaller|larger|top|bottom|middle|center|higher|lower|upper case|uppercase|capitals|font") || registry::FONTS.iter().any(|f| p.has(&f.to_lowercase())));
    if !p.has(CAPTION) && !same {
        return Ok(None);
    }
    if p.has("highlight the word|highlight the words") && p.find("highlight the word|highlight the words").is_some_and(|r| p.toks.get(r.end).is_some_and(|k| !k.is("in|as|that|while|when|being"))) {
        return Ok(ask("Captions share one style, so a single word cannot get its own colour. The word that is being said can.", &["Add karaoke captions", "Add bold captions in yellow"]));
    }
    let s = t.seq()?;
    let have: Vec<_> = s.tracks_of(TrackKind::Caption).cloned().collect();
    if p.has("remove|delete|no|without|turn off|get rid of|clear") && !p.has("filler|word|gap|background|highlight") {
        if have.is_empty() {
            return Ok(say("There are no captions."));
        }
        t.d.step("Remove the captions", "", 0.95);
        for x in &have {
            t.d.run(Command::RemoveTrack { id: x.id })?;
        }
        return t.done(&[]);
    }
    if p.has("hide|show") {
        if have.is_empty() {
            return Ok(say("There are no captions."));
        }
        let hide = p.has("hide");
        t.d.step(if hide { "Hide the captions" } else { "Show the captions" }, "", 0.95);
        for x in &have {
            t.d.run(Command::UpdateTrack { id: x.id, patch: TrackPatch { hidden: Some(hide), ..Default::default() } })?;
        }
        return t.done(&[]);
    }
    // "Replace 'teh' with 'the' in the captions"
    if let [a, b] = p.quotes()[..]
        && p.has("replace|change|correct|fix|rename|swap")
    {
        let (from, to) = (a.to_string(), b.to_string());
        let hits: Vec<(Id, String)> = have.iter().flat_map(|x| &x.clips).filter_map(|c| c.params.get("text").map(|v| (c.id, v.value.text()))).filter(|(_, x)| x.to_lowercase().contains(&from.to_lowercase())).collect();
        if hits.is_empty() {
            return Ok(say(format!("No caption says '{from}'.")));
        }
        t.d.step(format!("Replace '{}' with '{}'", shorten(&from, 24), shorten(&to, 24)), format!("In {}.", plural(hits.len(), "caption", "captions")), 0.95);
        for (id, x) in hits {
            t.d.run(Command::SetCaptionText { clip: id, text: replace_words(&x, &from, &to) })?;
        }
        return t.done(&[]);
    }
    let mut style = ParamMap::new();
    if let Some(name) = caption_look(p) {
        style = caption_style(name, &s.settings);
    }
    let color = names::color(p);
    if let Some((_, c, _)) = color {
        style.insert(if p.has("highlight|highlighted|spoken word|active word|current word") { "highlight_color" } else { "color" }.into(), c.into());
    }
    if let Some(f) = registry::FONTS.iter().find(|f| p.has(&f.to_lowercase())) {
        style.insert("font".into(), (*f).into());
    }
    if p.has("word by word|highlight|highlighted|one word") && !style.contains_key("highlight") {
        style.insert("highlight".into(), "word".into());
    }
    if p.has("upper case|uppercase|capital letters|capitals|all caps") {
        style.insert("case".into(), "upper".into());
    }
    let y = if p.has("top|upper") { Some(0.12) } else if p.has("middle|center|centre") { Some(0.5) } else if p.has("bottom|lower|down") { Some(0.88) } else if p.has("higher|up") { Some(0.72) } else { None };
    if let Some(y) = y {
        style.insert("place".into(), Value::from([0.5, y]).into());
    }
    let bigger = p.has("bigger|larger|big");
    let smaller = p.has("smaller|small|tiny");
    let per_line = p.toks.iter().enumerate().find_map(|(i, k)| match k.kind {
        Kind::Num(n) if p.toks[i + 1..].iter().take(3).any(|t| t.is("word")) => Some((n as usize).clamp(1, 20)),
        _ => None,
    }).or(if p.has("one word|word by word|single word|single words") { Some(1) } else { None });
    let restyle = same || p.has("make the captions|make the subtitles|make my captions|make my subtitles|change|move|restyle|set the captions|the captions bigger|the captions smaller") || p.has("make captions|make subtitles") && !have.is_empty();
    let add = p.has("add|create|generate|make|put|give|need|want|auto|automatic|with|caption this|caption the|burn|insert|turn on|subtitle the|use") && !restyle || p.starts("captions|subtitles|caption|subtitle") && have.is_empty();
    if !add || per_line.is_some() && !have.is_empty() {
        if have.is_empty() && !add {
            return Ok(ask("There are no captions yet. Should they be added?", &["Add captions", "Add bold captions", "Add karaoke captions"]));
        }
        if let Some(n) = per_line {
            let rules = LineRules { max_words: n, max_chars: 12 * n + 12, max_seconds: (0.6 * n as f64).max(1.2), min_seconds: 0.2, gap: 0.4 };
            let lines = query::caption_lines(&t.d.project, &s, &rules);
            if lines.is_empty() {
                return Ok(say("The clips have no transcript, so the lines cannot be made again. Transcribe them first."));
            }
            t.d.step(format!("Show {} at a time", plural(n, "word", "words")), "Text you changed by hand is made again from the transcript.", 0.85);
            let mut full = have[0].style.clone();
            full.extend(style);
            t.d.run(Command::SetCaptions { sequence: s.id, track: Some(have[0].id), name: None, lines, style: full })?;
            return t.done(&[]);
        }
        if style.is_empty() && !bigger && !smaller {
            return Ok(ask("What should change about the captions?", &["Make the captions bigger", "Make the captions yellow", "Move the captions to the top", "Change the captions to karaoke style"]));
        }
        t.d.step("Change the look of the captions", "For the whole caption track.", 0.92);
        for x in &have {
            let mut full = x.style.clone();
            if caption_look(p).is_some() && !(bigger || smaller) {
                full.clear();
            }
            if bigger || smaller {
                let now = full.get("size").map_or(56.0, |v| v.value.num());
                full.insert("size".into(), (now * if bigger { 1.3 } else { 0.77 }).round().into());
                style.retain(|k, _| matches!(k.as_str(), "color" | "place" | "font" | "highlight_color" | "case"));
            }
            full.extend(style.clone());
            t.d.run(Command::UpdateTrack { id: x.id, patch: TrackPatch { style: Some(full), ..Default::default() } })?;
        }
        return t.done(&[]);
    }
    let tall = s.settings.height > s.settings.width;
    let look = caption_look(p);
    let punchy = matches!(look, Some("bold" | "pop" | "karaoke")) || look.is_none() && tall;
    let rules = match per_line {
        Some(n) => LineRules { max_words: n, max_chars: 12 * n + 12, max_seconds: (0.6 * n as f64).max(1.2), min_seconds: 0.2, gap: 0.4 },
        None if punchy => LineRules { max_chars: if tall { 20 } else { 28 }, max_words: if tall { 4 } else { 6 }, ..LineRules::social() },
        None => LineRules::default(),
    };
    let lines = query::caption_lines(&t.d.project, &s, &rules);
    if lines.is_empty() {
        return Ok(say(if s.duration() == 0 { "There is nothing on the timeline yet, so there is nothing to caption." } else { "Captions are made from the transcript, and these clips have none yet. Choose Transcribe first, then ask again." }));
    }
    let mut full = caption_style(look.unwrap_or(if punchy { "bold" } else { "plain" }), &s.settings);
    full.extend(style);
    let n = lines.len();
    t.d.step(format!("Add {}", plural(n, "caption", "captions")), "Made from what is said. Each line can be edited.", 0.92).at = Some([lines[0].start, lines.last().map_or(0, |l| l.start + l.duration)]);
    // Captions that are there are made again instead of twice.
    t.d.run(Command::SetCaptions { sequence: s.id, track: have.first().filter(|x| !x.locked).map(|x| x.id), name: Some("Captions".into()), lines, style: full })?;
    t.done(&[])
}

/// Replaces whole words without minding the case.
fn replace_words(text: &str, from: &str, to: &str) -> String {
    let (low, f) = (text.to_lowercase(), from.to_lowercase());
    // Lowering can change lengths in some languages. Then only exact matches are replaced.
    if low.len() != text.len() || f.is_empty() {
        return text.replace(from, to);
    }
    let mut out = String::new();
    let mut at = 0;
    while let Some(i) = low[at..].find(&f).map(|i| at + i) {
        let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let whole = edge(low[..i].chars().next_back()) && edge(low[i + f.len()..].chars().next());
        out.push_str(&text[at..i]);
        out.push_str(if whole { to } else { &text[i..i + f.len()] });
        at = i + f.len();
    }
    out + &text[at..]
}

pub(super) fn music(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let track = p.word("track|tracks") && (names::mood(p).is_some() || p.has("lofi|ambient|hip hop|compose|generate")) && !p.has("video track|audio track|new track|marker|caption track");
    if !(track || p.has("music|song|soundtrack|background music|beat|tune|melody|score|theme song")) || p.has("volume|louder|quieter|fade|mute|beats|to the beat|on the beat|cut|trim|video|speed|remove|delete|lower|raise|louder|reverb|echo") && !p.has("add|replace") {
        return Ok(None);
    }
    let level = p.percent().map(|n| if n <= 0.0 { -96.0 } else { 20.0 * (n / 100.0).log10() }).or_else(|| p.first(|k| if let Kind::Decibel(n) = k { Some(n) } else { None })).map(|v| v.clamp(-96.0, 24.0));
    let there = !crate::planners::listen::music_clips(&t.d.project, &*t.seq()?).is_empty();
    // "Music at 20%" is about the music that is there.
    if level.is_some() && there && !p.has("add|new|put|insert|create|generate|replace") || p.has("marker|markers|mark") {
        return Ok(None);
    }
    let swap = p.has("replace|change|swap|different|another|other|new music|switch");
    if !(swap || p.has("add|put|use|make|create|generate|need|want|give|compose|find|insert|with|some|play|write|place") || p.toks.len() <= 4) {
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let old = crate::planners::listen::music_clips(&t.d.project, &s);
    let end = s.duration();
    let named = if swap { p.find("with|to|by|for").map(|r| t.files(&Phrase { toks: p.toks[r.end..].to_vec(), inherited: false }, true)).unwrap_or_default() } else { t.files(p, true) };
    let named = t.not_moods(p, named, p.has("the|my|this|file|called|named") || !p.quotes().is_empty());
    let own = named.first().copied().or_else(|| if p.has("my music|my song|the song|this song|my track|own music") { t.d.project.media.iter().find(|m| m.kind == MediaKind::Audio && role_of(m, "", "") == Role::Music).map(|m| m.id) } else { None });
    let len = p.length(rate.fps());
    let range = t.range(p, None);
    let start = if swap && !old.is_empty() { old.iter().map(|c| c.1.start).min().unwrap_or(0) } else { range.map(|r| r.0).or_else(|| t.point(p)).unwrap_or(0) };
    let stop = if swap && !old.is_empty() { old.iter().map(|c| c.1.end()).max().unwrap_or(end) } else { range.map_or(end, |r| r.1) };
    let stop = match len.filter(|_| range.is_none() && !swap) {
        Some(l) => start + rate.frames(l).max(1),
        None if stop > start => stop,
        None => start + rate.frames(60.0),
    };
    if swap && old.is_empty() && own.is_none() && !p.has("new music|add") {
        return Ok(ask("There is no music yet. Which kind should be added?", &["Add calm music", "Add upbeat music", "Add epic music"]));
    }
    let seconds = rate.seconds(stop - start);
    let mood = names::mood(p);
    let word = mood.and_then(|m| serde_json::to_value(m).ok()).and_then(|v| v.as_str().map(|s| s.replace('_', " "))).unwrap_or_default();
    let (item, title, why) = match own.and_then(|id| t.d.project.media(id).cloned()) {
        Some(m) => {
            let title = format!("Add '{}'", shorten(&m.name, 40));
            (MediaItem::clone(&m), title, "From your files.".to_string())
        }
        None => {
            let bpm = p.first(|k| if let Kind::Bpm(n) = k { Some(n.clamp(40.0, 240.0)) } else { None });
            let spec = MusicSpec { mood: mood.unwrap_or(vv_audio::synth::Mood::Cinematic), seconds: seconds.max(4.0), bpm, seed: seed_for(&t.d.project, old.len() as u64 + 11), ..Default::default() };
            let m = t.tools.asset(&AssetRequest::Music { spec })?;
            if !m.info.has_audio {
                return Ok(say("No music could be made. Import a song and ask for it by name."));
            }
            let title = format!("{} {}music", if swap { "Change to" } else { "Add" }, if word.is_empty() { String::new() } else { format!("{word} ") });
            (m, title, "Original music, made for this length. Free to use.".to_string())
        }
    };
    t.d.step(title, why, if mood.is_some() || own.is_some() { 0.9 } else { 0.75 }).required = true;
    t.d.last().at = Some([start, stop]);
    let volume = level.or_else(|| old.first().and_then(|c| c.1.audio.params.get("volume")).map(|v| v.value.num()));
    if swap && !old.is_empty() {
        t.d.run(Command::RemoveClips { ids: old.iter().map(|c| c.1.id).collect(), ripple: false, linked: false })?;
    }
    let long = item.info.duration.max(0.1);
    let media = if item.id != 0 { item.id } else { t.d.add_media(&item, None)? };
    let track = t.sound_track(start, stop, "Music")?;
    let whole = ((long * rate.fps() + 0.01).floor() as i64).max(1);
    let mut at = start;
    let mut ids = vec![];
    while at < stop && ids.len() < 500 {
        let n = whole.min(stop - at);
        let clip = NewClip { name: item.name.clone(), duration: Some(n), ..NewClip::new(Content::Media { media }, at) };
        ids.push(t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first());
        at += n;
        if own.is_none() {
            break;
        }
    }
    if ids.len() > 1 {
        t.d.warn(format!("'{}' is shorter than the film, so it repeats.", shorten(&item.name, 40)));
    }
    let out = rate.frames(1.5);
    if let Some(c) = ids.last().and_then(|i| t.clip(*i)).filter(|c| c.duration > out) {
        t.d.run(Command::SetParam { clip: c.id, path: "audio.fade_out".into(), value: Value::Num(out as f64) })?;
    }
    if let Some(v) = volume.filter(|v| *v != 0.0) {
        for id in &ids {
            t.d.run(Command::SetParam { clip: *id, path: "audio.volume".into(), value: Value::Num(v) })?;
        }
    }
    if !swap && !old.is_empty() && old.iter().any(|c| c.1.start < stop && c.1.end() > start) {
        t.d.warn(format!("'{}' plays at the same time. Say 'Replace the music' to keep only one.", shorten(&old[0].1.name, 40)));
    }
    // Speech stays easy to understand.
    t.duck(s.id, Some(&ids))?;
    t.done(&ids)
}

pub(super) fn voiceover(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let asked = p.has("voiceover|narration|narrator|narrate|read this|read the script|read it out|read aloud|speak this|text to speech|tts|say this|ai voice|synthetic voice") && p.has("add|make|create|generate|record|read|narrate|speak|put|with|say|text to speech|tts|insert") && !p.has("louder|quieter|remove|delete|volume|mute|enhance|under the");
    if !asked {
        return Ok(None);
    }
    let spoken = p.find("saying|says|that says|narrate|with the text|reading|read aloud|say this|script").filter(|_| p.quotes().is_empty());
    let text = p.quotes().first().map(|q| q.to_string()).or_else(|| spoken.clone().map(|r| raw(&p.toks[r.end..]))).filter(|x| !words_of(x).is_empty() && x.len() > 2);
    let Some(text) = text else {
        return Ok(ask("What should the voice say? Put the text in quotation marks.", &["Add a voiceover saying \"Welcome to our film\""]));
    };
    // What is said may name people too, so only the request itself decides the voice.
    let rest = Phrase { toks: p.toks[..spoken.map_or(p.toks.len(), |r| r.end)].iter().filter(|k| k.kind != Kind::Quote).cloned().collect(), inherited: false };
    let (voice, missing) = choose_voice(&crate::voice::voices(&t.tools.models()), &rest);
    if let Some(what) = missing {
        t.d.warn(format!("There is no {what} voice installed, so another one speaks. More voices can be downloaded in the settings."));
    }
    let speed = if rest.has("slowly|slow|slower") { Some(0.85) } else if rest.has("quickly|fast|faster") { Some(1.2) } else { None };
    let item = t.tools.asset(&AssetRequest::Speech { text: text.clone(), voice, speed })?;
    let rate = t.rate();
    let at = t.point(p).or_else(|| t.range(p, None).map(|r| r.0)).unwrap_or(t.focus.playhead);
    let n = ((item.info.duration * rate.fps()).floor() as i64).max(1);
    t.d.step("Add narration", format!("'{}'", shorten(&text, 70)), 0.9).at = Some([at, at + n]);
    t.d.last().required = true;
    let media = t.d.add_media(&item, None)?;
    let track = t.sound_track(at, at + n, "Voice")?;
    let clip = NewClip { name: format!("Narration: {}", shorten(&text, 30)), duration: Some(n), ..NewClip::new(Content::Media { media }, at) };
    let id = t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
    let seq = t.seq()?.id;
    t.duck(seq, None)?;
    t.done(&[id])
}

/// The installed voice that fits a request, or none for the best one, and what was asked for but is not there.
fn choose_voice(all: &[(String, String)], p: &Phrase) -> (String, Option<&'static str>) {
    // Ids end in the first letter of the kind, such as "kokoro/bf_emma" or "kitten-nano/2-f".
    let code = |id: &str| id.rsplit('/').next().unwrap_or("").to_lowercase();
    let woman = |v: &(String, String)| code(&v.0).get(1..3) == Some("f_") || code(&v.0).ends_with("-f") || v.1.starts_with("Linda");
    let man = |v: &(String, String)| code(&v.0).get(1..3) == Some("m_") || code(&v.0).ends_with("-m");
    let british = |v: &(String, String)| v.1.contains("British");
    let name = all.iter().find(|v| v.1.split(|c: char| !c.is_alphanumeric()).next().is_some_and(|n| !matches!(n, "Woman" | "Man" | "") && p.word(&n.to_lowercase())));
    if let Some(v) = name {
        return (v.0.clone(), None);
    }
    let (her, him, uk) = (p.has("female|woman|lady|girl"), p.has("male|man|guy|deep"), p.has("british|english accent"));
    let fits = |v: &&(String, String)| (!her || woman(v)) && (her || !him || man(v)) && (!uk || british(v));
    match all.iter().find(fits) {
        Some(v) if her || him || uk => (v.0.clone(), None),
        None if !all.is_empty() => (String::new(), Some(if uk { "British" } else if her { "female" } else { "male" })),
        _ => (String::new(), None),
    }
}

/// An animation of the text generator that some words ask for.
pub(super) fn text_animation(p: &Phrase) -> Option<&'static str> {
    const A: &[(&str, &str)] = &[
        ("typewriter|type out|typing|typed|type on|letter by letter|letters appear|one letter at a time|one letter after another", "typewriter"), ("decode|scramble|hacker|matrix", "decode"), ("glitch|glitchy", "glitch"), ("bounce|bouncing|bouncy", "bounce"), ("wave|wavy", "wave"), ("flip|flipping", "flip"), ("spin|spinning|rotate in", "spin"),
        ("stomp|slam|slams", "stomp"), ("zoom blur|zoom", "zoom_blur"), ("blur|blurry|out of focus", "blur"), ("flicker|flickering|neon flicker", "flicker"), ("swing|swinging", "swing"), ("stretch|stretchy", "stretch"), ("letter spacing|tracking|spread out", "tracking"),
        ("slide in from the left|from the left|slide right", "slide_right"), ("slide in from the right|from the right|slide left|slide|slides", "slide_left"), ("drop|drop in|fall|from the top|from above", "drop"), ("rise|from below|from the bottom|slide up|float up", "rise"), ("reveal|mask", "mask_up"),
        ("pop|pops|pop in|pop up", "pop"), ("scale|grow", "scale"), ("fade|fades|fade in", "fade"), ("no animation|without animation|static", "none"),
    ];
    A.iter().find(|a| p.has(a.0)).map(|a| a.1).filter(|a| registry::TEXT_ANIMATIONS.contains(a))
}

const TITLE: &str = "title|titles|text|lower third|headline|heading|name tag|end card|credits|credit|intro title|title card|chapter card|word|words|caption card|outro|end screen|subscribe";

/// The words of a title from a request, and what is left of it.
fn wording(p: &Phrase) -> (Vec<String>, Phrase) {
    if let Some(i) = p.toks.iter().position(|k| k.kind == Kind::Quote) {
        let all: Vec<String> = p.quotes().iter().map(|q| q.to_string()).collect();
        let rest = Phrase { toks: p.toks.iter().enumerate().filter(|(k, t)| *k != i && t.kind != Kind::Quote).map(|t| t.1.clone()).collect(), inherited: p.inherited };
        return (all, rest);
    }
    // "Credits: Directed by Anna Smith, Music by Tom Jones"
    let colon = p.toks.iter().position(|k| k.kind == Kind::Sep(':')).filter(|i| *i > 0 && *i + 1 < p.toks.len() && Phrase { toks: p.toks[..*i].to_vec(), inherited: false }.has(TITLE)).map(|i| i..i + 1);
    let lead = colon.or_else(|| p.find("saying|that says|which says|says|say|that reads|reading|reads|with the text|with the words|with the name|with the title|with text|the words|called|titled|named|name|text:|title:|for")).or_else(|| p.find("to|title|text|write|type").filter(|r| p.has("change|rename|replace|write|type|set|edit") || p.toks.get(r.end).is_some_and(|k| k.kind == Kind::Sep(':'))));
    let Some(r) = lead else { return (vec![], p.clone()) };
    let mut from = r.end + usize::from(p.toks.get(r.end).is_some_and(|k| k.kind == Kind::Sep(':')));
    // "Rename the title to Lisbon"
    if p.toks[r.clone()].iter().any(|k| k.is("title|text")) && p.toks.get(from).is_some_and(|k| matches!(k.low.as_str(), "to" | "into" | "as")) {
        from += 1;
    }
    // Times, places and colours after the text are settings, not text.
    let stop = |i: usize| {
        let k = &p.toks[i];
        let next = p.toks.get(i + 1);
        matches!(k.kind, Kind::Clock(_) | Kind::Time(_))
            || matches!(k.low.as_str(), "at" | "for" | "from" | "after") && next.is_some_and(|n| matches!(n.kind, Kind::Clock(_) | Kind::Time(_)) || matches!(n.low.as_str(), "the" | "playhead" | "here") && p.toks.get(i + 2).is_none_or(|x| x.is("start|end|beginning|playhead|top|bottom|first|second|third|last|middle")))
            || matches!(k.low.as_str(), "in" | "on" | "with") && next.is_some_and(|n| names::color(&Phrase { toks: vec![n.clone()], inherited: false }).is_some() || matches!(n.low.as_str(), "the" | "a" | "big" | "large" | "bold" | "screen")) && p.toks[i + 1..].iter().any(|x| x.is("corner|left|right|top|bottom|middle|center|animation|font|style|start|end|beginning|letters|screen|bold|size") || names::color(&Phrase { toks: vec![x.clone()], inherited: false }).is_some())
    };
    let end = (from..p.toks.len()).find(|i| *i > from && stop(*i)).unwrap_or(p.toks.len());
    // "Add her name under the interview" says no name.
    if from >= end || p.toks[r.end - 1].is("name") && p.toks[from].is("under|below|over|on|at|to|in|for|when|and|here|there") {
        return (vec![], p.clone());
    }
    let text = raw(&p.toks[from..end]);
    let mut toks = p.toks[..r.start].to_vec();
    toks.extend_from_slice(&p.toks[end..]);
    (vec![text], Phrase { toks, inherited: p.inherited })
}

pub(super) fn title(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let (mut text, mut rest) = wording(p);
    // "Add my handle @anna in the corner"
    let tag = p.toks.iter().position(|k| k.kind == Kind::Word && (k.raw.starts_with('@') && k.raw.len() > 1 || k.raw.starts_with("www.") || k.raw.ends_with(".com"))).filter(|_| p.quotes().is_empty() && p.has("add|put|show|write|insert|display"));
    if let Some(i) = tag {
        text = vec![p.toks[i].raw.clone()];
        rest = Phrase { toks: p.toks.iter().enumerate().filter(|(k, _)| *k != i).map(|t| t.1.clone()).collect(), inherited: p.inherited };
    }
    let opening = p.has("add|make|create|put|build|need|want") && p.word("intro|opening") && !p.has("music|sound|clip|shot|scene|video|remove|delete|before|after|trim|cut");
    let kind_word = p.has(TITLE) || tag.is_some() || opening;
    // Words that only the user knows.
    if text.is_empty() && p.has("add|put|show|write|insert|display") && !p.has("caption|captions|marker|clip|photo") {
        if p.has("call to action") {
            return Ok(ask("What should it say?", &["Add an end card saying \"Follow for more\"", "Add an end card saying \"Visit our website\""]));
        }
        if p.has("the date|date|the location|location|the address|address|website|phone number|email|instagram|username|my handle|slogan|the place|name of the place") && !p.has("sort|order") {
            return Ok(ask("What should the text say?", &["Add text saying \"Lisbon, June 2026\" in the bottom left", "Add a lower third saying \"Anna Smith\""]));
        }
    }
    // "Add a shadow to the title", "put a black box behind the title"
    let noun = p.find("title|titles|text|texts|headline|lower third|heading");
    if let (Some(x), Some(noun)) = (p.find("shadow|outline|stroke|box|border"), noun)
        && text.is_empty()
        && p.has("add|put|give|remove|without|no|take off|delete|get rid of|draw")
        && (x.start < noun.start && p.has("to|behind|on|around|from|under|of") || p.has("give"))
        && !p.has("add a title|add text|add a text")
    {
        let s = t.seq()?;
        let have: Vec<Id> = s.clips().filter(|(x, c)| x.kind == TrackKind::Video && is_text(c)).map(|c| c.1.id).collect();
        let ids: Vec<Id> = t.clips(p, Want::Text).ids.into_iter().filter(|i| have.contains(i)).collect();
        if have.is_empty() {
            return Ok(ask("There is no text on the timeline yet. Should some be added?", &["Add a title saying \"My film\"", "Add a lower third saying \"Anna Smith\""]));
        }
        return style_text(t, p, if ids.is_empty() { have } else { ids }, None, names::color(p).map(|c| c.1));
    }
    let write = p.has("write|type|put") && !text.is_empty() && !p.has("clip|music|sound");
    // "Make the title bold and red": the second half says no noun.
    let same = (p.inherited || p.has("it|them|its|this|these")) && !p.has("clip|shot|scene|film|video|photo|music") && { let v = if t.last.is_empty() { &t.focus.clips } else { &t.last }; !v.is_empty() && v.iter().all(|i| t.clip(*i).is_some_and(|c| is_text(&c))) };
    let kind_word = kind_word || same && p.has("change|make|set|turn|should");
    // "Change "My holiday" to "Our summer"" names the text itself.
    let swaps = text.len() == 2 && p.has("change|replace|rename|swap|correct|fix") && shown(t, &text[0]);
    // "Add my name Anna Smith", "put her name under the interview".
    let person = p.has("my name|his name|her name|their name|the name|name tag") && p.has("add|put|show|write|insert|display") && !p.has("title|rename|file|project|marker|clip");
    if person && text.is_empty() {
        return Ok(ask("Which name should be shown?", &["Add a lower third saying \"Anna Smith\"", "Add a lower third saying \"Anna Smith, Director\""]));
    }
    let kind_word = kind_word || swaps || person;
    if !(kind_word || write) || p.has("copy|duplicate|clone|caption|captions|subtitle|subtitles|chapter markers|marker|opacity|blend|blend mode|speed|volume|duration|transparent|longer|shorter") {
        return Ok(None);
    }
    // "Add a glow to the title" is about a title that is there.
    if text.is_empty() && p.find("to|on|over|under|behind|for").is_some_and(|r| p.find_from(TITLE, r.end).is_some_and(|x| x.start <= r.end + 2)) && !p.has("change|make|set") {
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let have: Vec<Id> = s.clips().filter(|(x, c)| x.kind == TrackKind::Video && is_text(c)).map(|c| c.1.id).collect();
    let change = p.has("change|rename|replace|edit|update|correct|fix|make|set|should|turn") && !p.has("add|insert|create|make a|make an|make me a|put a");
    let font = registry::FONTS.iter().find(|f| p.has(&f.to_lowercase())).copied();
    let color = names::color(&rest);
    let sized = rest.has("bigger|smaller|larger|size|big|huge|small|tiny");
    let weight = rest.has("bold|bolder|thin|thinner|light weight|heavy");
    let align = rest.has("align|left aligned|right aligned|justify|centered text");
    let case = rest.has("uppercase|upper case|lowercase|lower case|capital letters|all caps|capitals");
    let extras = rest.has("shadow|outline|stroke|box behind|text box|background behind|letter spacing|line spacing");
    if change && kind_word {
        if have.is_empty() {
            return Ok(ask("There is no text on the timeline yet. Should some be added?", &["Add a title saying \"My film\"", "Add a lower third saying \"Anna Smith\""]));
        }
        let f = t.clips(&rest, Want::Text);
        let ids: Vec<Id> = f.ids.iter().copied().filter(|i| have.contains(i)).collect();
        let ids = if ids.is_empty() { t.focus.clips.iter().copied().filter(|i| have.contains(i)).collect() } else { ids };
        let near = |ids: Vec<Id>, t: &Talk| t.nearest(&ids, p.has("lower third|name"));
        // "Replace the text 'A' with 'B'"
        if let [a, b] = &text[..]
            && p.has("replace|change|with|to")
        {
            let hits: Vec<(Id, String)> = have.iter().filter_map(|i| Some((*i, t.clip(*i)?.params.get("text")?.value.text()))).filter(|x| x.1.to_lowercase().contains(&a.to_lowercase())).collect();
            if hits.is_empty() {
                return Ok(say(format!("No text on the timeline says '{}'.", shorten(a, 40))));
            }
            t.d.step(format!("Replace '{}' with '{}'", shorten(a, 24), shorten(b, 24)), format!("In {}.", plural(hits.len(), "text", "texts")), 0.95);
            let ids: Vec<Id> = hits.iter().map(|h| h.0).collect();
            for (id, x) in hits {
                t.d.run(Command::SetParam { clip: id, path: "content.text".into(), value: replace_words(&x, a, b).into() })?;
            }
            return t.done(&ids);
        }
        let look = font.is_some() || color.is_some() || sized || weight || align || case || extras;
        if let Some(new) = text.first().filter(|_| p.has("to|say|says|read|with|called|:") && !(look && p.quotes().is_empty() && !p.has("say|says|saying|read"))) {
            // Changing all titles to one text is never meant.
            let ids = if ids.len() > 1 { near(ids, t) } else if ids.is_empty() { near(have.clone(), t) } else { ids };
            let label = t.label(&ids);
            t.d.step(format!("Change {label} to '{}'", shorten(new, 40)), "Font, size and animation stay.", 0.94).at = t.span(&ids);
            for id in &ids {
                t.d.run(Command::SetParam { clip: *id, path: "content.text".into(), value: new.as_str().into() })?;
            }
            return t.done(&ids);
        }
        if look {
            let ids = if ids.is_empty() { have.clone() } else { ids };
            return style_text(t, &rest, ids, font, color.map(|c| c.1));
        }
        return Ok(None);
    }
    let adding = p.has("add|insert|create|put|write|type|make|place|give|show|need|want|display|introduce|title:|text:") || p.starts("title|text|lower third|end card") && !text.is_empty();
    if !adding || p.has("remove|delete|move|animate|animation to|align") && !p.has("add") {
        return Ok(None);
    }
    let end = s.duration();
    let card = if person || p.has("lower third|name tag|name of|with the name|speaker name") {
        Card::LowerThird
    } else if p.has("end card|credits|credit|outro|end screen|closing title|end title") {
        Card::End
    } else if p.has("chapter|section title") {
        Card::Chapter
    } else {
        Card::Title
    };
    let simple = card == Card::Title && !p.has("title|title card|intro title|opening title|headline|intro");
    let mut parts = text.clone();
    if parts.len() == 1 && card == Card::LowerThird {
        // "Anna Smith, Director"
        if let Some((a, b)) = parts[0].clone().split_once(',') {
            parts = vec![a.trim().into(), b.trim().into()];
        }
    }
    // Credits are a list under one heading.
    if card == Card::End && p.has("credits|credit") && parts.len() == 1 && (parts[0].contains(',') || parts[0].contains('\n') || parts[0].to_lowercase().contains(" by ")) {
        let lines: Vec<&str> = parts[0].split([',', '\n', ';']).map(str::trim).filter(|l| !l.is_empty()).collect();
        parts = vec!["Credits".into(), lines.join("\n")];
    }
    let wordless = parts.is_empty();
    let first = parts.first().cloned().unwrap_or_else(|| match card {
        Card::End if p.has("credits|credit") => "Credits".into(),
        Card::End => "Thanks for watching".into(),
        Card::LowerThird | Card::Say | Card::Band => "Name".into(),
        _ if p.has("subscribe") => "Subscribe".into(),
        Card::Chapter => "Chapter".into(),
        Card::Title => {
            let name = t.d.project.name.trim();
            if name.is_empty() || name.to_lowercase().contains("untitled") || name.to_lowercase().starts_with("new ") { "Title".into() } else { name.to_string() }
        }
    });
    let sub = parts.get(1).cloned().unwrap_or_default();
    let len = rest.length(rate.fps()).unwrap_or(match card {
        Card::End => 5.0,
        Card::LowerThird => 5.0,
        _ => (2.5 + first.split_whitespace().count() as f64 * 0.3).clamp(3.0, 8.0),
    });
    let n = rate.frames(len).max(1);
    let over = t.clips(&rest, Want::Picture);
    let range = t.range(&rest, None);
    let a = range.map(|r| r.0).or_else(|| t.point(&rest).map(|f| if f >= end && end > 0 && card != Card::End { (end - n).max(0) } else { f })).unwrap_or_else(|| match card {
        Card::End => end,
        Card::LowerThird if over.selected || over.named => over.ids.first().and_then(|i| t.clip(*i)).map_or(t.focus.playhead, |c| c.start + rate.frames(0.5).min(c.duration / 4)),
        Card::Title if !simple && p.has("intro|opening|title card") => 0,
        _ if t.focus.playhead < end || end == 0 => t.focus.playhead,
        _ => 0,
    });
    let b = range.map_or(a + n, |r| r.1);
    let style = &find_style(&t.d.project.name).0.titles;
    let project = t.d.project.clone();
    let (_, layers) = if simple { (String::new(), titles::card(Card::LowerThird, "", &first, &sub, &s.settings, b - a)) } else { titles::make(card, style, &first, &sub, &project, s.id, &s.settings, b - a, t.tools) };
    drop(project);
    let what = match card {
        Card::Title if simple => "the text",
        Card::Title => "the title",
        Card::Chapter => "a chapter title",
        Card::End => "an end card",
        Card::LowerThird | Card::Say | Card::Band => "a lower third",
    };
    t.d.step(format!("Add {what} '{}'", shorten(&first, 40)), format!("{} to {}.", place(rate, a), place(rate, b)), if wordless { 0.7 } else { 0.92 }).at = Some([a, b]);
    if wordless {
        t.d.warn("No words were given, so the text is a placeholder. Double-click it to write your own.");
    }
    // Words of the style that go with the text.
    let mut extra: Vec<(&str, Value)> = vec![];
    if let Some(f) = font {
        extra.push(("font", f.into()));
    }
    if let Some((_, c, _)) = &color {
        extra.push(("color", (*c).into()));
    }
    if let Some(x) = text_animation(&rest) {
        extra.push(("anim_in", x.into()));
    }
    let k = if rest.has("big|huge|bigger|large|larger") { 1.5 } else if rest.has("small|tiny|smaller|little") { 0.65 } else { 1.0 };
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    // A lower third is at the bottom already.
    let spot = if card == Card::LowerThird && !rest.has("left|right|top|middle|center") { None } else { spot(&rest, w, h) };
    let mut ids = vec![];
    let mut below = 0;
    for (_, mut clip) in layers {
        clip.start += a;
        if let Content::Generator { kind } = &clip.content
            && kind == "title"
        {
            for (key, v) in &extra {
                if registry::generator("title").is_some_and(|d| d.param(key).is_some()) {
                    clip.params.insert(key.to_string(), v.clone().into());
                }
            }
            if simple {
                clip.params.insert("align".into(), "center".into());
                clip.params.insert("anim_in".into(), extra.iter().find(|e| e.0 == "anim_in").map_or_else(|| "fade".into(), |e| e.1.clone()).into());
                clip.params.insert("wrap".into(), (w * 0.84).round().into());
                clip.name = "Text".into();
                clip.transform.insert("position".into(), Value::from(spot.unwrap_or([0.0, 0.0])).into());
            } else if let Some(at) = spot {
                clip.transform.insert("position".into(), Value::from([at[0], at[1] + below as f64 * h * 0.06]).into());
                below += 1;
            }
            let size = clip.params.get("size").map_or(120.0, |v| v.value.num());
            clip.params.insert("size".into(), (size * k * if simple && k == 1.0 { 1.5 } else { 1.0 }).round().into());
        } else if spot.is_some() {
            continue;
        }
        let (x, y) = (clip.start, clip.start + clip.duration.unwrap_or(b - a));
        let track = t.top_track(x, y, Some("Titles"))?;
        ids.push(t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first());
    }
    let texts: Vec<Id> = ids.iter().copied().filter(|i| t.clip(*i).is_some_and(|c| is_text(&c))).collect();
    t.done(if texts.is_empty() { &ids } else { &texts })
}

/// "Add "Chapter 1" at 0:00": words in quotes that are nothing else are a title.
pub(super) fn quoted(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let q = p.quotes().first().map(|q| q.to_string());
    if q.is_none_or(|q| q.trim().is_empty()) || !p.has("add|put|show|insert|write|display|place") || p.has("remove|delete|marker|file|sound|effect|clip|music") {
        return Ok(None);
    }
    let mut toks = p.toks.clone();
    let i = toks.iter().position(|k| k.kind == Kind::Quote).unwrap_or(0);
    toks.insert(i, Tok { w: "title".into(), low: "title".into(), raw: "title".into(), kind: Kind::Word });
    title(t, &Phrase { toks, inherited: p.inherited })
}

/// Whether a title on the timeline says this.
fn shown(t: &Talk, text: &str) -> bool {
    let text = text.to_lowercase();
    t.seq().is_ok_and(|s| s.clips().any(|(_, c)| is_text(c) && c.params.get("text").is_some_and(|x| x.value.text().to_lowercase().contains(&text))))
}

/// Position in pixels from the centre for "top left" and the like.
fn spot(p: &Phrase, w: f64, h: f64) -> Option<[f64; 2]> {
    let y = if p.has("top|upper") { -0.36 } else if p.has("bottom|lower") && !p.has("lower third") { 0.36 } else { 0.0 };
    let x = if p.has("left") && !p.has("from the left") { -0.28 } else if p.has("right") && !p.has("from the right") { 0.28 } else { 0.0 };
    (x != 0.0 || y != 0.0 || p.has("in the middle|in the center|centered")).then_some([(x * w).round(), (y * h).round()])
}

fn style_text(t: &mut Talk, p: &Phrase, ids: Vec<Id>, font: Option<&'static str>, color: Option<&'static str>) -> Result<Option<Did>> {
    let mut set: Vec<(&str, Value)> = vec![];
    let mut said: Vec<String> = vec![];
    let stroke = p.has("outline|stroke|border");
    let off = p.has("no|remove|without|take off|delete|get rid of");
    if let Some(f) = font {
        set.push(("font", f.into()));
        said.push(format!("in {f}"));
    }
    if let Some(c) = color {
        let key = if stroke { "stroke_color" } else if p.has("shadow") { "shadow_color" } else if p.has("box|background") { "box_color" } else { "color" };
        set.push((key, c.into()));
        said.push(names::color(p).map_or("in another colour".into(), |n| n.0.to_string()));
    }
    if stroke {
        set.push(("stroke", if off { 0.0 } else { 6.0 }.into()));
        said.push(if off { "without an outline" } else { "with an outline" }.into());
    }
    if p.has("shadow") {
        set.push(("shadow_blur", if off { 0.0 } else { 18.0 }.into()));
        if off {
            set.push(("shadow_color", "#00000000".into()));
        }
        said.push(if off { "without a shadow" } else { "with a shadow" }.into());
    }
    if p.has("box behind|text box|background behind|box") {
        if color.is_none() || off {
            set.push(("box_color", if off { "#00000000" } else { "#000000b0" }.into()));
        }
        set.push(("box_padding", 24.0.into()));
        said.push(if off { "without a box" } else { "on a box" }.into());
    }
    if p.has("bold|bolder|heavy") {
        set.push(("weight", 800.0.into()));
        said.push("bold".into());
    } else if p.has("thin|thinner|light weight") {
        set.push(("weight", 300.0.into()));
        said.push("thin".into());
    }
    if p.has("uppercase|upper case|capital letters|all caps|capitals") {
        set.push(("case", "upper".into()));
        said.push("in capitals".into());
    } else if p.has("lowercase|lower case") {
        set.push(("case", "lower".into()));
        said.push("in lower case".into());
    }
    if let Some(a) = ["left", "right", "center"].iter().find(|a| p.has(a) && p.has("align|aligned|justify|centered text")) {
        set.push(("align", (*a).into()));
        said.push(format!("aligned {}", if *a == "center" { "to the centre" } else { a }));
    }
    if p.has("letter spacing|tracking") {
        set.push(("tracking", if p.has("less|tighter|smaller") { -20.0 } else { 120.0 }.into()));
        said.push("with other spacing".into());
    }
    let to = p.number().or_else(|| p.first(|k| if let Kind::Pixels(n) = k { Some(n) } else { None })).filter(|_| p.has("size|to"));
    let k = p.percent().map(|n| if p.has("by") { if p.has("smaller") { 1.0 - n / 100.0 } else { 1.0 + n / 100.0 } } else { n / 100.0 }).unwrap_or(if p.has("bigger|larger|big|huge") { 1.0 + 0.3 * names::strength(p) } else if p.has("smaller|small|tiny") { 0.72 } else { 1.0 });
    if to.is_some() || k != 1.0 {
        said.push(if to.is_some() { "in another size".into() } else if k > 1.0 { "bigger".into() } else { "smaller".to_string() });
    }
    if said.is_empty() {
        return Ok(None);
    }
    t.d.step(format!("Make {} {}", t.label(&ids), crate::planners::talk::list(&said)), "", 0.92).at = t.span(&ids);
    for id in &ids {
        let Some(c) = t.clip(*id) else { continue };
        let Content::Generator { kind } = &c.content else { continue };
        for (key, v) in &set {
            if registry::generator(kind).is_some_and(|d| d.param(key).is_some()) {
                t.d.run(Command::SetParam { clip: *id, path: format!("content.{key}"), value: v.clone() })?;
            }
        }
        if to.is_some() || k != 1.0 {
            let now = c.params.get("size").map_or(120.0, |v| v.value.num());
            t.d.run(Command::SetParam { clip: *id, path: "content.size".into(), value: to.unwrap_or(now * k).round().clamp(4.0, 4000.0).into() })?;
        }
    }
    t.done(&ids)
}

/// "Rename this clip to ..." and "call the film ...".
pub(super) fn rename(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("rename|name this|name the|call the|call this") || p.has("title|text") || p.quotes().len() == 2 && shown(t, p.quotes()[0]) {
        return Ok(None);
    }
    let name = p.quotes().first().map(|q| q.to_string()).or_else(|| p.find("to|as").map(|r| raw(&p.toks[r.end..]))).filter(|n| !n.trim().is_empty());
    let Some(name) = name else { return Ok(ask("What should the new name be?", &["Rename this clip to \"Intro\"", "Rename the project to \"Summer\""])) };
    if p.has("project|film|movie") {
        t.d.step(format!("Rename the project to '{}'", shorten(&name, 40)), "", 0.96);
        t.d.run(Command::RenameProject { name })?;
        return t.done(&[]);
    }
    if p.has("sequence|timeline") {
        let id = t.seq()?.id;
        t.d.step(format!("Rename the sequence to '{}'", shorten(&name, 40)), "", 0.96);
        t.d.run(Command::RenameSequence { id, name })?;
        return t.done(&[]);
    }
    let cut = p.find("to|as").map_or(p.toks.len(), |r| r.start);
    let ids = need!(t.need(&Phrase { toks: p.toks[..cut].to_vec(), inherited: false }, Want::Any));
    t.d.step(format!("Rename {} to '{}'", t.label(&ids), shorten(&name, 40)), "", 0.95).at = t.span(&ids);
    t.d.run(Command::UpdateClips { ids: ids.clone(), patch: Box::new(ClipPatch { name: Some(name), ..Default::default() }) })?;
    t.done(&ids)
}

/// The length of a text for messages.
pub(super) fn long(t: &Talk) -> String {
    t.seq().map(|s| clock(s.settings.rate.seconds(s.duration()))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::words;

    #[test]
    fn voices_by_kind_and_name() {
        let all: Vec<(String, String)> = [("kokoro/af_sarah", "Sarah, American (Kokoro)"), ("kokoro/am_adam", "Adam, American (Kokoro)"), ("kokoro/bf_emma", "Emma, British (Kokoro)"), ("kitten-nano/2-m", "Man 1 (Kitten)")].map(|v| (v.0.to_string(), v.1.to_string())).into();
        let ask = |list: &[(String, String)], t: &str| choose_voice(list, &Phrase { toks: words::read(t, &HashSet::new()), inherited: false });
        for (t, want) in [("add a voiceover", ""), ("add a female voiceover", "kokoro/af_sarah"), ("with a deep man's voice", "kokoro/am_adam"), ("a british voice", "kokoro/bf_emma"), ("read it with the voice of Emma", "kokoro/bf_emma")] {
            assert_eq!(ask(&all, t), (want.to_string(), None), "{t}");
        }
        assert_eq!(ask(&all[3..], "a male voice").0, "kitten-nano/2-m");
        assert_eq!(ask(&all[..1], "a male voice"), (String::new(), Some("male")));
        assert_eq!(ask(&[], "a male voice"), (String::new(), None));
    }
}
