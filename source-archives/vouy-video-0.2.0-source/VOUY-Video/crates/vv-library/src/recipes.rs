//! Recipes: how a kind of film is made, as text files that a person can write.
//!
//! Lines of `name: value`, one line for each part of the film, and at the end free words for an AI. A recipe chooses lengths, cards,
//! transitions and texts from what the app has. It cannot allow anything: no spending, no sending, no voice and no wider hand-over.

use crate::{Kind, assets, search};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use vv_audio::synth::Mood;
use vv_core::registry;

/// A recipe is a page of text. Anything larger is something else.
const MOST_BYTES: u64 = 64 * 1024;
const MOST_FILES: usize = 300;
const MOST_PARTS: usize = 24;
/// Between the accents of a film that has none.
const NEVER: f64 = 1e9;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    #[default]
    BuiltIn,
    Own(PathBuf),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    Opening,
    Title,
    #[default]
    Story,
    Climax,
    Ending,
}

const ROLES: [(&str, Role); 5] = [("opening", Role::Opening), ("title", Role::Title), ("story", Role::Story), ("climax", Role::Climax), ("ending", Role::Ending)];

/// Plain words for a look, next to the ids of the library.
const LOOKS: [&str; 12] = ["cinematic", "documentary", "warm", "vintage", "moody", "clean", "vibrant", "noir", "dreamy", "neon", "cold", "pastel"];

/// The cards of a drawn film.
pub const CARDS: &[&str] = &["statement", "list", "step", "number", "quote", "compare", "chart", "picture", "map", "end"];

/// What a recipe can ask for.
pub const NEEDS: &[&str] = &["footage", "photos", "recording", "speech", "sound", "words", "table"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub name: String,
    pub role: Role,
    /// Percent of the film.
    pub share: f64,
    /// 0 calm, 1 busy.
    pub energy: f64,
    pub cards: Vec<String>,
    /// Words for the pictures that fit this part.
    pub look_for: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Ending {
    #[default]
    Title,
    None,
    Text(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Captions {
    #[default]
    ByShape,
    Plain,
    Bold,
}

/// How footage is cut.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    /// Seconds of a shot when it is calm and when it is busy.
    pub slow: f64,
    pub fast: f64,
    /// Percent of the film with people talking, and the seconds of one statement.
    pub talk: f64,
    pub bites: [f64; 2],
    /// Seconds between two statements.
    pub pause: f64,
    /// Seconds a speaker stays in the picture before a cutaway.
    pub hold: f64,
    /// Level of the sound that came with the pictures. None leaves it out.
    pub own_sound: Option<f64>,
    /// Level of the music while somebody talks, and in a film full of talk.
    pub under: f64,
    pub music: f64,
    /// How much shots keep the order they were recorded in, in percent.
    pub order: f64,
    pub between: Vec<(String, f64)>,
    pub accents: Vec<(String, f64)>,
    /// Seconds between two accents, and whether they stand in the calm parts.
    pub every: f64,
    pub calm_accents: bool,
    pub ramps: bool,
    /// Long fades at the start and the end.
    pub soft: bool,
    /// The climax starts with a plain cut.
    pub hard: bool,
    pub ending: Ending,
    pub captions: Captions,
    /// Large hits and risers instead of quiet ones.
    pub big: bool,
}

impl Default for Cut {
    fn default() -> Self {
        Cut {
            slow: 3.2,
            fast: 1.1,
            talk: 0.0,
            bites: [2.0, 8.0],
            pause: 1.4,
            hold: 4.0,
            own_sound: None,
            under: -12.0,
            music: 0.0,
            order: 50.0,
            between: vec![("cross_dissolve".into(), 0.8)],
            accents: vec![],
            every: NEVER,
            calm_accents: false,
            ramps: false,
            soft: true,
            hard: true,
            ending: Ending::Title,
            captions: Captions::ByShape,
            big: false,
        }
    }
}

/// A film of the library that a recipe calls, and the fields that must be filled before it does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Template {
    pub id: String,
    pub with: Vec<String>,
}

/// Something that the words for the AI leave open, as `{key|usual}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blank {
    pub key: String,
    pub needed: bool,
    pub about: String,
}

/// How a recipe makes a film without an AI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Cuts footage.
    Cut,
    /// Draws cards from words.
    Cards,
    /// Fills a film of the library.
    Template,
    /// Only tells an AI what to do.
    Words,
}

impl Way {
    pub fn id(self) -> &'static str {
        match self {
            Way::Cut => "footage",
            Way::Cards => "cards",
            Way::Template => "template",
            Way::Words => "an AI",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recipe {
    pub id: String,
    pub name: String,
    /// With its article, inside a sentence: "a wedding film".
    pub called: String,
    pub about: String,
    /// Phrases that ask for this kind of film.
    pub words: Vec<String>,
    /// Single words that only hint at it.
    pub also: Vec<String>,
    pub needs: Vec<String>,
    pub takes: Vec<String>,
    /// Least, usual and most seconds.
    pub seconds: [f64; 3],
    pub shapes: Vec<[u32; 2]>,
    pub mood: Option<Mood>,
    pub look: String,
    /// Whose titles it uses. Empty uses its own id.
    pub titles: String,
    pub ask: Vec<String>,
    pub blanks: Vec<Blank>,
    pub cut: Option<Cut>,
    pub template: Option<Template>,
    pub parts: Vec<Part>,
    pub checks: Vec<String>,
    /// Said first when a film is made: what the program cannot know.
    pub says: String,
    /// Said when the person gave less than the recipe can use.
    pub hint: String,
    /// Why the films of it are not good enough to offer. It still works when somebody asks for it. Empty for most.
    pub kept_back: String,
    /// Said when something needed is missing, with requests that help.
    pub lacks: String,
    pub offers: Vec<String>,
    /// Words for an AI.
    pub brief: String,
    pub origin: Origin,
}

impl Recipe {
    pub fn way(&self) -> Way {
        if self.template.is_some() {
            Way::Template
        } else if self.cut.is_some() {
            Way::Cut
        } else if self.parts.iter().any(|p| !p.cards.is_empty()) {
            Way::Cards
        } else {
            Way::Words
        }
    }

    pub fn is_own(&self) -> bool {
        self.origin != Origin::BuiltIn
    }

    /// The name inside a sentence: "wedding film".
    pub fn noun(&self) -> &str {
        let c = self.called.trim();
        c.strip_prefix("an ").or_else(|| c.strip_prefix("a ")).unwrap_or(c)
    }
}

/// Something that is wrong with a line of a file, counted from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub line: usize,
    pub text: String,
}

/// A file that cannot be used.
#[derive(Clone, Debug, PartialEq)]
pub struct Broken {
    pub name: String,
    pub path: PathBuf,
    pub faults: Vec<Fault>,
}

impl std::fmt::Display for Broken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", told(&self.name, &self.faults))
    }
}

/// "The recipe 'my-vlog' cannot be used. Line 9: 'share' is missing after 'part: Hook'."
pub fn told(name: &str, faults: &[Fault]) -> String {
    let list: Vec<String> = faults.iter().take(5).map(|f| if f.line == 0 { f.text.clone() } else { format!("Line {}: {}", f.line, f.text) }).collect();
    let more = if faults.len() > 5 { format!(" There are {} more.", faults.len() - 5) } else { String::new() };
    format!("The recipe '{name}' cannot be used. {}{more}", list.join(" "))
}

/// Ids treat a dash, a space and an underscore alike.
pub fn same_id(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.trim().to_lowercase().replace(['-', ' '], "_");
    plain(a) == plain(b)
}

const BUILT_IN: &[&str] = &[
    // The eight ways to cut footage come first, in the order that settles a draw between their words.
    include_str!("../data/recipes/documentary.recipe"),
    include_str!("../data/recipes/trailer.recipe"),
    include_str!("../data/recipes/vlog.recipe"),
    include_str!("../data/recipes/music_video.recipe"),
    include_str!("../data/recipes/social.recipe"),
    include_str!("../data/recipes/montage.recipe"),
    include_str!("../data/recipes/interview.recipe"),
    include_str!("../data/recipes/product.recipe"),
    include_str!("../data/recipes/explainer.recipe"),
    include_str!("../data/recipes/kinetic_type.recipe"),
    include_str!("../data/recipes/data_story.recipe"),
    include_str!("../data/recipes/tutorial.recipe"),
    include_str!("../data/recipes/lesson.recipe"),
    include_str!("../data/recipes/slides.recipe"),
    include_str!("../data/recipes/slideshow.recipe"),
    include_str!("../data/recipes/audiogram.recipe"),
    include_str!("../data/recipes/event.recipe"),
    include_str!("../data/recipes/news.recipe"),
    include_str!("../data/recipes/wedding.recipe"),
    include_str!("../data/recipes/sports.recipe"),
    include_str!("../data/recipes/property.recipe"),
    include_str!("../data/recipes/podcast.recipe"),
    include_str!("../data/recipes/gaming.recipe"),
    include_str!("../data/recipes/company.recipe"),
    include_str!("../data/recipes/advert.recipe"),
    include_str!("../data/recipes/narrated.recipe"),
    include_str!("../data/recipes/travel.recipe"),
    include_str!("../data/recipes/launch_video.recipe"),
    include_str!("../data/recipes/clean_interview.recipe"),
    include_str!("../data/recipes/social_cuts.recipe"),
    include_str!("../data/recipes/translate_captions.recipe"),
    include_str!("../data/recipes/finish_film.recipe"),
    include_str!("../data/recipes/direct_film.recipe"),
];

/// The text of every built-in recipe, as it is kept.
pub fn sources() -> &'static [&'static str] {
    BUILT_IN
}

// A test reads every one of them, so none is ever left out here.
static BOOK: LazyLock<Book> = LazyLock::new(|| Book { list: BUILT_IN.iter().filter_map(|t| read(t).ok()).map(|(r, _)| Arc::new(r)).collect(), ..Default::default() });

/// All recipes that can be used, own ones first.
#[derive(Clone, Debug, Default)]
pub struct Book {
    list: Vec<Arc<Recipe>>,
    pub broken: Vec<Broken>,
    /// What was changed while reading, such as shares that did not add up.
    pub notes: Vec<String>,
}

impl Book {
    pub fn built_in() -> &'static Book {
        &BOOK
    }

    /// The built-in recipes and the `.recipe` files of a folder. A file that cannot be read is left out and named.
    pub fn with(dir: &Path) -> Book {
        let mut book = BOOK.clone();
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "recipe")).collect();
        files.sort();
        let mut own: Vec<Arc<Recipe>> = vec![];
        for path in files.into_iter().take(MOST_FILES) {
            let name: String = path.file_stem().unwrap_or_default().to_string_lossy().chars().filter(|c| !c.is_control()).take(60).collect();
            let text = match std::fs::metadata(&path) {
                Ok(m) if m.is_file() && m.len() <= MOST_BYTES => std::fs::read_to_string(&path).map_err(|_| "This file is not plain text.".to_string()),
                Ok(_) => Err("A recipe is a text file of at most 64 KB.".into()),
                Err(e) => Err(format!("The file cannot be read: {e}.")),
            };
            let made = text.map_err(|text| vec![Fault { line: 0, text }]).and_then(|t| read(&t));
            match made {
                Ok((r, _)) if own.iter().any(|o| same_id(&o.id, &r.id)) => {
                    let text = format!("Another file is called '{}' already.", r.id);
                    book.broken.push(Broken { name, path, faults: vec![Fault { line: 1, text }] });
                }
                Ok((mut r, notes)) => {
                    book.notes.extend(notes.into_iter().map(|n| format!("{}: {n}", r.id)));
                    r.origin = Origin::Own(path);
                    own.push(Arc::new(r));
                }
                Err(faults) => book.broken.push(Broken { name, path, faults }),
            }
        }
        own.append(&mut book.list);
        book.list = own;
        book
    }

    /// Every recipe once. An own one hides the built-in one with its id.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<Recipe>> {
        self.list.iter().enumerate().filter(|(i, r)| !self.list[..*i].iter().any(|o| same_id(&o.id, &r.id))).map(|(_, r)| r)
    }

    pub fn get(&self, id: &str) -> Option<&Arc<Recipe>> {
        self.list.iter().find(|r| same_id(&r.id, id))
    }

    /// Ids whose letters come nearest.
    pub fn nearest(&self, id: &str) -> Vec<String> {
        near(id, self.iter().map(|r| r.id.as_str()))
    }
}

/// The recipe that a file of this name would stand in for.
pub fn hides(id: &str) -> Option<&'static Arc<Recipe>> {
    BOOK.get(id)
}

fn apart(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (last + usize::from(x != *y)).min(row[j] + 1).min(row[j + 1] + 1);
            last = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}

/// The three names that come nearest.
fn near<'a>(name: &str, all: impl Iterator<Item = &'a str>) -> Vec<String> {
    let name: String = name.to_lowercase().chars().take(60).collect();
    // A name that holds the word whole is nearer than its letters say.
    let far = |a: &str| if !name.is_empty() && a.contains(name.as_str()) { 1 } else { apart(&name, a) };
    let mut v: Vec<(usize, &str)> = all.map(|a| (far(a), a)).collect();
    v.sort();
    v.dedup();
    v.into_iter().take(3).map(|v| v.1.to_string()).collect()
}

fn nearest_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => format!(" The nearest is {a}."),
        [rest @ .., last] => format!(" The nearest are {} and {last}.", rest.join(", ")),
    }
}

const KEYS: &[&str] = &[
    "recipe", "name", "called", "about", "words", "also", "needs", "takes", "length", "shapes", "mood", "look", "titles", "ask", "blank", "template", "with", "shots", "talk", "pause", "hold", "own sound", "under speech", "music level", "order",
    "between parts", "accents", "every", "accents in", "ramps", "fades", "climax", "ending", "captions", "sounds", "part", "check", "says", "hint", "kept back", "lacks", "offer",
];
/// Of these there can be several lines.
const MANY: &[&str] = &["part", "check", "blank", "offer", "ask"];

const FOR_AI: &str = "for the AI:";

struct Reader {
    faults: Vec<Fault>,
    line: usize,
}

impl Reader {
    fn fault(&mut self, text: impl Into<String>) {
        self.faults.push(Fault { line: self.line, text: text.into() });
    }

    fn number(&mut self, key: &str, v: &str, low: f64, high: f64) -> Option<f64> {
        let v = v.trim();
        let digits = |t: &str| t.trim_end().ends_with(|c: char| c.is_ascii_digit());
        let v = ["%", "s", "dB"].iter().find_map(|unit| v.strip_suffix(unit).filter(|t| digits(t))).unwrap_or(v).trim();
        match v.parse::<f64>() {
            Ok(n) if n.is_finite() && (low..=high).contains(&n) => Some(n),
            Ok(_) => {
                self.fault(format!("'{key}' goes from {low} to {high}, and this says {}.", cut_short(v)));
                None
            }
            Err(_) => {
                self.fault(format!("'{key}' needs a number, and this says '{}'.", cut_short(v)));
                None
            }
        }
    }

    fn choice<'a, T: Copy>(&mut self, key: &str, v: &str, all: &'a [(&'a str, T)]) -> Option<T> {
        let found = all.iter().find(|a| a.0.eq_ignore_ascii_case(v.trim())).map(|a| a.1);
        if found.is_none() {
            let names: Vec<&str> = all.iter().map(|a| a.0).collect();
            self.fault(format!("'{key}' can be {}, and this says '{}'.", names.join(", "), cut_short(v)));
        }
        found
    }

    /// "whip 0.35, zoom_in 0.4", or "none".
    fn transitions(&mut self, key: &str, v: &str) -> Vec<(String, f64)> {
        let mut out = vec![];
        for one in list(v).into_iter().filter(|o| o != "none") {
            let (kind, secs) = one.rsplit_once(' ').unwrap_or((&one, ""));
            if registry::transition(kind).is_none() {
                let names = near(kind, registry::TRANSITIONS.iter().map(|t| t.kind));
                self.fault(format!("There is no transition '{}'.{}", cut_short(kind), nearest_names(&names)));
            } else if let Some(s) = self.number(key, secs, 0.05, 5.0) {
                out.push((kind.to_string(), s));
            }
        }
        out
    }
}

fn cut_short(s: &str) -> String {
    let t: String = s.chars().filter(|c| !c.is_control()).take(40).collect();
    if s.chars().count() > 40 { t + "…" } else { t }
}

fn list(v: &str) -> Vec<String> {
    v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

fn bars(v: &str) -> Vec<String> {
    v.split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Pieces that two spaces or more keep apart, so several short settings fit on one line.
fn pieces(line: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut from = 0;
    for (i, _) in line.match_indices("  ") {
        let rest = line[i..].trim_start();
        let key = rest.split_once(':').map(|(k, _)| k.trim());
        if i >= from && key.is_some_and(|k| KEYS.contains(&k)) {
            out.push(line[from..i].trim());
            from = line.len() - rest.len();
        }
    }
    out.push(line[from..].trim());
    out
}

fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.starts_with(|c: char| c.is_ascii_lowercase()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
}

/// Reads a recipe. Gives it with notes on what was set right, or every fault with its line.
pub fn read(text: &str) -> Result<(Recipe, Vec<String>), Vec<Fault>> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut r = Recipe { seconds: [10.0, 60.0, 7200.0], ..Default::default() };
    let mut cut = Cut::default();
    let mut at = Reader { faults: vec![], line: 0 };
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut offset = 0;
    for (i, raw) in text.split_inclusive('\n').enumerate() {
        at.line = i + 1;
        let line = raw.trim();
        offset += raw.len();
        if line.eq_ignore_ascii_case(FOR_AI) {
            r.brief = text[offset..].chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>().trim().to_string();
            break;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        for piece in pieces(line) {
            let Some((key, v)) = piece.split_once(':') else {
                at.fault(format!("A line needs a name and a colon, and this says '{}'.", cut_short(piece)));
                continue;
            };
            let (key, v) = (key.trim().to_lowercase(), v.trim());
            if !KEYS.contains(&key.as_str()) {
                let names = near(&key, KEYS.iter().copied());
                at.fault(format!("'{}' is not known here.{}", cut_short(&key), nearest_names(&names)));
                continue;
            }
            if !MANY.contains(&key.as_str())
                && let Some(first) = seen.insert(key.clone(), at.line)
            {
                at.fault(format!("'{key}' stands in line {first} already."));
                continue;
            }
            seen.entry(key.clone()).or_insert(at.line);
            if v.is_empty() {
                at.fault(format!("Nothing follows '{key}'."));
                continue;
            }
            header(&mut r, &mut cut, &mut at, &key, v);
        }
    }
    at.line = 1;
    for key in ["recipe", "name", "about"] {
        if !seen.contains_key(key) {
            at.fault(format!("'{key}' is missing."));
        }
    }
    if seen.contains_key("shots") {
        r.cut = Some(cut);
        for role in [Role::Story, Role::Climax, Role::Ending, Role::Opening] {
            if !r.parts.is_empty() && !r.parts.iter().any(|p| p.role == role) {
                let name = ROLES.iter().find(|x| x.1 == role).unwrap().0;
                at.line = seen["part"];
                at.fault(format!("A film cut from footage needs a part 'as {name}'."));
            }
        }
        if r.parts.is_empty() {
            at.fault("A film cut from footage needs its parts.");
        }
    } else {
        let lost = ["talk", "pause", "hold", "own sound", "under speech", "music level", "order", "between parts", "accents", "every", "accents in", "ramps", "fades", "climax", "ending", "captions", "sounds"];
        if let Some((k, l)) = lost.iter().find_map(|k| seen.get(*k).map(|l| (k, *l))) {
            at.line = l;
            at.fault(format!("'{k}' is for films cut from footage, and those need 'shots'."));
        }
    }
    if r.template.is_none() && let Some(l) = seen.get("with") {
        at.line = *l;
        at.fault("'with' names fields of a template, and there is no 'template'.");
    }
    if let (Some(t), Some(l)) = (&r.template, seen.get("with")) {
        let fields = crate::fields(&format!("template/{}", t.id));
        at.line = *l;
        for f in t.with.iter().filter(|f| !fields.iter().any(|x| x.0 == **f)) {
            let names = near(f, fields.iter().map(|x| x.0.as_str()));
            at.faults.push(Fault { line: at.line, text: format!("The template '{}' has no field '{}'.{}", t.id, cut_short(f), nearest_names(&names)) });
        }
    }
    if !at.faults.is_empty() {
        at.faults.sort_by_key(|f| f.line);
        return Err(at.faults);
    }
    if r.called.is_empty() {
        let n = r.name.to_lowercase();
        r.called = format!("{} {n}", if n.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" });
    }
    let mut notes = vec![];
    let sum: f64 = r.parts.iter().map(|p| p.share).sum();
    if !r.parts.is_empty() && (sum - 100.0).abs() > 0.01 {
        r.parts.iter_mut().for_each(|p| p.share *= 100.0 / sum);
        notes.push(format!("The shares of the parts add up to {}, so they were scaled to 100.", (sum * 100.0).round() / 100.0));
    }
    Ok((r, notes))
}

fn header(r: &mut Recipe, cut: &mut Cut, at: &mut Reader, key: &str, v: &str) {
    let yes = [("yes", true), ("no", false)];
    let clean = |v: &str, most: usize| -> String { v.chars().filter(|c| !c.is_control()).take(most).collect() };
    match key {
        "recipe" if valid_id(v) => r.id = v.into(),
        "recipe" => at.fault(format!("The id '{}' can have small letters, digits, - and _, and starts with a letter.", cut_short(v))),
        "name" => r.name = clean(v, 60),
        "called" => r.called = clean(v, 80),
        "about" => r.about = clean(v, 300),
        "words" => r.words = bars(&v.to_lowercase()),
        "also" => r.also = v.to_lowercase().split_whitespace().map(String::from).collect(),
        "needs" => {
            for n in list(v) {
                if NEEDS.contains(&n.as_str()) {
                    r.needs.push(n);
                } else {
                    at.fault(format!("A recipe can need {}, and this says '{}'.", NEEDS.join(", "), cut_short(&n)));
                }
            }
        }
        "takes" => r.takes = list(&clean(v, 300)),
        "length" => {
            let t = v.replace(['(', ')'], " ").replace(" to ", " ");
            let n: Vec<f64> = t.split_whitespace().filter_map(|x| x.parse().ok()).filter(|x: &f64| x.is_finite()).collect();
            match n[..] {
                [usual, least, most] if 1.0 <= least && least <= usual && usual <= most && most <= 14400.0 => r.seconds = [least, usual, most],
                _ => at.fault(format!("'length' looks like '60 (30 to 180)' in seconds, and this says '{}'.", cut_short(v))),
            }
        }
        "shapes" => {
            for s in list(v) {
                match s.split_once(':').map(|(a, b)| (a.trim().parse::<u32>(), b.trim().parse::<u32>())) {
                    Some((Ok(a), Ok(b))) if (1..=100).contains(&a) && (1..=100).contains(&b) => r.shapes.push([a, b]),
                    _ => at.fault(format!("A shape looks like 16:9, and this says '{}'.", cut_short(&s))),
                }
            }
        }
        "mood" => {
            let all: Vec<(String, Mood)> = Mood::ALL.iter().map(|m| (mood_id(*m), *m)).collect();
            let all: Vec<(&str, Mood)> = all.iter().map(|m| (m.0.as_str(), m.1)).collect();
            r.mood = at.choice(key, v, &all);
        }
        "look" => {
            let ids = || assets().iter().filter(|a| a.kind == Kind::Look).map(|a| a.id.trim_start_matches("look/")).chain(LOOKS);
            if v != "none" && !ids().any(|i| i == v) {
                let names = near(v, ids());
                at.fault(format!("There is no look '{}'.{}", cut_short(v), nearest_names(&names)));
            }
            r.look = v.into();
        }
        "titles" => {
            let short = |s: &str| s.replace('_', " ");
            if search(Some(Kind::Title), &short(v)).is_empty() && !BUILT_IN.iter().any(|b| b.lines().next().and_then(|l| l.split_once(':')).is_some_and(|l| same_id(l.1, v))) {
                let names = near(v, assets().iter().filter(|a| a.kind == Kind::Title).map(|a| a.id.trim_start_matches("title/")));
                at.fault(format!("There are no titles for '{}'.{}", cut_short(v), nearest_names(&names)));
            }
            r.titles = v.into();
        }
        "ask" => r.ask.extend(bars(&clean(v, 600))),
        "blank" => {
            let p = bars(v);
            match &p[..] {
                [k, about] if valid_id(k) => r.blanks.push(Blank { key: k.clone(), needed: false, about: clean(about, 200) }),
                [k, n, about] if valid_id(k) && n == "needed" => r.blanks.push(Blank { key: k.clone(), needed: true, about: clean(about, 200) }),
                _ => at.fault("'blank' looks like 'product | needed | Name of the product'."),
            }
        }
        "template" => {
            if crate::asset(&format!("template/{v}")).is_none() {
                let names = near(v, assets().iter().filter(|a| a.kind == Kind::Template).map(|a| a.id.trim_start_matches("template/")));
                at.fault(format!("There is no template '{}'.{}", cut_short(v), nearest_names(&names)));
            }
            r.template.get_or_insert_default().id = v.into();
        }
        "with" => match &mut r.template {
            Some(t) => t.with = list(v),
            None => at.fault("'with' stands after 'template'."),
        },
        "shots" => {
            // "6.2 calm, 2.6 busy"
            let p = list(v);
            let one = |word: &str| p.iter().find_map(|x| x.strip_suffix(word)).map(|x| x.trim().to_string());
            match (one("calm"), one("busy")) {
                (Some(a), Some(b)) => {
                    cut.slow = at.number(key, &a, 0.2, 120.0).unwrap_or(cut.slow);
                    cut.fast = at.number(key, &b, 0.2, 120.0).unwrap_or(cut.fast);
                    if cut.fast > cut.slow {
                        at.fault("Busy shots are shorter than calm ones, and here they are longer.");
                    }
                }
                _ => at.fault(format!("'shots' looks like '6 calm, 2 busy' in seconds, and this says '{}'.", cut_short(v))),
            }
        }
        "talk" => {
            // "45, statements 3 to 14"
            let (share, len) = v.split_once(',').unwrap_or((v, ""));
            cut.talk = at.number(key, share, 0.0, 100.0).unwrap_or(0.0);
            if let Some((a, b)) = len.trim().strip_prefix("statements").and_then(|l| l.split_once(" to ")) {
                if let (Some(a), Some(b)) = (at.number(key, a, 0.5, 600.0), at.number(key, b, 0.5, 600.0)) {
                    cut.bites = [a.min(b), a.max(b)];
                }
            } else if !len.is_empty() {
                at.fault("'talk' looks like '45, statements 3 to 14': percent of the film, and seconds.");
            }
        }
        "pause" => cut.pause = at.number(key, v, 0.0, 60.0).unwrap_or(cut.pause),
        "hold" => cut.hold = at.number(key, v, 0.5, 600.0).unwrap_or(cut.hold),
        "own sound" => cut.own_sound = if v == "none" { None } else { at.number(key, v, -60.0, 6.0) },
        "under speech" => cut.under = at.number(key, v, -60.0, 0.0).unwrap_or(cut.under),
        "music level" => cut.music = at.number(key, v, -60.0, 6.0).unwrap_or(cut.music),
        "order" => cut.order = at.number(key, v, 0.0, 100.0).unwrap_or(cut.order),
        "between parts" => {
            let t = at.transitions(key, v);
            if t.is_empty() && v == "none" {
                at.fault("There has to be at least one transition between parts. Take cross_dissolve for a quiet one.");
            }
            cut.between = t;
        }
        "accents" => cut.accents = at.transitions(key, v),
        "every" => cut.every = at.number(key, v, 1.0, NEVER).unwrap_or(cut.every),
        "accents in" => cut.calm_accents = at.choice(key, v, &[("calm parts", true), ("busy parts", false)]).unwrap_or(false),
        "ramps" => cut.ramps = at.choice(key, v, &yes).unwrap_or(false),
        "fades" => cut.soft = at.choice(key, v, &[("long", true), ("short", false)]).unwrap_or(true),
        "climax" => cut.hard = at.choice(key, v, &[("plain cut", true), ("transition", false)]).unwrap_or(true),
        "ending" => {
            cut.ending = match v {
                "title" => Ending::Title,
                "none" => Ending::None,
                t => Ending::Text(clean(t.trim_matches('"'), 80)),
            }
        }
        "captions" => cut.captions = at.choice(key, v, &[("by shape", Captions::ByShape), ("plain", Captions::Plain), ("bold", Captions::Bold)]).unwrap_or_default(),
        "sounds" => cut.big = at.choice(key, v, &[("large", true), ("quiet", false)]).unwrap_or(false),
        "part" => part(r, at, v),
        "check" => r.checks.push(clean(v, 200)),
        "says" => r.says = clean(v, 400),
        "hint" => r.hint = clean(v, 400),
        "kept back" => r.kept_back = clean(v, 300),
        "lacks" => r.lacks = clean(v, 400),
        "offer" => r.offers.push(clean(v, 200)),
        _ => {}
    }
}

/// "Hook  as opening  share 10  energy 0.6  cards statement, number  look for face, hand"
fn part(r: &mut Recipe, at: &mut Reader, v: &str) {
    if r.parts.len() >= MOST_PARTS {
        return at.fault(format!("A recipe has at most {MOST_PARTS} parts."));
    }
    let mut it = v.split("  ").map(str::trim).filter(|s| !s.is_empty());
    let name = cut_short(it.next().unwrap_or_default());
    let mut p = Part { name: name.clone(), energy: 0.5, ..Default::default() };
    let mut share = false;
    let words = ["as", "share", "energy", "cards", "look for"];
    if words.iter().any(|w| name.contains(&format!(" {w} "))) {
        return at.fault(format!("Keep the settings of 'part: {name}' apart with two spaces."));
    }
    for s in it {
        let Some((w, rest)) = words.iter().find_map(|w| s.strip_prefix(w).filter(|r| r.starts_with(' ')).map(|r| (*w, r.trim()))) else {
            at.fault(format!("A part can have {}, and this says '{}'.", words.join(", "), cut_short(s)));
            continue;
        };
        match w {
            "as" => p.role = at.choice("as", rest, &ROLES).unwrap_or_default(),
            "share" => {
                share = true;
                p.share = at.number("share", rest, 0.5, 100.0).unwrap_or(1.0);
            }
            "energy" => p.energy = at.number("energy", rest, 0.0, 1.0).unwrap_or(0.5),
            "cards" => {
                for c in list(rest) {
                    if CARDS.contains(&c.as_str()) {
                        p.cards.push(c);
                    } else {
                        at.fault(format!("There is no card '{}'.{}", cut_short(&c), nearest_names(&near(&c, CARDS.iter().copied()))));
                    }
                }
            }
            _ => p.look_for = list(&rest.to_lowercase()),
        }
    }
    if !share {
        at.fault(format!("'share' is missing after 'part: {name}'."));
    }
    r.parts.push(p);
}

fn mood_id(m: Mood) -> String {
    serde_json::to_value(m).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

/// The recipe as a file. Reading it again gives the same recipe.
pub fn write(r: &Recipe) -> String {
    let mut t = String::new();
    let mut line = |key: &str, v: String| {
        if !v.is_empty() {
            t.push_str(&format!("{key}: {v}\n"));
        }
    };
    let kinds = |v: &[(String, f64)]| if v.is_empty() { "none".to_string() } else { v.iter().map(|(k, s)| format!("{k} {s}")).collect::<Vec<_>>().join(", ") };
    line("recipe", r.id.clone());
    line("name", r.name.clone());
    line("called", r.called.clone());
    line("about", r.about.clone());
    line("words", r.words.join(" | "));
    line("also", r.also.join(" "));
    line("needs", r.needs.join(", "));
    line("takes", r.takes.join(", "));
    line("length", format!("{} ({} to {})", r.seconds[1], r.seconds[0], r.seconds[2]));
    line("shapes", r.shapes.iter().map(|[a, b]| format!("{a}:{b}")).collect::<Vec<_>>().join(", "));
    line("mood", r.mood.map(mood_id).unwrap_or_default());
    line("look", r.look.clone());
    line("titles", r.titles.clone());
    r.ask.iter().for_each(|a| line("ask", a.clone()));
    r.blanks.iter().for_each(|b| line("blank", if b.needed { format!("{} | needed | {}", b.key, b.about) } else { format!("{} | {}", b.key, b.about) }));
    line("says", r.says.clone());
    line("hint", r.hint.clone());
    line("kept back", r.kept_back.clone());
    line("lacks", r.lacks.clone());
    r.offers.iter().for_each(|o| line("offer", o.clone()));
    if let Some(m) = &r.template {
        line("template", m.id.clone());
        line("with", m.with.join(", "));
    }
    if let Some(c) = &r.cut {
        line("shots", format!("{} calm, {} busy", c.slow, c.fast));
        line("talk", format!("{}, statements {} to {}", c.talk, c.bites[0], c.bites[1]));
        line("pause", c.pause.to_string());
        line("hold", c.hold.to_string());
        line("own sound", c.own_sound.map_or("none".into(), |v| v.to_string()));
        line("under speech", c.under.to_string());
        line("music level", c.music.to_string());
        line("order", c.order.to_string());
        line("between parts", kinds(&c.between));
        line("accents", kinds(&c.accents));
        if c.every < NEVER {
            line("every", c.every.to_string());
        }
        line("accents in", if c.calm_accents { "calm parts" } else { "busy parts" }.into());
        line("ramps", if c.ramps { "yes" } else { "no" }.into());
        line("fades", if c.soft { "long" } else { "short" }.into());
        line("climax", if c.hard { "plain cut" } else { "transition" }.into());
        line(
            "ending",
            match &c.ending {
                Ending::Title => "title".into(),
                Ending::None => "none".into(),
                Ending::Text(t) => format!("\"{t}\""),
            },
        );
        line("captions", match c.captions { Captions::ByShape => "by shape", Captions::Plain => "plain", Captions::Bold => "bold" }.into());
        line("sounds", if c.big { "large" } else { "quiet" }.into());
    }
    for p in &r.parts {
        let mut v = p.name.clone();
        if r.cut.is_some() || p.role != Role::Story {
            v.push_str(&format!("  as {}", ROLES.iter().find(|x| x.1 == p.role).unwrap().0));
        }
        v.push_str(&format!("  share {}  energy {}", p.share, p.energy));
        if !p.cards.is_empty() {
            v.push_str(&format!("  cards {}", p.cards.join(", ")));
        }
        if !p.look_for.is_empty() {
            v.push_str(&format!("  look for {}", p.look_for.join(", ")));
        }
        line("part", v);
    }
    r.checks.iter().for_each(|c| line("check", c.clone()));
    if !r.brief.is_empty() {
        t.push_str(&format!("\n{FOR_AI}\n{}\n", r.brief));
    }
    t
}

/// The words for an AI with its blanks filled in. A blank without a value takes what stands after its bar.
pub fn fill(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('}') else {
            rest = &rest[i..];
            break;
        };
        let (key, usual) = rest[i + 1..i + j].split_once('|').unwrap_or((&rest[i + 1..i + j], ""));
        out.push_str(&value(key).filter(|v| !v.trim().is_empty()).unwrap_or_else(|| usual.to_string()));
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}
