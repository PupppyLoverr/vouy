//! From a typed request to clean clauses: numbers with units, quoted text, corrected spelling, one verb each.

use crate::planners::text::{group_of, letters_apart, stem};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Word,
    Quote,
    /// A length in seconds.
    Time(f64),
    /// A place such as 0:10, in seconds.
    Clock(f64),
    Frames(f64),
    Num(f64),
    Percent(f64),
    Factor(f64),
    Decibel(f64),
    Fps(f64),
    Bpm(f64),
    Ratio(f64, f64),
    Size(u32, u32),
    Pixels(f64),
    Degrees(f64),
    Ordinal(usize),
    /// A comma or the end of a sentence.
    Sep(char),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tok {
    /// Stem for words, `#` for quotes and numbers.
    pub w: String,
    /// Lower case, corrected.
    pub low: String,
    /// As typed.
    pub raw: String,
    pub kind: Kind,
}

impl Tok {
    fn new(low: &str, raw: &str, kind: Kind) -> Self {
        let w = if matches!(kind, Kind::Word | Kind::Ordinal(_)) { stem(low) } else { "#".into() };
        Tok { w, low: low.into(), raw: raw.into(), kind }
    }
    pub fn is(&self, words: &str) -> bool {
        matches!(self.kind, Kind::Word | Kind::Ordinal(_)) && words.split('|').any(|x| x == self.low || stem(x) == self.w)
    }
}

/// One thing to do.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Phrase {
    pub toks: Vec<Tok>,
    /// The verb came from the clause before.
    pub inherited: bool,
}

impl Phrase {
    /// Where one of `a|b c|d` stands, as whole words in any form.
    pub fn find(&self, alternatives: &str) -> Option<std::ops::Range<usize>> {
        self.find_from(alternatives, 0)
    }

    pub fn find_from(&self, alternatives: &str, from: usize) -> Option<std::ops::Range<usize>> {
        let mut best: Option<std::ops::Range<usize>> = None;
        for alt in alternatives.split('|') {
            let words: Vec<(String, &str)> = alt.split_whitespace().map(|w| (stem(w), w)).collect();
            if words.is_empty() || words.len() > self.toks.len() {
                continue;
            }
            for i in from..=self.toks.len() - words.len() {
                if words.iter().zip(&self.toks[i..]).all(|((s, w), t)| matches!(t.kind, Kind::Word | Kind::Ordinal(_)) && (*w == t.low || *s == t.w)) {
                    if best.as_ref().is_none_or(|b| i < b.start || i == b.start && words.len() > b.len()) {
                        best = Some(i..i + words.len());
                    }
                    break;
                }
            }
        }
        best
    }

    pub fn has(&self, alternatives: &str) -> bool {
        self.find(alternatives).is_some()
    }

    /// One of these words exactly as said, so that "clips" is not "clip".
    pub fn word(&self, words: &str) -> bool {
        self.toks.iter().any(|t| t.kind == Kind::Word && words.split('|').any(|w| w == t.low))
    }

    pub fn starts(&self, alternatives: &str) -> bool {
        self.find(alternatives).is_some_and(|r| r.start == 0)
    }

    pub fn quotes(&self) -> Vec<&str> {
        self.toks.iter().filter(|t| t.kind == Kind::Quote).map(|t| t.raw.as_str()).collect()
    }

    pub fn first<T>(&self, f: impl Fn(Kind) -> Option<T>) -> Option<T> {
        self.toks.iter().find_map(|t| f(t.kind))
    }

    /// Lengths, in seconds.
    pub fn length(&self, fps: f64) -> Option<f64> {
        self.first(|k| length(k, fps))
    }

    pub fn number(&self) -> Option<f64> {
        self.first(|k| if let Kind::Num(n) = k { Some(n) } else { None })
    }

    pub fn percent(&self) -> Option<f64> {
        self.first(|k| if let Kind::Percent(n) = k { Some(n) } else { None })
    }

    /// Without some words.
    pub fn skip(&self, words: &str) -> Phrase {
        Phrase { toks: self.toks.iter().filter(|t| !t.is(words)).cloned().collect(), inherited: self.inherited }
    }

    /// As typed.
    pub fn raw(&self) -> String {
        raw(&self.toks)
    }
}

pub(super) fn length(k: Kind, fps: f64) -> Option<f64> {
    match k {
        Kind::Time(s) => Some(s),
        Kind::Frames(f) => Some(f / fps),
        _ => None,
    }
}

pub(super) fn raw(toks: &[Tok]) -> String {
    let mut s = String::new();
    for t in toks {
        if !s.is_empty() && !matches!(t.kind, Kind::Sep(_)) {
            s.push(' ');
        }
        s.push_str(&t.raw);
    }
    s
}

/// Words that start a new request.
const VERBS: &str = "add make cut remove delete put insert place set change turn mute unmute split trim shorten lengthen extend speed slow fade zoom move swap reverse rotate flip crop apply give create build generate \
    find get show use replace play stabilize sharpen blur color grade match fix clean sync switch raise lower increase decrease reduce boost duck normalize export render save duplicate copy repeat loop freeze group ungroup link \
    unlink detach separate extract keep take drop pull push bring start end finish close fill check look caption subtitle transcribe write name rename call animate slide spin shake enhance improve denoise convert resize reframe \
    scale enlarge shrink hide unhide enable disable undo redo select deselect mark tag isolate brighten darken warm cool saturate desaturate layer overlay mix master level pan silence tighten polish storyboard edit \
    nest unnest lift pitch narrate say speak read swell mirror align center position punch focus follow track clear erase wipe dissolve transition crossfade go give introduce select";

const FILLERS: &str = "please pls can could would you i want need like id lets let just now also then and maybe kindly hey hi hello ok okay so well actually really finally first next afterwards but plus to me us we try go ahead";

/// Words people use in requests. Order decides between equally near words.
const VOCABULARY: &str = "brightest generator glide grab shortest shown clip clips video videos music title titles caption captions subtitle subtitles transition transitions effect effects silence silences sound sounds audio volume speed second seconds minute minutes \
    frame frames shot shots scene scenes cut cuts trim split delete remove add make fade zoom music voice voiceover narration interview speech speaker text texts font color colors bright brighter brightness brighten dark darker darken warm \
    warmer cool cooler cold contrast saturation saturated desaturate saturate exposure highlights shadows temperature sharp sharper sharpen blur blurry blurred vignette grain cinematic documentary trailer vlog montage \
    film movie story storyboard script emotional uplifting tense calm electronic corporate playful epic happy sad upbeat relaxing beat beats rhythm highlight highlights moment moments best short shorts vertical horizontal portrait landscape square \
    reverse reversed backwards rotate flip mirror crop freeze slow slower fast faster motion smooth smoothly stabilize shaky steady background green screen chroma key opacity transparent position corner picture \
    between before after from until start beginning end ending first last middle whole entire every everything everywhere selected marker markers chapter chapters playhead timeline sequence track tracks volume louder quieter loud quiet mute unmute noise \
    reduction reverb echo pitch equalizer compressor limiter loudness normalize ducking duck export youtube instagram tiktok reels resolution quality format settings aspect ratio rate widescreen dissolve crossfade wipe slide push whip flash glitch \
    burn light leak flare shake spin pixelate mosaic vintage retro noir dreamy neon moody clean vibrant pastel look looks grade grading filter filters lut template animation animate typewriter bounce karaoke style styles bold yellow white \
    black red blue orange purple pink golden size bigger smaller larger lower third thirds countdown counter progress particles snow rain confetti starfield gradient circle rectangle arrow waveform visualizer whoosh impact riser ambience ambient applause \
    photo photos image images footage camera cameras angle angles multicam switch match matching gap gaps jump filler fillers pause pauses awkward breath retake retakes mistake mistakes sentence word words broll cutaway cutaways overlay \
    duplicate repeat loop replace swap move group ungroup detach separate link unlink nest compound increase decrease lower raise reduce boost percent degrees slightly more less much little minutes hours half twice double triple length duration shorten \
    longer shorter extend original loop professional sound design project check problems issues mistakes render letterbox bars rounded border shadow outline glow emboss halftone cartoon kaleidoscope fisheye ripple wave turbulence \
    subject person face faces detect blurring censor hide show logo watermark sticker emoji description summary help undo redo thumbnail chapter normal original reset default intro outro voice enhance denoise hum hiss sibilance telephone \
    lofi trailer generate create insert place apply change convert turn vertical reframe resize widen narrow center left right top bottom above below behind front layer";

/// Ordinary words that must not be bent into commands.
const COMMON: &str = "a an the and or but if so as at by for in into of off on onto out over per than that this these those to too up down with without within it its is are was were be been am i you he she we they my your our his her their me us him them \
    not no yes all any both each few many most much more less some such only own same other another one ones two three four five six seven eight nine ten can could may might must shall should will would do does did done have has had get got give go goes \
    going gone come came take took put let want need like love know think see saw seen say says said saying tell told ask call called named name please thanks just very really quite rather also again back here there where when while what which who whose \
    whom why how now today tomorrow yesterday day days week month year time times always never often once about around across against along among because below beside besides during except near since through throughout toward under upon via \
    good better great nice cool bad worse worst new old young big small long tall high low deep wide thin thick full empty open closed easy hard soft loud right wrong left next previous early late later soon fast quick slowly quickly gentle gently \
    people person man men woman women boy girl child children kid kids baby friend family mother father brother sister wife husband guy guys group team company house home room door window table chair kitchen bed bathroom garden street road car bus \
    train plane boat ship bike city town village country world earth sea ocean beach reach coast lake river mountain hill forest tree flower grass sky sun moon star cloud snow storm wind fire water ice food bread coffee tea drink dog cat bird horse \
    fish animal book page paper pen school student teacher class work job office computer phone money shop store market bank hospital doctor church hotel restaurant park game sport ball football guitar piano song dance party wedding birthday holiday \
    summer winter spring autumn morning evening night trip travel journey life death heart mind body head hair eye eyes ear nose mouth hand hands arm leg foot feet walk walking run running jump sit stand sleep eat eating swim drive driving fly \
    ride play playing work working talk talking speak speaking listen hear watch read write writing sing cook buy sell pay build open close begin stop wait meet help hope feel find found lose lost keep hold bring carry send follow lead \
    form bleach beach peach real reel meal deal sale safe same sand send sent band bend mode mood more most move mine mind wine line lines live love hello world welcome bye amazing awesome beautiful gorgeous lovely pretty epic funny serious simple \
    dynamic energetic smooth strong weak heavy bit lot lots little slight whole part parts piece pieces place point side area item thing things stuff kind type sort way idea style feature look feel mean means order instead between everybody everyone \
    someone something anything nothing nobody anybody because than rest total amount number version draft final test example mark tag bin folder file files import save drone aerial wide close closeup detail product customer brand logo client launch \
    tour guide lesson course episode season series part news report review interview wear warn worn born burn turn learn earn blue clue glue plate plot slot shot shut show slow flow blow grow brow crow snow know known own town gown down dawn lawn \
    clear clean clan plan plain plane planet panel channel tunnel funnel spin skin thin twin win wind find kind blind friend trend spend mend bend lend tend send send her here hair fair pair chair share spare scare square stare stair staff stage state \
    three free tree true blue tone tune zone bone alone phone stone store score core more shore short sport port sort fort force forth north south east west";

/// Ordinary words that are only one letter away from a word above.
const NEAR: &str = "affect aloud apple atmosphere audience bare base bash batch being belt beta bitter blank blink blood bluer bolder bolt boom boring boss bottle brain bunny bury butter care catch cattle cause cell chance charge chat cheat cheek \
    chip chop clap cleaner click clone closer coal codec collection connection contract correlation cost cover creative crispy dare date deck deer detector different direction dist ditch drain ease emotion event ever exclusion exit \
    expansion expert fact fail fake fame farmer feed fever fight fine firm fist flat flight flush follower formal frog fuel gain gave gaze given glove gold grape grave greet ground hairy hang hash hate hire hole hollow insect inter \
    invent keen keeper knight land lane large lawyer least letter lighten lime lined list lite lock logger lord loss lunch maker male mango march marginal mass mate matter mess miss mouse movement movies narrator neat neural newer \
    noon orchestra oven overlap overwrite pace pain palace pale parse paste patch peace peer pending personal pick pine ping plastic player poll power praise pray present preset produce producer protect quit rail rainy range rank rare \
    rattle reaction reader ready redder relay remote renderer repo retry revert rice riddle risk rock role root rose sage sample scarf scope scream seed sender sentiment shade shame shave shell shirt shoe shout shower sight simpler \
    simply site situation slash slice smart smell snake snap sneak soap solver spain spell spice spoke spot stale stay steak steal steep stir stomp straight strike subset supper swamp swan swear sweet swift sword taken tame tear tent \
    though throw tide tight tiny tire tired tower trace trade transcript transfer translation transport tremble trick unset vibrance vibrancy wake weave wedge whale wheat wild wing winner wire wise worm wound wrap writer prevent even \
    language languages translate subject drop drift dead grass skin plate plates licence license snappy fluff rambling waffle boredom lifeless drab washed magic impress mask masks muted contrasty tighter titled";

static KNOWN: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let mut s: HashSet<String> = HashSet::new();
    for w in [VERBS, FILLERS, VOCABULARY, COMMON, NEAR].iter().flat_map(|l| l.split_whitespace()) {
        s.insert(w.into());
        s.insert(stem(w));
    }
    s
});

static VERB: LazyLock<HashSet<String>> = LazyLock::new(|| VERBS.split_whitespace().map(stem).collect());
static FILL: LazyLock<HashSet<&'static str>> = LazyLock::new(|| FILLERS.split_whitespace().collect());

/// Other spellings and short forms. The right side can be several words.
const ALIASES: &[(&str, &str)] = &[
    ("colour", "color"), ("colours", "colors"), ("coloured", "colored"), ("colourful", "colorful"), ("colouring", "color"), ("grey", "gray"), ("greyscale", "grayscale"), ("centre", "center"), ("centred", "center"), ("stabilise", "stabilize"),
    ("stabilised", "stabilize"), ("stabilisation", "stabilize"), ("stabilization", "stabilize"), ("normalise", "normalize"), ("equaliser", "equalizer"), ("visualiser", "visualizer"), ("posterise", "posterize"), ("organise", "organize"),
    ("slowmo", "slow motion"), ("slomo", "slow motion"), ("slowmotion", "slow motion"), ("fadein", "fade in"), ("fadeout", "fade out"), ("fadeins", "fade in"), ("zoomin", "zoom in"), ("zoomout", "zoom out"), ("speedup", "speed up"), ("slowdown", "slow down"),
    ("vid", "video"), ("vids", "videos"), ("pic", "picture"), ("pics", "pictures"), ("bg", "background"), ("bgm", "background music"), ("vo", "voiceover"), ("sfx", "sound effects"), ("vfx", "effects"), ("fx", "effects"),
    ("bw", "black and white"), ("subs", "subtitles"), ("cc", "captions"), ("pip", "picture in picture"), ("ig", "instagram"), ("yt", "youtube"), ("tik", "tiktok"), ("teh", "the"), ("hte", "the"), ("adn", "and"), ("nad", "and"), ("wiht", "with"), ("wth", "with"),
    ("clp", "clip"), ("clps", "clips"), ("vdeo", "video"), ("ad", "add"), ("ading", "add"), ("mak", "make"), ("mke", "make"), ("ct", "cut"), ("u", "you"), ("pls", "please"), ("plz", "please"), ("thx", "thanks"), ("wanna", "want"), ("gonna", "going"), ("gimme", "give me"), ("dont", "do not"), ("don't", "do not"),
    ("secs", "seconds"), ("sec", "seconds"), ("mins", "minutes"), ("min", "minutes"), ("hrs", "hours"), ("hr", "hours"), ("thru", "through"), ("til", "until"), ("till", "until"), ("beggining", "beginning"), ("begining", "beginning"), ("autocaptions", "captions"), ("autocaption", "captions"),
    ("softer", "soft"), ("hillarious", "funny"), ("musik", "music"), ("mussic", "music"), ("backround", "background"), ("backgroud", "background"), ("transistion", "transition"), ("transistions", "transitions"), ("lowerthird", "lower third"), ("greenscreen", "green screen"), ("jumpcut", "jump cut"), ("jumpcuts", "jump cuts"),
    ("what's", "what is"), ("whats", "what is"), ("how's", "how is"), ("where's", "where is"), ("can't", "can not"), ("cant", "can not"), ("cannot", "can not"), ("doesn't", "does not"), ("isn't", "is not"), ("aren't", "are not"), ("won't", "will not"),
    ("lightleak", "light leak"), ("wobbly", "shaky"), ("timelapse", "time lapse"), ("widescreen", "widescreen"), ("webcam", "camera"), ("soundtrack", "music"), ("umms", "filler words"), ("ums", "filler words"), ("uhs", "filler words"), ("uhms", "filler words"),
];

/// Joins words that belong together, before anything else reads them.
const JOINS: &[(&[&str], &str)] = &[
    (&["b", "roll"], "broll"), (&["lo", "fi"], "lofi"), (&["low", "fi"], "lofi"), (&["voice", "over"], "voiceover"), (&["sub", "titles"], "subtitles"), (&["slo", "mo"], "slow motion"), (&["slow", "mo"], "slow motion"), (&["tik", "tok"], "tiktok"), (&["you", "tube"], "youtube"),
    (&["de", "noise"], "denoise"), (&["re", "frame"], "reframe"), (&["wide", "screen"], "widescreen"), (&["back", "ground"], "background"), (&["key", "frames"], "keyframes"), (&["b", "w"], "black and white"), (&["cross", "fade"], "crossfade"), (&["type", "writer"], "typewriter"),
    (&["a", "few"], "3"), (&["a", "couple", "of"], "2"), (&["a", "couple"], "2"), (&["play", "head"], "playhead"), (&["sci", "fi"], "scifi"), (&["hip", "hop"], "hiphop"), (&["light", "leaks"], "light leak"), (&["multi", "cam"], "multicam"), (&["de", "ess"], "deesser"),
    (&["de", "esser"], "deesser"), (&["stop", "motion"], "stopmotion"), (&["but", "keep"], "except"), (&["but", "leave"], "except"), (&["but", "not"], "except"),
];

fn small_number(w: &str) -> Option<f64> {
    const N: &[&str] = &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const T: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    N.iter().position(|x| *x == w).map(|i| i as f64).or_else(|| T.iter().position(|x| *x == w).map(|i| 20.0 + 10.0 * i as f64))
}

fn ordinal(w: &str) -> Option<usize> {
    const O: &[&str] = &["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "eleventh", "twelfth"];
    O.iter().position(|x| *x == w).map(|i| i + 1).or_else(|| ["st", "nd", "rd", "th"].iter().find_map(|e| w.strip_suffix(e)).and_then(|n| n.parse().ok()).filter(|n| *n > 0))
}

/// A number with an optional unit stuck to it.
fn numeric(w: &str) -> Option<Kind> {
    let plain = w.trim_start_matches('+');
    if let Some((a, b)) = plain.split_once(':') {
        let parts: Vec<&str> = plain.split(':').collect();
        let nums: Vec<f64> = parts.iter().filter_map(|p| p.parse::<f64>().ok()).collect();
        if nums.len() != parts.len() {
            return None;
        }
        if parts.len() == 2 {
            let r = (nums[0], nums[1]);
            if matches!((a, b), ("16", "9") | ("9", "16") | ("4", "5") | ("5", "4") | ("1", "1") | ("4", "3") | ("3", "4") | ("21", "9") | ("2.35", "1") | ("2.39", "1") | ("1.85", "1") | ("3", "2") | ("2", "3") | ("2", "1")) {
                return Some(Kind::Ratio(r.0, r.1));
            }
        }
        // The last part of four is frames, which ordinary words rarely need, so it is rounded away.
        let used = &nums[..nums.len().min(3)];
        return Some(Kind::Clock(used.iter().fold(0.0, |s, n| s * 60.0 + n)));
    }
    if let Some((a, b)) = plain.split_once(['x', '×'])
        && let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>())
    {
        return Some(if a >= 100 && b >= 100 { Kind::Size(a, b) } else { Kind::Ratio(a as f64, b as f64) });
    }
    if let Some((a, b)) = plain.split_once('/')
        && let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>())
        && b != 0.0
    {
        return Some(Kind::Num(a / b));
    }
    if let Some(n) = plain.strip_prefix('x').and_then(|n| n.parse::<f64>().ok()) {
        return Some(Kind::Factor(n));
    }
    let end = plain.char_indices().find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || *c == '-' && *i == 0)).map_or(plain.len(), |c| c.0);
    let n: f64 = plain[..end].trim_end_matches('.').parse().ok()?;
    let unit = plain[end..].trim_end_matches('.');
    if unit.is_empty() {
        return Some(Kind::Num(n));
    }
    // 1m30s
    if let Some(i) = unit.find(|c: char| c.is_ascii_digit())
        && let (Some(Kind::Time(a)), Some(Kind::Time(b))) = (numeric(&plain[..end + i]), numeric(&unit[i..]))
    {
        return Some(Kind::Time(a + b));
    }
    unit_of(n, unit)
}

fn unit_of(n: f64, unit: &str) -> Option<Kind> {
    Some(match unit {
        "s" | "sec" | "secs" | "second" | "seconds" => Kind::Time(n),
        "ms" | "milliseconds" | "millisecond" => Kind::Time(n / 1000.0),
        "m" | "min" | "mins" | "minute" | "minutes" => Kind::Time(n * 60.0),
        "h" | "hr" | "hrs" | "hour" | "hours" => Kind::Time(n * 3600.0),
        "f" | "fr" | "frame" | "frames" => Kind::Frames(n),
        "%" | "percent" | "pct" => Kind::Percent(n),
        "x" | "×" => Kind::Factor(n),
        "db" | "dbs" | "decibel" | "decibels" => Kind::Decibel(n),
        "fps" => Kind::Fps(n),
        "bpm" => Kind::Bpm(n),
        "px" | "pixel" | "pixels" => Kind::Pixels(n),
        "°" | "deg" | "degree" | "degrees" => Kind::Degrees(n),
        "p" if n == 720.0 => Kind::Size(1280, 720),
        "p" if n == 1080.0 => Kind::Size(1920, 1080),
        "p" if n == 1440.0 => Kind::Size(2560, 1440),
        "p" if n == 2160.0 => Kind::Size(3840, 2160),
        "k" if n == 4.0 => Kind::Size(3840, 2160),
        "k" if n == 2.0 => Kind::Size(2560, 1440),
        "k" if n == 8.0 => Kind::Size(7680, 4320),
        "k" => Kind::Num(n * 1000.0),
        "stop" | "stops" => Kind::Num(n),
        _ => return None,
    })
}

/// Splits a request into tokens. `mine` holds words of the project, which are never corrected.
pub(super) fn read(text: &str, mine: &HashSet<String>) -> Vec<Tok> {
    let text: String = text.chars().map(|c| match c {
        '“' | '”' | '«' | '»' | '„' => '"',
        '’' | '‘' | '`' => '\'',
        '\u{2013}' | '\u{2014}' => ',',
        '\n' => ';',
        c => c,
    }).collect();
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Tok> = vec![];
    let mut word = String::new();
    let mut i = 0;
    let flush = |word: &mut String, out: &mut Vec<Tok>| {
        if !word.is_empty() {
            out.push(Tok { w: String::new(), low: word.to_lowercase(), raw: std::mem::take(word), kind: Kind::Word });
        }
    };
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied().unwrap_or(' ');
        let opens = c == '"' || c == '\'' && word.is_empty() && !next.is_whitespace();
        if opens {
            let close = (i + 1..chars.len()).find(|j| chars[*j] == c && (c == '"' || chars.get(j + 1).is_none_or(|n| !n.is_alphanumeric())));
            if let Some(j) = close {
                flush(&mut word, &mut out);
                let q: String = chars[i + 1..j].iter().collect();
                if !q.trim().is_empty() {
                    out.push(Tok::new("#", q.trim(), Kind::Quote));
                }
                i = j + 1;
                continue;
            }
        }
        match c {
            c if c.is_whitespace() => flush(&mut word, &mut out),
            ',' | ';' | '!' | '?' | '(' | ')' => {
                flush(&mut word, &mut out);
                if !matches!(c, '(' | ')') {
                    out.push(Tok { w: "".into(), low: "".into(), raw: c.to_string(), kind: Kind::Sep(c) });
                }
            }
            '.' | ':' if next.is_whitespace() || i + 1 == chars.len() => {
                flush(&mut word, &mut out);
                out.push(Tok { w: "".into(), low: "".into(), raw: c.to_string(), kind: Kind::Sep(if c == ':' { ':' } else { '.' }) });
            }
            '-' if !word.is_empty() && next.is_alphanumeric() => flush(&mut word, &mut out),
            '&' => {
                flush(&mut word, &mut out);
                word.push_str("and");
                flush(&mut word, &mut out);
            }
            '"' => {}
            c => word.push(c),
        }
        i += 1;
    }
    flush(&mut word, &mut out);

    // Short forms, words that belong together, and spelling.
    let mut v: Vec<Tok> = vec![];
    let mut spelled: HashMap<String, String> = HashMap::new();
    let mut i = 0;
    while i < out.len() {
        let t = &out[i];
        if t.kind != Kind::Word {
            v.push(t.clone());
            i += 1;
            continue;
        }
        if let Some((from, to)) = JOINS.iter().filter(|(f, _)| f.len() <= out.len() - i && f.iter().zip(&out[i..]).all(|(a, b)| b.kind == Kind::Word && *a == b.low)).max_by_key(|j| j.0.len()) {
            let whole = out[i..i + from.len()].iter().map(|t| t.raw.as_str()).collect::<Vec<_>>().join(" ");
            for (k, w) in to.split(' ').enumerate() {
                v.push(Tok { w: String::new(), low: w.into(), raw: if k == 0 { whole.clone() } else { String::new() }, kind: numeric(w).unwrap_or(Kind::Word) });
            }
            i += from.len();
            continue;
        }
        let low = t.low.trim_end_matches("'s").to_string();
        if let Some(k) = numeric(&low) {
            v.push(Tok::new(&low, &t.raw, k));
        } else {
            let low = if let Some(to) = ALIAS.get(t.low.as_str()) { to.to_string() } else if mine.contains(&low) { low } else { spelled.entry(low.clone()).or_insert_with(|| spell(&low, mine)).clone() };
            for (k, w) in low.split(' ').enumerate() {
                v.push(Tok { w: String::new(), low: w.into(), raw: if k == 0 { t.raw.clone() } else { String::new() }, kind: Kind::Word });
            }
        }
        i += 1;
    }
    numbers(v)
}

static ALIAS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| ALIASES.iter().copied().collect());

fn spell(w: &str, mine: &HashSet<String>) -> String {
    if let Some(to) = ALIAS.get(w) {
        return to.to_string();
    }
    let s = stem(w);
    let n = w.chars().count();
    if n < 4 || KNOWN.contains(w) || KNOWN.contains(&s) || mine.contains(&s) || !group_of(&s).is_empty() || w.chars().any(|c| c.is_ascii_digit()) || super::names::known(w) || super::kinds::known(w) {
        return w.into();
    }
    let most = if n >= 8 { 2 } else { 1 };
    let first = w.chars().next();
    VOCABULARY
        .split_whitespace()
        .chain(VERBS.split_whitespace())
        .chain(super::names::words())
        .filter(|v| v.chars().count().abs_diff(n) <= most && v.len() >= 4)
        .enumerate()
        .filter_map(|(i, v)| {
            let d = letters_apart(w, v);
            let start = v.chars().next() == first;
            // Another first letter is rare in typing mistakes, except for swapped ones.
            (d <= most && (start || d == 1 && n >= 5)).then_some(((d, !start, !v.starts_with(w), i), v))
        })
        .min()
        .map_or_else(|| w.into(), |b| b.1.to_string())
}

/// Turns number words into numbers and joins them with their units.
fn numbers(v: Vec<Tok>) -> Vec<Tok> {
    let mut out: Vec<Tok> = vec![];
    let low = |i: usize| v.get(i).filter(|t| t.kind == Kind::Word).map_or("", |t| t.low.as_str());
    let is_unit = |w: &str| unit_of(1.0, w).is_some_and(|k| !matches!(k, Kind::Size(..))) && w.len() > 1;
    let noun = |w: &str| matches!(w, "clip" | "clips" | "shot" | "shots" | "scene" | "scenes" | "video" | "title" | "titles" | "photo" | "picture" | "image" | "one" | "part" | "take" | "caption" | "transition" | "cut" | "marker" | "track" | "half" | "sentence" | "speaker" | "angle" | "camera" | "last" | "and" | "to" | "text" | "sound" | "song" | "effect");
    let mut i = 0;
    while i < v.len() {
        let t = &v[i];
        let start = i;
        let push = |out: &mut Vec<Tok>, k: Kind, a: usize, b: usize| {
            let r = v[a..b].iter().map(|t| t.raw.as_str()).filter(|r| !r.is_empty()).collect::<Vec<_>>().join(" ");
            let low = if let Kind::Ordinal(_) = k { v[a].low.clone() } else { "#".into() };
            out.push(Tok::new(&low, &r, k));
        };
        let mut n: Option<f64> = None;
        if let Kind::Num(x) = t.kind {
            n = Some(x);
            i += 1;
        } else if t.kind == Kind::Word {
            if let Some(x) = small_number(&t.low) {
                let mut x = x;
                i += 1;
                if x >= 20.0 && x % 10.0 == 0.0
                    && let Some(y) = small_number(low(i)).filter(|y| *y >= 1.0 && *y < 10.0)
                {
                    x += y;
                    i += 1;
                }
                if low(i) == "hundred" {
                    x *= 100.0;
                    i += 1;
                }
                // "the first one" and "this one" are not numbers.
                n = if t.low == "one" && !is_unit(low(i)) && !(low(i) == "and" && low(i + 1) == "a") && !(low(i) == "hundred") {
                    i = start;
                    None
                } else {
                    Some(x)
                };
            } else if t.low == "half" && (matches!(low(i + 1), "a" | "an") && is_unit(low(i + 2)) || is_unit(low(i + 1))) {
                n = Some(0.5);
                i += if is_unit(low(i + 1)) { 1 } else { 2 };
            } else if matches!(t.low.as_str(), "a" | "an") && is_unit(low(i + 1)) && !(low(i + 1) == "second" && noun(low(i + 2))) {
                n = Some(1.0);
                i += 1;
            } else if t.low == "twice" {
                push(&mut out, Kind::Factor(2.0), i, i + 1);
                i += 1;
                continue;
            }
        }
        if let Some(mut x) = n {
            if low(i) == "and" && matches!(low(i + 1), "a") && low(i + 2) == "half" {
                x += 0.5;
                i += 3;
            }
            if low(i) == "point"
                && let Some(y) = small_number(low(i + 1))
            {
                x += y / 10.0;
                i += 2;
            }
            if low(i) == "frames" && low(i + 1) == "per" && low(i + 2) == "second" {
                push(&mut out, Kind::Fps(x), start, i + 3);
                i += 3;
                continue;
            }
            if low(i) == "times" {
                push(&mut out, Kind::Factor(x), start, i + 1);
                i += 1;
                continue;
            }
            let ambiguous = matches!(low(i), "m" | "h" | "f" | "k" | "p");
            if let Some(k) = unit_of(x, low(i)).filter(|_| !low(i).is_empty() && (!ambiguous || low(i) == "k")) {
                i += 1;
                let mut k = k;
                // "a minute and a half"
                if let Kind::Time(s) = k
                    && low(i) == "and" && low(i + 1) == "a" && low(i + 2) == "half"
                {
                    k = Kind::Time(s + 0.5 * s / x.max(1e-9));
                    i += 3;
                }
                push(&mut out, k, start, i);
                join_times(&mut out);
                continue;
            }
            push(&mut out, Kind::Num(x), start, i);
            continue;
        }
        if t.kind == Kind::Word
            && let Some(o) = ordinal(&t.low)
        {
            // "second" is also a unit.
            if t.low != "second" || out.last().is_none_or(|p| p.low != "per") {
                push(&mut out, Kind::Ordinal(o), i, i + 1);
                i += 1;
                continue;
            }
        }
        let mut t = t.clone();
        if t.kind == Kind::Word {
            t.w = stem(&t.low);
        }
        out.push(t);
        join_times(&mut out);
        i += 1;
    }
    out
}

/// "1 minute 30 seconds" and "1 minute and 30 seconds" are one length.
fn join_times(out: &mut Vec<Tok>) {
    let n = out.len();
    let Some(Kind::Time(b)) = out.last().map(|t| t.kind) else { return };
    let back = if n >= 3 && out[n - 2].low == "and" { 3 } else { 2 };
    if n >= back
        && let Kind::Time(a) = out[n - back].kind
        && a >= 60.0
        && b < 60.0
    {
        let r = raw(&out[n - back..]);
        out.truncate(n - back);
        out.push(Tok::new("#", &r, Kind::Time(a + b)));
    }
}

fn verb(t: &Tok) -> bool {
    t.kind == Kind::Word && VERB.contains(&t.w)
}

/// Splits a request into clauses. Lists such as "add a title and music" repeat the verb.
pub(super) fn clauses(toks: Vec<Tok>) -> Vec<Phrase> {
    let mut out: Vec<Phrase> = vec![];
    let mut cur: Vec<Tok> = vec![];
    let mut lead: Vec<Tok> = vec![];
    let mut inherited = false;
    let mut i = 0;
    let starts_verb = |v: &[Tok]| {
        let mut k = 0;
        while v.get(k).is_some_and(|t| t.kind == Kind::Word && FILL.contains(t.low.as_str()) && !verb(t)) {
            k += 1;
        }
        // "level", "cut" or "light" can also be things, so a verb needs something after it or a known pair.
        v.get(k).is_some_and(|t| verb(t) && !matches!(t.low.as_str(), "color" | "colors" | "look" | "track" | "layer" | "mix" | "transition" | "transitions" | "effect" | "warm" | "cool" | "clean" | "dissolve" | "level" | "caption" | "captions" | "subtitle" | "subtitles" | "title" | "fades" | "blur" | "overlay" | "slow" | "cuts" | "zooms" | "short" | "master" | "end" | "start" | "center" | "wipe" | "crossfade" | "script" | "storyboard" | "saturated" | "slowly" | "music" | "take" | "takes" | "loop" | "text" | "mirror" | "shake" | "spin" | "slide" | "push" | "focus"))
            || v.get(k).is_some_and(|t| matches!(t.low.as_str(), "slow" | "blur" | "end" | "start" | "center" | "color" | "warm" | "transcribe" | "mirror" | "shake" | "spin" | "clean" | "caption" | "slide" | "loop" | "cool") && v.get(k + 1).is_some_and(|n| matches!(n.low.as_str(), "the" | "it" | "this" | "that" | "down" | "all" | "every" | "them" | "everything" | "with" | "up" | "my")))
    };
    let flush = |cur: &mut Vec<Tok>, out: &mut Vec<Phrase>, inherited: bool| {
        while cur.last().is_some_and(|t| matches!(t.kind, Kind::Sep(_)) || t.kind == Kind::Word && matches!(t.low.as_str(), "and" | "then" | "also" | "plus" | "please" | "but")) {
            cur.pop();
        }
        while cur.first().is_some_and(|t| matches!(t.kind, Kind::Sep(_)) || t.kind == Kind::Word && FILL.contains(t.low.as_str()) && !(t.kind == Kind::Word && VERB.contains(&t.w))) {
            // "to the beat" and "like a film" need their first word.
            if matches!(cur[0].low.as_str(), "to" | "like") && cur.len() > 1 && !verb(&cur[1]) {
                break;
            }
            cur.remove(0);
        }
        if !cur.is_empty() {
            out.push(Phrase { toks: std::mem::take(cur), inherited });
        }
    };
    while i < toks.len() {
        let t = &toks[i];
        let hard = matches!(t.kind, Kind::Sep('.' | ';' | '!' | '?')) || t.kind == Kind::Word && (t.low == "then" || t.low == "afterwards") && !cur.is_empty();
        let soft = t.kind == Kind::Sep(',') || t.kind == Kind::Word && matches!(t.low.as_str(), "and" | "also" | "plus" | "but");
        if hard {
            flush(&mut cur, &mut out, inherited);
            inherited = false;
            i += 1;
            continue;
        }
        if !soft || cur.is_empty() {
            if !(soft && cur.is_empty()) && t.kind != Kind::Sep(':') || t.kind == Kind::Sep(':') && !cur.is_empty() {
                cur.push(t.clone());
            }
            i += 1;
            continue;
        }
        // Skip ", and".
        let mut j = i + 1;
        while toks.get(j).is_some_and(|t| t.kind == Kind::Sep(',') || t.kind == Kind::Word && matches!(t.low.as_str(), "and" | "also" | "then" | "plus" | "finally")) {
            j += 1;
        }
        let rest = &toks[j.min(toks.len())..];
        if rest.is_empty() {
            break;
        }
        let here = Phrase { toks: cur.clone(), inherited: false };
        // Everything after "Credits:" is the text.
        let listed = here.toks.iter().any(|t| t.kind == Kind::Sep(':')) && here.has("credits|credit|title|text|saying|say|lower third|end card|caption|write|read|narrate|narration|voiceover|script|storyboard");
        if listed || t.kind == Kind::Sep(',') && here.has("lower third for|name tag for|lower third saying|name tag saying") && !rest[0].is("add|make|put|cut|remove|and|with|then|captions|music|title") {
            cur.push(t.clone());
            i += 1;
            continue;
        }
        if starts_verb(rest) {
            flush(&mut cur, &mut out, inherited);
            inherited = false;
            i = j;
            continue;
        }
        let (a, b) = (cur.last().unwrap(), &rest[0]);
        let count = |t: &Tok| matches!(t.kind, Kind::Num(_) | Kind::Ordinal(_) | Kind::Time(_) | Kind::Clock(_) | Kind::Quote) || matches!(t.low.as_str(), "last" | "one");
        let pair = |x: &str, y: &str| a.is(x) && b.is(y);
        let after_the = |k: usize| rest.get(k).filter(|t| t.low != "the").or(rest.get(k + 1));
        let says = here.has("saying|say|reads|called|named|titled|word|words|text|type|write|narrate|script|voiceover|about") && here.toks.len() > 1 && !here.toks.iter().any(|t| t.kind == Kind::Quote);
        // "Trim 1 second from the start and 1 second from the end"
        let timed = |t: &Tok| matches!(t.kind, Kind::Time(_) | Kind::Frames(_));
        let again = timed(b) && rest.get(1).is_some_and(|t| matches!(t.low.as_str(), "from" | "off")) && here.toks.iter().any(timed);
        // "Add "One" at 0:00 and "Two" at 0:47"
        let again = again || b.kind == Kind::Quote && matches!(a.kind, Kind::Clock(_) | Kind::Time(_)) && here.toks.iter().any(|t| t.kind == Kind::Quote);
        let joined = !again && (here.has("between") && !here.toks.iter().rev().take_while(|t| t.low != "between").any(|t| t.low == "and")
            || matches!(b.low.as_str(), "with" | "in" | "for" | "from" | "at" | "to" | "using" | "over" | "of" | "on" | "by" | "about" | "called" | "saying" | "until" | "while" | "so" | "as" | "without" | "during" | "under" | "that" | "which" | "its" | "their")
            || count(a) && after_the(0).is_some_and(count)
            || pair("black", "white") || pair("white", "black") || pair("in", "out") || pair("out", "in") || pair("picture|video|image", "sound|audio") || pair("sound|audio", "picture|video|image") || pair("start|beginning", "end") || pair("up", "down") || pair("teal", "orange") || pair("again", "again")
            || says
            || here.has("caption|title|film|movie|trailer|vlog|montage|documentary|story") && here.has("with|in") && !b.is("music|caption|title"));
        if joined {
            // The word stays, so that "between a and b" can be read later.
            cur.push(t.clone());
            i += 1;
            continue;
        }
        if !inherited {
            let from = cur.iter().position(|t| !(t.kind == Kind::Word && FILL.contains(t.low.as_str())) || verb(t)).unwrap_or(0);
            let to = cur[from..].iter().position(verb).map_or(from, |k| from + k + 1);
            lead = cur[from..to].to_vec();
            if lead.first().is_some_and(|t| t.is("make|get|turn")) && cur.get(to).is_some_and(|t| t.is("it|this|them|everything")) {
                lead.push(cur[to].clone());
            }
        }
        flush(&mut cur, &mut out, inherited);
        inherited = true;
        cur.extend(lead.clone());
        i = j;
    }
    flush(&mut cur, &mut out, inherited);
    share_tail(&mut out);
    out
}

/// "Add a vignette and grain to the first clip" means the clip for both.
fn share_tail(out: &mut [Phrase]) {
    let preposition = |t: &Tok| t.kind == Kind::Word && matches!(t.low.as_str(), "to" | "on" | "from" | "at" | "between" | "over" | "for" | "of" | "onto" | "during" | "after" | "before");
    for i in (1..out.len()).rev() {
        if !out[i].inherited {
            continue;
        }
        let Some(k) = out[i].toks.iter().position(preposition).filter(|k| *k > 0) else { continue };
        if !out[i - 1].toks.iter().any(preposition) {
            let tail = out[i].toks[k..].to_vec();
            out[i - 1].toks.extend(tail);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(t: &str) -> Vec<String> {
        clauses(read(t, &HashSet::new())).iter().map(|p| p.toks.iter().map(|t| if t.kind == Kind::Word || matches!(t.kind, Kind::Ordinal(_)) { t.low.clone() } else { format!("{:?}", t.kind) }).collect::<Vec<_>>().join(" ")).collect()
    }

    #[test]
    fn numbers_and_units() {
        for (t, want) in [
            ("trim 2 seconds", "trim Time(2.0)"),
            ("a two-minute film", "a Time(120.0) film"),
            ("a minute and a half", "Time(90.0)"),
            ("1 min 30 sec", "Time(90.0)"),
            ("one and a half minutes", "Time(90.0)"),
            ("half a second", "Time(0.5)"),
            ("twenty five percent", "Percent(25.0)"),
            ("at 0:10", "at Clock(10.0)"),
            ("the second clip", "the second clip"),
            ("make it 9:16", "make it Ratio(9.0, 16.0)"),
            ("2x", "Factor(2.0)"),
            ("lower by -6dB", "lower by Decibel(-6.0)"),
            ("24 frames per second", "Fps(24.0)"),
            ("a couple of seconds", "Time(2.0)"),
            ("1m30s", "Time(90.0)"),
        ] {
            assert_eq!(go(t), [want], "{t}");
        }
    }

    #[test]
    fn spelling_is_corrected_but_names_stay() {
        assert_eq!(go("remvoe teh silnces"), ["remove the silences"]);
        assert_eq!(go("add a transiton and captoins"), ["add a transition", "add captions"]);
        assert_eq!(go("find the beach"), ["find the beach"]);
        assert_eq!(go("add a cros disolve"), ["add a cross dissolve"]);
    }

    /// A rule that waits for "cover" never fires when the spelling turns it into "over".
    #[test]
    fn words_of_the_rules_are_not_corrected() {
        let sources = [include_str!("edits.rs"), include_str!("film.rs"), include_str!("guide.rs"), include_str!("help.rs"), include_str!("kinds.rs"), include_str!("layers.rs"), include_str!("looks.rs"), include_str!("names.rs"), include_str!("order.rs"), include_str!("repair.rs"), include_str!("scope.rs")];
        let mut bent = vec![];
        for text in sources.iter().flat_map(|s| s.split("#[cfg(test)]").next()).flat_map(|s| s.split('"').skip(1).step_by(2)) {
            if !text.contains('|') || !text.chars().all(|c| c.is_ascii_lowercase() || " |'".contains(c)) {
                continue;
            }
            for w in text.split(['|', ' ']).filter(|w| w.len() > 3) {
                let now = spell(w, &HashSet::new());
                // "Sped up" may become "speed up" where the rule knows both.
                let both = text.split(['|', ' ']).any(|x| x == now);
                if !ALIAS.contains_key(w) && !both && stem(&now) != stem(w) {
                    bent.push(format!("{w} becomes {now}"));
                }
            }
        }
        bent.sort();
        bent.dedup();
        assert!(bent.is_empty(), "{}", bent.join(", "));
    }

    #[test]
    fn sentences_become_clauses() {
        assert_eq!(go("Cut the silences and add captions, then make it warmer."), ["cut the silences", "add captions", "make it warmer"]);
        assert_eq!(go("make it black and white"), ["make it black and white"]);
        assert_eq!(go("add a wipe between the first and second clip"), ["add a wipe between the first and second clip"]);
        assert_eq!(go("add a vignette and film grain to the first clip"), ["add a vignette to the first clip", "add film grain to the first clip"]);
        assert_eq!(go("make it warmer and less saturated"), ["make it warmer", "make it less saturated"]);
        assert_eq!(go("add a title saying salt and pepper"), ["add a title saying salt and pepper"]);
    }
}
