//! What the library holds, and which of it stands in which column.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use vv_core::model::Project;
use vv_engine::library::recipes::{Recipe, Way};
use vv_engine::library::{self, Asset, Kind};

use super::place;
use crate::effects::entries::{self, Entry, Make};

/// A column. The person's own pictures and films have one only when there are some.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Part {
    Music,
    Sounds,
    Titles,
    Templates,
    Recipes,
    Own,
}

impl Part {
    pub const ALL: [Part; 6] = [Part::Music, Part::Sounds, Part::Titles, Part::Templates, Part::Recipes, Part::Own];

    pub fn name(self) -> &'static str {
        match self {
            Part::Music => "Music",
            Part::Sounds => "Sounds",
            Part::Titles => "Titles",
            Part::Templates => "Templates",
            Part::Recipes => "Recipes",
            Part::Own => "Pictures and film",
        }
    }

    /// Sounds, recipes and files are rows, titles and templates cards.
    pub fn rows(self) -> bool {
        !matches!(self, Part::Titles | Part::Templates)
    }

    /// What a row brings with it, "Pictures and film" apart: these are heard.
    pub fn heard(self) -> bool {
        matches!(self, Part::Music | Part::Sounds)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Thing {
    /// Music and sounds that come with the program.
    Sound(&'static Asset),
    /// Titles and templates, as the list Titles has them too.
    Made(Entry),
    /// How a kind of film is made.
    Recipe(Arc<Recipe>),
    /// A file of the person.
    File(PathBuf),
}

impl Thing {
    pub fn key(&self) -> String {
        match self {
            Thing::Sound(a) => a.id.clone(),
            Thing::Made(e) => e.id.clone(),
            Thing::Recipe(r) => format!("recipe:{}", r.id),
            Thing::File(p) => p.display().to_string(),
        }
    }

    pub fn name(&self) -> String {
        match self {
            Thing::Sound(a) => a.name.clone(),
            Thing::Made(e) => e.name.clone(),
            Thing::Recipe(r) => r.name.clone(),
            Thing::File(p) => p.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        }
    }

    /// The few dim words after the name.
    pub fn words(&self) -> String {
        match self {
            Thing::Sound(a) => a.category.clone(),
            Thing::Made(e) => e.category.clone(),
            Thing::Recipe(r) => match r.way() {
                Way::Cut => "From footage".into(),
                Way::Cards => "From words".into(),
                Way::Template => "From a template".into(),
                Way::Words => "With an AI".into(),
            },
            Thing::File(p) => p.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        }
    }

    pub fn part(&self) -> Part {
        match self {
            Thing::Sound(a) if a.kind == Kind::Music => Part::Music,
            Thing::Sound(_) => Part::Sounds,
            Thing::Made(e) if matches!(e.make, Make::Template(_)) => Part::Templates,
            Thing::Made(_) => Part::Titles,
            Thing::Recipe(_) => Part::Recipes,
            Thing::File(p) if file_kind(p) == "Sound" => Part::Sounds,
            Thing::File(_) => Part::Own,
        }
    }

    pub fn is_own(&self) -> bool {
        match self {
            Thing::Recipe(r) => r.is_own(),
            _ => matches!(self, Thing::File(_)),
        }
    }
}

pub fn file_kind(p: &Path) -> &'static str {
    let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match ext.as_str() {
        "wav" | "mp3" | "flac" | "ogg" | "opus" | "m4a" | "aac" | "aif" | "aiff" => "Sound",
        "png" | "jpg" | "jpeg" | "webp" | "tif" | "tiff" | "bmp" | "gif" | "exr" | "svg" => "Picture",
        _ => "Film",
    }
}

/// The titles and templates that come with the program, in the order of the library.
static MADE: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let mut all: Vec<Entry> = entries::entries(&[]).into_iter().filter(|e| library::asset(&e.id).is_some() && matches!(e.make, Make::Title(_) | Make::Template(_))).collect();
    all.sort_by_key(|e| library::assets().iter().position(|a| a.id == e.id));
    all
});

pub fn made(id: &str) -> Option<Entry> {
    MADE.iter().find(|e| e.id == id).cloned()
}

/// What the head of the library asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Want {
    pub words: String,
    /// One column, or all of them.
    pub only: Option<Part>,
    /// Only the favourites, or only the person's own files.
    pub liked: bool,
    pub mine: bool,
}

/// The columns with what stands in them. A search with words is ordered by how well things fit. Own files come first.
pub fn columns(want: &Want, own: &[PathBuf], recipes: &[Arc<Recipe>], liked: &BTreeSet<String>) -> Vec<(Part, Vec<Thing>)> {
    let words = want.words.trim();
    let each: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let fits = |t: &Thing| {
        let mut text = format!("{} {}", t.name(), t.words());
        if let Thing::Recipe(r) = t {
            text = format!("{text} {} {}", r.about, r.words.join(" "));
        }
        let text = text.to_lowercase();
        each.iter().all(|w| text.contains(w.as_str()))
    };
    let of = |kind: Kind| -> Vec<Thing> {
        if want.mine {
            return vec![];
        }
        let ids: Vec<&'static Asset> = if words.is_empty() { library::assets().iter().filter(|a| a.kind == kind).collect() } else { library::search(Some(kind), words) };
        ids.into_iter().filter_map(|a| if matches!(kind, Kind::Music | Kind::Sound) { Some(Thing::Sound(a)) } else { made(&a.id).map(Thing::Made) }).collect()
    };
    let files = |part: Part| own.iter().cloned().map(Thing::File).filter(move |t| t.part() == part).filter(|t| fits(t));
    Part::ALL
        .into_iter()
        .filter(|p| want.only.is_none_or(|o| o == *p || o == Part::Own && *p == Part::Own))
        .map(|p| {
            let all: Vec<Thing> = match p {
                Part::Music => of(Kind::Music),
                Part::Sounds => files(p).chain(of(Kind::Sound)).collect(),
                Part::Titles => of(Kind::Title),
                Part::Templates => of(Kind::Template),
                Part::Recipes => recipes.iter().cloned().map(Thing::Recipe).filter(|t| (!want.mine || t.is_own()) && fits(t)).collect(),
                Part::Own => files(p).collect(),
            };
            (p, all.into_iter().filter(|t| !want.liked || liked.contains(&t.key())).collect::<Vec<_>>())
        })
        .filter(|(_, all)| !all.is_empty())
        .collect()
}

/// The keys of the sounds and own files that are in the film.
pub fn in_film(p: &Project, folder: &str) -> HashSet<String> {
    let unused = vv_core::query::unused_media(p);
    p.media.iter().filter(|m| !unused.contains(&m.id)).map(|m| place::origin(m, folder).map_or_else(|| m.path.clone(), |a| a.id.clone())).collect()
}

/// "4 in this film, 18 in all", or only the number.
pub fn count_line(all: &[Thing], used: &HashSet<String>) -> String {
    match all.iter().filter(|t| used.contains(&t.key())).count() {
        0 => all.len().to_string(),
        n => format!("{n} in this film, {} in all", all.len()),
    }
}

/// The name of a key, from 0 for C to 11 for B.
pub fn key_name(key: u8) -> &'static str {
    ["C", "C sharp", "D", "E flat", "E", "F", "F sharp", "G", "A flat", "A", "B flat", "B"][key as usize % 12]
}

/// What a licence means for the person.
pub fn licence(id: &str) -> String {
    match id {
        "CC0-1.0" => "Free, no credit needed".into(),
        "" => "Not known".into(),
        other => other.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(want: Want, own: &[&str], liked: &[&str]) -> Vec<(Part, usize)> {
        let own: Vec<PathBuf> = own.iter().map(PathBuf::from).collect();
        columns(&want, &own, &[], &liked.iter().map(|s| s.to_string()).collect()).into_iter().map(|(p, all)| (p, all.len())).collect()
    }

    #[test]
    fn everything_stands_in_one_column() {
        let all = names(Want::default(), &["/x/logo.png", "/x/sting.wav"], &[]);
        assert_eq!(all.iter().map(|c| c.0).collect::<Vec<_>>(), [Part::Music, Part::Sounds, Part::Titles, Part::Templates, Part::Own]);
        let of = |k: Kind| library::assets().iter().filter(|a| a.kind == k).count();
        assert_eq!(all.iter().map(|c| c.1).collect::<Vec<_>>(), [of(Kind::Music), of(Kind::Sound) + 1, of(Kind::Title), of(Kind::Template), 1]);
        let mut keys: Vec<String> = columns(&Want::default(), &[], &[], &BTreeSet::new()).into_iter().flat_map(|c| c.1).map(|t| t.key()).collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), n);
        assert_eq!(names(Want::default(), &[], &[]).len(), 4, "no column for own pictures without one");
    }

    #[test]
    fn words_and_switches_narrow_it() {
        let whoosh = Want { words: "whoosh".into(), ..Default::default() };
        let found = names(whoosh.clone(), &["/x/Whoosh mine.wav", "/x/logo.png"], &[]);
        let all = names(Want::default(), &[], &[]);
        assert!(found.iter().any(|c| c.0 == Part::Sounds && c.1 > 1 && c.1 < all[1].1), "{found:?}");
        assert_eq!(names(Want { mine: true, ..whoosh }, &["/x/Whoosh mine.wav", "/x/logo.png"], &[]), [(Part::Sounds, 1)]);
        assert_eq!(names(Want { only: Some(Part::Titles), ..Default::default() }, &["/x/logo.png"], &[]), [all[2]]);
        let first = columns(&Want::default(), &[], &[], &BTreeSet::new())[0].1[0].key();
        assert_eq!(names(Want { liked: true, ..Default::default() }, &[], &[&first]), [(Part::Music, 1)]);
        assert!(names(Want { words: "zzz".into(), ..Default::default() }, &[], &[]).is_empty());
    }

    #[test]
    fn recipes_are_found_by_what_people_call_the_film() {
        let book: Vec<Arc<Recipe>> = library::recipes::Book::built_in().iter().cloned().collect();
        let find = |want: Want, liked: &[&str]| columns(&Want { only: Some(Part::Recipes), ..want }, &[], &book, &liked.iter().map(|s| s.to_string()).collect()).into_iter().flat_map(|c| c.1).map(|t| t.name()).collect::<Vec<_>>();
        assert_eq!(find(Want::default(), &[]).len(), book.len());
        assert!(find(Want { words: "bulletin".into(), ..Default::default() }, &[]).contains(&"News report".to_string()));
        assert_eq!(find(Want { liked: true, ..Default::default() }, &["recipe:vlog"]), ["Vlog"]);
        assert!(find(Want { mine: true, ..Default::default() }, &[]).is_empty(), "none of them is the person's own");
    }

    #[test]
    fn a_column_says_what_is_in_the_film() {
        let all = columns(&Want { only: Some(Part::Sounds), ..Default::default() }, &[], &[], &BTreeSet::new()).remove(0).1;
        assert_eq!(count_line(&all[..3], &HashSet::new()), "3");
        assert_eq!(count_line(&all[..3], &HashSet::from([all[1].key(), "elsewhere".into()])), "1 in this film, 3 in all");
    }
}
