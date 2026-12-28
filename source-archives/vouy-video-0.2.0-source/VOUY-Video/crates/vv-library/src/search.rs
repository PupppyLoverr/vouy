//! Word search over names, tags and categories that forgives endings, small typos and other words for the same thing.

use crate::{Asset, Kind, assets};
use std::sync::LazyLock;

/// Words that people use for each other. Every word of a row finds the others, a little weaker.
const SAME: &[&str] = &[
    "whoosh swoosh swish swipe woosh",
    "impact hit slam bang punch",
    "boom explosion blast",
    "bass sub low rumble",
    "riser rise build buildup uplifter tension",
    "click tap press button",
    "notification alert ping chime bell ding",
    "typing keyboard type typewriter",
    "wind breeze gale",
    "rain storm shower",
    "sea ocean waves beach water",
    "city traffic street urban town",
    "forest birds nature woods woodland",
    "fire flames campfire burning",
    "space sci-fi scifi cosmic futuristic",
    "glitch error digital broken",
    "static noise interference",
    "happy cheerful joyful uplifting positive bright",
    "sad emotional melancholy tender",
    "scary horror creepy dark tense",
    "calm peaceful relaxing ambient quiet gentle soft",
    "epic trailer heroic huge",
    "electronic synth techno edm dance house",
    "lofi lo-fi chill study chillhop",
    "business corporate office company",
    "funny comedy playful quirky silly",
    "cinematic film movie cinema",
    "title text heading headline caption",
    "lower third name strap nametag",
    "quote saying citation testimonial",
    "countdown timer clock",
    "chapter section part",
    "credits ending outro end finish",
    "intro opener opening start",
    "social instagram tiktok youtube reel shorts vertical",
    "subscribe follow like",
    "news breaking report",
    "hud technology tech futuristic interface",
    "arrow callout pointer label",
    "number stat statistic counter data",
    "price sale shop offer",
    "zoom push dolly",
    "pan drift move",
    "shake handheld wobble jitter",
    "bounce pop elastic spring",
    "slide enter fly",
    "spin rotate turn roll",
    "beat pulse rhythm",
    "photo picture image still",
    "dissolve fade crossfade blend",
    "wipe blinds",
    "flash light leak flare",
    "vintage retro old nostalgic aged",
    "vhs tape video camcorder",
    "black white monochrome noir grey gray bw",
    "warm golden sunset orange",
    "cold cool blue winter",
    "night dark moon",
    "wedding romantic love romance",
    "travel holiday trip vlog vacation",
    "product advert commercial ad",
    "podcast interview talk speaker",
    "colour color",
    "grade look lut filter",
    "slideshow album gallery",
    "tutorial lesson howto guide",
];

const SKIP: &[&str] = &["a", "an", "the", "of", "for", "and", "with", "in", "to", "some", "my", "is"];

struct Entry {
    name: Vec<String>,
    tags: Vec<String>,
    category: Vec<String>,
    id: Vec<String>,
}

fn split(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(stem).collect()
}

/// Cuts common endings, so that "clicks" and "clicking" meet "click".
fn stem(w: &str) -> String {
    if !w.is_ascii() {
        return w.into();
    }
    let n = w.len();
    let cut = if n > 5 && w.ends_with("ing") {
        let base = &w[..n - 3];
        let b = base.as_bytes();
        // "running" to "run", but "falling" keeps both letters.
        if b.len() > 3 && b[b.len() - 1] == b[b.len() - 2] && !matches!(b[b.len() - 1], b'l' | b's') { &base[..base.len() - 1] } else { base }
    } else if n > 4 && w.ends_with("ies") {
        return format!("{}y", &w[..n - 3]);
    } else if n > 4 && ["shes", "ches", "xes", "sses"].iter().any(|e| w.ends_with(e)) {
        &w[..n - 2]
    } else if n > 3 && w.ends_with('s') && !w.ends_with("ss") {
        &w[..n - 1]
    } else {
        w
    };
    cut.into()
}

static INDEX: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    assets()
        .iter()
        .map(|a| Entry {
            name: split(&a.name),
            tags: a.tags.iter().flat_map(|t| split(t)).collect(),
            category: split(&a.category),
            id: split(a.id.split_once('/').map_or(&a.id, |p| p.1)),
        })
        .collect()
});
static GROUPS: LazyLock<Vec<Vec<String>>> = LazyLock::new(|| SAME.iter().map(|g| split(g)).collect());

/// Whether two words are one typing mistake apart. Short words must match.
fn near(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (a, b) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if a.len() < 4 || b.len() - a.len() > 1 {
        return false;
    }
    let i = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if a.len() < b.len() {
        return a[i..] == b[i + 1..];
    }
    // One wrong letter, or two that changed places.
    i == a.len() || a[i + 1..] == b[i + 1..] || (i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
}

fn meets(want: &str, have: &str) -> f32 {
    if want == have {
        1.0
    } else if want.len() >= 2 && have.starts_with(want) {
        0.75
    } else if want.len() >= 4 && have.contains(want) {
        0.5
    } else if near(want, have) {
        0.45
    } else {
        0.0
    }
}

fn best(want: &str, list: &[String]) -> f32 {
    list.iter().map(|h| meets(want, h)).fold(0.0, f32::max)
}

fn score(want: &str, e: &Entry) -> f32 {
    (best(want, &e.name) * 10.0).max(best(want, &e.id) * 9.0).max(best(want, &e.tags) * 6.0).max(best(want, &e.category) * 5.0)
}

pub(crate) fn search(kind: Option<Kind>, words: &str) -> Vec<&'static Asset> {
    let of_kind = |a: &&Asset| kind.is_none_or(|k| k == a.kind);
    let all = split(words);
    let mut want: Vec<&String> = all.iter().filter(|w| !SKIP.contains(&w.as_str())).collect();
    if want.is_empty() {
        want = all.iter().collect();
    }
    if want.is_empty() {
        return assets().iter().filter(of_kind).collect();
    }
    let others: Vec<Vec<&String>> = want.iter().map(|w| GROUPS.iter().filter(|g| g.contains(w)).flatten().filter(|o| o != w).collect()).collect();
    let mut found: Vec<(f32, &Asset)> = assets()
        .iter()
        .zip(INDEX.iter())
        .filter(|(a, _)| of_kind(a))
        .filter_map(|(a, e)| {
            let mut hits = 0;
            let mut total = 0.0;
            for (w, o) in want.iter().zip(&others) {
                let s = o.iter().map(|o| score(o, e) * 0.55).fold(score(w, e), f32::max);
                hits += (s > 0.0) as usize;
                total += s;
            }
            // Someone who types several words wants most of them. One stray word does not empty the list.
            (hits > 0 && hits * 2 >= want.len()).then(|| (total * hits as f32 / want.len() as f32, a))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().map(|f| f.1).collect()
}
