//! Which tools a request carries: a small first set, and groups that the model opens when it needs them.
//! The table is the assistant's own until the tool registry says which group a tool belongs to. Then `group_of` and
//! `FIRST` are the two places to change.

use crate::tools;
use serde_json::{Value, json};
use vv_connect::ai::Tool;

/// Tools the model never gets: the rules for plain words would only be a second assistant, what only the person may do is
/// refused anyway, and [`MORE`] takes the place of the two that find and run tools by name.
pub const WITHHELD: &[&str] = &["ask_editor", "activity", "person_hand", "person_review", "version_edit", "tool_find", "tool_run"];

/// The tool of the loop that opens a group.
pub const MORE: &str = "more_tools";
/// The tool of the loop that shows a frame before and after the last change.
pub const CHANGE: &str = "view_change";

/// What every request carries.
pub const FIRST: &[&str] = &[
    "project_state",
    "timeline_get",
    "clip_get",
    "media_list",
    "media_get",
    "media_search",
    "clip_add",
    "clip_remove",
    "clip_move",
    "clip_split",
    "clip_trim",
    "clip_update",
    "timeline_range",
    "title_add",
    "transition_add",
    "undo",
    "redo",
    "history",
    "view_frame",
    "view_strip",
    "film_check",
    "show_user",
    "catalog",
    "work_status",
];

pub struct Group {
    pub id: &'static str,
    pub about: &'static str,
    pub tools: &'static [&'static str],
}

pub const GROUPS: &[Group] = &[
    Group {
        id: "media",
        about: "bring in files, sort them into bins, analyse and transcribe footage, see a file, search the library",
        tools: &["media_import", "media_update", "media_remove", "media_relink", "bin_edit", "media_analyse", "media_transcribe", "media_transcript", "media_proxy", "media_similar", "media_view", "library_search"],
    },
    Group {
        id: "cutting",
        about: "slip, speed, groups, tracks, markers, multicam, sequences, many edits in one step",
        tools: &["clip_slip", "clip_speed", "clip_group", "clip_copy_look", "track_edit", "marker_edit", "multicam_create", "multicam_switch", "batch", "title_gather", "apply_commands", "sequence_create", "sequence_update", "sequence_duplicate", "sequence_remove"],
    },
    Group {
        id: "scenes",
        about: "scenes and chapters: list, name, cut and join them",
        tools: &["scene_list", "scene_edit", "chapter_edit"],
    },
    Group {
        id: "papers",
        about: "plan and direct a longer film: treatment, scene cards, quotes from talk, laying scenes, findings, rights",
        tools: &["paper_get", "paper_edit", "scene_lay"],
    },
    Group {
        id: "person",
        about: "for long jobs: tell your plan and what you are unsure of, ask the person for a part or an answer, read and answer their notes, see what changed since",
        tools: &["work_ask", "work_tell", "wait", "notes", "note_edit", "changes", "versions"],
    },
    Group {
        id: "picture",
        about: "effects, colour, looks, masks, animation, motion, stabilising, tracking, reframing, zooming to a place",
        tools: &["effect_add", "effect_update", "param_set", "animate", "mask_edit", "transition_update", "look_apply", "motion_apply", "graph_set", "stabilise", "track_motion", "color_match", "reframe", "zoom_to"],
    },
    Group {
        id: "sound",
        about: "add sound, music and voice, set levels, measure loudness, find beats, duck music, cut to the beat",
        tools: &["sound_add", "music_make", "voice_make", "sound_level", "sound_effect_add", "sound_measure", "sound_beats", "follow_sound", "music_duck", "sound_design", "cut_to_beat"],
    },
    Group {
        id: "words",
        about: "edit by the spoken words, clean speech, make and edit captions, change the words of a title, draw titles again for another shape, charts from tables",
        tools: &["title_text", "title_redraw", "table_read", "chart_make", "words_get", "words_cut", "words_move", "speech_clean", "captions_make", "captions_get", "captions_edit", "captions_file"],
    },
    Group {
        id: "film",
        about: "make a whole film or a part of one, from footage or from a script alone: recipes, rough cut, b-roll, highlights, storyboard, templates, versions with other texts, shapes and lengths",
        tools: &["film_make", "b_roll", "highlights", "speakers_switch", "storyboard", "template_use", "variants_make", "plan_apply", "recipe_list", "recipe_get", "recipe_save"],
    },
    Group { id: "output", about: "export films, stills and timelines, follow long jobs, chapters, text and covers for an upload", tools: &["export", "export_batch", "export_status", "export_still", "export_timeline", "job_status", "publish_text"] },
    Group {
        id: "project",
        about: "create, open, save and rename projects, collect their files",
        tools: &["project_create", "project_open", "project_save", "project_update", "project_recent", "project_collect"],
    },
    Group { id: "outside", about: "other servers, services that generate media, and models to install", tools: &["connections_list", "generate", "server_call", "model_install"] },
];

/// The group for tools that no group names, so that a new tool is never out of reach.
pub const OTHER: &str = "other";

/// The group of a tool. None for the first set and for tools the model never gets.
pub fn group_of(tool: &str) -> Option<&'static str> {
    if FIRST.contains(&tool) || WITHHELD.contains(&tool) {
        return None;
    }
    Some(GROUPS.iter().find(|g| g.tools.contains(&tool)).map_or(OTHER, |g| g.id))
}

fn others() -> Vec<&'static str> {
    tools::all().iter().map(|t| t.name).filter(|n| group_of(n) == Some(OTHER)).collect()
}

/// The names of all groups that have tools now.
pub fn names() -> Vec<&'static str> {
    let mut all: Vec<&str> = GROUPS.iter().map(|g| g.id).collect();
    if !others().is_empty() {
        all.push(OTHER);
    }
    all
}

/// The groups as the instructions list them.
pub fn list() -> String {
    let mut out = String::new();
    for group in GROUPS {
        out.push_str(&format!("- {}: {}\n", group.id, group.about));
    }
    let rest = others();
    if !rest.is_empty() {
        out.push_str(&format!("- {OTHER}: {}\n", rest.join(", ")));
    }
    out
}

fn own() -> Vec<Tool> {
    vec![
        Tool {
            name: CHANGE.into(),
            description: "Shows one frame as it was before the last change of this talk and as it is now, side by side, with light readings of both. Use it to judge your own change.".into(),
            schema: json!({"type": "object", "properties": {
                "time": {"description": "Time on the timeline in seconds. Default is the playhead.", "type": ["number", "string"]},
                "sequence": {"description": "Id of the sequence. Default is the open one.", "type": ["integer", "string"]},
            }}),
        },
        Tool {
            name: MORE.into(),
            description: "Gives you the tools of one more group for the rest of this talk. The groups are listed in your instructions.".into(),
            schema: json!({"type": "object", "properties": {"group": {"type": "string", "enum": names()}}, "required": ["group"]}),
        },
    ]
}

/// The tools of a request: the first set, the open groups, then the two tools of the loop. The order never changes,
/// so that a service can reuse what it read before.
pub fn offered(open: &[String]) -> Vec<Tool> {
    let has = |name: &str| match group_of(name) {
        None => FIRST.contains(&name),
        Some(group) => open.iter().any(|o| o == group),
    };
    let mut list: Vec<Tool> = tools::all()
        .iter()
        .filter(|t| has(t.name))
        .map(|t| {
            let d = t.describe();
            Tool { name: d.name, description: d.description, schema: d.input_schema }
        })
        .collect();
    list.extend(own());
    list
}

/// These tools and no others, in the order of the registry. A name that no tool has is left out.
pub fn only(names: &[&str]) -> Vec<Tool> {
    let named = tools::all().iter().filter(|t| names.contains(&t.name)).map(|t| t.describe()).map(|d| Tool { name: d.name, description: d.description, schema: d.input_schema });
    named.chain(own().into_iter().filter(|t| t.name == CHANGE && names.contains(&CHANGE))).collect()
}

/// Every tool at once, as the model got them before there were groups. Kept to measure against.
pub fn everything() -> Vec<Tool> {
    let all: Vec<String> = names().iter().map(|n| (*n).to_owned()).collect();
    offered(&all)
}

/// Opens a group. Returns the words for the model.
pub fn open(open: &mut Vec<String>, arguments: &Value) -> Result<String, String> {
    let wanted = arguments["group"].as_str().unwrap_or("").trim().to_ascii_lowercase();
    if !names().contains(&wanted.as_str()) {
        return Err(format!("There is no group called '{wanted}'. The groups are: {}.", names().join(", ")));
    }
    let tools: Vec<&str> = tools::all().iter().map(|t| t.name).filter(|n| group_of(n) == Some(wanted.as_str())).collect();
    if open.contains(&wanted) {
        return Ok(format!("You have the tools of {wanted} already: {}.", tools.join(", ")));
    }
    open.push(wanted.clone());
    Ok(format!("You now also have: {}.", tools.join(", ")))
}
