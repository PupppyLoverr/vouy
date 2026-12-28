//! What a step of the built-in AI did, as one plain sentence. The raw call and its answer stay behind a click.

use serde_json::Value;
use vv_core::{Id, Project};

/// A tool, and its verb while it runs, when it is done and when it failed. The last text is what it was done to.
type Verb = (&'static str, &'static str, &'static str, &'static str, &'static str);

const VERBS: &[Verb] = &[
    ("activity", "Reading", "Read", "read", "what was done lately"),
    ("animate", "Animating", "Animated", "animate", "{clips}"),
    ("apply_commands", "Editing", "Edited", "edit", "the film with raw commands"),
    ("b_roll", "Adding", "Added", "add", "cutaways"),
    ("bin_edit", "Changing", "Changed", "change", "the folders of the footage"),
    ("captions_edit", "Correcting", "Corrected", "correct", "captions"),
    ("captions_file", "Working on", "Worked on", "use", "a caption file"),
    ("captions_get", "Reading", "Read", "read", "the captions"),
    ("captions_make", "Making", "Made", "make", "captions"),
    ("catalog", "Looking up", "Looked up", "look up", "what the editor has{query}"),
    ("changes", "Reading", "Read", "read", "what changed"),
    ("chapter_edit", "Changing", "Changed", "change", "the chapters"),
    ("chart_make", "Making", "Made", "make", "a chart"),
    ("clip_add", "Adding", "Added", "add", "{new}"),
    ("clip_copy_look", "Copying", "Copied", "copy", "the look of one clip to others"),
    ("clip_get", "Reading", "Read", "read", "{clips}"),
    ("clip_group", "Grouping", "Grouped", "group", "{clips}"),
    ("clip_move", "Moving", "Moved", "move", "{clips}"),
    ("clip_remove", "Removing", "Removed", "remove", "{clips}"),
    ("clip_slip", "Shifting", "Shifted", "shift", "{clips}"),
    ("clip_speed", "Changing", "Changed", "change", "the speed of {clips}"),
    ("clip_split", "Splitting", "Split", "split", "{clips}"),
    ("clip_trim", "Trimming", "Trimmed", "trim", "{clips}"),
    ("clip_update", "Changing", "Changed", "change", "{clips}"),
    ("color_match", "Matching", "Matched", "match", "the colours of {clips}"),
    ("connections_list", "Looking at", "Looked at", "look at", "the connected services"),
    ("cut_to_beat", "Cutting", "Cut", "cut", "the film to the beat"),
    ("effect_add", "Adding", "Added", "add", "{kind} to {clips}"),
    ("effect_update", "Changing", "Changed", "change", "an effect"),
    ("export", "Exporting", "Exported", "export", "the film"),
    ("export_batch", "Exporting", "Exported", "export", "several versions of the film"),
    ("export_status", "Checking", "Checked", "check", "the exports"),
    ("export_still", "Saving", "Saved", "save", "a frame as a picture"),
    ("export_timeline", "Writing", "Wrote", "write", "the timeline for another editor"),
    ("film_check", "Checking", "Checked", "check", "the film for faults"),
    ("film_make", "Making", "Made", "make", "a first cut"),
    ("follow_sound", "Making", "Made", "make", "{clips} follow the sound"),
    ("generate", "Generating", "Generated", "generate", "pictures and sound with a service"),
    ("graph_set", "Setting", "Set", "set", "the effects of {clips}"),
    ("highlights", "Looking for", "Looked for", "look for", "highlights"),
    ("history", "Reading", "Read", "read", "the undo history"),
    ("job_status", "Checking", "Checked", "check", "work in the background"),
    ("library_search", "Searching", "Searched", "search", "the library{query}"),
    ("look_apply", "Applying", "Applied", "apply", "a look"),
    ("marker_edit", "Changing", "Changed", "change", "the markers"),
    ("mask_edit", "Changing", "Changed", "change", "a mask on {clips}"),
    ("media_analyse", "Looking through", "Looked through", "look through", "{media}"),
    ("media_get", "Reading about", "Read about", "read about", "{media}"),
    ("media_import", "Importing", "Imported", "import", "media"),
    ("media_list", "Reading", "Read", "read", "the list of footage"),
    ("media_proxy", "Making", "Made", "make", "light copies of {media}"),
    ("media_relink", "Finding", "Found", "find", "footage that was moved"),
    ("media_remove", "Removing", "Removed", "remove", "{media}"),
    ("media_search", "Searching", "Searched", "search", "the footage{query}"),
    ("media_similar", "Looking for", "Looked for", "look for", "similar clips"),
    ("media_transcribe", "Writing down", "Wrote down", "write down", "what is said in {media}"),
    ("media_transcript", "Reading", "Read", "read", "the words of {media}"),
    ("media_update", "Changing", "Changed", "change", "the details of {media}"),
    ("media_view", "Looking at", "Looked at", "look at", "{media}"),
    ("model_install", "Installing", "Installed", "install", "a model on this computer"),
    ("more_tools", "Getting", "Got", "get", "more tools{group}"),
    ("motion_apply", "Applying", "Applied", "apply", "motion to {clips}"),
    ("multicam_create", "Lining up", "Lined up", "line up", "cameras"),
    ("multicam_switch", "Switching", "Switched", "switch", "the camera"),
    ("music_duck", "Lowering", "Lowered", "lower", "the music under speech"),
    ("music_make", "Making", "Made", "make", "music"),
    ("note_edit", "Answering", "Answered", "answer", "a note"),
    ("notes", "Reading", "Read", "read", "your notes"),
    ("param_set", "Changing", "Changed", "change", "{values} of {clips}"),
    ("plan_apply", "Applying", "Applied", "apply", "a plan"),
    ("project_collect", "Collecting", "Collected", "collect", "the files of the film"),
    ("project_create", "Making", "Made", "make", "a new film"),
    ("project_open", "Opening", "Opened", "open", "another film"),
    ("project_recent", "Reading", "Read", "read", "the list of films"),
    ("project_save", "Saving", "Saved", "save", "the film"),
    ("project_state", "Reading", "Read", "read", "the state of the film"),
    ("project_update", "Changing", "Changed", "change", "the name or notes of the film"),
    ("publish_text", "Gathering", "Gathered", "gather", "what the upload needs"),
    ("recipe_get", "Reading", "Read", "read", "a recipe"),
    ("recipe_list", "Looking up", "Looked up", "look up", "the recipes"),
    ("recipe_save", "Saving", "Saved", "save", "a recipe"),
    ("redo", "Redoing", "Redid", "redo", "{steps}"),
    ("reframe", "Reframing", "Reframed", "reframe", "the film for another shape"),
    ("scene_edit", "Changing", "Changed", "change", "the scenes"),
    ("scene_list", "Reading", "Read", "read", "the scenes"),
    ("sequence_create", "Making", "Made", "make", "a new sequence"),
    ("sequence_duplicate", "Copying", "Copied", "copy", "the sequence"),
    ("sequence_remove", "Removing", "Removed", "remove", "a sequence"),
    ("sequence_update", "Changing", "Changed", "change", "the sequence"),
    ("server_call", "Using", "Used", "use", "{tool} on another server"),
    ("show_user", "Showing", "Showed", "show", "you a place in the film"),
    ("sound_add", "Adding", "Added", "add", "sound from the library"),
    ("sound_beats", "Listening for", "Listened for", "listen for", "the beat of {media}"),
    ("sound_design", "Adding", "Added", "add", "sounds that fit the picture"),
    ("sound_effect_add", "Adding", "Added", "add", "a sound effect filter"),
    ("sound_level", "Setting", "Set", "set", "the sound of {clips}"),
    ("sound_measure", "Measuring", "Measured", "measure", "how loud the film is"),
    ("speakers_switch", "Cutting", "Cut", "cut", "to who speaks"),
    ("speech_clean", "Cleaning up", "Cleaned up", "clean up", "the speech"),
    ("stabilise", "Steadying", "Steadied", "steady", "{clips}"),
    ("storyboard", "Planning", "Planned", "plan", "the scenes"),
    ("table_read", "Reading", "Read", "read", "a table"),
    ("template_use", "Using", "Used", "use", "a film template"),
    ("timeline_get", "Reading", "Read", "read", "the timeline"),
    ("timeline_range", "Changing", "Changed", "change", "a stretch of the film"),
    ("title_add", "Adding", "Added", "add", "a title"),
    ("title_gather", "Gathering", "Gathered", "gather", "old titles"),
    ("title_redraw", "Drawing", "Drew", "draw", "titles again"),
    ("title_text", "Changing", "Changed", "change", "the words of a title"),
    ("track_edit", "Changing", "Changed", "change", "the tracks"),
    ("track_motion", "Following", "Followed", "follow", "movement in {clips}"),
    ("transition_add", "Adding", "Added", "add", "transitions"),
    ("transition_update", "Changing", "Changed", "change", "a transition"),
    ("undo", "Undoing", "Undid", "undo", "{steps}"),
    ("versions", "Reading", "Read", "read", "the versions"),
    ("view_change", "Comparing", "Compared", "compare", "the frame before and after the change"),
    ("view_frame", "Looking at", "Looked at", "look at", "the frame"),
    ("view_strip", "Looking at", "Looked at", "look at", "frames of the film"),
    ("voice_make", "Speaking", "Spoke", "speak", "a text"),
    ("wait", "Waiting", "Waited", "wait", "for you"),
    ("words_cut", "Cutting", "Cut", "cut", "words out"),
    ("words_get", "Reading", "Read", "read", "what is said"),
    ("words_move", "Moving", "Moved", "move", "words"),
    ("work_ask", "Asking", "Asked", "ask", "you for what the job needs"),
    ("work_status", "Reading", "Read", "read", "what it holds"),
    ("work_tell", "Telling", "Told", "tell", "you where it is"),
    ("work_tell finished", "Handing", "Handed", "hand", "the part back"),
    ("work_tell planned", "Marking", "Marked", "mark", "what comes next"),
    ("work_tell question", "Asking", "Asked", "ask", "you something"),
    ("work_tell stage_done", "Finishing", "Finished", "finish", "a stage"),
    ("work_tell stages", "Telling", "Told", "tell", "you its plan"),
    ("work_tell unsure", "Marking", "Marked", "mark", "a change it is not sure about"),
];

/// "0:07" or "1:02.5".
pub fn clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.) * 10.).round() as u64;
    let (s, t) = (tenths / 10, tenths % 10);
    let whole = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) };
    if t == 0 { whole } else { format!("{whole}.{t}") }
}

fn ids(v: &Value) -> Vec<u64> {
    let one = |v: &Value| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok());
    match v {
        Value::Array(list) => list.iter().filter_map(one).collect(),
        other => one(other).into_iter().collect(),
    }
}

fn short(text: &str, most: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= most { text } else { format!("{}...", text.chars().take(most).collect::<String>().trim_end()) }
}

/// A name as it stands inside a sentence: "Film grain" is "film grain", and "LUT" stays.
fn small(name: &str) -> String {
    let mut c = name.chars();
    match (c.next(), c.clone().next()) {
        (Some(a), Some(b)) if b.is_lowercase() => a.to_lowercase().chain(c).collect(),
        _ => name.to_owned(),
    }
}

fn clip_name(p: &Project, id: Id) -> Option<String> {
    let clip = p.sequences.iter().flat_map(|s| &s.tracks).flat_map(|t| &t.clips).find(|c| c.id == id)?;
    (!clip.name.trim().is_empty()).then(|| short(&clip.name, 40))
}

fn media_name(p: &Project, id: Id) -> Option<String> {
    p.media(id).map(|m| short(&m.name, 40)).filter(|n| !n.is_empty())
}

/// "Osprey", "Osprey and Harbour", "4 clips" or "a clip".
fn named(ids: &[u64], find: impl Fn(Id) -> Option<String>, one: &str, many: &str) -> String {
    match ids {
        [] => many.to_owned(),
        [a] => find(*a).unwrap_or_else(|| format!("a {one}")),
        [a, b] => match (find(*a), find(*b)) {
            (Some(a), Some(b)) if a != b => format!("{a} and {b}"),
            _ => format!("2 {many}"),
        },
        all => format!("{} {many}", all.len()),
    }
}

fn filled(what: &str, a: &Value, p: &Project) -> String {
    let Some((before, rest)) = what.split_once('{') else { return what.to_owned() };
    let Some((name, after)) = rest.split_once('}') else { return what.to_owned() };
    let words = |v: &Value| v.as_str().map(|s| short(&s.replace('_', " "), 40)).filter(|s| !s.is_empty());
    let value = match name {
        "clips" => {
            let list = if a["clips"].is_null() { ids(&a["clip"]) } else { ids(&a["clips"]) };
            let tracks = ids(&a["tracks"]).len();
            match (list.is_empty(), tracks) {
                (true, 1) => "a track".into(),
                (true, n) if n > 1 => format!("{n} tracks"),
                (true, _) if a["master"] == true => "the whole film".into(),
                _ => named(&list, |id| clip_name(p, id), "clip", "clips"),
            }
        }
        "media" => named(&ids(&a["media"]), |id| media_name(p, id), "file", "files"),
        "new" => match a["clips"].as_array().map(Vec::as_slice) {
            Some([one]) => ids(&one["media"]).first().and_then(|id| media_name(p, *id)).unwrap_or_else(|| "a clip".into()),
            Some(many) => format!("{} clips", many.len()),
            None => "clips".into(),
        },
        "query" => words(&a["query"]).map(|q| format!(" for \"{q}\"")).unwrap_or_default(),
        "group" => match a["group"].as_str() {
            Some("person") => " for working with you".into(),
            Some("outside") => " for other services".into(),
            _ => words(&a["group"]).map(|g| format!(" for {g}")).unwrap_or_default(),
        },
        "kind" => a["kind"].as_str().and_then(vv_core::registry::effect).map(|d| small(d.name)).or_else(|| words(&a["kind"])).map_or("an effect".into(), |k| format!("the effect {k}")),
        "doing" => words(&a["doing"]).unwrap_or_else(|| "the film".into()),
        "tool" => words(&a["tool"]).unwrap_or_else(|| "a tool".into()),
        "steps" => match a["steps"].as_u64() {
            Some(n) if n > 1 => format!("the last {n} edits"),
            _ => "the last edit".into(),
        },
        "values" => match a["values"].as_object().map(|o| o.keys().collect::<Vec<_>>()) {
            Some(keys) if keys.len() == 1 => format!("the {}", short(&keys[0].rsplit('.').next().unwrap_or(keys[0]).replace('_', " "), 30)),
            _ => "settings".into(),
        },
        _ => String::new(),
    };
    format!("{before}{value}{}", filled(after, a, p))
}

/// What the arguments add to the sentence: a time, a length, a number.
fn rest(tool: &str, a: &Value) -> String {
    // A time comes in seconds, or as a timecode in words.
    let time = |k: &str| match &a[k] {
        Value::String(s) if !s.is_empty() && s.len() <= 16 && s.chars().all(|c| c.is_ascii_digit() || matches!(c, ':' | ';' | '.')) => Some(s.clone()),
        v => v.as_f64().map(clock),
    };
    let length = |k: &str| a[k].as_f64().map(|s| format!("{} s", (s * 100.).round() / 100.));
    let text = |k: &str| a[k].as_str().map(|s| s.replace('_', " "));
    let span = || match (time("from"), time("to")) {
        (Some(a), Some(b)) => format!(" from {a} to {b}"),
        (Some(a), None) => format!(" from {a} on"),
        (None, Some(b)) => format!(" up to {b}"),
        _ => String::new(),
    };
    match tool {
        "view_frame" | "export_still" | "show_user" | "multicam_switch" => time("time").map(|t| format!(" at {t}")).unwrap_or_default(),
        "timeline_get" | "captions_get" | "words_get" | "view_strip" | "export" | "sound_measure" | "timeline_range" | "scene_list" => span(),
        "clip_trim" => match (a["edge"].as_str(), time("to")) {
            (Some("start" | "in" | "left"), Some(t)) => format!(", so that it starts at {t}"),
            (Some(_), Some(t)) => format!(", so that it ends at {t}"),
            _ => String::new(),
        },
        "clip_split" => match a["times"].as_array().map(Vec::as_slice) {
            Some([one]) => one.as_f64().map(|t| format!(" at {}", clock(t))).unwrap_or_default(),
            Some([]) => String::new(),
            Some(many) => format!(" at {} places", many.len()),
            None => time("times").map(|t| format!(" at {t}")).unwrap_or_default(),
        },
        "clip_move" => time("to").map(|t| format!(" to {t}")).or_else(|| a["by"].as_f64().map(|s| if s < 0. { format!(" {} earlier", clip_length(-s)) } else { format!(" {} later", clip_length(s)) })).unwrap_or_default(),
        "clip_speed" => a["speed"].as_f64().map(|s| format!(" to {} times", (s * 100.).round() / 100.)).unwrap_or_default(),
        "title_add" => {
            let words = a["fields"].as_object().and_then(|o| o.values().find_map(Value::as_str)).map(|s| format!(" \"{}\"", short(s, 40))).unwrap_or_default();
            format!("{words}{}", time("start").map(|t| format!(" at {t}")).unwrap_or_default())
        }
        "transition_add" => format!("{}{}", text("kind").map(|k| format!(" ({k})")).unwrap_or_default(), length("seconds").map(|s| format!(", {s} long")).unwrap_or_default()),
        "project_open" | "media_relink" => a["path"].as_str().and_then(|p| p.rsplit(['/', '\\']).next()).map(|n| format!(" ({})", short(n, 40))).unwrap_or_default(),
        "sound_level" => a["volume"].as_f64().map(|v| format!(" to {} dB", (v * 10.).round() / 10.)).unwrap_or_default(),
        _ => String::new(),
    }
}

fn clip_length(s: f64) -> String {
    format!("{} s", (s * 100.).round() / 100.)
}

/// The sentence of a step. `failed` is None while it runs, and stays None for one that did not finish.
pub fn says(tool: &str, title: &str, arguments: &Value, failed: Option<bool>, running: bool, p: &Project) -> String {
    let name = if title.trim().is_empty() { tool.replace('_', " ") } else { title.trim().to_owned() };
    // One tool tells the person several kinds of things.
    let told = ["stages", "stage_done", "finished", "question", "unsure", "planned", "doing"].into_iter().find(|k| tool == "work_tell" && !matches!(arguments[*k], Value::Null | Value::Bool(false)));
    // What it does, in its own words.
    if let (Some("doing"), Some(own)) = (told, arguments["doing"].as_str()) {
        let mut own = own.trim().chars();
        return own.next().map(|c| c.to_uppercase().chain(own).collect()).unwrap_or(name);
    }
    let tool = &told.map_or_else(|| tool.to_owned(), |k| format!("{tool} {k}"));
    let Some((_, ing, ed, to, what)) = VERBS.iter().find(|v| v.0 == tool) else {
        return match failed {
            None if running => name,
            None => format!("{name}: did not finish"),
            Some(true) => format!("{name}: did not work"),
            Some(false) => name,
        };
    };
    let what = format!("{}{}", filled(what, arguments, p), rest(tool, arguments));
    match failed {
        None if running => format!("{ing} {what}"),
        None => format!("Did not finish: {to} {what}"),
        Some(true) => format!("Could not {to} {what}"),
        Some(false) => format!("{ed} {what}"),
    }
}

/// A note of the engine, which is written for the record, as it reads for the person it speaks of.
pub fn note(text: &str) -> String {
    let text = text.replace("Stopped by the person.", "You stopped it.").replace("the person opened", "you opened").replace("the person's ", "your ");
    let number = |w: &str| w.len() > 4 && w.bytes().all(|b| b.is_ascii_digit());
    let words = text.split(' ').map(|w| w.parse().ok().filter(|_| number(w)).map_or_else(|| w.to_owned(), vv_connect::ai::thousands));
    words.collect::<Vec<_>>().join(" ")
}

/// What the engine tells the model when a change is refused because of who holds what, and how the person reads it.
const HELD: [(&str, &str); 10] = [
    ("Tell your plan first", "It has to tell its plan first."),
    ("s for the person's yes", "It had no yes from you yet."),
    ("waits for their yes", "It had no yes from you yet."),
    ("has not answered your last question", "It had no answer from you yet."),
    ("The person paused you", "You paused it."),
    ("The person took ", "You took that part back."),
    ("so it is theirs again", "You changed that clip after it, so it is yours."),
    ("which is outside it, so nothing was changed", "That is outside the part it holds."),
    ("You hold no part of the film", "It holds no part of the film."),
    ("did not hand you a part", "It holds no part of the film."),
];

/// Why a step failed, without raw data and without the advice that is meant for the model.
pub fn why(summary: &str) -> String {
    // What the program tells the model beside the answer is not for the person.
    let text = summary.split("Messages from V-O-U-Y VIDEO:").next().unwrap_or_default().trim();
    if text.is_empty() || text.starts_with(['{', '[']) {
        return String::new();
    }
    if text.starts_with("You do not have a tool called ") {
        return "The AI has to open this tool first. It can try again.".into();
    }
    if text.contains(" was not run: ") {
        return "The AI asked for it in a way this program does not know. It can try again.".into();
    }
    if text.contains("The person did not allow this") || text.contains("You did not allow this") {
        return "You did not allow it.".into();
    }
    if let Some((_, words)) = HELD.iter().find(|(with, _)| text.contains(with)) {
        return (*words).into();
    }
    let text = names_for_paths(&text.lines().take(3).collect::<Vec<_>>().join(" "));
    let tool = |s: &str| s.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w.trim_matches('_').contains('_'));
    let kept: Vec<&str> = text.split_inclusive(". ").filter(|s| !tool(s)).collect();
    if kept.is_empty() { text } else { kept.concat().trim_end().to_owned() }
}

/// A whole path says less than the name of the file at its end. The path is in the raw text.
fn names_for_paths(text: &str) -> String {
    text.split_inclusive(' ')
        .map(|w| {
            let from = w.find(|c: char| c.is_alphanumeric() || c == '/').unwrap_or(0);
            let to = w.trim_end_matches(|c: char| c.is_whitespace() || ".,;:)]'\"".contains(c)).len();
            let path = w.get(from..to).unwrap_or("");
            match path.trim_end_matches('/').rsplit_once('/') {
                Some((before, name)) if path.starts_with('/') && !before.is_empty() && !name.is_empty() => format!("{}{name}{}", &w[..from], &w[to..]),
                _ => w.to_owned(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use vv_core::model::{Clip, Content, Track, TrackKind};

    fn film() -> (Project, [u64; 3]) {
        let mut p = Project::new("Film");
        let mut track = Track::new(900, TrackKind::Video, "Main");
        for (i, name) in ["Osprey", "Harbour", ""].into_iter().enumerate() {
            track.clips.push(Clip::new(901 + i as u64, name, Content::Media { media: 1 }, 100 * i as i64, 100).into());
        }
        std::sync::Arc::make_mut(&mut p.sequences[0]).tracks.push(track.into());
        (p, [901, 902, 903])
    }

    #[test]
    fn steps_are_told_in_plain_words() {
        let (p, [osprey, harbour, bare]) = film();
        for (tool, a, says_done) in [
            ("clip_trim", json!({"clip": osprey, "edge": "end", "to": 2}), "Trimmed Osprey, so that it ends at 0:02"),
            ("clip_trim", json!({"clip": osprey, "edge": "start", "to": 62.5}), "Trimmed Osprey, so that it starts at 1:02.5"),
            ("clip_move", json!({"clips": [osprey, harbour], "by": -1.5}), "Moved Osprey and Harbour 1.5 s earlier"),
            ("clip_remove", json!({"clips": [bare]}), "Removed a clip"),
            ("clip_split", json!({"times": [3], "clips": [harbour.to_string()]}), "Split Harbour at 0:03"),
            ("view_frame", json!({"time": 3.0}), "Looked at the frame at 0:03"),
            ("timeline_get", json!({}), "Read the timeline"),
            ("timeline_get", json!({"from": 0, "to": 70}), "Read the timeline from 0:00 to 1:10"),
            ("more_tools", json!({"group": "sound"}), "Got more tools for sound"),
            ("more_tools", json!({"group": "person"}), "Got more tools for working with you"),
            ("media_search", json!({"query": "a bird"}), "Searched the footage for \"a bird\""),
            ("title_add", json!({"id": "x", "start": 1, "fields": {"title": "Harbour"}}), "Added a title \"Harbour\" at 0:01"),
            ("undo", json!({"steps": 3}), "Undid the last 3 edits"),
            ("effect_add", json!({"clips": [osprey], "kind": "film_grain"}), "Added the effect film grain to Osprey"),
            ("effect_add", json!({"clips": [osprey], "kind": "color"}), "Added the effect basic colour to Osprey"),
            ("work_tell", json!({"stages": ["Read it", "Trim"]}), "Told you its plan"),
            ("work_tell", json!({"at": 3, "doing": "comparing the two scenes", "stage_done": false}), "Comparing the two scenes"),
            ("work_tell", json!({"finished": true}), "Handed the part back"),
            ("sound_level", json!({"master": true, "volume": -3}), "Set the sound of the whole film to -3 dB"),
        ] {
            assert_eq!(says(tool, "", &a, Some(false), false, &p), says_done);
        }
    }

    #[test]
    fn a_failed_and_a_broken_off_step_do_not_read_as_done() {
        let (p, [osprey, ..]) = film();
        let a = json!({"clip": osprey, "edge": "end", "to": 2});
        assert_eq!(says("clip_trim", "Trim", &a, Some(true), false, &p), "Could not trim Osprey, so that it ends at 0:02");
        assert_eq!(says("clip_trim", "Trim", &a, None, true, &p), "Trimming Osprey, so that it ends at 0:02");
        assert_eq!(says("clip_trim", "Trim", &a, None, false, &p), "Did not finish: trim Osprey, so that it ends at 0:02");
        assert_eq!(says("new_tool", "Something new", &json!({}), Some(true), false, &p), "Something new: did not work");
        assert_eq!(says("new_tool", "", &json!({}), Some(false), false, &p), "new tool");
        assert_eq!((why("There is no clip 9. Use timeline_get to see the clips."), why("{\"a\":1}")), ("There is no clip 9.".into(), String::new()));
        assert_eq!(note("Stopped by the person. It used 197900 of 200000 tokens in 2024 steps."), "You stopped it. It used 197,900 of 200,000 tokens in 2024 steps.");
        assert_eq!(why("more.mp4: The file does not exist. Messages from V-O-U-Y VIDEO: The person handed you scene 1. It waits for their yes."), "more.mp4: The file does not exist.");
        assert_eq!(note("Waiting for the person's yes to go on"), "Waiting for your yes to go on");
        assert_eq!(why("Unknown argument sync_lock."), "Unknown argument sync_lock.", "better than nothing");
        assert_eq!(why("/home/ada/more.mp4 is outside the folders open to agents (/home/ada/film). Add its folder in Permissions to allow this. You did not allow this for assistant."), "You did not allow it.");
        assert_eq!(why("There is no file \"/home/ada/more.mp4\", or it moved to /mnt/."), "There is no file \"more.mp4\", or it moved to /mnt/.");
        assert_eq!(why("Use 16/9 and/or 1/2."), "Use 16/9 and/or 1/2.");
        assert_eq!(why("Your plan waits for the person's yes, so no stage has begun."), "It had no yes from you yet.");
        assert_eq!(why("You hold scene 21, 'Osprey'. This would change Main from 1:00 to 1:02, which is outside it, so nothing was changed."), "That is outside the part it holds.");
    }

    #[test]
    fn odd_arguments_never_show_as_raw_text() {
        let (p, _) = film();
        let odd = [json!(null), json!([]), json!({"INVALID_JSON": "{\"clip\": "}), json!({"clips": {"a": 1}, "times": "x", "to": "y", "values": 3, "query": 4, "steps": "all"}), json!({"clip": 77_777})];
        for (tool, ..) in VERBS {
            for a in &odd {
                for failed in [None, Some(false), Some(true)] {
                    let text = says(tool, "", a, failed, false, &p);
                    assert!(!text.contains(['{', '}', '_', '[']) && !text.contains("null") && text.len() < 120, "{tool}: {text}");
                }
            }
        }
        let mut names: Vec<_> = VERBS.iter().map(|v| v.0).collect();
        names.dedup();
        assert!(names.is_sorted() && names.len() == VERBS.len());
    }
}
