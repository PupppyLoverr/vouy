//! What people call effects, transitions, generators and moods. Registry names always work too.

use super::words::Phrase;
use crate::planners::kit::map;
use crate::planners::text::stem;
use std::collections::HashSet;
use std::sync::LazyLock;
use vv_audio::synth::Mood;
use vv_core::registry::{self, Def};
use vv_core::*;

type Row = (&'static str, &'static str, &'static str);

/// Phrases, effect kind and settings.
const EFFECTS: &[Row] = &[
    ("black and white|monochrome|grayscale|desaturate completely|no color", "mono", ""),
    ("film grain|grain|grainy|film noise", "film_grain", ""),
    ("old film|old movie|silent film|scratches|dust and scratches|scratched film", "old_film", ""),
    ("vhs|video tape|vcr|camcorder|nineties home video", "vhs", ""),
    ("crt|old tv|old television|tv screen|scan lines", "crt", ""),
    ("blur|blurry|blurred|gaussian blur|soft focus|out of focus", "gaussian_blur", ""),
    ("motion blur|directional blur", "directional_blur", ""),
    ("radial blur|zoom blur", "radial_blur", ""),
    ("spin blur", "radial_blur", "style=spin"),
    ("lens blur|bokeh|shallow depth of field|depth of field", "lens_blur", ""),
    ("tilt shift|miniature|miniature effect|toy town", "tilt_shift", ""),
    ("sharpen|sharper|crisper|sharpness", "sharpen", ""),
    ("denoise|video noise|remove noise|noise reduction|less noisy|grain removal", "denoise", ""),
    ("stabilize|stabilizer|steady|shaky|shakiness|less shaky|warp stabilizer", "stabilize", ""),
    ("deflicker|flicker removal|remove flicker|flickering", "deflicker", ""),
    ("lens correction|straighten the lens|barrel distortion|wide angle distortion", "lens_correct", "k1=-0.15"),
    ("glow|bloom|halation|glowing", "glow", ""),
    ("light rays|god rays|sun rays|sunbeams|rays of light", "light_rays", ""),
    ("lens flare|flare|sun flare", "lens_flare", ""),
    ("lut|.cube|cube file", "lut", ""),
    ("light leak|film leak", "light_leak", ""),
    ("vignette|dark edges|dark corners|darken the edges", "vignette", ""),
    ("fog|mist|haze|smoke layer", "fog", ""),
    ("spotlight", "spotlight", ""),
    ("drop shadow|shadow behind", "drop_shadow", ""),
    ("outline|stroke|border around the subject", "outline", ""),
    ("halftone|comic dots|comic book", "halftone", ""),
    ("pixelate|mosaic|pixelated|8 bit|pixels effect", "pixelate", ""),
    ("edges|edge detection|find edges|sketch|pencil", "edges", ""),
    ("cartoon|anime look|toon", "cartoon", ""),
    ("emboss", "emboss", ""),
    ("text art|ascii|matrix code", "ascii", ""),
    ("tile|tiles|tiled", "repeat", ""),
    ("reflection", "reflection", ""),
    ("glitch|glitchy|digital glitch|datamosh", "glitch", ""),
    ("chromatic aberration|color split|rgb split|rgb shift|color fringing|3d glasses", "chromatic", ""),
    ("wave effect|wavy|waves effect", "wave", ""),
    ("ripple|water ripple", "ripple", ""),
    ("turbulence|liquid|warp|displacement", "turbulence", ""),
    ("heat haze|heat distortion", "heat_haze", ""),
    ("bulge|pinch", "bulge", ""),
    ("twirl|swirl", "twirl", ""),
    ("fisheye|fish eye|gopro", "fisheye", ""),
    ("kaleidoscope", "kaleidoscope", ""),
    ("mirror effect|mirrored halves|symmetry", "mirror", ""),
    ("camera shake|handheld|hand held|earthquake|shake", "shake", ""),
    ("beat zoom|zoom on the beat|pulse to the beat|punch zoom", "punch_zoom", ""),
    ("green screen|chroma key|chromakey|key out the green", "chroma_key", ""),
    ("blue screen|key out the blue", "chroma_key", "color=#0047bb"),
    ("luma key", "luma_key", ""),
    ("remove the background|remove background|background removal|cut out the subject|cut out the person|without the background|transparent background", "remove_background", ""),
    ("blur the background|background blur|blurred background|blur background|blur behind", "remove_background", "output=blur"),
    ("echo effect|motion trails|trails|ghosting", "echo", ""),
    ("strobe|strobe light|flashing", "strobe", ""),
    ("stopmotion|choppy|low frame rate|lower frame rate|stepped", "posterize_time", ""),
    ("negative|invert|inverted colors", "invert", ""),
    ("posterize|fewer tones", "posterize", ""),
    ("threshold|two tones", "threshold", ""),
    ("duotone|duo tone|two color", "tint", ""),
    ("sepia", "tint", "dark=#1a0f05 light=#f3d9ac"),
    ("night vision", "tint", "dark=#001a05 light=#6dff8a"),
    ("tone map|hdr to sdr", "tonemap", ""),
];

const SOUND_EFFECTS: &[Row] = &[
    ("noise reduction|background noise|hiss|reduce noise|remove noise|denoise|clean audio|clean up the audio|clean the audio|room noise|wind noise|noisy", "noise_reduction", ""),
    ("hum|mains hum|buzz|electrical hum", "dehum", ""),
    ("room echo|echo removal|reverb removal|dereverb|less echo|less reverb|less echoey|too echoey", "dereverb", ""),
    ("enhance voice|voice enhance|enhance speech|studio sound|better voice|clearer voice|clearer|improve the voice|improve the sound of the voice|enhance dialogue|podcast voice|enhance", "voice", ""),
    ("deesser|sibilance|harsh s", "deesser", ""),
    ("compressor|compression|compress the audio|even out the volume|even volume", "compressor", ""),
    ("multiband", "multiband", ""),
    ("limiter|stop clipping|prevent clipping", "limiter", ""),
    ("noise gate|gate", "gate", ""),
    ("equalizer|eq", "eq", ""),
    ("more bass|bass boost|boost the bass|increase the bass|raise the bass|deeper bass|bassier|more low end", "eq", "low_gain=5"),
    ("less bass|cut the bass|reduce the bass|lower the bass|rumble|boomy|low frequencies|cut the lows|high pass|low cut", "eq", "low_cut=110"),
    ("more treble|boost the treble|brighter sound|crisper sound", "eq", "high_gain=4"),
    ("less treble|cut the treble|high frequencies|low pass|high cut|harsh sound", "eq", "high_gain=-5"),
    ("reverb|echoey room|hall sound|cathedral|church sound", "reverb", ""),
    ("echo|delay|echoes", "delay", ""),
    ("chorus effect", "chorus", ""),
    ("wider stereo|stereo width|wider sound", "stereo_width", "width=140"),
    ("mono sound|make it mono", "stereo_width", "width=0"),
    ("chipmunk|higher pitch|high voice|higher voice|voice higher|sound higher|raise the pitch|pitch up", "pitch", "semitones=5"),
    ("deep voice|deeper voice|voice deeper|sound deeper|voice lower|lower voice|lower pitch|lower the pitch|pitch down|monster voice", "pitch", "semitones=-4"),
    ("robot|robotic|robot voice|android voice", "delay", "time=11 feedback=0.75 ping_pong=false mix=55"),
    ("pitch", "pitch", "semitones=2"),
    ("distortion|overdrive|distorted|saturate the sound", "distortion", ""),
    ("telephone|phone call|old radio|walkie talkie|megaphone|radio voice", "telephone", ""),
];

const TRANSITIONS: &[Row] = &[
    ("cross dissolve|dissolve|cross fade|crossfade|fade between|soft transition|smooth transition|fade transition|simple transition", "cross_dissolve", ""),
    ("fade through black|dip to black|fade to black between|black fade", "dip_to_color", ""),
    ("fade through white|dip to white|white fade", "dip_to_color", "color=#ffffff"),
    ("dip to color", "dip_to_color", ""),
    ("additive dissolve|film dissolve", "additive_dissolve", ""),
    ("blur dissolve|blur transition|blurry transition", "blur_dissolve", ""),
    ("luma fade|luma wipe", "luma_fade", ""),
    ("push", "push", ""),
    ("slide|slide over", "slide", ""),
    ("whip|whip pan|swish pan|swipe|fast pan", "whip", ""),
    ("zoom transition|zoom in transition|punch in transition|zoom through", "zoom_in", ""),
    ("zoom out transition", "zoom_out", ""),
    ("spin|spin transition|rotate transition", "spin", ""),
    ("roll|barrel roll|camera roll", "roll", ""),
    ("cube|3d cube", "cube", ""),
    ("flip transition|card flip", "flip", ""),
    ("fold", "fold", ""),
    ("page curl|page turn|page peel", "page_curl", ""),
    ("elastic|bouncy transition|bounce transition", "elastic", ""),
    ("shake cut|impact cut|shake transition", "shake_cut", ""),
    ("wipe|linear wipe", "wipe", ""),
    ("circle|iris|circle wipe", "circle", ""),
    ("diamond", "diamond", ""),
    ("clock|clock wipe|radial wipe", "clock", ""),
    ("blinds|venetian blinds", "blinds", ""),
    ("checkerboard|checker", "checker", ""),
    ("split|barn doors|doors", "split", ""),
    ("color blocks|shape transition|blocks", "shape_blocks", ""),
    ("ink|ink drop", "ink", ""),
    ("film burn|burn", "burn", ""),
    ("light leak|light leaks", "light_leak", ""),
    ("flash|camera flash|white flash", "flash", ""),
    ("lens flare|flare sweep|flare", "lens_flare", ""),
    ("rack focus|focus pull|defocus", "defocus", ""),
    ("ripple|water", "ripple", ""),
    ("morph|morph cut|smooth cut|flow", "morph", ""),
    ("glitch", "glitch", ""),
    ("pixelate|pixel transition|mosaic", "pixelate", ""),
    ("color split|rgb split", "rgb_split", ""),
    ("static|tv static|television noise", "static", ""),
    ("smear|data mosh|datamosh", "data_mosh", ""),
];

const GENERATORS: &[Row] = &[
    ("confetti", "particles", "preset=confetti"),
    ("snow|snowfall|falling snow|snowflakes", "particles", "preset=snow"),
    ("rain|raindrops|falling rain", "particles", "preset=rain"),
    ("embers|floating embers", "particles", "preset=embers"),
    ("sparks", "particles", "preset=sparks"),
    ("bubbles", "particles", "preset=bubbles"),
    ("magic dust|sparkles|magic|glitter|fairy dust", "particles", "preset=magic"),
    ("smoke", "particles", "preset=smoke"),
    ("explosion", "particles", "preset=explosion"),
    ("dust|floating dust|dust particles|particles", "particles", "preset=dust"),
    ("starfield|star field|stars|stars background|space background", "starfield", ""),
    ("speed lines|manga lines|anime lines|action lines", "rays", ""),
    ("circle|oval|ellipse", "ellipse", ""),
    ("rectangle|square shape|box|rectangle shape", "rectangle", ""),
    ("star shape", "polygon", "sides=5 inner=45"),
    ("triangle", "polygon", "sides=3"),
    ("hexagon|polygon", "polygon", "sides=6"),
    ("arrow", "line", "arrow=true"),
    ("line", "line", ""),
    ("grid", "grid", ""),
    ("fractal noise|noise background|cloudy background", "noise", ""),
    ("flowing gradient|animated gradient|moving gradient|mesh gradient|animated background|moving background", "mesh", ""),
    ("gradient|gradient background", "gradient", ""),
    ("solid|solid color|color background|plain background|colored background", "solid", ""),
    ("progress bar|loading bar", "progress", ""),
    ("progress ring", "progress", "style=ring"),
    ("bar chart|chart|graph|bar graph", "chart", ""),
    ("line chart", "chart", "style=line"),
    ("pie chart|donut chart|ring chart", "chart", "style=ring"),
    ("audio visualizer|visualizer|waveform|sound bars|spectrum|audio visual|audio waveform|sound wave", "waveform", ""),
    ("browser window|browser frame|window frame", "frame", "style=browser"),
    ("phone frame|phone mockup|iphone frame|phone", "frame", "style=phone"),
    ("counter|count up|number counter", "counter", ""),
];

/// Movements a clip can get. The library has more.
pub(super) const MOTIONS: &[(&str, &str)] = &[
    ("slide in from the left|slide in from left|slide from the left|fly in from the left|come in from the left|enter from the left", "slide_left"),
    ("slide in from the right|slide in from right|slide from the right|fly in from the right|come in from the right|enter from the right", "slide_right"),
    ("slide in from the bottom|slide in from below|slide up|rise|come up|fly in from the bottom|slide from the bottom", "slide_up"),
    ("slide in from the top|slide in from above|slide down|drop in|fall in|fly in from the top|slide from the top|fall from the top", "slide_down"),
    ("slide in|fly in|swipe in", "slide_left"),
    ("slide out|fly out|swipe out", "slide_out"),
    ("pop in|pop up|pop|scale in|grow in", "pop"),
    ("bounce in|bounce|bouncy|bouncing", "bounce"),
    ("spin in|spin|rotate in|spinning", "spin"),
    ("float|floating|hover|drift", "float"),
    ("pulse|pulsing|heartbeat|breathe|breathing|throb", "pulse"),
    ("swing|swinging|sway|wiggle|wobble|wiggling", "swing"),
    ("shrink out|scale out|pop out", "pop_out"),
];

const MOODS: &[(&str, Mood)] = &[
    ("trailer|epic|heroic|powerful|massive|intense|action|battle|orchestral|big|adventure|adventurous", Mood::Trailer),
    ("cinematic|movie|film score|filmic|atmospheric|majestic|inspiring|inspirational|documentary", Mood::Cinematic),
    ("emotional|sad|touching|melancholic|melancholy|romantic|love|heartfelt|tender|nostalgic|sentimental|wedding|piano|moving", Mood::Emotional),
    ("uplifting|happy|upbeat|joyful|cheerful|positive|energetic|bright|summer|motivational|hopeful|feel good|party", Mood::Uplifting),
    ("tense|suspense|suspenseful|scary|dark|horror|creepy|thriller|mysterious|ominous|spooky|dramatic", Mood::Tense),
    ("calm|relaxing|peaceful|chill|soft|ambient|gentle|meditation|quiet|soothing|slow|nature|sleepy|relaxed", Mood::Calm),
    ("electronic|edm|techno|house|dance|synth|synthwave|club|futuristic|cyberpunk|electro|dubstep|trap", Mood::Electronic),
    ("lofi|hiphop|jazzy|study|laid back|beats to study|vlog", Mood::LoFi),
    ("corporate|business|professional|tech|presentation|product|clean", Mood::Corporate),
    ("playful|funny|fun|cute|quirky|comedy|kids|childish|silly|cartoon", Mood::Playful),
];

pub(super) const COLORS: &[(&str, &str)] = &[
    ("white", "#ffffff"), ("black", "#000000"), ("red", "#ff3b30"), ("yellow", "#ffd60a"), ("orange", "#ff9500"), ("green", "#34c759"), ("blue", "#0a84ff"), ("light blue", "#7cc4ff"), ("dark blue", "#0b2a5b"), ("navy", "#0b2a5b"),
    ("cyan|turquoise|teal", "#30d5c8"), ("purple|violet", "#af52de"), ("pink", "#ff2d92"), ("magenta", "#ff00ff"), ("gold|golden", "#ffcc4d"), ("silver", "#c7ccd4"), ("gray", "#8e8e93"), ("dark gray", "#3a3a3c"), ("light gray", "#d1d1d6"), ("brown", "#8b5a2b"),
    ("beige|cream", "#f3e9d2"), ("lime", "#b6ff3c"), ("dark red", "#8b0000"), ("dark green", "#0b5d2a"),
];

/// One find: the words that named it, its kind and settings.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Named {
    pub span: std::ops::Range<usize>,
    pub kind: &'static str,
    pub name: &'static str,
    pub params: ParamMap,
}

fn settings(text: &str) -> ParamMap {
    text.split_whitespace()
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_string(), Param::from(match v {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            v => v.parse::<f64>().map(Value::Num).unwrap_or_else(|_| Value::from(v)),
        })))
        .collect()
}

fn search(p: &Phrase, rows: &'static [Row], defs: &'static [Def]) -> Vec<Named> {
    let mut found: Vec<Named> = vec![];
    let mut add = |span: std::ops::Range<usize>, d: &'static Def, params: ParamMap| found.push(Named { span, kind: d.kind, name: d.name, params });
    for (words, kind, set) in rows {
        if let (Some(r), Some(d)) = (p.find(words), defs.iter().find(|d| d.kind == *kind)) {
            let params: ParamMap = settings(set).into_iter().filter(|(k, _)| d.param(k).is_some()).collect();
            add(r, d, params);
        }
    }
    for d in defs {
        // Registry names are in British spelling.
        let name = d.name.to_lowercase().replace("colour", "color").replace("posterise", "posterize").replace("stabilise", "stabilize").replace("equaliser", "equalizer").replace("grey", "gray").replace('-', " ");
        // The kind "voice" is an ordinary word, and so is "saturation" for colour.
        let kind = d.kind.replace('_', " ");
        let common = matches!(d.kind, "voice" | "distortion" | "chorus") && !p.has("effect");
        if let Some(r) = p.find(&name).filter(|_| !common).or_else(|| p.find(&kind).filter(|_| !common)) {
            add(r, d, ParamMap::new());
        }
    }
    // The longest name wins where names overlap.
    found.sort_by_key(|f| (std::cmp::Reverse(f.span.len()), f.params.is_empty(), f.span.start));
    let mut out: Vec<Named> = vec![];
    for f in found {
        if out.iter().all(|o| (o.span.end <= f.span.start || f.span.end <= o.span.start) && o.kind != f.kind) {
            out.push(f);
        }
    }
    out.sort_by_key(|f| f.span.start);
    out
}

pub(super) fn effects(p: &Phrase) -> Vec<Named> {
    search(p, EFFECTS, &registry::EFFECTS)
}
pub(super) fn sound_effects(p: &Phrase) -> Vec<Named> {
    search(p, SOUND_EFFECTS, &registry::AUDIO_EFFECTS)
}
pub(super) fn transitions(p: &Phrase) -> Vec<Named> {
    search(p, TRANSITIONS, &registry::TRANSITIONS).into_iter().filter(|n| n.kind != "crossfade").collect()
}
pub(super) fn generators(p: &Phrase) -> Vec<Named> {
    search(p, GENERATORS, &registry::GENERATORS).into_iter().filter(|n| !matches!(n.kind, "title" | "caption" | "path")).collect()
}

pub(super) fn motion(p: &Phrase) -> Option<(&'static str, std::ops::Range<usize>)> {
    MOTIONS.iter().filter_map(|(w, k)| p.find(w).map(|r| (*k, r))).max_by_key(|(_, r)| r.len())
}

pub(super) fn mood(p: &Phrase) -> Option<Mood> {
    MOODS.iter().filter_map(|(w, m)| p.find(w).map(|r| (r.start, *m))).min_by_key(|m| m.0).map(|m| m.1)
}

pub(super) fn color(p: &Phrase) -> Option<(&'static str, &'static str, std::ops::Range<usize>)> {
    COLORS.iter().filter_map(|(w, c)| p.find(w).map(|r| (w.split('|').next().unwrap_or(w), *c, r))).max_by_key(|f| (f.2.len(), std::cmp::Reverse(f.2.start)))
}

static WORDS: LazyLock<Vec<String>> = LazyLock::new(|| {
    let mut seen = HashSet::new();
    let rows = [EFFECTS, SOUND_EFFECTS, TRANSITIONS, GENERATORS].into_iter().flatten().map(|r| r.0.to_string());
    let defs = registry::EFFECTS.iter().chain(registry::AUDIO_EFFECTS.iter()).chain(registry::TRANSITIONS.iter()).chain(registry::GENERATORS.iter()).map(|d| d.name.to_lowercase().replace("colour", "color"));
    let more = MOTIONS.iter().map(|m| m.0.to_string()).chain(MOODS.iter().map(|m| m.0.to_string())).chain(COLORS.iter().map(|c| c.0.to_string())).chain(crate::planners::look::LOOKS.iter().map(|l| l.words.replace('_', " ")));
    rows.chain(defs)
        .chain(more)
        .flat_map(|t| t.split(['|', ' ', '-']).map(str::to_string).collect::<Vec<_>>())
        .filter(|w| w.len() > 2 && seen.insert(w.clone()))
        .collect()
});
static STEMS: LazyLock<HashSet<String>> = LazyLock::new(|| WORDS.iter().flat_map(|w| [w.clone(), stem(w)]).collect());

/// Every word used in a name, for spelling.
pub(super) fn words() -> impl Iterator<Item = &'static str> {
    WORDS.iter().map(String::as_str)
}

pub(super) fn known(w: &str) -> bool {
    STEMS.contains(w) || STEMS.contains(&stem(w))
}

/// The picture is said to be flat or without colour.
pub(super) fn fault(p: &Phrase) -> bool {
    p.has("washed out|flat|dull|faded|pale|lifeless|drab|bland|no contrast|colorless") && p.has("look|looks|looking|is|are|too|feel|feels|seem|seems|fix|why|so") && !p.has("make|want|give|should|more|add|voice|sound|audio|music|title|text")
}

/// A cast of colour that should go or come: "less orange", "too green", "a blue tint".
pub(super) fn cast(p: &Phrase) -> Option<(&'static str, f64)> {
    const CASTS: &[(&str, &str, f64)] = &[
        ("orange|yellow|yellowish|reddish|red", "temperature", 22.0),
        ("blue|bluish|blueish", "temperature", -22.0),
        ("green|greenish", "tint", -20.0),
        ("magenta|pink|pinkish|purple|purplish", "tint", 20.0),
    ];
    let about = p.has("tint|cast|tinge|color cast|yellowish|reddish|bluish|blueish|greenish|pinkish|purplish");
    let away = p.has("less|too|not so|not as|remove|reduce|get rid of|fix|without|take out|tone down|correct");
    if !(about || p.has("less|too|not so|not as")) || p.has("teal and orange|green screen|except|title|text|caption|captions|border|solid|light leak") {
        return None;
    }
    CASTS.iter().find(|c| p.has(c.0)).map(|c| (c.1, if away { -c.2 } else { c.2 }))
}

/// Change of the basic colour effect for words such as "warmer". The sign follows "more" or "less".
pub(super) fn color_change(p: &Phrase) -> Vec<(&'static str, f64)> {
    let strength = strength(p);
    let less = p.has("less|reduce|lower|decrease|not so|not as|too|drop|remove|tone down|turn down|bring down|pull down|pull back|push down|take down");
    let more = p.has("more|increase|raise|boost|add|higher|up");
    let sign = if less && !(more && !p.has("less|too")) { -1.0 } else { 1.0 };
    let mut out: Vec<(&'static str, f64)> = vec![];
    // Comparatives already have a direction, unless "too" or "less" turns it round.
    let turn = if p.has("less|too|not so|not as") { -1.0 } else { 1.0 };
    // "The colours look dull" is a complaint, "make them dull" is a wish.
    if fault(p) {
        return vec![("contrast", 16.0 * strength), ("saturation", 20.0 * strength)];
    }
    if let Some((key, v)) = cast(p) {
        return vec![(key, v * strength)];
    }
    if p.has("pop") && !p.has("pop in|pop up|pop out|animation|animate") {
        return vec![("contrast", 14.0 * strength), ("vibrance", 28.0 * strength)];
    }
    let table: &[(&str, &'static str, f64)] = &[
        ("warmer|warm|warmth|hotter", "temperature", 25.0),
        ("cooler|colder|cool|cold|bluer|blue tint", "temperature", -25.0),
        ("brighter|bright|brighten|lighter|lighten|light", "exposure", 0.5),
        ("darker|dark|darken|dimmer|dim", "exposure", -0.5),
        ("greener", "tint", -20.0),
        ("pinker|more magenta", "tint", 20.0),
        ("punchier|punchy|contrasty", "contrast", 22.0),
        ("flatter|flat|washed out", "contrast", -20.0),
        ("faded|matte", "blacks", 18.0),
        ("colorful|saturated|saturate", "saturation", 25.0),
        ("desaturated|desaturate|muted colors|dull", "saturation", -30.0),
    ];
    for (w, key, v) in table {
        if p.has(w) {
            out.push((key, v * turn * strength));
        }
    }
    let nouns: &[(&str, &'static str, f64)] = &[
        ("contrast", "contrast", 22.0),
        ("saturation|color intensity", "saturation", 25.0),
        ("vibrance|vibrancy", "vibrance", 30.0),
        ("brightness|exposure", "exposure", 0.5),
        ("highlights|highlight|bright areas", "highlights", 30.0),
        ("shadows|shadow|dark areas", "shadows", 30.0),
        ("whites", "whites", 25.0),
        ("blacks", "blacks", 20.0),
        ("temperature", "temperature", 25.0),
        ("tint", "tint", 20.0),
        ("hue", "hue", 20.0),
    ];
    for (w, key, v) in nouns {
        // "Black" and "white" are colours, "blacks" and "whites" are parts of the picture.
        let named = if matches!(*key, "blacks" | "whites") { p.toks.iter().any(|t| t.low == *w) } else { p.has(w) };
        if named && !out.iter().any(|o| o.0 == *key) {
            let exact = p.percent().or_else(|| p.number()).filter(|n| n.abs() <= 100.0);
            let amount = match exact {
                Some(n) if *key == "exposure" && p.percent().is_some() => n / 50.0,
                Some(n) => n,
                None => v * strength,
            };
            // "lift the shadows" and "bring down the highlights".
            let s = if p.has("lift|open|open up|recover") && *key == "shadows" { 1.0 } else if p.has("recover|protect|tame") && *key == "highlights" || p.has("crush|crushed|deeper|deepen") && *key == "blacks" { -1.0 } else { sign };
            out.push((key, if amount < 0.0 { amount } else { amount * s }));
        }
    }
    out.retain(|(k, _)| !(*k == "highlights" && p.has("best highlights|highlights reel|highlight reel")));
    let mut seen = HashSet::new();
    out.retain(|o| seen.insert(o.0));
    out
}

/// 0.5 for "a bit", 1 for nothing said and up to 1.7 for "much".
pub(super) fn strength(p: &Phrase) -> f64 {
    if p.has("a bit|a little|slightly|slight|a touch|subtle|subtly|a tad|gently|little|tiny|soft") {
        0.5
    } else if p.has("very|much|a lot|way|heavy|heavily|strong|strongly|extreme|extremely|super|really|lots") {
        1.7
    } else {
        1.0
    }
}

/// Params that set how strong an effect is, best first.
const AMOUNTS: &[&str] = &["amount", "intensity", "radius", "length", "luma", "smoothness", "size", "opacity", "density", "strength", "semitones", "mix", "dust", "ratio", "angle", "height", "levels", "distance", "width", "count", "rate"];

/// Settings an effect gets from words such as "strong" or "30%".
pub(super) fn tuned(def: &Def, p: &Phrase, mut params: ParamMap) -> ParamMap {
    let Some(d) = AMOUNTS.iter().find_map(|k| def.param(k)) else { return params };
    if params.contains_key(d.key) {
        return params;
    }
    let registry::ParamKind::Number { default, min, max, .. } = d.kind else { return params };
    use super::words::Kind;
    let given = p.first(|k| match k {
        Kind::Percent(n) if max <= 100.0 && max > 1.0 => Some(n),
        Kind::Percent(n) if max <= 1.0 => Some(n / 100.0),
        Kind::Percent(n) => Some(default * n / 50.0),
        Kind::Pixels(n) if d.key != "amount" || max > 100.0 => Some(n),
        _ => None,
    });
    let v = match given {
        Some(v) => v,
        None if strength(p) != 1.0 => default * strength(p),
        None => return params,
    };
    params.extend(map([(d.key, Value::Num(v.clamp(min, max)))]));
    params
}

#[cfg(test)]
mod tests {
    use super::super::words::{clauses, read};
    use super::*;

    fn p(t: &str) -> Phrase {
        clauses(read(t, &HashSet::new())).remove(0)
    }

    #[test]
    fn every_registry_name_is_found() {
        for (defs, find) in [
            (&registry::EFFECTS, effects as fn(&Phrase) -> Vec<Named>),
            (&registry::AUDIO_EFFECTS, sound_effects),
            (&registry::TRANSITIONS, transitions),
            (&registry::GENERATORS, generators),
        ] {
            for d in defs.iter().filter(|d| !matches!(d.kind, "crossfade" | "title" | "caption" | "path")) {
                let v = find(&p(&format!("add a {} effect", d.name)));
                assert!(v.iter().any(|n| n.kind == d.kind), "{} gives {v:?}", d.name);
            }
        }
        // Every synonym names a real kind with real settings.
        for (rows, defs) in [(EFFECTS, &registry::EFFECTS), (SOUND_EFFECTS, &registry::AUDIO_EFFECTS), (TRANSITIONS, &registry::TRANSITIONS), (GENERATORS, &registry::GENERATORS)] {
            for (w, k, set) in rows {
                let d = defs.iter().find(|d| d.kind == *k).unwrap_or_else(|| panic!("{k} for {w}"));
                for (key, v) in settings(set) {
                    let def = d.param(&key).unwrap_or_else(|| panic!("{k} has no {key}"));
                    assert_eq!(def.check(v.value.clone()), Ok(v.value), "{k} {key}");
                }
            }
        }
    }

    #[test]
    fn colour_words() {
        assert_eq!(color_change(&p("make it warmer")), [("temperature", 25.0)]);
        assert_eq!(color_change(&p("a bit less saturated")), [("saturation", -12.5)]);
        assert_eq!(color_change(&p("add more contrast")), [("contrast", 22.0)]);
        assert_eq!(color_change(&p("reduce the highlights")), [("highlights", -30.0)]);
        assert_eq!(color_change(&p("it is too dark")), [("exposure", 0.5)]);
        assert_eq!(color_change(&p("lift the shadows")), [("shadows", 30.0)]);
    }
}
