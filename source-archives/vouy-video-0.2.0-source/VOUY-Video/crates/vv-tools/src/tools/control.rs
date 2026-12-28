//! Who holds the film, seen from an agent and from the person. Agents ask, tell and read. The person hands over, pauses,
//! takes back and looks at what changed, through the same tools as everyone, under their own name.

use crate::args::Clock;
use crate::start::{FolderAsk, Terms};
use crate::{Cx, Kind, Out, PERSON, Stop, ToolDef, said};
use serde_json::{Value, json};
use std::time::Duration;
use vv_core::control::{Asks, Now, Part, Planned, WorkState};
use vv_core::{Command, Id, Project, Sequence};

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "work_status",
            title: "What you hold",
            about: "What you hold of the film and may do: your part, how often to ask, your stages, what waits for the person, your folders and budget. Also the person's selection and playhead. Call it first, and when a change was refused.",
            kind: Kind::Read,
            args: &[],
            run: |cx| said(status(cx)),
        },
        ToolDef {
            name: "work_ask",
            title: "Ask the person for work",
            about: "Asks the person, in one question, for all that the job needs: a part of the film, folders, paid requests, services to send material to. Ask once, at the start.",
            kind: Kind::Work,
            args: &[
                ("film?", "flag", "The whole film."),
                ("scene?", "id", ""),
                ("tracks?", "ids", "With from and to: only that stretch of them."),
                ("from?", "time", ""),
                ("to?", "time", ""),
                ("sequence?", "id", ""),
                ("why?", "text", "What you want to do, in a few words."),
                ("read?", "texts", "Folders to read."),
                ("write?", "texts", "Folders to write to."),
                ("paid_requests?", "integer", "How many you expect. By default each is asked about."),
                ("send?", "texts", "Services to send material to."),
                ("wait?", "number", "Seconds, up to 120. Default 30."),
            ],
            run: work_ask,
        },
        ToolDef {
            name: "work_tell",
            title: "Tell the person about your work",
            about: "Tells the person your plan and where you are. stages: the plan, before your first change; for a whole film plan film: papers first, the cut after a yes to the treatment. stage_done: the next change may wait for their yes. at, track, clip, doing: where you work. planned: clips you mean to make. unsure with why: a doubtful change. question: asks something. finished: the part is theirs again.",
            kind: Kind::Work,
            args: &[
                ("stages?", "texts", "1 to 24, a few words each."),
                ("plan?", "text", "film"),
                ("stage_done?", "flag", ""),
                ("finished?", "flag", ""),
                ("at?", "time", ""),
                ("track?", "id", ""),
                ("clip?", "id", ""),
                ("doing?", "text", "A few words."),
                ("sequence?", "id", ""),
                ("planned?", r#"[{"type":"object","properties":{"track":{"type":"integer"},"start":{"type":["number","string"]},"seconds":{"type":"number"},"name":{"type":"string"}},"required":["track","start","seconds"]}]"#, "An empty list removes the outlines."),
                ("unsure?", "flag", "False takes the mark away."),
                ("why?", "text", "The reason, for unsure."),
                ("change?", "integer", "From changes. Default: your latest."),
                ("question?", "text", ""),
                ("answers?", "texts", "To pick from."),
            ],
            run: work_tell,
        },
        ToolDef {
            name: "wait",
            title: "Wait for the person",
            about: "Waits until the person has answered (a part, a yes to go on, an answer) or the time is over. Answers like work_status, with answered true or false.",
            kind: Kind::Read,
            args: &[("seconds?", "number", "Up to 120. Default 30.")],
            run: |cx| {
                let limit = seconds(cx, "seconds", 30.0);
                let answered = cx.wait_person(limit);
                let mut v = status(cx);
                v["answered"] = answered.into();
                if !answered {
                    v["next"] = "The person has not answered yet. Do other work that needs no answer, or call wait again.".into();
                }
                said(v)
            },
        },
        ToolDef {
            name: "notes",
            title: "Read notes",
            about: "Notes that the person and agents left at times of the film, with answers. yours: true marks those in your part: answer them with note_edit.",
            kind: Kind::Read,
            args: &[("sequence?", "id", ""), ("from?", "time", ""), ("to?", "time", "")],
            run: notes,
        },
        ToolDef {
            name: "note_edit",
            title: "Write or answer a note",
            about: "Leaves a note at a time, answers one, or changes or removes one of your own.",
            kind: Kind::Edit,
            args: &[("action", "add|answer|update|remove", ""), ("note?", "id", "For answer, update and remove."), ("at?", "time", "For add and update."), ("text?", "text", ""), ("sequence?", "id", "For add.")],
            run: note_edit,
        },
        ToolDef {
            name: "changes",
            title: "What changed since",
            about: "What an agent changed since a hand-over began, by scene and kind, with what it was not sure about and what the person said to each (open, kept, asked, undone). Default: your latest hand-over.",
            kind: Kind::Read,
            args: &[("job?", "integer", "From work_status or person_hand.")],
            run: changes,
        },
        ToolDef {
            name: "versions",
            title: "Kept versions",
            about: "The kept versions of this film, newest first, one from every hand-over. With id: what differs from the film now.",
            kind: Kind::Read,
            args: &[("id?", "integer", "")],
            run: versions,
        },
        ToolDef {
            name: "person_hand",
            title: "Hand over, pause, take back",
            about: "For the person only. list shows the agents, what they hold and the questions that wait. hand_over gives an agent a part (film, scene, tracks, from and to) with how often it asks, folders, paid requests and services; with question it answers that question, and without a part it gives what was asked. not_now turns a question down. pause, resume, take_back, take_back_all and hand_back act on an agent's part. yes lets a waiting change go on. send_back returns a treatment with text. asks changes how often it asks. answer replies to an agent's question.",
            kind: Kind::Work,
            args: &[
                ("action", "list|hand_over|not_now|pause|resume|take_back|take_back_all|hand_back|yes|send_back|asks|answer", ""),
                ("agent?", "text", "Its name."),
                ("new?", "flag", "For hand_over: no agent has that name yet. It takes the part up when it comes with a key of that name."),
                ("question?", "integer", "The id of a waiting question from list."),
                ("film?", "flag", ""),
                ("scene?", "id", ""),
                ("tracks?", "ids", ""),
                ("from?", "time", ""),
                ("to?", "time", ""),
                ("sequence?", "id", ""),
                ("asks?", "every_stage|start_and_end|never", ""),
                ("request?", "text", "What you want done."),
                ("read?", "texts", "Folders it may read."),
                ("write?", "texts", "Folders it may write to."),
                ("paid_requests?", "integer", "Default 0: nothing may be spent without a question."),
                ("send?", "texts", "Services it may send material to."),
                ("text?", "text", "For answer and send_back."),
            ],
            run: person_hand,
        },
        ToolDef {
            name: "person_review",
            title: "Keep, ask about or undo changes",
            about: "For the person only. looked marks an agent's changes as seen. keep, ask and undo act on single changes from changes. undo_all takes back everything an agent changed in a hand-over.",
            kind: Kind::Work,
            args: &[("action", "looked|keep|ask|undo|undo_all", ""), ("changes?", "ids", "Change ids."), ("job?", "integer", "For looked and undo_all.")],
            run: person_review,
        },
        ToolDef {
            name: "version_edit",
            title: "Keep or restore a version",
            about: "For the person only. keep stores the film as it is now under a name. restore brings a version back as the film. restore_part brings back only some tracks between two times, restore_scene one scene. remove deletes a version.",
            kind: Kind::Work,
            args: &[("action", "keep|restore|restore_part|restore_scene|remove", ""), ("id?", "integer", ""), ("name?", "text", "For keep."), ("sequence?", "id", ""), ("tracks?", "ids", ""), ("scene?", "id", ""), ("from?", "time", ""), ("to?", "time", "")],
            run: version_edit,
        },
    ]
}

fn seconds(cx: &Cx, key: &str, default: f64) -> Duration {
    Duration::from_secs_f64(cx.args.num(key).unwrap_or(default).clamp(0.0, 120.0))
}

fn state_word(state: WorkState) -> &'static str {
    match state {
        WorkState::Editing => "editing",
        WorkState::Paused => "paused",
        WorkState::Asking => "asking",
        WorkState::Done => "done",
        WorkState::TakenBack => "taken_back",
    }
}

fn asks_word(asks: Asks) -> &'static str {
    match asks {
        Asks::EveryStage => "every_stage",
        Asks::StartAndEnd => "start_and_end",
        Asks::Never => "never",
    }
}

fn asks_of(cx: &Cx) -> Option<Asks> {
    Some(match cx.args.text("asks")? {
        "every_stage" => Asks::EveryStage,
        "never" => Asks::Never,
        _ => Asks::StartAndEnd,
    })
}

fn clock_of(cx: &Cx, p: &Project, sequence: Id) -> Clock {
    let s = p.sequence(sequence).unwrap_or_else(|| p.active());
    cx.clock(s)
}

/// What the caller holds and may do, in one answer.
pub(crate) fn status(cx: &Cx) -> Value {
    let s = cx.session();
    let (view, p) = (s.control_view(), cx.project());
    let mut v = json!({ "you": cx.who, "person_present": view.present, "revision": s.revision() });
    let mut waits: Option<String> = None;
    if cx.who != PERSON {
        // Proven: the person made this agent and the client showed its key. Otherwise it is an unnamed session agent.
        v["proven"] = view.known.iter().any(|a| a.name == cx.who && a.proven).into();
    }
    if cx.who == PERSON {
        v["holds"] = "You are the person: you may always edit everything.".into();
    } else if !view.present {
        v["holds"] = "No person is at a window, so nothing is held. You may edit what the rules of this server allow.".into();
        if let Some(a) = view.of(cx.who).filter(|a| a.film) {
            v["plan"] = "film".into();
            v["stages"] = json!(a.steps);
            v["note"] = "No person can answer here, so no stage waits for a yes.".into();
        }
    } else if let Some(a) = view.of(cx.who) {
        let at = clock_of(cx, &p, a.sequence);
        if a.state == WorkState::Done {
            v["holds"] = format!("Nothing now. Your work on {} is done and that part is the person's again. Ask with work_ask if there is more to do.", a.holds).into();
        } else {
            v["holds"] = a.holds.clone().into();
            v["part"] = json!(a.gets);
        }
        v["sequence"] = a.sequence.into();
        v["job"] = a.job.into();
        v["state"] = state_word(a.state).into();
        v["asks"] = asks_word(a.asks).into();
        if !a.request.is_empty() {
            v["request"] = a.request.clone().into();
        }
        if !a.steps.is_empty() {
            v["stages"] = json!(a.steps);
        }
        if a.film {
            v["plan"] = "film".into();
        }
        if let Some(q) = &a.question {
            waits = Some(if q.treatment.is_some() { "the person's yes to the treatment. Papers may be written meanwhile, the cut waits".into() } else if q.gate { "the person's yes to go on".into() } else { format!("the person's answer to your question: {}", q.text) });
        }
        if a.state == WorkState::Paused {
            waits = Some("the person paused you: your changes are refused until they resume".into());
        }
        if !a.notes.is_empty() {
            v["notes"] = a.notes.iter().map(|n| json!({ "id": n.id, "time": at.seconds(n.frame), "text": n.text, "by": n.by, "answers": n.answers.len() })).collect();
        }
        if !a.planned.is_empty() {
            v["planned"] = a.planned.len().into();
        }
        v["changes"] = a.changes.into();
    } else {
        v["holds"] = "Nothing yet. Ask the person with work_ask: you may change only a part that they hand to you.".into();
        v["state"] = "none".into();
    }
    if cx.who != PERSON
        && let Some(sheet) = cx.app.sheets().into_iter().find(|x| x.who == cx.who)
    {
        waits = Some(format!("the person's answer to what you asked for: {}", if sheet.part_words.is_empty() { sheet.need.clone() } else { sheet.part_words.clone() }));
    }
    if let Some(w) = waits {
        v["waits_for"] = w.into();
    }
    if cx.who != PERSON {
        let g = cx.app.grant_of(cx.who);
        if !g.folders.is_empty() {
            v["folders"] = g.folders.iter().map(|f| json!({ "path": f.path, "write": f.write })).collect();
        }
        v["paid_requests"] = json!({ "given": g.budget, "used": g.spent });
        if !g.send.is_empty() {
            v["send"] = json!(g.send);
        }
    }
    let play = s.player().state();
    let active = p.active();
    let at = cx.clock(active);
    let mut person = json!({ "sequence": p.active_sequence, "playhead": at.seconds(play.frame), "playing": play.playing, "dragging": s.in_gesture() });
    match cx.app.person_focus() {
        Some(f) => {
            person["selected_clips"] = json!(f.clips);
            person["selected_media"] = json!(f.media);
            if let Some([a, b]) = f.range {
                person["range"] = json!([at.seconds(a), at.seconds(b)]);
            }
        }
        None => person["selection"] = "not known: no window has told it".into(),
    }
    v["person"] = person;
    let others: Vec<Value> = view.agents.iter().filter(|a| a.name != cx.who).map(|a| json!({ "name": a.name, "holds": a.holds, "state": state_word(a.state) })).collect();
    if !others.is_empty() {
        v["others"] = others.into();
    }
    v
}

/// The part named by film, scene, tracks, from and to.
fn part_of(cx: &Cx, p: &Project) -> Result<Option<(Part, Option<Id>)>, Stop> {
    let sequence = cx.args.maybe_id("sequence");
    let s: &Sequence = match sequence {
        Some(id) => p.sequence(id).ok_or_else(|| Stop::Said(format!("There is no sequence {id}.")))?,
        None => p.sequence(cx.session().working_sequence(cx.who)).unwrap_or_else(|| p.active()),
    };
    let tracks = cx.args.ids("tracks");
    let (from, to) = (cx.time(s, "from")?, cx.time(s, "to")?);
    let range = (from.is_some() || to.is_some()).then(|| (from.unwrap_or(0), to.unwrap_or(s.duration())));
    let part = if let Some(scene) = cx.args.maybe_id("scene") {
        Part::Scene { scene }
    } else if let Some((start, end)) = range {
        if tracks.is_empty() { Part::Range { start, end } } else { Part::TracksInRange { tracks, start, end } }
    } else if !tracks.is_empty() {
        Part::Tracks { tracks }
    } else if cx.args.is("film") {
        Part::Film
    } else {
        return Ok(None);
    };
    Ok(Some((part, sequence)))
}

fn folders_of(cx: &Cx) -> Vec<FolderAsk> {
    let list = |key: &str, write: bool| cx.args.texts(key).into_iter().map(move |p| FolderAsk { path: crate::expand(&p), write });
    list("read", false).chain(list("write", true)).collect()
}

fn work_ask(cx: &Cx) -> Out {
    if cx.who == PERSON {
        return Err("You are the person: you hold everything. Use person_hand to hand a part to an agent.".into());
    }
    if !cx.session().person_present() {
        let mut v = status(cx);
        v["asked"] = false.into();
        return said(v);
    }
    let p = cx.project();
    let part = part_of(cx, &p)?;
    let (folders, budget, send) = (folders_of(cx), cx.args.int("paid_requests").unwrap_or(0).clamp(0, 10_000) as u32, cx.args.texts("send"));
    let why = cx.args.text("why").unwrap_or("");
    if part.is_none() && folders.is_empty() && budget == 0 && send.is_empty() {
        return Err("Say what you need: a part of the film (film, scene, tracks, from and to), folders (read, write), paid_requests or send.".into());
    }
    if let Some((part, sequence)) = part {
        cx.session().ask_for(cx.who, part, sequence, why)?;
    }
    if !(folders.is_empty() && budget == 0 && send.is_empty()) || !why.is_empty() {
        cx.app.ask_at_start(cx.who, why, folders, budget, send, None, None);
    }
    let answered = cx.wait_person(seconds(cx, "wait", 30.0));
    let mut v = status(cx);
    v["asked"] = true.into();
    v["answered"] = answered.into();
    if !answered {
        v["next"] = "The person has the question and has not answered yet. Call wait, or do work that needs no answer. Nothing was handed to you so far.".into();
    }
    said(v)
}

fn work_tell(cx: &Cx) -> Out {
    if cx.who == PERSON {
        return Err("This is for agents. As the person you need no plan.".into());
    }
    let s = cx.session();
    let p = cx.project();
    let mut done: Vec<&str> = vec![];
    let mut waits = false;
    let stages = cx.args.texts("stages");
    if !stages.is_empty() {
        s.tell_stages(cx.who, &stages)?;
        done.push("stages");
    }
    if let Some(plan) = cx.args.text("plan") {
        if plan != "film" {
            return Err("The only plan with a name is film. Tell any other one as stages.".into());
        }
        s.tell_film(cx.who)?;
        done.push("plan");
    }
    if cx.args.is("stage_done") {
        waits = s.stage_done(cx.who)?;
        if s.control_view().of(cx.who).is_none_or(|a| a.state == WorkState::Done) {
            cx.app.job_ended(cx.who);
        }
        done.push("stage_done");
    }
    if cx.args.get("at").is_some() || cx.args.get("clip").is_some() || cx.args.get("doing").is_some() {
        let clip = cx.args.maybe_id("clip");
        let found = clip.and_then(|id| p.find_clip(id));
        let seq = match (found, cx.args.maybe_id("sequence")) {
            (Some((s, _, _)), _) => s,
            (None, Some(id)) => p.sequence(id).ok_or_else(|| Stop::Said(format!("There is no sequence {id}.")))?,
            (None, None) => p.sequence(s.working_sequence(cx.who)).unwrap_or_else(|| p.active()),
        };
        let frame = match (cx.time(seq, "at")?, found) {
            (Some(f), _) => f,
            (None, Some((_, _, c))) => c.start,
            (None, None) => return Err("Say where you work: give at, or clip.".into()),
        };
        let track = cx.args.maybe_id("track").or(found.map(|(_, t, _)| t.id)).or(seq.tracks.first().map(|t| t.id)).unwrap_or(0);
        let label: String = cx.args.text("doing").unwrap_or("").chars().take(80).collect();
        s.set_now(cx.who, Some(Now { sequence: seq.id, frame, track, clip, label }))?;
        done.push("now");
    }
    if let Some(list) = cx.args.get("planned").and_then(Value::as_array) {
        let seq = match cx.args.maybe_id("sequence") {
            Some(id) => p.sequence(id).ok_or_else(|| Stop::Said(format!("There is no sequence {id}.")))?,
            None => p.sequence(s.working_sequence(cx.who)).unwrap_or_else(|| p.active()),
        };
        let at = cx.clock(seq);
        let mut planned = vec![];
        for item in list {
            let track = item["track"].as_u64().ok_or("Each planned clip needs a track.")?;
            let start = at.frames(&item["start"])?;
            let duration = at.lasting(item.get("start"), start, item["seconds"].as_f64().unwrap_or(0.0));
            planned.push(Planned { sequence: seq.id, track, start, duration, name: item["name"].as_str().unwrap_or("").chars().take(80).collect() });
        }
        s.plan_clips(cx.who, planned)?;
        done.push("planned");
    }
    if let Some(unsure) = cx.args.flag("unsure") {
        s.remark(cx.who, cx.args.int("change").map(|c| c as u64), unsure, cx.args.text("why").unwrap_or(""))?;
        done.push("unsure");
    }
    let mut asked = None;
    if let Some(q) = cx.args.text("question") {
        asked = Some(s.ask(cx.who, q, &cx.args.texts("answers"))?);
        done.push("question");
    }
    if cx.args.is("finished") {
        s.finish(cx.who)?;
        cx.app.job_ended(cx.who);
        done.push("finished");
    }
    if done.is_empty() {
        return Err("Say something: stages, plan, stage_done, at or clip with doing, planned, unsure with why, question, or finished.".into());
    }
    let mut v = status(cx);
    v["told"] = json!(done);
    if let Some(id) = asked {
        v["question_id"] = id.into();
    }
    if waits && s.person_present() {
        v["next"] = "Your next change waits for the person's yes. Call wait, then go on.".into();
    }
    said(v)
}

fn notes(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let at = cx.clock(s);
    let (from, to) = (cx.time(s, "from")?.unwrap_or(0), cx.time(s, "to")?.unwrap_or(i64::MAX));
    let view = cx.session().control_view();
    let mine: Vec<Id> = view.of(cx.who).map(|a| a.notes.iter().map(|n| n.id).collect()).unwrap_or_default();
    let list: Vec<Value> = s
        .notes
        .iter()
        .filter(|n| n.frame >= from && n.frame < to)
        .map(|n| json!({ "id": n.id, "time": at.seconds(n.frame), "text": n.text, "by": n.by, "yours": cx.who == PERSON || mine.contains(&n.id), "answers": n.answers.iter().map(|a| json!({ "by": a.by, "text": a.text })).collect::<Vec<_>>() }))
        .collect();
    said(json!({ "sequence": s.id, "notes": list }))
}

fn note_edit(cx: &Cx) -> Out {
    let p = cx.project();
    let mut d = cx.draft()?;
    let text = || cx.args.need_text("text").map(String::from);
    let label = match cx.args.need_text("action")? {
        "add" => {
            let s = cx.sequence(&p)?;
            let id = d.run(Command::AddNote { sequence: s.id, frame: cx.need_time(s, "at")?, text: text()?, by: cx.who.into() })?.first();
            return cx.finish("Add note", d, json!({ "note": id }));
        }
        "answer" => {
            d.run(Command::AnswerNote { id: cx.args.id("note")?, text: text()?, by: cx.who.into() })?;
            "Answer note"
        }
        "update" => {
            let id = cx.args.id("note")?;
            let s = p.sequences.iter().find(|s| s.note(id).is_some()).ok_or_else(|| Stop::Said(format!("There is no note {id}. Use notes to see them.")))?;
            d.run(Command::UpdateNote { id, frame: cx.time(s, "at")?, text: cx.args.text("text").map(String::from) })?;
            "Change note"
        }
        _ => {
            d.run(Command::RemoveNote { id: cx.args.id("note")? })?;
            "Remove note"
        }
    };
    cx.finish(label, d, json!({}))
}

fn changes(cx: &Cx) -> Out {
    let s = cx.session();
    let view = s.control_view();
    let own = view.of(cx.who).map(|a| a.job);
    let job = cx.args.int("job").map(|j| j as u64).or(own).or(view.since).ok_or("There is no hand-over to look at yet.")?;
    let since = s.since(job).ok_or_else(|| Stop::Said(format!("There is no hand-over {job}.")))?;
    let p = cx.project();
    let list: Vec<Value> = since
        .changes
        .iter()
        .map(|c| {
            let at = clock_of(cx, &p, c.sequence);
            let mut v = json!({ "id": c.id, "what": c.what, "time": c.time, "scene": c.scene, "tracks": c.tracks, "ranges": c.ranges.iter().map(|(a, b)| json!([at.seconds(*a), at.seconds(*b)])).collect::<Vec<_>>(), "verdict": c.verdict });
            if c.sequence != 0 {
                v["sequence"] = c.sequence.into();
            }
            if c.unsure {
                v["unsure"] = true.into();
                v["why"] = c.why.clone().into();
            }
            if c.moved {
                v["moved"] = true.into();
            }
            v
        })
        .collect();
    let mut v = json!({ "job": since.job, "by": since.who, "working": since.working, "from": since.from, "until": since.until, "changes": list, "kinds": since.measured, "looked_at": since.looked, "version": since.version });
    if !since.untouched.is_empty() {
        v["scenes_the_person_edited"] = json!(since.untouched);
    }
    if since.dropped > 0 {
        v["older_changes_not_listed"] = since.dropped.into();
    }
    said(v)
}

fn versions(cx: &Cx) -> Out {
    let s = cx.session();
    if let Some(id) = cx.args.int("id") {
        let (info, _) = s.version(id as u64)?;
        let t = s.differs_from_version(id as u64)?;
        let p = cx.project();
        let at = cx.clock(p.active());
        let ranges: Vec<Value> = t.ranges(p.active_sequence).iter().map(|(a, b)| json!([at.seconds(*a), at.seconds((*b).min(p.active().duration()))])).collect();
        return said(json!({ "version": info, "same_as_now": t.is_empty(), "clips_that_differ": t.clips.len(), "tracks_that_differ": t.tracks.len() + t.new_tracks.len(), "differs_at": ranges, "other": t.whole }));
    }
    let mut list = s.versions();
    list.sort_by_key(|v| std::cmp::Reverse(v.time));
    said(json!({ "versions": list }))
}

fn agent_of<'a>(cx: &'a Cx) -> Result<&'a str, Stop> {
    Ok(cx.args.need_text("agent").map_err(|_| "Name the agent.")?)
}

fn person_hand(cx: &Cx) -> Out {
    let s = cx.session();
    let p = cx.project();
    let done = |text: String| said(json!({ "done": text, "agents": agents(cx) }));
    match cx.args.need_text("action")? {
        "list" => said(json!({ "person_present": s.person_present(), "agents": agents(cx), "questions": cx.app.sheets(), "known": s.control_view().known })),
        "hand_over" => {
            let part = part_of(cx, &p)?;
            let terms = |sheet: Option<&crate::Sheet>| {
                let mut t = sheet.map(Terms::as_asked).unwrap_or_default();
                if let Some((part, sequence)) = part.clone() {
                    (t.part, t.sequence) = (Some(part), sequence);
                }
                t.asks = asks_of(cx).or(t.asks);
                let folders = folders_of(cx);
                if !folders.is_empty() || cx.args.get("read").is_some() || cx.args.get("write").is_some() {
                    t.folders = folders;
                }
                if let Some(n) = cx.args.int("paid_requests") {
                    t.budget = n.clamp(0, 10_000) as u32;
                } else if sheet.is_some() {
                    // A budget is never given by silence.
                    t.budget = 0;
                }
                if cx.args.get("send").is_some() {
                    t.send = cx.args.texts("send");
                }
                t
            };
            let sheets = cx.app.sheets();
            let sheet = match (cx.args.int("question"), cx.args.text("agent")) {
                (Some(id), _) => Some(sheets.iter().find(|x| x.id == id as u64).ok_or("That question is no longer open. Use action list to see the ones that wait.")?),
                (None, Some(name)) => sheets.iter().find(|x| x.who == name),
                (None, None) => return Err("Name the agent, or the question.".into()),
            };
            if let Some(sheet) = sheet {
                return done(cx.app.answer_sheet(sheet.id, Some(terms(Some(sheet))))?);
            }
            let found = match vv_core::control::find(&s.control_view().known, agent_of(cx)?) {
                Ok(a) => Some(a.name.clone()),
                Err(_) if cx.args.is("new") => None,
                Err(e) => return Err(format!("{e} If it is an agent that comes later, say that it is new.").into()),
            };
            let t = terms(None);
            let Some(part) = t.part.clone() else { return Err("Say which part: film, scene, tracks, or from and to.".into()) };
            let name = agent_of(cx)?;
            let who = &found.unwrap_or_else(|| s.expect_agent(name, None).name);
            let handed = s.hand_over(who, part, t.sequence, t.asks.unwrap_or(s.control_defaults().asks), cx.args.text("request").unwrap_or(""))?;
            cx.app.give(who, &t);
            let mut text = format!("{who} holds {}.", s.holds(who));
            if let Some(fault) = handed.fault {
                text.push_str(&format!(" No version could be kept: {fault}"));
            }
            done(text)
        }
        "not_now" => {
            let sheets = cx.app.sheets();
            let sheet = match (cx.args.int("question"), cx.args.text("agent")) {
                (Some(id), _) => sheets.iter().find(|x| x.id == id as u64),
                (None, Some(name)) => sheets.iter().find(|x| x.who == name),
                (None, None) => return Err("Name the agent, or the question.".into()),
            };
            let sheet = sheet.ok_or("No question of that agent waits.")?;
            done(cx.app.answer_sheet(sheet.id, None)?)
        }
        "pause" => done(if s.pause(agent_of(cx)?) { "Paused.".into() } else { "It holds nothing that could be paused.".into() }),
        "resume" => done(if s.resume(agent_of(cx)?) { "It may go on.".into() } else { "It was not paused.".into() }),
        "take_back" => {
            let who = agent_of(cx)?;
            let said = s.take_back(who).ok_or_else(|| Stop::Said(format!("{who} holds nothing.")))?;
            cx.app.job_ended(who);
            done(said)
        }
        "take_back_all" => {
            let said = s.take_back_all();
            cx.app.all_jobs_ended();
            done(if said.is_empty() { "Nobody held anything.".into() } else { said.join(" ") })
        }
        "hand_back" => {
            let who = agent_of(cx)?;
            let job = s.hand_back(who)?;
            said(json!({ "done": format!("{who} holds {} again.", s.holds(who)), "job": job, "agents": agents(cx) }))
        }
        "yes" => done(if s.approve_question(agent_of(cx)?, cx.args.int("question").map(|q| q as u64)) { "It may go on.".into() } else { "Nothing of it waited for a yes.".into() }),
        "send_back" => done(if s.send_back(agent_of(cx)?, cx.args.text("text").unwrap_or("")) { "The treatment went back.".into() } else { "No treatment of it waits.".into() }),
        "asks" => {
            let asks = asks_of(cx).ok_or("Say how often: asks every_stage, start_and_end or never.")?;
            done(if s.set_asks(agent_of(cx)?, asks) { format!("It now asks {}.", asks.words()) } else { "It holds nothing.".into() })
        }
        _ => done(if s.answer(agent_of(cx)?, cx.args.need_text("text")?) { "Answered.".into() } else { "It has asked nothing.".into() }),
    }
}

fn agents(cx: &Cx) -> Value {
    let view = cx.session().control_view();
    view.agents
        .iter()
        .map(|a| {
            let g = cx.app.grant_of(&a.name);
            json!({ "name": a.name, "proven": a.proven, "colour": a.colour, "job": a.job, "holds": a.holds, "state": state_word(a.state), "asks": asks_word(a.asks), "stages": a.steps, "question": a.question, "changes": a.changes, "folders": g.folders, "paid_requests": { "given": g.budget, "used": g.spent }, "send": g.send })
        })
        .collect()
}

fn person_review(cx: &Cx) -> Out {
    let s = cx.session();
    let ids: Vec<u64> = cx.args.ids("changes");
    let job = || cx.args.int("job").map(|j| j as u64).or(s.control_view().since).ok_or(Stop::Said("Say which hand-over: job.".into()));
    let each = |f: &dyn Fn(u64) -> bool| -> Out {
        if ids.is_empty() {
            return Err("Give the change ids: changes.".into());
        }
        let done: Vec<u64> = ids.iter().copied().filter(|id| f(*id)).collect();
        said(json!({ "done": done, "not_found": ids.iter().filter(|id| !done.contains(id)).collect::<Vec<_>>() }))
    };
    match cx.args.need_text("action")? {
        "looked" => {
            let job = job()?;
            s.looked(job);
            said(json!({ "looked": job }))
        }
        "keep" => each(&|id| s.keep_change(id)),
        "ask" => each(&|id| s.ask_about_change(id)),
        "undo" => {
            if ids.is_empty() {
                return Err("Give the change ids: changes.".into());
            }
            let mut undone = vec![];
            for id in ids {
                undone.push(json!({ "change": id, "undone": s.undo_change(id)? }));
            }
            said(json!({ "undone": undone, "revision": s.revision() }))
        }
        _ => {
            let (undone, left) = s.undo_all(job()?)?;
            said(json!({ "undone": undone, "could_not_be_undone": left, "revision": s.revision() }))
        }
    }
}

fn version_edit(cx: &Cx) -> Out {
    let s = cx.session();
    let id = || cx.args.int("id").map(|i| i as u64).ok_or(Stop::Said("Give the version: id.".into()));
    match cx.args.need_text("action")? {
        "keep" => said(json!({ "kept": s.keep_version(cx.args.text("name").unwrap_or(""))? })),
        "restore" => {
            s.restore_version(id()?)?;
            said(json!({ "restored": id()?, "revision": s.revision() }))
        }
        "restore_part" => {
            let p = cx.project();
            let seq = cx.sequence(&p)?;
            let (from, to) = (cx.time(seq, "from")?.unwrap_or(0), cx.time(seq, "to")?.unwrap_or(i64::MAX));
            s.restore_part(id()?, seq.id, &cx.args.ids("tracks"), from, to)?;
            said(json!({ "restored": id()?, "revision": s.revision() }))
        }
        "restore_scene" => {
            let p = cx.project();
            let notes = s.restore_scene(id()?, cx.sequence(&p)?.id, cx.args.id("scene")?, false)?;
            said(json!({ "restored": id()?, "notes": notes, "revision": s.revision() }))
        }
        _ => {
            s.remove_version(id()?)?;
            said(json!({ "removed": id()? }))
        }
    }
}
