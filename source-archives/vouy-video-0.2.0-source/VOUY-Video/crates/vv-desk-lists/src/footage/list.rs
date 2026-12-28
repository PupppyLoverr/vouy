//! What the list of footage holds: which files fit, in which order, under which folders.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use vv_core::model::{MediaItem, MediaKind, Project};
use vv_core::{Id, query};

/// Which files the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Video,
    Image,
    Sound,
    Unused,
    Offline,
}

impl Filter {
    /// With the name in the menu, and the words for "Only ..." while it is on.
    pub const ALL: [(Filter, &'static str, &'static str); 6] = [
        (Filter::All, "Everything", ""),
        (Filter::Video, "Video", "Only video"),
        (Filter::Image, "Pictures", "Only pictures"),
        (Filter::Sound, "Sound", "Only sound"),
        (Filter::Unused, "Not in the film yet", "Only what is not in the film yet"),
        (Filter::Offline, "Missing files", "Only missing files"),
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// As the files were added.
    #[default]
    Added,
    Name,
    Length,
    Kind,
    Rating,
}

impl Sort {
    pub const ALL: [(Sort, &'static str); 5] =
        [(Sort::Added, "As added"), (Sort::Name, "By name"), (Sort::Length, "By length"), (Sort::Kind, "By kind"), (Sort::Rating, "By rating")];
}

/// The words a file can be found by, made once and again when the file changes.
#[derive(Default)]
pub struct Words {
    of: HashMap<Id, (Arc<MediaItem>, String)>,
}

impl Words {
    fn fits(&mut self, m: &Arc<MediaItem>, words: &[String]) -> bool {
        if self.of.get(&m.id).is_none_or(|k| !Arc::ptr_eq(&k.0, m)) {
            let file = m.path.rsplit(['/', '\\']).next().unwrap_or_default();
            let all = format!("{}\n{}\n{}\n{file}", m.name, m.tags.join("\n"), m.info.video_codec).to_lowercase();
            self.of.insert(m.id, (m.clone(), all));
        }
        words.iter().all(|w| self.of[&m.id].1.contains(w))
    }
}

/// What the list was asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Want {
    pub filter: Filter,
    pub sort: Sort,
    pub down: bool,
}

/// The files that fit, in order. Words are looked for in the name, the tags, the codec and the name on the disk.
pub fn listed(p: &Project, words: &str, want: Want, known: &mut Words, offline: impl Fn(Id) -> bool) -> Vec<Arc<MediaItem>> {
    let words: Vec<String> = words.to_lowercase().split_whitespace().map(str::to_string).collect();
    let unused: HashSet<Id> = if want.filter == Filter::Unused { query::unused_media(p).into_iter().collect() } else { HashSet::new() };
    let kind = |m: &MediaItem| match want.filter {
        Filter::All => true,
        Filter::Video => m.kind == MediaKind::Video,
        Filter::Image => m.kind == MediaKind::Image,
        Filter::Sound => m.kind == MediaKind::Audio,
        Filter::Unused => unused.contains(&m.id),
        Filter::Offline => offline(m.id),
    };
    let mut out: Vec<Arc<MediaItem>> = p.media.iter().filter(|m| kind(m) && (words.is_empty() || known.fits(m, &words))).cloned().collect();
    match want.sort {
        Sort::Added => {}
        Sort::Name => out.sort_by_cached_key(|m| m.name.to_lowercase()),
        Sort::Length => out.sort_by(|a, b| a.info.duration.total_cmp(&b.info.duration)),
        Sort::Kind => out.sort_by_key(|m| m.kind as u8),
        Sort::Rating => out.sort_by_key(|m| std::cmp::Reverse(m.rating)),
    }
    if want.down {
        out.reverse();
    }
    out
}

/// A folder with its place among the others ("Day 1 / Birds").
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: Id,
    pub path: String,
}

/// The folders of a film, each after the one that holds it.
pub fn folders(p: &Project) -> Vec<Folder> {
    let mut out = vec![];
    let mut open: Vec<(Option<Id>, String)> = vec![(None, String::new())];
    while let Some((parent, before)) = open.pop() {
        if let Some(id) = parent {
            out.push(Folder { id, path: before.clone() });
        }
        for b in p.bins.iter().rev().filter(|b| b.parent == parent && !out.iter().any(|f| f.id == b.id)) {
            open.push((Some(b.id), if before.is_empty() { b.name.clone() } else { format!("{before} / {}", b.name) }));
        }
    }
    out
}

/// One part of the list: the files without a folder, or a folder.
#[derive(Clone, Debug)]
pub struct Part {
    pub folder: Option<Folder>,
    pub files: Vec<Arc<MediaItem>>,
}

/// The files by folder. While only some files are shown, folders with none of them are left out.
pub fn parts(p: &Project, files: Vec<Arc<MediaItem>>, all: bool) -> Vec<Part> {
    let folders = folders(p);
    let place: HashMap<Id, usize> = folders.iter().enumerate().map(|(i, f)| (f.id, i + 1)).collect();
    let mut out: Vec<Part> = std::iter::once(None).chain(folders.into_iter().map(Some)).map(|folder| Part { folder, files: vec![] }).collect();
    for m in files {
        out[m.bin.and_then(|b| place.get(&b).copied()).unwrap_or(0)].files.push(m);
    }
    out.retain(|p| !p.files.is_empty() || (all && p.folder.is_some()));
    out
}

#[cfg(test)]
mod tests {
    use vv_core::Command;

    use super::*;
    use crate::sample::file;

    fn project() -> Project {
        let mut p = Project::new("Test");
        vv_core::ops::apply(&mut p, &Command::AddBin { name: "Day 1".into(), parent: None }).unwrap();
        let day = p.bins[0].id;
        vv_core::ops::apply(&mut p, &Command::AddBin { name: "Birds".into(), parent: Some(day) }).unwrap();
        vv_core::ops::apply(&mut p, &Command::AddBin { name: "Day 2".into(), parent: None }).unwrap();
        let birds = p.bins[1].id;
        for (id, name, kind, seconds, bin) in [
            (50, "Beach walk", MediaKind::Video, 12., None),
            (51, "Beach photo", MediaKind::Image, 0., None),
            (52, "Song", MediaKind::Audio, 180., None),
            (53, "Alley", MediaKind::Video, 4., Some(birds)),
        ] {
            let mut m = file(id, name, kind, seconds);
            (m.bin, m.rating) = (bin, (id - 50) as u8);
            m.tags = if id == 52 { vec!["Calm".into()] } else { vec![] };
            p.media.push(Arc::new(m));
        }
        p
    }

    fn names(p: &Project, words: &str, filter: Filter, sort: Sort, down: bool) -> Vec<String> {
        listed(p, words, Want { filter, sort, down }, &mut Words::default(), |id| id == 53).into_iter().map(|m| m.name.clone()).collect()
    }

    #[test]
    fn folders_follow_the_one_that_holds_them() {
        let p = project();
        let paths: Vec<String> = folders(&p).into_iter().map(|f| f.path).collect();
        assert_eq!(paths, ["Day 1", "Day 1 / Birds", "Day 2"]);
        let show = |all| -> Vec<(String, usize)> {
            let files = listed(&p, "", Want::default(), &mut Words::default(), |_| false);
            parts(&p, files, all).into_iter().map(|x| (x.folder.map_or_else(String::new, |f| f.path), x.files.len())).collect()
        };
        assert_eq!(show(true), [("".to_string(), 3), ("Day 1".into(), 0), ("Day 1 / Birds".into(), 1), ("Day 2".into(), 0)]);
        assert_eq!(show(false), [("".to_string(), 3), ("Day 1 / Birds".into(), 1)], "a search shows no empty folder");
    }

    #[test]
    fn search_looks_in_all_folders() {
        let p = project();
        assert_eq!(names(&p, "beach", Filter::All, Sort::Added, false).len(), 2);
        assert_eq!(names(&p, "beach photo", Filter::All, Sort::Added, false), ["Beach photo"]);
        assert_eq!(names(&p, "calm", Filter::All, Sort::Added, false), ["Song"], "tags count");
        assert_eq!(names(&p, "ALLEY", Filter::All, Sort::Added, false), ["Alley"]);
    }

    #[test]
    fn a_new_name_is_found_at_once() {
        let mut p = project();
        let mut known = Words::default();
        assert_eq!(listed(&p, "harbour", Want::default(), &mut known, |_| false).len(), 0);
        Arc::make_mut(&mut p.media[0]).name = "Harbour".into();
        assert_eq!(listed(&p, "harbour", Want::default(), &mut known, |_| false).len(), 1);
    }

    #[test]
    fn filters_and_order() {
        let p = project();
        assert_eq!(names(&p, "", Filter::Video, Sort::Name, false), ["Alley", "Beach walk"]);
        assert_eq!(names(&p, "", Filter::Offline, Sort::Name, false), ["Alley"]);
        assert_eq!(names(&p, "", Filter::Unused, Sort::Length, true), ["Song", "Beach walk", "Alley", "Beach photo"]);
        assert_eq!(names(&p, "", Filter::All, Sort::Rating, false)[0], "Alley");
    }
}
