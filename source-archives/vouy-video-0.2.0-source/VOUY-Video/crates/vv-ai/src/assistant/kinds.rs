//! Which kind of video is asked for, and whether there is a recipe for it.
//!
//! The words of each kind stand in the recipes. A film that needs something this project does not have, or that nothing here can make, gets a plain answer and something that works, never a montage under another name.

use super::words::{Kind as Token, Phrase, raw};
use crate::planners::cards::{CardBrief, card_film, write_cards};
use crate::planners::charts::{Ask, suit};
use crate::planners::kit::{Draft, clock, map, plural};
use crate::planners::listen::{Role, role_of};
use crate::planners::moments::{choose, heard, passages};
use crate::planners::rough::{cut_from, loudness_gain};
use crate::planners::text::{capital, shorten, stem};
use crate::planners::{Brief, check};
use crate::table::{self, Hints, Table};
use crate::{AiError, AssetRequest, Focus, Later, Plan, Result, Toolbox};
use std::collections::HashSet;
use std::sync::{Arc, LazyLock};
use vv_audio::synth::{Mood, MusicSpec};
use vv_core::edit::{NewClip, Target};
use vv_core::papers::*;
use vv_core::*;
use vv_library::recipes::{Book, Recipe, Way};

/// A kind of video that no recipe makes.
pub(super) struct Kind {
    /// With its article, as it stands in the answer.
    pub name: &'static str,
    pub words: &'static str,
    /// What is missing, and what the rules can do instead.
    pub instead: &'static str,
    /// Requests that go some of the way. `{}` is what the video is about.
    pub offers: &'static [&'static str],
}

const BOARD: &str = "Storyboard \"{}\"";
const TITLE: &str = "Add a title saying \"{}\"";

pub(super) const KINDS: &[Kind] = &[
    Kind {
        name: "an animated story",
        words: "animated story|animated film|animated short|animated video|animated movie|animated series|animated cartoon|animation video|animation film|animation about|cartoon|anime|stopmotion|stopmotion film|stopmotion video|claymation",
        instead: "They cannot draw pictures or characters. I can lay out a storyboard with a prompt for each shot, for you or a generator to fill.",
        offers: &[BOARD],
    },
    Kind {
        name: "a sports film with replays or a scoreboard",
        words: "replay|replays|instant replay|instant replays|slow motion replay|slow motion replays|scoreboard|score board|score overlay|play by play",
        instead: "I can find the best moments, cut a montage, or slow one clip down.",
        offers: &["Find the 3 best moments", "Make a one minute montage", "Play this clip at half speed"],
    },
    Kind {
        name: "a generated video",
        words: "avatar video|talking avatar|deepfake|generated video|text to video|generate a video|generate video|generate a clip|generate a scene|generate footage|generate a film|generate a movie",
        instead: "They cannot make pictures that do not exist yet. I can lay out a storyboard with a prompt for each shot, for a generator to fill.",
        offers: &[BOARD],
    },
    Kind {
        name: "an animated map",
        words: "animated map|map animation|route map|travel map|map video",
        instead: "There are no maps in the library. I can add a title with the name of the place.",
        offers: &[TITLE],
    },
];

const RECORD: &str = "record my screen|record the screen|record screen|screen record|record my webcam|record my camera|record myself|record a screencast|capture my screen|capture the screen|start recording|start a recording";
const MAKERS: &str = "make|create|build|edit|produce|generate|assemble|turn|cut|give|want|need|compile|put together|convert|transform|do|craft|design|prepare|draft|start|get|throw together|whip up|animate";

static WORDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let recipes = Book::built_in().iter().filter(|r| r.also.is_empty()).flat_map(|r| r.words.iter().map(String::as_str));
    KINDS.iter().map(|k| k.words).chain([RECORD]).chain(recipes).flat_map(|l| l.split(['|', ' '])).flat_map(|w| [w.to_string(), stem(w)]).collect()
});

/// Words of the kinds, which are never typing mistakes.
pub(super) fn known(w: &str) -> bool {
    WORDS.contains(w) || WORDS.contains(&stem(w))
}

/// Where the name of a new film may stand: after a word for making, or at the start, and not as the subject or the title of another film.
fn names_film(p: &Phrase, words: &str) -> bool {
    let Some(r) = p.find(words) else { return false };
    let made = p.find(MAKERS).is_some_and(|m| m.start < r.start);
    let leads = r.start <= 4 && !p.has("add|remove|delete|like|look|is|was|are|cut the|fix|change|move|trim|split");
    let own = p.toks[..r.start].iter().rev().take(4).any(|t| matches!(t.low.as_str(), "the" | "this" | "that" | "it" | "his" | "her"));
    let subject = p.find("about|called|titled|named|saying|says|for the|for my|for our|of the|of my|of our|from the|from my|from our").is_some_and(|a| a.start < r.start);
    // "Turn the second clip into a cartoon" is about a clip that is there, not about a new film.
    let changed = p.find("into|in to").is_some_and(|i| i.start < r.start && p.toks[..i.start].iter().any(|t| matches!(t.low.as_str(), "clip" | "clips" | "shot" | "shots" | "it" | "this" | "that" | "them" | "these" | "selection" | "footage")));
    (made || leads) && !own && !subject && !changed && !p.has("look like|feel like|like a|like an|captions to|music to")
}

/// A kind without a recipe that this request asks for.
pub(super) fn asked(p: &Phrase) -> Option<&'static Kind> {
    KINDS.iter().find(|k| names_film(p, k.words))
}

/// Recipes with words of their own. The eight styles are found by their looser words.
fn told_apart(book: &Book) -> impl Iterator<Item = &Arc<Recipe>> {
    book.iter().filter(|r| r.way() != Way::Words && (r.is_own() || r.also.is_empty()))
}

/// The recipe that a request for a new film names, the longest name first.
pub(super) fn recipe<'a>(p: &Phrase, book: &'a Book) -> Option<&'a Arc<Recipe>> {
    if asked(p).is_some() {
        return None;
    }
    // "Make a film with the recipe my vlog"
    if p.has("recipe") {
        let text = p.raw().to_lowercase().replace(['_', '-'], " ");
        let spoken = |r: &Recipe| text.contains(&r.id.replace(['_', '-'], " ")) || text.contains(&r.name.to_lowercase());
        if let Some(r) = book.iter().filter(|r| r.way() != Way::Words && spoken(r)).max_by_key(|r| r.id.len()) {
            return Some(r);
        }
    }
    let long = |r: &Recipe| r.words.iter().filter(|w| names_film(p, w)).map(|w| w.len()).max();
    let mut best: Option<(usize, &Arc<Recipe>)> = None;
    for r in told_apart(book) {
        if let Some(n) = long(r).filter(|n| best.is_none_or(|b| *n > b.0)) {
            best = Some((n, r));
        }
    }
    best.map(|b| b.1)
}

/// The recipe that the words of a request for a film mean, when nothing else in it names another kind.
pub(super) fn meant<'a>(p: &Phrase, book: &'a Book) -> Option<&'a Arc<Recipe>> {
    recipe(p, book).or_else(|| {
        told_apart(book).filter(|r| r.cut.is_some()).find(|r| {
            r.words.iter().filter_map(|w| p.find(w)).any(|at| {
                let rest = Phrase { toks: p.toks[..at.start].iter().chain(&p.toks[at.end..]).cloned().collect(), inherited: false };
                !rest.has("documentary|trailer|teaser|vlog|music video|montage|interview|commercial|advert|tiktok|reel|reels|shorts")
            })
        })
    })
}

/// What the video is about, in the person's words: a quote, or what follows "about" or "that says".
pub(super) fn subject(p: &Phrase, words: &str) -> String {
    if let Some(q) = p.quotes().first() {
        return q.to_string();
    }
    let after = |words: &str| p.find(words).map(|r| &p.toks[r.end..]);
    let rest = after("that says|which says|saying|that reads|with the words|with the text|about|on the topic of|on the subject of|explaining|that explains|which explains|showing|that shows").or_else(|| p.find(words).map(|r| &p.toks[r.end..]));
    let rest = rest.unwrap_or(&[]);
    let stop = rest.iter().position(|k| matches!(k.kind, Token::Sep(_) | Token::Time(_)) || matches!(k.low.as_str(), "with" | "using" | "from" | "for" | "and" | "music" | "lasting" | "in")).unwrap_or(rest.len());
    let rest = &rest[..stop];
    let skip = rest.iter().take_while(|k| matches!(k.low.as_str(), "of" | "on" | "the" | "a" | "an" | "my" | "our" | "video" | "film")).count();
    let rest = &rest[skip.min(rest.len())..];
    if rest.is_empty() { String::new() } else { capital(&shorten(&raw(rest), 80)) }
}

/// The honest answer to a request the rules have no recipe for, with requests that work on this project.
pub(super) fn answer(project: &Project, focus: &Focus, phrases: &[Phrase], request: &str, tools: &dyn Toolbox, book: &Book) -> Option<(String, Vec<String>)> {
    let works = |request: &str| matches!(super::understand(project, focus, request, tools, true, book), Ok(super::Reply::Plan { .. }));
    let pick = |offers: &[String]| -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for o in offers {
            if out.len() < 3 && !out.contains(o) && works(o) {
                out.push(o.clone());
            }
        }
        out
    };
    let footage = project.media.iter().any(|m| m.kind != MediaKind::Audio);
    let cut = "Make a one minute film".to_string();
    for p in phrases {
        if p.has(RECORD) {
            let offers = pick(&["Remove the silences".into(), "Add captions".into(), cut.clone()]);
            return Some(("This program cannot record a screen or a camera yet. Record with another program and import the file, and I can cut it.".into(), offers));
        }
        if let Some(k) = asked(p) {
            let about = subject(p, k.words);
            let mut offers: Vec<String> = k.offers.iter().filter(|o| !o.contains("{}") || !about.is_empty()).map(|o| o.replace("{}", &about)).collect();
            if footage {
                offers.push(cut.clone());
            }
            return Some((format!("The built-in rules have no recipe for {} yet. {}", k.name, k.instead), pick(&offers)));
        }
        if let Some(r) = recipe(p, book)
            && lacks(project, r, &words_for(p, request, book))
        {
            let about = subject(p, &r.words.join("|"));
            let mut offers: Vec<String> = r.offers.iter().filter(|o| !o.contains("{}") || !about.is_empty()).map(|o| o.replace("{}", &about)).collect();
            if footage {
                offers.push(cut.clone());
            }
            let mut text = if r.lacks.is_empty() { format!("This recipe needs {}, and I have none.", r.needs.join(" and ")) } else { r.lacks.clone() };
            if r.needs.iter().any(|n| n == "photos") {
                text.push_str(if footage { " Import some pictures, or I can cut your video footage as a montage." } else { " Import some pictures first." });
            }
            return Some((text, pick(&offers)));
        }
    }
    None
}

// Making a film from a recipe: footage that is cut, words that become cards, and films of the library that are filled in.

/// Seconds a slide stays when nobody says how long.
const SLIDE: f64 = 5.0;
/// Other words for the fields of a template.
const NAMES: &[(&str, &str)] = &[("reporter", "name"), ("speaker", "name"), ("event", "title"), ("episode", "title"), ("last line", "ending"), ("said by", "author"), ("podcast", "show"), ("quote by", "author")];

pub(super) fn takes_words(r: &Recipe) -> bool {
    r.template.is_some() || r.way() == Way::Cards || r.needs.iter().any(|n| n == "words")
}

/// "With this text:" says that what follows is spoken or shown, in any kind of film.
pub(super) fn brings_text(head: &str) -> bool {
    let low = head.trim_end_matches([':', '.', ' ']).to_lowercase();
    ["with this", "with these", "with the", "with my", "from this", "from the", "using this", "from my"].iter().any(|w| ["text", "words", "script", "sentences", "narration", "voiceover"].iter().any(|n| low.ends_with(&format!("{w} {n}"))))
}

/// The request, and what stands below it or after its colon.
pub(super) fn apart(request: &str) -> Option<(&str, &str)> {
    let text = request.trim();
    let line = text.find('\n');
    let first = &text[..line.unwrap_or(text.len())];
    let colon = first.find(": ").filter(|i| first[..*i].split_whitespace().count() <= 24);
    let (head, body) = match (colon, line) {
        (Some(i), _) => {
            // "Make a news report. Headline: Ferry stops" begins with the field, not with its value.
            let from = first[..i].rfind(['.', ',', ';']).map_or(0, |k| k + 1);
            if from > 0 && field_name(&first[from..i]).is_some() { (&text[..from], &text[from..]) } else { (&text[..i], &text[i + 2..]) }
        }
        (None, Some(i)) => (first, &text[i..]),
        _ => return None,
    };
    (!head.trim().is_empty() && !body.trim().is_empty()).then(|| (head.trim(), body.trim()))
}

/// The words for a film: those given with the request, else what it quotes or says after "that says".
pub(super) fn words_for(p: &Phrase, given: &str, book: &Book) -> String {
    if !given.trim().is_empty() {
        return given.into();
    }
    let quotes = p.quotes().join("\n\n");
    if !quotes.is_empty() {
        // A name in quotes is a title and not a text.
        return if p.has("called|titled|named") && p.quotes().len() == 1 { String::new() } else { quotes };
    }
    match recipe(p, book) {
        Some(r) if p.has("that says|which says|saying|that reads|with the words|with the text") => subject(p, &r.words.join("|")),
        _ => String::new(),
    }
}

fn field_name(s: &str) -> Option<String> {
    let low = s.trim().to_lowercase();
    let own = ["headline", "detail", "place", "ticker", "name", "role", "title", "date", "numbers", "quote", "author", "ending", "show", "subtitle", "color", "tag", "price", "rent", "size", "area", "rooms", "bedrooms", "bathrooms", "address", "agent", "phone", "website", "venue", "city", "location", "year"];
    NAMES.iter().find(|n| n.0 == low).map(|n| n.1.to_string()).or_else(|| own.contains(&low.as_str()).then_some(low))
}

/// Splits lines such as "Headline: Ferry stops, Place: Bergen" from the rest of the words.
fn fields(words: &str) -> (Vec<(String, String)>, String) {
    let (mut found, mut rest): (Vec<(String, String)>, Vec<&str>) = (vec![], vec![]);
    for line in words.lines() {
        // Where a known name with a colon begins: at the start, or after a stop.
        let mut marks: Vec<(usize, usize, String)> = vec![];
        for (i, _) in line.match_indices(':') {
            let from = line[..i].rfind([',', ';', '.', '|']).map_or(0, |k| k + 1);
            if let Some(f) = field_name(&line[from..i]) {
                marks.push((from, i + 1, f));
            }
        }
        if marks.first().is_none_or(|m| m.0 > 0 && !line[..m.0].trim_matches([' ', '.', ',', ';']).is_empty()) {
            rest.push(line);
            continue;
        }
        for (k, m) in marks.iter().enumerate() {
            let end = marks.get(k + 1).map_or(line.len(), |n| n.0);
            let v = line[m.1.min(end)..end].trim().trim_end_matches([',', ';', '|']).trim_matches(['"', '“', '”']).trim();
            if !v.is_empty() && !found.iter().any(|f| f.0 == m.2) {
                found.push((m.2.clone(), v.to_string()));
            }
        }
    }
    (found, rest.join("\n").trim().to_string())
}

/// Names before a colon that say how the film is made and not what it is about.
const WISHES: &[&str] = &["length", "duration", "music", "mood", "style", "format", "shape", "note", "notes", "voice", "captions", "subtitles", "titles", "look", "ending", "color", "colour", "colours", "colors", "song", "sound", "text", "script", "output", "resolution", "pace", "transitions", "ps"];

/// What the words give as name and value, such as "Price: 480,000", and the rest. With `any` a short name that is not known counts too.
pub(super) fn facts(words: &str, any: bool) -> (Vec<(String, String)>, String) {
    let (known, rest) = fields(words);
    let mut found: Vec<(String, String)> = known.into_iter().map(|(k, v)| if k == "name" && words.to_lowercase().contains("reporter:") { ("Reporter".into(), v) } else { (capital(&k), v) }).collect();
    let mut left = vec![];
    for line in rest.lines() {
        let fact = line.trim().trim_start_matches(['-', '*', '•']).trim().split_once(':').map(|(k, v)| (k.trim(), v.trim())).filter(|(k, v)| {
            any && !k.is_empty() && k.split_whitespace().count() <= 3 && k.chars().all(|c| c.is_alphabetic() || c == ' ') && !WISHES.contains(&k.to_lowercase().as_str()) && !v.is_empty() && v.split_whitespace().count() <= 12
        });
        match fact {
            Some((k, v)) => found.push((capital(k), v.to_string())),
            None => left.push(line),
        }
    }
    (found, left.join("\n").trim().to_string())
}

/// "1200 guests, 14 talks" as the number title reads it.
fn numbers(v: &str) -> String {
    v.split([',', '\n', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| if s.contains(':') { s.to_string() } else { s.split_once(' ').map_or(s.to_string(), |(a, b)| format!("{a}: {}", b.trim())) })
        .take(4)
        .collect::<Vec<_>>()
        .join("\n")
}

fn table(words: &str) -> std::result::Result<Table, String> {
    // Points such as "- Kenya: 12" are rows too.
    let rows: Vec<String> = words.lines().map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim()).filter(|l| !l.is_empty()).map(|l| if l.contains([',', ';', '\t', '|']) { l.to_string() } else { l.replacen(": ", ", ", 1) }).collect();
    let t = table::from_text("your table", &rows.join("\n"), Hints::default())?;
    if t.rows.len() < 2 || !t.columns.iter().any(|c| matches!(c.kind, table::Kind::Number | table::Kind::Percent)) { Err("I need at least two rows with a name and a number, one line each, such as Kenya, 12.".into()) } else { Ok(t) }
}

fn is_photo(m: &MediaItem) -> bool {
    m.kind == MediaKind::Image
}

/// A recording that was measured and holds nothing to hear.
fn silent(m: &MediaItem) -> bool {
    m.analysis.as_ref().and_then(|a| a.loudness).is_some_and(|l| l < -60.0)
}

/// Whether the first card of a part can be a photo alone, so photos can stand in for words.
fn shows_photos(r: &Recipe) -> bool {
    r.parts.iter().any(|p| p.cards.first().is_some_and(|c| c == "picture"))
}

/// A recipe that is nearly all talk works from the sound alone.
pub(super) fn heard_alone(r: &Recipe) -> bool {
    r.cut.as_ref().is_some_and(|c| c.talk >= 90.0)
}

pub(super) fn missing(p: &Project, r: &Recipe) -> Vec<String> {
    let any = |f: &dyn Fn(&MediaItem) -> bool| p.media.iter().any(|m| f(m));
    let spoken = |m: &MediaItem| m.transcript.as_ref().is_some_and(|t| !t.words.is_empty());
    // Over a sound without any picture a wave moves, and that needs no words.
    let waves = heard_alone(r) && !p.media.is_empty() && p.media.iter().all(|m| m.kind == MediaKind::Audio && !silent(m));
    r.needs
        .iter()
        .filter(|n| match n.as_str() {
            "footage" => !any(&|m| m.kind != MediaKind::Audio) && !waves && !(heard_alone(r) && any(&spoken)),
            "photos" => !any(&is_photo),
            "recording" | "sound" => !any(&|m| m.info.has_audio && !silent(m)),
            // A talk can be heard alone, with pictures or a wave over it. In any other film the people are seen.
            "speech" => !waves && !any(&|m| (m.kind != MediaKind::Audio || r.way() != Way::Cut || heard_alone(r)) && m.info.has_audio && spoken(m)),
            _ => false,
        })
        .cloned()
        .collect()
}

/// Whether something is missing without which the recipe cannot begin. Footage has an answer of its own.
pub(super) fn lacks(p: &Project, r: &Recipe, words: &str) -> bool {
    missing(p, r).iter().any(|n| matches!(n.as_str(), "photos" | "recording" | "sound" | "speech"))
        || r.needs.iter().any(|n| match n.as_str() {
            "words" => words.split_whitespace().count() < 2 && !(shows_photos(r) && p.media.iter().any(|m| is_photo(m))),
            "table" => words.trim().is_empty(),
            _ => false,
        })
}

pub(super) fn make(p: &Project, r: &Recipe, brief: &Brief, words: &str, shapes: &[[u32; 2]], tools: &dyn Toolbox) -> Result<Plan> {
    let (values, script) = fields(words);
    let usual = |b: &Brief| Brief { seconds: if b.seconds > 0.0 { b.seconds } else { r.seconds[1] }, script: if b.script.is_empty() { script.clone() } else { b.script.clone() }, ..b.clone() };
    let mut plan = match r.way() {
        Way::Template => {
            let t = r.template.as_ref().unwrap();
            let mut values = values;
            if !brief.title.trim().is_empty() && !values.iter().any(|v| v.0 == "title") {
                values.push(("title".into(), brief.title.trim().into()));
            }
            let filled = t.with.iter().all(|f| values.iter().any(|v| v.0 == *f));
            // The template has no place for sentences to say, so with a script the film is cut around them.
            if filled && usual(brief).script.trim().is_empty() || r.cut.is_none() {
                return template(p, r, &t.id, brief, values, tools);
            }
            let mut b = usual(&fitting(p, brief, r, &script));
            if let Some(h) = values.iter().find(|v| v.0 == "headline" || v.0 == "title") {
                b.title = h.1.clone();
            }
            b.facts = facts(words, false).0.into_iter().filter(|f| !matches!(f.0.as_str(), "Title" | "Color" | "Numbers" | "Show" | "Ticker" | "Ending")).collect();
            if !b.facts.iter().any(|f| f.0 == "Headline") && !b.title.trim().is_empty() {
                b.facts.insert(0, ("Headline".into(), b.title.trim().into()));
            }
            cut_from(p, r, &b, tools)?
        }
        Way::Cut if heard_alone(r) && !p.media.iter().any(|m| m.kind != MediaKind::Audio && (brief.media.is_empty() || brief.media.contains(&m.id))) => wave(p, brief, tools)?,
        Way::Cut => {
            let (given, script) = facts(words, !takes_words(r));
            let mut b = usual(&fitting(p, brief, r, &script));
            if brief.script.is_empty() {
                b.script = script;
            }
            if let Some(t) = given.iter().find(|f| f.0 == "Title").filter(|_| b.title.trim().is_empty()) {
                b.title = t.1.clone();
            }
            b.facts = given.into_iter().filter(|f| !matches!(f.0.as_str(), "Title" | "Color" | "Numbers" | "Ending")).chain(b.facts).collect();
            if heard_alone(r) {
                b.media = with_talk(p, &b);
                // Photos do not move their lips, so the words help.
                b.captions |= !p.media.iter().any(|m| m.kind != MediaKind::Audio && (b.media.is_empty() || b.media.contains(&m.id)) && m.transcript.as_ref().is_some_and(|t| !t.words.is_empty()));
            }
            cut_from(p, r, &b, tools)?
        }
        Way::Cards => cards(p, r, brief, words, shapes, tools)?,
        Way::Words => return Err(AiError::Invalid(format!("The recipe '{}' is written for an AI. Connect one, or choose another recipe.", r.name))),
    };
    // The length comes before what is said about every film of this kind.
    let first = usize::from(plan.warnings.first().is_some_and(|w| w.starts_with(crate::planners::cards::LENGTH)));
    if !r.hint.is_empty() && (r.way() == Way::Template || r.way() == Way::Cards && words.trim().is_empty()) {
        plan.warnings.insert(first, r.hint.clone());
    }
    if !r.says.is_empty() {
        plan.warnings.insert(first, r.says.clone());
    }
    if !r.kept_back.is_empty() {
        plan.warnings.insert(0, format!("This kind of film is not good enough yet: {}", r.kept_back));
    }
    Ok(plan)
}

/// Pictures to see, and what people say when that is only heard.
fn with_talk(p: &Project, b: &Brief) -> Vec<Id> {
    let talks = |m: &Arc<MediaItem>| m.info.has_audio && m.transcript.as_ref().is_some_and(|t| !t.words.is_empty());
    let chosen: Vec<&Arc<MediaItem>> = p.media.iter().filter(|m| b.media.is_empty() || b.media.contains(&m.id)).collect();
    if chosen.iter().any(|m| m.kind != MediaKind::Audio && talks(m)) {
        return b.media.clone();
    }
    // Photos were chosen, and the talk they go with was not named.
    p.media.iter().filter(|m| chosen.iter().any(|c| c.id == m.id && c.kind != MediaKind::Audio) || m.kind == MediaKind::Audio && talks(m) && b.music != Some(m.id)).map(|m| m.id).collect()
}

/// A talk without any picture: its strongest passage with a wave that moves to it.
fn wave(p: &Project, brief: &Brief, tools: &dyn Toolbox) -> Result<Plan> {
    let book = Book::built_in();
    let r = book.get("audiogram").ok_or_else(|| AiError::Failed("The recipe for an audiogram is missing.".into()))?;
    let mut plan = make(p, r, brief, "", &[], tools)?;
    plan.warnings.insert(0, "There is no picture, so a wave moves to the voice, and one passage is used. Add photos for a longer episode.".into());
    Ok(plan)
}

/// A length that nobody asked for is as long as the words need, or no longer than the footage lasts.
fn fitting(p: &Project, brief: &Brief, r: &Recipe, script: &str) -> Brief {
    if brief.seconds > 0.0 {
        return brief.clone();
    }
    if heard_alone(r) {
        let talk: f64 = p.media.iter().filter(|m| m.info.has_audio && m.transcript.as_ref().is_some_and(|t| !t.words.is_empty())).map(|m| m.info.duration).sum();
        return Brief { seconds: r.seconds[1].min((talk * 0.95 + 6.0).max(10.0)).round(), ..brief.clone() };
    }
    let said = if brief.script.is_empty() { script } else { &brief.script }.split_whitespace().count();
    if said > 0 && r.needs.iter().any(|n| n == "words") {
        return Brief { seconds: (said as f64 / 2.4 + 5.0).clamp(r.seconds[0], r.seconds[2]).round(), ..brief.clone() };
    }
    // A photo stands as long as a shot of this kind of film.
    let photo = r.cut.as_ref().map_or(4.0, |c| ((c.slow + c.fast) * 0.625).clamp(3.0, 6.0));
    let have: f64 = p.media.iter().filter(|m| m.kind != MediaKind::Audio && (brief.media.is_empty() || brief.media.contains(&m.id))).map(|m| if is_photo(m) { photo } else { m.info.duration }).sum();
    Brief { seconds: r.seconds[1].min((have * 0.8).max(6.0)).round(), ..brief.clone() }
}

fn in_order(p: &Project, chosen: &[Id]) -> Vec<Arc<MediaItem>> {
    let mut v: Vec<Arc<MediaItem>> = p.media.iter().filter(|m| is_photo(m) && m.waiting.is_none() && (chosen.is_empty() || chosen.contains(&m.id))).cloned().collect();
    // "slide 10" comes after "slide 9".
    let key = |s: &str| -> Vec<(u64, String)> {
        let mut out = vec![(0u64, String::new())];
        for c in s.to_lowercase().chars() {
            match (c.to_digit(10), out.last_mut().unwrap()) {
                (Some(d), l) if l.1.is_empty() => l.0 = l.0.saturating_mul(10).saturating_add(d as u64),
                (Some(d), _) => out.push((d as u64, String::new())),
                (None, l) => l.1.push(c),
            }
        }
        out
    };
    if chosen.is_empty() {
        v.sort_by_cached_key(|m| key(&m.name));
    }
    v
}

fn cards(p: &Project, r: &Recipe, brief: &Brief, words: &str, shapes: &[[u32; 2]], tools: &dyn Toolbox) -> Result<Plan> {
    let mut notes = vec![];
    // Words in quotes are the text, not also a name that stands before it.
    let bare = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let title = if bare(&brief.title) == bare(words) { "" } else { brief.title.trim() };
    let mut scenes: Vec<SceneCard> = vec![];
    let mut plain: Option<Vec<SceneCard>> = None;
    let opening = |scenes: &mut Vec<SceneCard>| {
        if !title.is_empty() {
            let shot = ShotCard { text: title.into(), body: Some(Body::Statement), ..Default::default() };
            scenes.push(SceneCard { name: "Opening".into(), words: vec![Said { text: title.into(), how: How::OnScreen, ..Default::default() }], shots: vec![shot], ..Default::default() });
        }
    };
    let wants_table = r.needs.iter().any(|n| n == "table");
    if wants_table {
        let t = table(words).map_err(AiError::Invalid)?;
        opening(&mut scenes);
        notes.extend(t.doubts.iter().take(5).cloned());
        let figures: Vec<String> = t.columns.iter().filter(|c| matches!(c.kind, table::Kind::Number | table::Kind::Percent)).map(|c| c.name.clone()).collect();
        // What is measured the same way stands in one chart, so that it can be compared.
        let mut groups: Vec<Vec<String>> = vec![];
        for name in &figures {
            let i = t.column(name).unwrap_or(0);
            let most = |i: usize| t.rows.iter().filter_map(|r| r.cells[i].value).fold(0.0, |a: f64, v| a.max(v.abs()));
            let near = |g: &Vec<String>| {
                let k = t.column(&g[0]).unwrap_or(0);
                let (a, b) = (&t.columns[i], &t.columns[k]);
                g.len() < 4 && a.unit == b.unit && a.kind == b.kind && measure(name) == measure(&g[0]) && (0.1..=10.0).contains(&(most(i) / most(k).max(1e-12)))
            };
            match groups.iter_mut().find(|g| near(g)) {
                Some(g) => g.push(name.clone()),
                None => groups.push(vec![name.clone()]),
            }
        }
        for group in groups.iter().take(6) {
            let name = group.join(" and ");
            let one = suit(&t, &Ask { columns: group.clone(), ..Default::default() }).map_err(AiError::Invalid)?;
            if group.len() > 1 {
                // Their names stand over the chart, each with its colour.
                let text = if title.is_empty() { if one.chart.title.is_empty() { name.clone() } else { one.chart.title.clone() } } else { title.to_string() };
                let read = (5.0 + 0.3 * (one.chart.labels.len() * group.len()) as f64).min(11.0);
                notes.extend(one.notes);
                let top = one.chart.series.iter().flat_map(|s| s.values.iter().enumerate().map(move |(i, v)| (s.name.clone(), i, *v))).max_by(|a, b| a.2.total_cmp(&b.2)).and_then(|(s, i, v)| Some((s, one.chart.labels.get(i).filter(|l| *l != "Others")?.clone(), format!("{}{}", shown(v), if one.chart.unit == "%" { "%" } else { "" }))));
                let mut shots = vec![ShotCard { text: text.clone(), seconds: read, body: Some(Body::Chart { chart: Chart { title: text.clone(), ..one.chart } }), ..Default::default() }];
                let mut said = vec![Said { text, ..Default::default() }];
                if let Some((series, label, value)) = top {
                    let text = format!("{series}, {label}: {value}");
                    shots.push(ShotCard { text: text.clone(), seconds: 3.5, body: Some(Body::Number { value, label: format!("{series}, {label}") }), ..Default::default() });
                    said.push(Said { text, how: How::OnScreen, ..Default::default() });
                }
                scenes.push(SceneCard { name: capital(&name), words: said, shots, ..Default::default() });
                continue;
            }
            let name = name.as_str();
            // The words over a chart say what is measured.
            let text = if one.chart.title.to_lowercase().contains(&name.to_lowercase()) { one.chart.title.clone() } else { format!("{}. {}", capital(name), one.chart.title) };
            let read = (4.0 + 0.4 * one.chart.labels.len() as f64).min(9.0);
            // The figure that stands out is said again, large.
            let top = one.chart.series.first().and_then(|s| {
                let i = (0..s.values.len()).filter(|i| one.chart.labels.get(*i).is_some_and(|l| l != "Others")).max_by(|a, b| s.values[*a].total_cmp(&s.values[*b]))?;
                Some((format!("{}{}", shown(s.values[i]), if one.chart.unit == "%" { "%" } else { "" }), one.chart.labels[i].clone()))
            });
            notes.extend(one.notes);
            let mut shots = vec![ShotCard { text: text.clone(), seconds: read, body: Some(Body::Chart { chart: Chart { title: text.clone(), ..one.chart } }), ..Default::default() }];
            let mut said = vec![Said { text, ..Default::default() }];
            if let Some((value, label)) = top {
                let text = format!("{label}: {value}");
                shots.push(ShotCard { text: text.clone(), seconds: 3.5, body: Some(Body::Number { value, label: capital(name) }), ..Default::default() });
                said.push(Said { text, how: How::OnScreen, ..Default::default() });
            }
            scenes.push(SceneCard { name: capital(name), words: said, shots, ..Default::default() });
        }
        if groups.len() > 6 {
            notes.push(format!("The table has {} columns with numbers. The first {} are shown.", figures.len(), groups.iter().take(6).map(Vec::len).sum::<usize>()));
        }
    } else if words.trim().is_empty() {
        opening(&mut scenes);
        for m in in_order(p, &brief.media) {
            let shot = ShotCard { seconds: SLIDE, body: Some(Body::Picture { media: Some(m.id), crop: None }), ..Default::default() };
            scenes.push(SceneCard { name: m.name.clone(), words: vec![Said { how: How::OnScreen, ..Default::default() }], shots: vec![shot], ..Default::default() });
        }
    } else {
        (scenes, notes) = write_cards(p, title, words)?;
        plain = Some(scenes.clone());
        // A heading is a card of its own.
        let heads: Vec<&str> = words.lines().filter_map(|l| l.trim().strip_prefix('#')).map(|l| l.trim_start_matches('#').trim()).collect();
        for s in scenes.iter_mut().filter(|s| heads.contains(&s.name.as_str()) && s.name != title && s.shots.first().is_some_and(|x| x.text != s.name)) {
            s.shots.insert(0, ShotCard { text: s.name.clone(), body: Some(Body::Statement), ..Default::default() });
            s.words.insert(0, Said { text: s.name.clone(), how: How::OnScreen, ..Default::default() });
        }
    }
    let s = p.active();
    // Words that move to music are not read out.
    let speak = !brief.script.is_empty() || !(wants_table || r.takes.iter().any(|t| t == "music") && !r.takes.iter().any(|t| t == "photos"));
    let mut b = CardBrief {
        title: title.into(),
        recipe: r.id.clone(),
        scenes,
        // The planner counts words, and a chart needs longer than its few words. A length without end gives every card the most air it may have.
        seconds: if brief.seconds > 0.0 { Some(brief.seconds) } else { wants_table.then_some(7200.0) },
        usual: (!wants_table).then_some(r.seconds[1]),
        speak,
        add_music: brief.add_music,
        sound_design: brief.sound_design,
        mood: brief.mood.or(r.mood),
        shapes: if shapes.is_empty() { vec![[s.settings.width, s.settings.height]] } else { shapes.to_vec() },
        seed: brief.seed,
        sketch: brief.sketch,
        ..Default::default()
    };
    let mut plan = match card_film(p, &b, tools) {
        // Cards for the headings can be what makes a script too long.
        Err(e) if e.to_string().contains("Make the film longer") => match plain.filter(|x| *x != b.scenes) {
            Some(x) => {
                b.scenes = x;
                notes.push("The headings have no card of their own, so that the film keeps to its length.".into());
                card_film(p, &b, tools).map_err(|_| e)?
            }
            None => return Err(e),
        },
        x => x?,
    };
    plan.title = format!("Make {}", r.called);
    if wants_table && brief.seconds <= 0.0 {
        if let Some(i) = plan.warnings.iter().position(|w| w.starts_with(crate::planners::cards::LENGTH)) {
            let w = plan.warnings.remove(i);
            plan.summary = plan.summary.replacen(&format!("{w} "), "", 1);
        }
    }
    plan.warnings.extend(notes);
    Ok(plan)
}

/// What a heading says it is measured in: "Rain in mm" and "Rain (mm)" both give "mm".
fn measure(name: &str) -> String {
    let low = name.trim().to_lowercase();
    let inside = low.split_once('(').and_then(|x| x.1.split_once(')')).map(|x| x.0.trim().to_string());
    inside.or_else(|| low.rsplit_once(" in ").map(|x| x.1.trim().to_string())).unwrap_or_default()
}

/// A figure as people read it: 12400 is 12,400.
fn shown(v: f64) -> String {
    let t = format!("{}", (v * 100.0).round() / 100.0);
    let (whole, part) = t.split_once('.').map_or((t.as_str(), ""), |(a, b)| (a, b));
    let digits = whole.trim_start_matches('-');
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) && digits.len() > 3 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out}{}{part}", if v < 0.0 { "-" } else { "" }, if part.is_empty() { "" } else { "." })
}

/// Fills in a film of the library. A field that nobody gave stays empty, so no example text gets into the film.
fn template(p: &Project, r: &Recipe, id: &str, brief: &Brief, given: Vec<(String, String)>, tools: &dyn Toolbox) -> Result<Plan> {
    let id = format!("template/{id}");
    let known = vv_library::fields(&id);
    let values: Vec<(String, String)> = known
        .iter()
        .map(|(key, _, usual)| {
            let v = given.iter().find(|g| g.0 == *key).map(|g| if key == "numbers" { numbers(&g.1) } else { g.1.clone() });
            // A colour is not a text, so the usual one may stay.
            (key.clone(), v.unwrap_or_else(|| if key.starts_with("color") { usual.clone() } else { String::new() }))
        })
        .collect();
    let says = |k: &str| values.iter().any(|v| v.0 == k && !v.1.is_empty());
    let mut d = Draft::new(p, format!("Make {}", r.called));
    d.warn(r.says.clone());
    let rate = p.active().settings.rate;
    let mut seen = p.clone();
    let mut media: Vec<Id> = vec![];
    let mut cut: Option<(Id, f64)> = None;
    let voice = r.needs.iter().any(|n| n == "sound" || n == "recording");
    let mut reason = String::new();
    if voice {
        let (m, from, to, why, note) = passage(p, brief, r, tools)?;
        d.warn(note);
        reason = why;
        // The template sees only the passage, and the clips are moved back to it below.
        let words = m.transcript.as_ref().map(|t| Transcript { words: t.words.iter().filter(|w| w.start >= from - 0.02 && w.end <= to + 0.02).map(|w| Word { start: (w.start - from).max(0.0), end: w.end - from, ..w.clone() }).collect(), ..Transcript::clone(t) });
        for x in seen.media.iter_mut().filter(|x| x.id == m.id) {
            let x = Arc::make_mut(x);
            x.info.duration = to - from;
            x.transcript = words.clone().map(Arc::new);
        }
        cut = Some((m.id, from));
        media.push(m.id);
        let photos: Vec<Id> = in_order(p, &brief.media).iter().map(|m| m.id).collect();
        if !brief.media.is_empty() || photos.len() == 1 {
            media.extend(photos.first());
        }
    } else if r.needs.iter().any(|n| n == "photos") {
        let all: Vec<Id> = in_order(p, &brief.media).iter().map(|m| m.id).collect();
        // The first photo stays for 5 seconds and the others for 4.2. The last line takes 4.5.
        let end = if says("ending") { 4.5 } else { 0.0 };
        let fits = if brief.seconds > 0.0 { (((brief.seconds - 5.0 - end) / 4.2).round() + 1.0).clamp(3.0, 60.0) as usize } else { 60 };
        if all.len() > fits {
            d.warn(format!("{fits} of {} photos fit, spread over all of them. Ask for a longer film to see more.", all.len()));
            media = (0..fits).map(|i| all[i * (all.len() - 1) / (fits - 1)]).collect();
        } else {
            if brief.seconds > 0.0 && all.len() + 1 < fits {
                d.warn(format!("There {} for {} of film, so it is shorter. Each stays for about four seconds.", if all.len() == 1 { "is 1 photo".into() } else { format!("are {} photos", all.len()) }, clock(brief.seconds)));
            }
            media = all;
        }
    } else {
        media = if brief.media.is_empty() { p.media.iter().filter(|m| m.kind != MediaKind::Audio && m.waiting.is_none()).map(|m| m.id).collect() } else { brief.media.clone() };
        // The strongest pictures come first, because a template has few places.
        let best = |id: &Id| p.media(*id).and_then(|m| m.analysis.as_ref()).map_or(0.4, |a| a.shots.iter().map(|s| s.score).fold(0.0, f32::max));
        if brief.media.is_empty() {
            media.sort_by(|a, b| best(b).total_cmp(&best(a)));
        }
    }
    let build = |project: &Project, media: &[Id]| vv_library::template(&id, project, media, &values).ok_or_else(|| AiError::Failed(format!("The template of '{}' could not be used.", r.name)));

    // The film without music tells how long the music has to be.
    if !voice {
        let own = brief.music.filter(|m| p.media(*m).is_some_and(|m| m.info.has_audio));
        if let Some(m) = own {
            media.push(m);
        } else if brief.add_music {
            let mut ed = Editor::new(p.clone());
            for c in build(p, &media)? {
                ed.apply(c).map_err(|e| AiError::Failed(e.to_string()))?;
            }
            let seconds = rate.seconds(ed.project().active().duration()) + 1.0;
            let request = AssetRequest::Music { spec: MusicSpec { mood: brief.mood.or(r.mood).unwrap_or(Mood::Uplifting), seconds, seed: brief.seed, ..Default::default() } };
            let sketched = if brief.sketch { tools.outline(&request).filter(|m| m.info.has_audio) } else { None };
            let item = match sketched {
                Some(m) => {
                    d.plan.later.push(Later::Asset { path: m.path.clone(), request });
                    Some(m)
                }
                None => tools.asset(&request).ok().filter(|m| m.info.has_audio && m.info.duration > 1.0),
            };
            match item {
                Some(m) => {
                    d.step("Make the music", "Original music that is free to use, as long as the film.", 0.85).required = true;
                    media.push(d.add_media(&m, None)?);
                }
                None => d.warn("No music could be made, so the film has none. Add your own."),
            }
        }
        seen = d.project.clone();
    }

    let name = capital(r.noun());
    let base = p.active().id;
    let (tag, ticker) = (given.iter().find(|g| g.0 == "tag").map(|g| g.1.as_str()), says("ticker"));
    d.step(format!("Build the {}", r.noun()), if reason.is_empty() { "Every picture and text stays editable.".to_string() } else { reason }, 0.85).required = true;
    for mut c in build(&seen, &media)? {
        if let (Command::AddClip { clip, .. }, Some((m, from))) = (&mut c, cut)
            && matches!(clip.content, Content::Media { media } if media == m)
        {
            clip.src_in += from;
        }
        if let Command::AddClip { clip, .. } = &mut c {
            untold(&seen, base, clip, tag);
        }
        d.run(c)?;
    }
    let seq = d.project.active().id;
    if !ticker {
        let bare: Vec<Id> = d.sequence(seq)?.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.made.as_ref().is_some_and(|m| m.asset == "title/news-ticker")).map(|c| c.id).collect();
        if !bare.is_empty() {
            d.run(Command::RemoveClips { ids: bare, ripple: false, linked: false })?;
        }
    }
    if known.iter().any(|f| f.0 == "ending") && !says("ending") {
        without_end(&mut d, seq)?;
    }
    sounds(&mut d, seq, brief.sound_design, tools)?;
    let s = d.sequence(seq)?;
    let total = s.duration();
    d.last().at = Some([0, total]);
    if s.audible_tracks().any(|t| !t.clips.is_empty()) {
        let gain = if brief.sketch {
            d.plan.later.push(Later::Loudness { sequence: seq });
            0.0
        } else {
            loudness_gain(&d.project, &s, tools)
        };
        d.step(format!("Set the loudness to {:.0} LUFS", check::TARGET), "The level web players expect, with a limiter against peaks.", 0.85).at = Some([0, total]);
        for (kind, params) in [("loudness", map([("target", check::TARGET.into()), ("gain", gain.into())])), ("limiter", map([("ceiling", (-1.0).into())]))] {
            d.run(Command::AddEffect { target: Target::Master { id: seq }, kind: kind.into(), params, index: None })?;
        }
    }
    let empty: Vec<String> = known.iter().filter(|f| !f.0.starts_with("color") && !says(&f.0)).map(|f| f.1.split(',').next().unwrap_or("").to_lowercase()).collect();
    if !empty.is_empty() {
        // With named fields the hint was needed only to get here.
        if r.template.as_ref().is_none_or(|t| t.with.is_empty()) {
            d.warn(r.hint.clone());
        }
        d.warn(format!("Left empty, because nobody said: {}.", empty.join(", ")));
    }
    let seen: HashSet<Id> = d.sequence(seq)?.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).filter_map(|c| if let Content::Media { media } = c.content { Some(media) } else { None }).collect();
    let pictures = seen.len();
    Ok(d.finish(format!("{name} of {} with {}. Everything stays editable.", clock(rate.seconds(total)), if voice { "a moving wave".into() } else { plural(pictures, "picture", "pictures") })))
}

/// The library writes "Breaking" and "Live" on its news titles. Nobody said that, so a plain word or the person's own stands there.
fn untold(p: &Project, seq: Id, clip: &mut NewClip, tag: Option<&str>) {
    let Some(made) = clip.made.clone().filter(|m| m.fields.contains_key("tag")) else { return };
    let plain = if made.asset == "title/live-location" { "From" } else { "News" };
    let with = |tag: Option<&str>| -> Vec<(String, String)> { made.fields.iter().map(|(k, v)| (k.clone(), tag.filter(|_| k == "tag").unwrap_or(v).to_string())).collect() };
    let values = with(Some(tag.unwrap_or(plain)));
    let i = made.layer.unwrap_or(0) as usize;
    let draw = |v: &[(String, String)]| vv_library::title(&made.asset, p, seq, made.frames, v).and_then(|l| l.into_iter().nth(i)).map(|l| l.clip);
    if let (Some(old), Some(mut new)) = (draw(&with(None)), draw(&values)) {
        new.start += clip.start - old.start;
        new.made = Some(Arc::new(Made { fields: values.into_iter().collect(), ..Made::clone(&made) }));
        *clip = new;
    }
}

/// Takes off the closing card when there is no last line for it.
fn without_end(d: &mut Draft, seq: Id) -> Result<()> {
    let s = d.sequence(seq)?;
    let end = s.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).filter(|c| matches!(c.content, Content::Media { .. })).map(|c| c.end()).max().unwrap_or(0);
    if end <= 0 {
        return Ok(());
    }
    let late: Vec<Id> = s.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).filter(|c| c.start >= end).map(|c| c.id).collect();
    if !late.is_empty() {
        d.run(Command::RemoveClips { ids: late, ripple: false, linked: false })?;
    }
    let long: Vec<(Id, i64)> = s.tracks_of(TrackKind::Audio).flat_map(|t| &t.clips).filter(|c| c.start < end && c.end() > end).map(|c| (c.id, c.start)).collect();
    for (id, _) in long {
        d.run(Command::Trim { id, edge: edit::Edge::End, to: end, ripple: false, linked: false })?;
    }
    Ok(())
}

/// Puts the sounds of a template where its markers ask for them. The markers go, also when there is no sound.
fn sounds(d: &mut Draft, seq: Id, wanted: bool, tools: &dyn Toolbox) -> Result<()> {
    let s = d.sequence(seq)?;
    let rate = s.settings.rate;
    let cues: Vec<(Id, i64, String)> = s.markers.iter().filter(|m| m.name.starts_with("Sound: ")).map(|m| (m.id, m.frame, m.note.clone())).collect();
    for (marker, frame, id) in cues {
        d.run(Command::RemoveMarker { id: marker })?;
        let Some(hit) = vv_library::asset(&id).map(|a| rate.frames(a.hit)).filter(|_| wanted) else { continue };
        let Ok(m) = tools.asset(&AssetRequest::Library { id }) else { continue };
        let (start, src_in) = ((frame - hit).max(0), rate.seconds((hit - frame).max(0)));
        let long = rate.frames(m.info.duration - src_in).min(s.duration() - start);
        if long < 1 {
            continue;
        }
        let media = d.add_media(&m, None)?;
        let free = d.sequence(seq)?.tracks_of(TrackKind::Audio).find(|t| !t.locked && t.is_free(start, start + long, &[])).map(|t| t.id);
        let track = match free {
            Some(t) => t,
            None => d.run(Command::AddTrack { sequence: seq, kind: TrackKind::Audio, name: Some("Sounds".into()), index: None, role: Some(TrackRole::Sound) })?.first(),
        };
        let clip = NewClip { src_in, duration: Some(long), ..NewClip::new(Content::Media { media }, start) };
        d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Strict })?;
    }
    Ok(())
}

/// The recording for an audiogram and its strongest passage, with the reason and what there is to say.
fn passage(p: &Project, brief: &Brief, r: &Recipe, tools: &dyn Toolbox) -> Result<(Arc<MediaItem>, f64, f64, String, String)> {
    let spoken = |m: &MediaItem| m.transcript.as_ref().is_some_and(|t| t.words.len() > 5);
    let song = |m: &MediaItem| m.kind == MediaKind::Audio && !spoken(m) && role_of(m, "", "") == Role::Music;
    let m = p
        .media
        .iter()
        .filter(|m| m.info.has_audio && !silent(m) && m.info.duration >= 2.0 && m.waiting.is_none() && (brief.media.is_empty() || brief.media.contains(&m.id) || !p.media.iter().any(|x| brief.media.contains(&x.id) && x.info.has_audio)))
        .max_by(|a, b| (spoken(a), !song(a), a.kind == MediaKind::Audio).cmp(&(spoken(b), !song(b), b.kind == MediaKind::Audio)).then(a.info.duration.total_cmp(&b.info.duration)))
        .cloned()
        .ok_or_else(|| AiError::Invalid(r.lacks.clone()))?;
    let whole = m.info.duration;
    let want = if brief.seconds > 0.0 { brief.seconds.clamp(5.0, r.seconds[2].min(90.0)) } else { r.seconds[1] };
    if whole <= want.max(if brief.seconds > 0.0 { 0.0 } else { r.seconds[2].min(90.0) }) {
        let note = if spoken(&m) { String::new() } else { "The words of this recording are not known yet, so there are no captions. Ask me to transcribe it first.".into() };
        return Ok((m, 0.0, whole, "The whole recording.".into(), note));
    }
    if !spoken(&m) {
        let note = "The words of this recording are not known yet, so this is its beginning, without captions. Transcribe it to get the strongest passage.".into();
        return Ok((m, 0.0, want, "The beginning of the recording.".into(), note));
    }
    let found = choose(passages(&heard(&m, tools), (want * 0.6).min(20.0), want), 1).into_iter().next();
    let (from, to, why) = found.map_or((0.0, want, String::new()), |b| ((b.start - 0.15).max(0.0), (b.end + 0.35).min(whole), b.reasons.join(", ")));
    let reason = format!("From {} to {}{}.", clock(from), clock(to), if why.is_empty() { String::new() } else { format!(": {why}") });
    Ok((m, from, to, reason, String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::words::{clauses, read};

    fn phrase(text: &str) -> Phrase {
        clauses(read(text, &HashSet::new())).into_iter().next().unwrap()
    }

    #[test]
    fn kinds_are_named_only_by_requests_for_a_new_film() {
        for (text, name) in [
            ("make a 30 second explainer about how rain forms", "explainer"),
            ("create a kinetic typography video", "kinetic_type"),
            ("tutorial video for my app, two minutes", "tutorial"),
            ("build a data story from my numbers", "data_story"),
            ("turn my notes into an explainer video", "explainer"),
            ("make a podcast clip", "audiogram"),
            ("make a podcast episode", "podcast"),
        ] {
            assert_eq!(recipe(&phrase(text), Book::built_in()).map(|r| r.id.as_str()), Some(name), "{text}");
        }
        for text in ["i need an animated story about a fox", "make a stop motion film with clay figures"] {
            assert_eq!(asked(&phrase(text)).map(|k| k.name), Some("an animated story"), "{text}");
        }
        for text in ["make the tutorial shorter", "add a title saying \"Explainer\"", "make a documentary about cartoons", "make it look like a cartoon", "add captions to the lecture", "make a film called The Lesson", "remove the replay", "turn the second clip into a cartoon"] {
            assert!(asked(&phrase(text)).is_none() && recipe(&phrase(text), Book::built_in()).is_none(), "{text}");
        }
    }

    #[test]
    fn the_subject_is_what_the_person_wrote() {
        let words = |id: &str| Book::built_in().get(id).unwrap().words.join("|");
        let k = &words("kinetic_type");
        assert_eq!(subject(&phrase("make a kinetic type video that says Hello world"), k), "Hello world");
        assert_eq!(subject(&phrase("make a kinetic type video saying \"Less is more\""), k), "Less is more");
        assert_eq!(subject(&phrase("make a 30 second explainer about how rain forms"), &words("explainer")), "How rain forms");
        assert_eq!(subject(&phrase("make an explainer"), &words("explainer")), "");
    }

    #[test]
    fn a_request_and_its_words_are_told_apart() {
        assert_eq!(apart("make an explainer: Rain falls. It is wet."), Some(("make an explainer", "Rain falls. It is wet.")));
        assert_eq!(apart("make an explainer\n\nRain falls."), Some(("make an explainer", "Rain falls.")));
        assert_eq!(apart("make a news report. Headline: Ferry stops, Place: Bergen"), Some(("make a news report.", "Headline: Ferry stops, Place: Bergen")));
        assert_eq!(apart("make a 1:30 explainer"), None);
    }

    #[test]
    fn fields_are_read_from_lines_and_the_rest_is_the_script() {
        let (f, rest) = fields("Headline: Ferry stops, Place: Bergen harbour, Reporter: Aiko Mori\nThe storm came at six.\nDetail: Until Thursday, at least");
        assert_eq!(f, [("headline", "Ferry stops"), ("place", "Bergen harbour"), ("name", "Aiko Mori"), ("detail", "Until Thursday, at least")].map(|(a, b)| (a.to_string(), b.to_string())));
        assert_eq!(rest, "The storm came at six.");
        assert_eq!(numbers("1200 guests, 14 talks"), "1200: guests\n14: talks");
        assert_eq!((shown(12400.0), shown(-1234567.5), shown(12.0)), ("12,400".into(), "-1,234,567.5".into(), "12".into()));
    }
}
