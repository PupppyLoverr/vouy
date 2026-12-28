use crate::args::round;
use crate::{Cx, Hint, Kind, Out, PERSON, Stop, ToolDef, describe, files, said};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vv_ai::Focus;
use vv_connect::permissions::{Rule, Scope, real_path};
use vv_core::{ColorMode, Command, Rate, SequenceSettings};
use vv_engine::{Event, NewProject};

const SIZES: &str = "landscape|vertical|square|portrait|cinema|landscape_4k|vertical_4k";

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "project_create",
            title: "New project",
            about: "Starts a new project in place of the open one. Refuses when there is unsaved work, unless discard. With a window open the person is asked.",
            kind: Kind::Work,
            args: &[
                ("name", "text", "Project name."),
                ("format?", SIZES, "Default landscape. portrait is 1080x1350, cinema 2048x858."),
                ("width?", "integer", "Instead of format."),
                ("height?", "integer", ""),
                ("fps?", "number", "Default 30."),
                ("color?", "rec709|hdr10|hlg", "Default rec709."),
                ("save_to?", "text", "Also saves it to this file."),
                ("discard?", "flag", "Throws unsaved changes away."),
            ],
            run: create,
        },
        ToolDef {
            name: "project_open",
            title: "Open project",
            about: "Opens a .vvproj project, or a timeline of another editor (.fcpxml, .xml, .otio, .edl) as a new one, in place of the open project. With a window open the person is asked.",
            kind: Kind::Work,
            args: &[("path", "text", "File to open."), ("discard?", "flag", "Throws unsaved changes away.")],
            run: open,
        },
        ToolDef {
            name: "project_save",
            title: "Save project",
            about: "Saves the project. Give a path the first time, or for a copy under a new name.",
            kind: Kind::Work,
            args: &[("path?", "text", "Ends in .vvproj.")],
            run: |cx| {
                let what = save_words(cx);
                let path = match cx.args.text("path") {
                    Some(p) => {
                        let place = place_for(cx, p)?;
                        one_question(cx, &format!("{what} to {}", place.file.display()), None, place.needs, &place.file)?;
                        cx.granted.lock().extend(place.folder);
                        Some(place.file)
                    }
                    None => {
                        // The film goes to its own file, which is not written when another program changed it.
                        cx.session().path().map(|p| cx.write_path(&p.to_string_lossy(), &what, false)).transpose()?;
                        None
                    }
                };
                // A question may have waited in between. Only the project it was asked about is written.
                let p = cx.session().save_project(Some(cx.seen.project), path.as_deref())?;
                said(json!({ "path": p }))
            },
        },
        ToolDef {
            name: "project_state",
            title: "Look at the project",
            about: "Overview of the open project: sequences, tracks, counts, revision, unsaved changes, running jobs and problems. Start here.",
            kind: Kind::Read,
            args: &[],
            run: state,
        },
        ToolDef {
            name: "project_update",
            title: "Rename or annotate project",
            about: "Changes the project name or its notes.",
            kind: Kind::Edit,
            args: &[("name?", "text", ""), ("notes?", "text", "Free text, such as the brief.")],
            run: |cx| {
                let mut d = cx.draft()?;
                if let Some(n) = cx.args.text("name") {
                    d.run(Command::RenameProject { name: n.into() })?;
                }
                if let Some(n) = cx.args.text("notes") {
                    d.run(Command::SetNotes { notes: n.into() })?;
                }
                cx.finish("Change project details", d, json!({}))
            },
        },
        ToolDef {
            name: "project_recent",
            title: "Recent projects",
            about: "Projects opened lately on this machine, and unsaved work that a crash left behind. project_open with its file gets it back.",
            kind: Kind::Read,
            args: &[],
            run: |cx| {
                let recent: Vec<Value> = cx.session().recent().into_iter().map(|(p, n, t)| json!({ "path": p, "name": n, "time": t })).collect();
                let left: Vec<Value> = cx.session().leftovers().into_iter().map(|r| json!({ "file": r.file, "name": r.project_name, "original": r.original })).collect();
                said(json!({ "recent": recent, "unsaved_work": left }))
            },
        },
        ToolDef {
            name: "project_collect",
            title: "Collect files",
            about: "Copies the project and all its media into one folder, for moving to another machine.",
            kind: Kind::Work,
            args: &[("folder", "text", ""), ("wait?", "flag", "Default true.")],
            run: |cx| {
                let f = cx.write_path(cx.args.need_text("folder")?, "Copy the project and its media", false)?;
                if std::fs::read_dir(&f).is_ok_and(|mut files| files.next().is_some()) {
                    cx.replace(&f)?;
                }
                cx.follow(cx.session().collect(f))
            },
        },
        ToolDef {
            name: "undo",
            title: "Undo",
            about: "Takes back your own latest edits. Each tool call that edited is one step. It stops at a step that someone else made.",
            kind: Kind::Work,
            args: &[("steps?", "integer", "Default 1.")],
            run: |cx| step(cx, true),
        },
        ToolDef {
            name: "redo",
            title: "Redo",
            about: "Brings back your own edits that were undone. It stops at a step that someone else made.",
            kind: Kind::Work,
            args: &[("steps?", "integer", "Default 1.")],
            run: |cx| step(cx, false),
        },
        ToolDef {
            name: "history",
            title: "Undo history",
            about: "Lists the edits that can be undone (newest last) and redone, with who made each: user is the person, assistant the built-in one, any other name an agent. You can undo those marked yours while they are the latest.",
            kind: Kind::Read,
            args: &[("limit?", "integer", "The newest steps. Default 50.")],
            run: |cx| {
                let limit = cx.args.int("limit").unwrap_or(50).clamp(1, 500) as usize;
                let (u, r) = cx.session().steps();
                let line = |s: &vv_core::StepInfo| json!({ "label": s.label, "by": s.who, "yours": s.who == cx.who, "time": s.time });
                let newest = &u[u.len().saturating_sub(limit)..];
                let next = &r[..r.len().min(limit)];
                let mut v = json!({ "steps": newest.iter().map(line).collect::<Vec<_>>(), "redo_steps": next.iter().map(line).collect::<Vec<_>>(), "revision": cx.session().revision() });
                if u.len() > newest.len() {
                    v["earlier"] = (u.len() - newest.len()).into();
                }
                said(v)
            },
        },
        ToolDef {
            name: "sequence_create",
            title: "New sequence",
            about: "Adds an empty sequence with two video and two audio tracks and makes it active.",
            kind: Kind::Edit,
            args: &[("name", "text", ""), ("format?", SIZES, ""), ("width?", "integer", ""), ("height?", "integer", ""), ("fps?", "number", ""), ("color?", "rec709|hdr10|hlg", "")],
            run: |cx| {
                let base = cx.project().active().settings.clone();
                let settings = settings(cx, base)?;
                let mut d = cx.draft()?;
                let id = d.run(Command::AddSequence { name: cx.args.need_text("name")?.into(), settings: Some(settings) })?.first();
                d.run(Command::SetActiveSequence { id })?;
                let v = describe::fitting(d.project(), d.project().sequence(id).unwrap());
                cx.finish("New sequence", d, v)
            },
        },
        ToolDef {
            name: "sequence_update",
            title: "Change sequence",
            about: "Changes the name, size, frame rate, colour or marked range of a sequence, or opens it. Cuts keep their times.",
            kind: Kind::Edit,
            args: &[
                ("sequence?", "id", ""),
                ("name?", "text", ""),
                ("format?", SIZES, ""),
                ("width?", "integer", ""),
                ("height?", "integer", ""),
                ("fps?", "number", ""),
                ("color?", "rec709|hdr10|hlg", ""),
                ("background?", "text", "Colour such as #000000."),
                ("linear_blending?", "flag", ""),
                ("mark_in?", "time", "Start of the marked range."),
                ("mark_out?", "time", "End of the marked range."),
                ("clear_marks?", "flag", ""),
                ("active?", "flag", "True opens this sequence."),
            ],
            run: update_sequence,
        },
        ToolDef {
            name: "sequence_duplicate",
            title: "Duplicate sequence",
            about: "Copies a sequence with all clips, for a second version.",
            kind: Kind::Edit,
            args: &[("sequence?", "id", ""), ("name?", "text", "")],
            run: |cx| {
                let p = cx.project();
                let id = cx.sequence(&p)?.id;
                let mut d = cx.draft()?;
                let new = d.run(Command::DuplicateSequence { id, name: cx.args.text("name").map(String::from) })?.first();
                cx.finish("Duplicate sequence", d, json!({ "sequence": new }))
            },
        },
        ToolDef {
            name: "sequence_remove",
            title: "Remove sequence",
            about: "Removes a sequence. The last one stays.",
            kind: Kind::Edit,
            args: &[("sequence", "id", "")],
            run: |cx| {
                let mut d = cx.draft()?;
                d.run(Command::RemoveSequence { id: cx.args.id("sequence")? })?;
                cx.finish("Remove sequence", d, json!({}))
            },
        },
        ToolDef {
            name: "show_user",
            title: "Show in the app",
            about: "Moves the playhead and selection in the open window, so the person sees what you mean, or plays. While they play the film or drag something, nothing moves and they get a hint.",
            kind: Kind::Read,
            args: &[("time?", "time", ""), ("clips?", "ids", ""), ("media?", "ids", ""), ("play?", "flag", "")],
            run: |cx| {
                let p = cx.project();
                let s = p.active();
                let playhead = cx.time(s, "time")?.unwrap_or_else(|| cx.session().player().state().frame);
                if let Some(busy) = busy(cx) {
                    return leave_hint(cx, s, playhead, busy);
                }
                cx.session().player().seek(playhead);
                cx.session().send(Event::Focus { focus: Focus { sequence: s.id, playhead, clips: cx.args.ids("clips"), media: cx.args.ids("media"), range: None } });
                match cx.args.flag("play") {
                    Some(true) => {
                        cx.session().player().play();
                        *cx.app.played_by.lock() = Some(cx.who.to_string());
                    }
                    Some(false) => cx.session().player().pause(),
                    None => {}
                }
                said(json!({ "shown": true, "playhead": round(s.settings.rate.seconds(playhead)) }))
            },
        },
    ]
}

pub fn settings(cx: &Cx, base: SequenceSettings) -> Result<SequenceSettings, Stop> {
    let mut s = base;
    if let Some(f) = cx.args.text("format") {
        (s.width, s.height) = match f {
            "vertical" => (1080, 1920),
            "square" => (1080, 1080),
            "portrait" => (1080, 1350),
            "cinema" => (2048, 858),
            "landscape_4k" => (3840, 2160),
            "vertical_4k" => (2160, 3840),
            _ => (1920, 1080),
        };
    }
    for (key, slot) in [("width", &mut s.width), ("height", &mut s.height)] {
        if let Some(n) = cx.args.int(key) {
            if !(16..=16384).contains(&n) {
                return Err(format!("'{key}' must be between 16 and 16384 pixels.").into());
            }
            *slot = n as u32;
        }
    }
    if let Some(f) = cx.args.num("fps") {
        if !(1.0..=240.0).contains(&f) {
            return Err("'fps' must be between 1 and 240.".into());
        }
        s.rate = Rate::from_fps(f);
    }
    match cx.args.text("color") {
        Some("hdr10") => s.color = ColorMode::Hdr10,
        Some("hlg") => s.color = ColorMode::Hlg,
        Some("rec709") => s.color = ColorMode::Rec709,
        _ => {}
    }
    Ok(s)
}

/// What the person is doing with the playhead or the timeline right now, if an agent should keep its hands off.
fn busy(cx: &Cx) -> Option<&'static str> {
    if cx.who == PERSON {
        return None;
    }
    if cx.session().in_gesture() {
        return Some("The person is dragging something in the window.");
    }
    let own = cx.app.played_by.lock().as_deref() == Some(cx.who);
    (cx.session().player().state().playing && !own).then_some("The person is playing the film.")
}

/// Moves nothing and leaves word of what the agent wanted to show.
fn leave_hint(cx: &Cx, s: &vv_core::Sequence, playhead: i64, busy: &str) -> Out {
    let at = cx.clock(s).seconds(playhead);
    let time = format!("{}:{:02}", (at / 60.0) as i64, (at % 60.0) as i64);
    let (clips, media) = (cx.args.ids("clips"), cx.args.ids("media"));
    let what = match (clips.len(), media.len()) {
        (0, 0) => format!("{time} in the timeline"),
        (0, n) => format!("{n} media {}", if n == 1 { "item" } else { "items" }),
        (n, _) => format!("{n} {} at {time}", if n == 1 { "clip" } else { "clips" }),
    };
    let mut v = json!({ "shown": false, "busy": busy, "playhead": round(s.settings.rate.seconds(cx.session().player().state().frame)) });
    if cx.app.interactive {
        let text = format!("{} wants to show you {what}.", cx.who);
        *cx.app.hint.lock() = Some(Hint { who: cx.who.into(), text: text.clone(), focus: Focus { sequence: s.id, playhead, clips, media, range: None } });
        // The activity list is where the window shows it today.
        let id = cx.app.activity.start(cx.who, &text);
        cx.app.activity.finish(id, "done", "Nothing was moved, because you were busy.", None);
        v["hint"] = "Nothing was moved. A note is left for the person, who can go there when they are free.".into();
    } else {
        v["hint"] = "Nothing was moved.".into();
    }
    said(v)
}

/// What is asked before a save.
fn save_words(cx: &Cx) -> String {
    format!("Save the project '{}'", cx.start.name)
}

/// The open project as it is before another one takes its place, whether it has unsaved work, and what is lost in words.
/// Refuses while there is unsaved work that the call does not say to lose.
fn leaving(cx: &Cx) -> Result<(vv_engine::Seen, bool, String), Stop> {
    let seen = cx.session().seen();
    let p = cx.project();
    let empty = p.media.is_empty() && p.sequences.iter().all(|s| s.duration() == 0);
    let unsaved = cx.session().is_dirty() && !empty;
    if unsaved && !cx.args.is("discard") {
        // Advice that the caller cannot follow helps nobody.
        let saves = match cx.app.approvals.rule(cx.who, Scope::Files) {
            _ if cx.who == PERSON => true,
            Rule::Allow => true,
            Rule::Ask => cx.app.interactive || !cx.app.approvals.policy().folders.is_empty() || cx.call.client_supports(&json!({ "elicitation": { "form": {} } })),
            Rule::Deny => false,
        };
        let first = if saves { "Save it with project_save first" } else { "You may not save files here, so ask the person to save it" };
        return Err(format!("The open project has unsaved changes. {first}, or pass discard: true to lose them.").into());
    }
    let line = if unsaved { format!("'{}' has unsaved changes. They are lost, and so are its undo steps.", p.name) } else { format!("'{}' closes in this window. Its undo steps are lost.", p.name) };
    Ok((seen, unsaved, line))
}

/// Keeps the open project from being lost or taken away. Returns the project as it was when this was checked: the caller
/// replaces only that.
fn guard(cx: &Cx, incoming: &str) -> Result<vv_engine::Seen, Stop> {
    let (seen, unsaved, line) = leaving(cx)?;
    let name = &cx.project().name;
    if cx.who != PERSON && cx.app.interactive {
        // The person is looking at this project. It never goes away without their word, saved or not.
        cx.confirm(Scope::Destroy, &format!("Replace the open project '{name}' with {incoming}"), &line)?;
    } else if unsaved {
        cx.allow(Scope::Destroy, "Throw away unsaved changes", &format!("Project '{name}'"), None)?;
    }
    Ok(seen)
}

/// Where a project is saved, and what that needs from the person, each with the words for it.
struct Place {
    file: PathBuf,
    /// The folder that agents can read once the project is in it.
    folder: Option<PathBuf>,
    needs: Vec<(Scope, String)>,
}

/// Where to save the project. The ending that saving adds is part of the question.
fn place_for(cx: &Cx, path: &str) -> Result<Place, Stop> {
    let ending = vv_core::persist::EXTENSION;
    let path = if Path::new(path).extension().is_some_and(|e| e == ending) { path.to_string() } else { format!("{path}.{ending}") };
    let file = crate::expand(&path);
    if cx.who == PERSON {
        return Ok(Place { file, folder: None, needs: vec![] });
    }
    let a = &cx.app.approvals;
    let inside = a.check_path(&file);
    let opened = inside.is_ok() && !a.policy().folders.is_empty();
    let file = inside.or_else(|_| real_path(&file))?;
    let mut needs = vec![];
    let given = cx.app.grant_of(cx.who).covers(&crate::start::Need::Write(file.clone()));
    if (!opened && !given) || a.rule(cx.who, Scope::Files) == Rule::Deny {
        needs.push((Scope::Files, String::new()));
    }
    if file.exists() {
        needs.push((Scope::Destroy, "The file that is there now is replaced and cannot be brought back.".into()));
    }
    let folder = cx.folder_to_open(&file)?;
    if let Some(f) = &folder {
        needs.push((Scope::Outside, format!("The folder {} is opened to agents, who can then read every file in it.", f.display())));
    }
    Ok(Place { file, folder, needs })
}

/// Asks once for everything that a call needs. What a rule allows is not mentioned, and what a rule forbids ends the call.
/// With `takes` the person is asked in any case, because the call takes the open project away from them.
fn one_question(cx: &Cx, what: &str, takes: Option<String>, needs: Vec<(Scope, String)>, file: &Path) -> Result<(), Stop> {
    let mut asks = vec![];
    for (scope, line) in needs {
        match cx.app.approvals.rule(cx.who, scope) {
            Rule::Allow => {}
            Rule::Deny => cx.allow(scope, what, &line, None)?,
            Rule::Ask => asks.push((scope, line)),
        }
    }
    let detail = takes.iter().map(String::as_str).chain(asks.iter().map(|a| a.1.as_str())).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    let gravest = [Scope::Destroy, Scope::Files, Scope::Outside].into_iter().find(|s| asks.iter().any(|a| a.0 == *s));
    match (takes, gravest) {
        (Some(_), _) => cx.confirm(Scope::Destroy, what, &detail),
        (None, None) => Ok(()),
        // The person can cover the folder for the whole job here.
        (None, Some(Scope::Files)) => cx.allow_for(crate::start::Need::Write(file.to_path_buf()), Scope::Files, what, &detail, None),
        (None, Some(scope)) if asks.len() == 1 => cx.allow(scope, what, &detail, None),
        // Always would answer one of the needs only, so it is not offered.
        (None, Some(scope)) => cx.confirm(scope, what, &detail),
    }
}

fn create(cx: &Cx) -> Out {
    let name = cx.args.need_text("name")?;
    let settings = settings(cx, SequenceSettings::default())?;
    let (seen, save) = match cx.args.text("save_to") {
        None => (guard(cx, &format!("a new project '{name}'"))?, None),
        Some(path) => {
            let (seen, unsaved, line) = leaving(cx)?;
            let mut place = place_for(cx, path)?;
            let what = format!("Replace the open project '{}' with a new project '{name}' and save it to {}", cx.project().name, place.file.display());
            let window = cx.who != PERSON && cx.app.interactive;
            if unsaved && !window && cx.who != PERSON {
                place.needs.insert(0, (Scope::Destroy, line.clone()));
            }
            one_question(cx, &what, window.then_some(line), place.needs, &place.file)?;
            cx.granted.lock().extend(place.folder);
            (seen, Some(place.file))
        }
    };
    cx.session().create_at(NewProject { name: name.into(), settings }, Some(seen)).map_err(|e| e.to_string())?;
    if let Some(p) = save {
        cx.session().save(Some(&p))?;
    }
    state(cx)
}

/// Asks once when a project uses files that the agent may not read by itself. Opening it would show them.
fn check_uses(cx: &Cx, path: &Path, project: Option<vv_core::Project>) -> Result<(), Stop> {
    let Some(p) = project.filter(|_| cx.who != PERSON) else { return Ok(()) };
    let proxies = cx.session().folders().cache.join("proxies");
    let there = |f: &Path| (f.exists() || f.to_string_lossy().contains('%')) && !f.starts_with(&proxies);
    let far: Vec<String> = files::named(&p).into_iter().filter(|f| there(Path::new(f)) && cx.may_read(Path::new(f)).is_err()).collect();
    let Some(first) = far.first() else { return Ok(()) };
    cx.allow(Scope::Outside, &format!("Open {}, which uses {} files outside the folders open to agents", path.display(), far.len()), &format!("One of them is {first}."), None)
}

/// The project in a file, read by the app before anyone is shown it, and for kept work the file it belongs to.
/// A file that cannot be read is reported when it is opened.
fn peek(path: &Path, foreign: bool, lost: bool) -> Result<(Option<vv_core::Project>, Option<PathBuf>), Stop> {
    Ok(if foreign {
        (std::fs::read(path).ok().and_then(|d| vv_interchange::import(&vv_interchange::decode(&d), path).ok()).map(|r| r.0), None)
    } else if lost {
        let (p, original) = vv_core::persist::Autosave::recover(path).map_err(|e| e.to_string())?;
        (Some(p), original.filter(|o| o.parent().is_some_and(Path::is_dir)))
    } else {
        (vv_core::persist::load(path).ok(), None)
    })
}

/// Everything that opening a project needs from the person, as one question: the open project goes away, the folder of
/// the new one becomes readable, and the new one may use files from other places. Returns the project as it was.
fn ask_once(cx: &Cx, path: &str, foreign: bool, lost: bool) -> Result<vv_engine::Seen, Stop> {
    let (seen, _, line) = leaving(cx)?;
    let name = cx.project().name.clone();
    let file = real_path(&crate::expand(path))?;
    let mut lines = vec![line];
    let (mut outside, mut grant) = (vec![], vec![]);
    let mut folder_of = |f: &Path| -> Result<(), Stop> {
        if let Some(folder) = cx.folder_to_open(f)? {
            outside.push(format!("The folder {} is opened to agents, who can then read every file in it.", folder.display()));
            grant.push(folder);
        }
        Ok(())
    };
    if !foreign && !lost {
        folder_of(&file)?;
    }
    let (uses, original) = peek(&file, foreign, lost)?;
    if let Some(o) = &original {
        folder_of(o)?;
    }
    let reads = |f: &Path, grant: &[PathBuf]| cx.may_read(f).is_ok() || std::fs::canonicalize(f).is_ok_and(|real| grant.iter().any(|g| real.starts_with(g)));
    if !reads(&file, &grant) {
        outside.push("The file is outside the folders that are open to agents.".into());
        grant.push(file.clone());
    }
    if let Some(project) = &uses {
        let proxies = cx.session().folders().cache.join("proxies");
        let far: Vec<String> = files::named(project).into_iter().filter(|f| (Path::new(f).exists() || f.contains('%')) && !Path::new(f).starts_with(&proxies) && !reads(Path::new(f), &grant)).collect();
        if let Some(first) = far.first() {
            outside.push(format!("It uses {} file{} outside the folders open to agents, such as {first}.", far.len(), if far.len() == 1 { "" } else { "s" }));
            grant.extend(far.iter().filter_map(|f| std::fs::canonicalize(f).ok()));
        }
    }
    match cx.app.approvals.rule(cx.who, Scope::Outside) {
        // A rule that says never is not asked around.
        Rule::Deny if !outside.is_empty() => cx.allow(Scope::Outside, &format!("Open {}", file.display()), "", None)?,
        Rule::Ask => lines.append(&mut outside),
        _ => {}
    }
    cx.confirm(Scope::Destroy, &format!("Replace the open project '{name}' with the one in {path}"), &lines.join(" "))?;
    cx.granted.lock().extend(grant);
    Ok(seen)
}

fn open(cx: &Cx) -> Out {
    let path = cx.args.need_text("path")?;
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let foreign = ["fcpxml", "xml", "otio", "edl"].contains(&ext.as_str());
    let lost = ext == "autosave";
    // An agent at a window raises one question for all of it. Elsewhere each rule is asked about on its own.
    let once = cx.who != PERSON && cx.app.interactive;
    let seen = Some(if once { ask_once(cx, path, foreign, lost)? } else { guard(cx, &format!("the one in {path}"))? });
    if !foreign && !lost {
        cx.open_folder(&crate::expand(path))?;
    }
    if lost {
        // The app wrote this copy, and the film it belongs to is one the agent may read.
        let file = crate::expand(path);
        let real = std::fs::canonicalize(&file).ok();
        let mine = cx.session().leftovers().into_iter().find(|r| real.is_some() && std::fs::canonicalize(&r.file).ok() == real);
        if mine.and_then(|r| r.original).is_some_and(|o| cx.may_read(&o).is_ok()) {
            cx.granted.lock().extend(real);
        }
    }
    let path = cx.read_path(path)?;
    let (uses, original) = peek(&path, foreign, lost)?;
    if let Some(o) = original {
        cx.open_folder(&o)?;
    }
    if !once {
        check_uses(cx, &path, uses)?;
    }
    if foreign {
        let r = cx.session().open_timeline_at(&path, seen).map_err(|e| e.to_string())?;
        return said(json!({ "project": describe::overview(&cx.project()), "report": r }));
    }
    let done = if lost { cx.session().recover_at(&path, seen) } else { cx.session().open_at(&path, seen) };
    done.map_err(|e| e.to_string())?;
    state(cx)
}

fn state(cx: &Cx) -> Out {
    let s = cx.session();
    let (p, revision) = cx.now();
    let mut v = describe::overview(&p);
    v["path"] = json!(s.path());
    v["revision"] = revision.into();
    v["unsaved_changes"] = s.is_dirty().into();
    if let Some(alone) = cx.app.no_window().filter(|_| cx.who != PERSON) {
        v["window"] = alone.into();
    }
    // Work that a killed program left behind is said here, or an agent that goes on begins again.
    if !s.is_dirty() {
        let mine = s.path();
        let left: Vec<Value> = s.leftovers().into_iter().filter(|r| r.original == mine && mine.as_ref().is_none_or(|f| std::fs::metadata(f).and_then(|m| m.modified()).is_ok_and(|t| r.modified > t))).map(|r| json!({ "file": r.file, "name": r.project_name })).collect();
        if !left.is_empty() {
            v["unsaved_work"] = json!({ "files": left, "note": "A program ended before this was saved. project_open with the file gets it back." });
        }
    }
    let play = s.player().state();
    v["playhead"] = round(p.active().settings.rate.seconds(play.frame)).into();
    let jobs: Vec<Value> = s.jobs().into_iter().filter(|j| !j.state.is_over()).map(|j| json!({ "id": j.id, "title": j.title, "progress": round(j.progress) })).collect();
    if !jobs.is_empty() {
        v["jobs"] = jobs.into();
    }
    let offline: Vec<&str> = p.media.iter().filter(|m| s.is_offline(m.id)).map(|m| m.name.as_str()).collect();
    if !offline.is_empty() {
        v["offline_media"] = json!(offline);
    }
    said(v)
}

/// What an undo or redo changed is told with every answer about the film.
fn step(cx: &Cx, back: bool) -> Out {
    let n = cx.args.int("steps").unwrap_or(1).clamp(1, 500);
    let mut done = vec![];
    let mut stopped = None;
    for _ in 0..n {
        // Everyone takes back their own steps, the person too.
        match if back { cx.session().undo_as(cx.who) } else { cx.session().redo_as(cx.who) } {
            Ok(Some(l)) => done.push(l),
            Ok(None) => break,
            Err(e) => {
                stopped = Some(e.to_string());
                break;
            }
        }
    }
    if done.is_empty() {
        return Err(stopped.unwrap_or_else(|| if back { "There is nothing to undo." } else { "There is nothing to redo." }.into()).into());
    }
    let mut v = json!({ "steps": done, "revision": cx.session().revision() });
    if let Some(why) = stopped {
        v["stopped"] = why.into();
    }
    said(v)
}

fn update_sequence(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let id = s.id;
    let mut d = cx.draft()?;
    if let Some(n) = cx.args.text("name") {
        d.run(Command::RenameSequence { id, name: n.into() })?;
    }
    let mut new = settings(cx, s.settings.clone())?;
    if let Some(b) = cx.args.text("background") {
        vv_core::value::parse_color(b).ok_or("'background' needs a colour such as #101010.")?;
        new.background = b.into();
    }
    new.linear_blending = cx.args.flag("linear_blending").unwrap_or(new.linear_blending);
    if new != s.settings {
        d.run(Command::SetSequenceSettings { id, settings: new })?;
    }
    if cx.args.is("clear_marks") {
        d.run(Command::SetMarks { sequence: id, mark_in: None, mark_out: None })?;
    } else if cx.args.get("mark_in").is_some() || cx.args.get("mark_out").is_some() {
        let (a, b) = (cx.time(s, "mark_in")?.or(s.mark_in), cx.time(s, "mark_out")?.or(s.mark_out));
        d.run(Command::SetMarks { sequence: id, mark_in: a, mark_out: b })?;
    }
    if cx.args.is("active") {
        d.run(Command::SetActiveSequence { id })?;
    }
    let s = d.project().sequence(id).unwrap();
    let v = json!({ "id": id, "name": s.name, "settings": describe::settings(&s.settings), "active": d.project().active_sequence == id });
    cx.finish("Change sequence", d, v)
}
