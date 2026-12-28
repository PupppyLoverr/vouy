//! Everything the panel lists: what the registry knows, what comes with the app, and what the user saved.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use vv_core::ParamMap;
use vv_core::registry::{self, Def};
use vv_engine::library::{self, Kind};

use crate::presets::Preset;

/// What kind of thing an entry is. The list Titles holds the first, the list Effects all others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Titles,
    Effects,
    Transitions,
    Sound,
    Moves,
}

impl Section {
    pub const ALL: [Section; 5] = [Section::Titles, Section::Effects, Section::Transitions, Section::Sound, Section::Moves];

    /// What stands before the name of its groups. The groups of titles and effects speak for themselves.
    fn before(self) -> &'static str {
        match self {
            Section::Titles | Section::Effects => "",
            Section::Transitions => "Transitions",
            Section::Sound => "Sound",
            Section::Moves => "Moves",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Section::Titles => "typography",
            Section::Effects => "effects",
            Section::Transitions => "transition",
            Section::Sound => "waveform",
            Section::Moves => "keyframes",
        }
    }
}

/// What an entry puts into the project.
#[derive(Clone, Debug, PartialEq)]
pub enum Make {
    /// An effect on picture or sound.
    Effect {
        kind: String,
        params: ParamMap,
        sound: bool,
    },
    /// `frames` counts at 30 frames per second. Without it the usual length is taken.
    Transition {
        kind: String,
        params: ParamMap,
        frames: Option<i64>,
    },
    Generator {
        kind: String,
    },
    /// Titles, templates and moves of the library, by their id there.
    Title(String),
    Template(String),
    Motion(String),
    /// Big letters filled with a clip of the film.
    Letters,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub section: Section,
    pub name: String,
    pub category: String,
    pub about: String,
    pub make: Make,
    /// How long it is in the film, where it has a length of its own.
    pub seconds: Option<f64>,
    /// Saved by the user, so it can be removed.
    pub own: bool,
    /// The effects that follow the first one, where a whole row was saved.
    pub more: Vec<(String, ParamMap)>,
    words: String,
}

impl Entry {
    fn new(id: String, section: Section, name: &str, category: &str, about: &str, make: Make, more: &str) -> Self {
        let words = format!("{name} {category} {about} {more}").to_lowercase();
        Entry { id, section, name: name.into(), category: category.into(), about: about.into(), make, seconds: None, own: false, more: vec![], words }
    }

    /// Name, group and description in small letters, for a search.
    pub fn words(&self) -> &str {
        &self.words
    }

    fn lasts(mut self, seconds: Option<f64>) -> Self {
        self.seconds = seconds;
        self
    }

    pub fn matches(&self, words: &str) -> bool {
        words.to_lowercase().split_whitespace().all(|w| self.words.contains(w))
    }
}

/// American and other usual words for things that have a British name here.
fn also(kind: &str) -> &'static str {
    match kind {
        "color" => "color grade exposure saturation temperature",
        "mono" => "monochrome grayscale greyscale",
        "gaussian_blur" => "gaussian soft",
        "lut" => "lut cube table",
        "pixelate" => "pixelate pixel censor",
        "chroma_key" => "chroma key greenscreen",
        "remove_background" => "cutout rotoscope roto",
        "stabilize" => "stabilize steady warp",
        "chromatic" => "chromatic aberration rgb split",
        "old_film" => "vintage retro scratches",
        "vhs" => "retro tape analog",
        "film_grain" => "noise",
        "eq" => "equalizer",
        "noise_reduction" => "denoise hiss clean",
        "distortion" => "distortion overdrive",
        "ducking" => "sidechain",
        "cross_dissolve" => "fade crossfade",
        "wipe" => "swipe",
        "morph" => "jump cut smooth optical flow",
        _ => "",
    }
}

static BUILT_IN: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let mut out = vec![];
    let id = |group: &str, d: &Def| format!("{group}/{}", d.kind);
    for d in registry::EFFECTS.iter() {
        out.push(Entry::new(
            id("effect", d),
            Section::Effects,
            // A look is called a look everywhere in the window.
            if d.kind == "lut" { "Look from a file" } else { d.name },
            d.category,
            d.about,
            Make::Effect { kind: d.kind.into(), params: ParamMap::new(), sound: false },
            also(d.kind),
        ));
    }
    for d in registry::TRANSITIONS.iter() {
        out.push(Entry::new(
            id("cut", d),
            Section::Transitions,
            d.name,
            d.category,
            d.about,
            Make::Transition { kind: d.kind.into(), params: ParamMap::new(), frames: None },
            also(d.kind),
        ));
    }
    for a in library::search(Some(Kind::Transition), "") {
        let Some((kind, params, frames)) = library::transition(&a.id) else { continue };
        let about = library::about(&a.id).unwrap_or_default();
        out.push(Entry::new(
            a.id.clone(),
            Section::Transitions,
            &a.name,
            &a.category,
            &about,
            Make::Transition { kind, params, frames: Some(frames) },
            &a.tags.join(" "),
        ));
    }
    out.push(Entry::new(
        LETTERS.into(),
        Section::Titles,
        "Letters filled with footage",
        "Titles",
        "Big letters cut out of a clip. The clip plays inside them.",
        Make::Letters,
        "matte mask knockout cutout video in text",
    ));
    for kind in [Kind::Title, Kind::Template] {
        for a in library::search(Some(kind), "") {
            let about = library::about(&a.id).unwrap_or_default();
            let (make, group) = match kind {
                Kind::Title => (Make::Title(a.id.clone()), a.category.clone()),
                _ => (Make::Template(a.id.clone()), "Templates".to_string()),
            };
            let more = format!("{} {}", a.category, a.tags.join(" "));
            out.push(Entry::new(a.id.clone(), Section::Titles, &a.name, &group, &about, make, &more).lasts(a.seconds));
        }
    }
    // Captions have a track and a list of their own.
    for d in registry::GENERATORS.iter().filter(|d| d.kind != "caption") {
        out.push(Entry::new(id("generator", d), Section::Titles, d.name, d.category, d.about, Make::Generator { kind: d.kind.into() }, "generator"));
    }
    for d in registry::AUDIO_EFFECTS.iter() {
        out.push(Entry::new(
            id("sound", d),
            Section::Sound,
            d.name,
            d.category,
            d.about,
            Make::Effect { kind: d.kind.into(), params: ParamMap::new(), sound: true },
            also(d.kind),
        ));
    }
    for a in library::search(Some(Kind::Motion), "") {
        let about = library::about(&a.id).unwrap_or_default();
        out.push(Entry::new(a.id.clone(), Section::Moves, &a.name, &a.category, &about, Make::Motion(a.id.clone()), &a.tags.join(" ")));
    }
    out
});

/// The id of the letters that are filled with footage.
pub const LETTERS: &str = "letters";

/// Every entry, the saved ones of a section first.
pub fn entries(saved: &[Preset]) -> Vec<Entry> {
    let own = saved.iter().filter_map(|p| {
        let (def, sound) = registry::effect(&p.kind).map(|d| (d, false)).or_else(|| registry::audio_effect(&p.kind).map(|d| (d, true)))?;
        let section = if sound { Section::Sound } else { Section::Effects };
        let make = Make::Effect { kind: p.kind.clone(), params: p.params.clone(), sound };
        let of = |kind: &str| if sound { registry::audio_effect(kind) } else { registry::effect(kind) };
        let more: Vec<(String, ParamMap)> = p.more.iter().filter(|m| of(&m.0).is_some()).cloned().collect();
        let about = match more.len() {
            0 => format!("{} with your settings.", def.name),
            _ => format!("{} with your settings.", std::iter::once(def.name).chain(more.iter().filter_map(|m| of(&m.0)).map(|d| d.name)).collect::<Vec<_>>().join(", ")),
        };
        Some(Entry { own: true, more, ..Entry::new(format!("own/{}/{}", p.kind, p.name), section, &p.name, "Saved", &about, make, def.name) })
    });
    own.chain(BUILT_IN.iter().cloned()).collect()
}

/// The entry with an id.
pub fn find(id: &str, cx: &gpui::App) -> Option<Entry> {
    BUILT_IN.iter().find(|e| e.id == id).cloned().or_else(|| entries(&crate::presets::all(cx)).into_iter().find(|e| e.id == id))
}

/// A heading with the places of its entries in the full list.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub items: Vec<usize>,
}

/// The names of the groups of things that somebody chose or used, which stand first.
pub const LIKED: &str = "Favourites";
pub const LATELY: &str = "Used last";

/// What a list shows: the favourites and the ones used last, then each category. A search looks through the names and
/// says each thing once.
pub fn groups(all: &[Entry], titles: bool, search: &str, liked: &BTreeSet<String>, recent: &[String]) -> Vec<Group> {
    let search = search.trim();
    let mine = |e: &Entry| (e.section == Section::Titles) == titles;
    let mut out: Vec<Group> = vec![];
    if search.is_empty() {
        let first = |name: &str, items: Vec<usize>| (!items.is_empty()).then(|| Group { name: name.into(), items });
        out.extend(first(LIKED, (0..all.len()).filter(|i| mine(&all[*i]) && liked.contains(&all[*i].id)).collect()));
        let known = recent.iter().filter_map(|id| all.iter().position(|e| e.id == *id && mine(e)));
        // More than a few would push the categories away.
        out.extend(first(LATELY, known.take(4).collect()));
    }
    let own = out.len();
    let mut hits: Vec<usize> = (0..all.len()).filter(|i| mine(&all[*i]) && all[*i].matches(search)).collect();
    if !search.is_empty() {
        // Names that begin with the search come first.
        let first = search.to_lowercase();
        hits.sort_by_key(|i| !all[*i].name.to_lowercase().starts_with(&first));
    }
    for i in hits {
        let e = &all[i];
        let name = match e.section.before() {
            "" => e.category.clone(),
            before => format!("{before}, {}", e.category.to_lowercase()),
        };
        match out[own..].iter_mut().find(|g| g.name == name) {
            Some(g) => g.items.push(i),
            None => out.push(Group { name, items: vec![i] }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> BTreeSet<String> {
        BTreeSet::new()
    }

    #[test]
    fn everything_is_listed_once() {
        let all = entries(&[]);
        let ids: BTreeSet<&str> = all.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids.len(), all.len());
        for d in registry::EFFECTS.iter() {
            assert!(ids.contains(format!("effect/{}", d.kind).as_str()));
        }
        let (titles, effects) = (groups(&all, true, "", &none(), &[]), groups(&all, false, "", &none(), &[]));
        let n = |g: &[Group]| g.iter().map(|g| g.items.len()).sum::<usize>();
        assert_eq!(n(&titles) + n(&effects), all.len());
        for s in Section::ALL {
            assert!(all.iter().any(|e| e.section == s), "{s:?} is empty");
        }
        assert!(!ids.contains("generator/caption"));
        let names: BTreeSet<&str> = titles.iter().chain(&effects).map(|g| g.name.as_str()).collect();
        assert_eq!(names.len(), titles.len() + effects.len(), "no two groups have the same name");
    }

    #[test]
    fn search_knows_other_words() {
        let all = entries(&[]);
        let names = |titles, words: &str| -> Vec<String> {
            groups(&all, titles, words, &none(), &[]).iter().flat_map(|g| g.items.iter().map(|i| all[*i].id.clone())).collect()
        };
        assert_eq!(names(false, "blur")[0], "effect/gaussian_blur", "names that begin with the word come first");
        assert!(names(false, "greyscale").contains(&"effect/mono".to_string()));
        assert!(names(true, "knockout").contains(&LETTERS.to_string()));
        assert!(names(false, "zzz").is_empty());
    }

    #[test]
    fn favourites_saved_and_used_last() {
        let saved = Preset { name: "Dream".into(), kind: "glow".into(), params: ParamMap::new(), more: vec![("vignette".into(), ParamMap::new()), ("no_such".into(), ParamMap::new())] };
        let all = entries(&[saved, Preset { name: "Gone".into(), kind: "no_such".into(), params: ParamMap::new(), more: vec![] }]);
        assert_eq!((all[0].more.len(), all[0].about.as_str()), (1, "Glow, Vignette with your settings."));
        assert!(all[0].own && all[0].id == "own/glow/Dream" && !all.iter().any(|e| e.name == "Gone"));
        let recent = ["effect/glow".to_string(), "effect/gone".into(), "generator/solid".into()];
        let liked = BTreeSet::from(["effect/vhs".to_string()]);
        let g = groups(&all, false, "", &liked, &recent);
        assert_eq!((g[0].name.as_str(), all[g[0].items[0]].id.as_str()), (LIKED, "effect/vhs"));
        assert_eq!((g[1].name.as_str(), g[1].items.len(), g[2].name.as_str()), (LATELY, 1, "Saved"));
        assert_eq!(groups(&all, false, "vhs", &liked, &recent).len(), 1, "a search says each thing once");
    }
}
