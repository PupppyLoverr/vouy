mod control;
mod look;
mod media;
mod meta;
mod outside;
mod output;
pub(crate) mod papers;
mod project;
mod publish;
mod recipes;
mod scenes;
mod smart;
mod sound;
mod tables;
mod timeline;
mod words;
mod zoom;

pub use meta::fill;
pub(crate) use meta::Batch;

use crate::ToolDef;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Which tools an agent gets listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    /// The small first set. The others are found with tool_find and run with tool_run, or opened group by group.
    First,
    All,
}

/// The groups of tools, each with a line for agents.
pub(crate) const GROUPS: &[(&str, &str)] = &[
    ("work", "Who holds the film: ask for a part, tell your plan, notes, what changed, versions."),
    ("project", "Projects, sequences, undo and what to show the person."),
    ("media", "Import, look at, analyse, transcribe and search media."),
    ("timeline", "Clips, tracks, markers, ranges and multicam."),
    ("scenes", "Scenes and chapters of a long film."),
    ("papers", "Treatment, shot list, scene cards, cast, findings and rights, and laying a scene."),
    ("look", "Effects, settings, keyframes, masks, transitions, titles, looks, pictures of the result."),
    ("sound", "Music, voice, levels, sound effects, loudness and beats."),
    ("words", "Editing by transcript, and captions."),
    ("smart", "Whole first cuts, checks, and edits that plan themselves."),
    ("output", "Export of films, stills, timelines and captions."),
    ("outside", "Other services and servers, and the record of what agents did."),
    ("tools", "Finding and running tools, and several edits as one step."),
];

/// What an agent sees without asking: enough to read a film, cut it, check it and say what it does.
pub(crate) const FIRST: &[&str] = &[
    "work_status", "work_ask", "work_tell", "wait", "notes", "note_edit", "changes", "tool_find", "tool_run", "batch", "project_state", "project_open", "project_save", "undo", "media_import", "media_list", "media_get",
    "media_view", "timeline_get", "clip_add", "clip_update", "clip_move", "clip_trim", "clip_remove", "title_add", "transition_add", "param_set", "catalog", "library_search", "view_frame", "view_strip", "film_check", "export",
];

fn lists() -> Vec<(&'static str, Vec<ToolDef>)> {
    vec![
        ("work", control::list()),
        ("tools", meta::list()),
        ("project", project::list()),
        ("media", media::list()),
        ("timeline", timeline::list()),
        ("scenes", scenes::list()),
        ("papers", papers::list()),
        ("look", look::list()),
        ("look", zoom::list()),
        ("sound", sound::list()),
        ("words", words::list()),
        ("smart", smart::list()),
        ("smart", recipes::list()),
        ("smart", tables::list()),
        ("output", output::list()),
        ("output", publish::list()),
        ("outside", outside::list()),
    ]
}

pub(crate) fn all() -> &'static [ToolDef] {
    static ALL: LazyLock<Vec<ToolDef>> = LazyLock::new(|| lists().into_iter().flat_map(|(_, tools)| tools).collect());
    &ALL
}

pub(crate) fn group_of(name: &str) -> &'static str {
    static OF: LazyLock<BTreeMap<&'static str, &'static str>> = LazyLock::new(|| lists().into_iter().flat_map(|(group, tools)| tools.into_iter().map(move |t| (t.name, group))).collect());
    OF.get(name).copied().unwrap_or("")
}
