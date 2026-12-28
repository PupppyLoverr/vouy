//! The papers of a film: treatment, shot list, scene cards, cast and findings, and laying a scene card on the timeline.

use crate::args::round;
use crate::describe::clip_text;
use crate::{App, Cx, Draft, Kind, Out, Stop, ToolDef, files, said};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use vv_ai::planners::{self, LayScene, Line};
use vv_core::papers::*;
use vv_core::{Command, Id, Likeness, Project};

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "paper_get",
            title: "Read the papers",
            about: "The papers of the film. Without which, a short overview, what comes next and whether anybody can answer you here. rights lists who made everything the film uses, under which licence, with lines for the credits.",
            kind: Kind::Read,
            args: &[("which?", "overview|treatment|footage|scenes|cast|findings|rights", ""), ("id?", "id", "A card, or the file of a footage card."), ("state?", "text", "Of scenes or findings, such as planned or open.")],
            run: |cx| {
                let (p, revision) = cx.now();
                let mut v = match (cx.args.maybe_id("id"), cx.args.text("which").unwrap_or("overview")) {
                    (Some(id), _) => one(&p, id)?,
                    (None, "overview") => overview(cx.app, &p),
                    (None, "treatment") => json!({ "treatment": p.papers.as_ref().map(|x| flat(&x.treatment)) }),
                    (None, "rights") => rights(&p),
                    (None, which) => cards(&p, which, cx.args.text("state"))?,
                };
                v["revision"] = revision.into();
                said(v)
            },
        },
        ToolDef {
            name: "paper_edit",
            title: "Write the papers",
            about: "Writes papers, never the timeline.\nset writes the fields given in cards, with the rev you read; without id a card is new. treatment: says, audience, seconds, recipe, language, style, tone, sources, order, open. footage: media, worth good|usable|poor, about, parts, looked. scene: name, chapter, purpose, seconds, words, sound, shots, state. shot: card, text, size, movement, seconds, prompt, body, from {media, at}, reason. cast: name, what person|place|thing|look, looks. finding: card, from, to, kind, text, weight must|should|taste, fix, state, why.\nwords: {text, how narration|dialogue|on_screen, takes [{media, from, to}]}. Dialogue is said in the footage; no voice speaks it. A shot that nothing fits has no from.\nquote finds the best lines of the talk, or the takes of text. script makes scene cards.",
            kind: Kind::Edit,
            args: &[
                ("action", "set|remove|order|quote|script", ""),
                ("which?", "treatment|footage|scene|shot|cast|finding", "For set."),
                ("cards?", r#"[{"type":"object"}]"#, "For set. For remove: id and rev."),
                ("ids?", "ids", "For order: every scene. For remove: your own."),
                ("text?", "text", "For quote."),
                ("count?", "integer", "Quotes, default 5."),
                ("media?", "ids", "To quote from."),
                ("card?", "id", "The scene that quotes go on. Default: a new one."),
                ("script?", "text", "INT., EXT. or # begins a scene. 'Anna says: ...' is looked up in the footage."),
                ("seconds?", "number", "For script."),
                ("drawn?", "flag", "For script: type and shapes instead of shots."),
            ],
            run: paper_edit,
        },
        ToolDef {
            name: "scene_lay",
            title: "Lay a scene",
            about: "Puts a scene card on the timeline in one step: its shots, the narration in a voice of this computer, what people say in the footage, and its music. A shot without footage or drawing becomes an empty card. Laid again, the scene keeps its clips and gets only what is missing.",
            kind: Kind::Edit,
            args: &[("card?", "id", "Default: the next planned one."), ("voice?", "text", ""), ("speak?", "flag", "false leaves the narration out.")],
            run: scene_lay,
        },
    ]
}

/// A card as agents read it: who wrote it last and its `rev` beside the fields.
fn flat(card: &impl serde::Serialize) -> Value {
    let mut v = serde_json::to_value(card).unwrap_or_default();
    if let Some(m) = v.as_object_mut().and_then(|o| o.remove("mark")) {
        v["rev"] = m["rev"].clone();
        v["by"] = m["by"].clone();
    }
    v
}

fn one(p: &Project, id: Id) -> Result<Value, Stop> {
    let none = || Stop::Said(format!("There is no card {id}. paper_get without an id shows them."));
    let (which, card) = match p.papers.as_ref().and_then(|x| x.card(id)).ok_or_else(none)? {
        Card::Footage(c) => ("footage", flat(c)),
        Card::Scene(c) | Card::Shot(c, _) => ("scene", flat(c)),
        Card::Cast(c) => ("cast", flat(c)),
        Card::Finding(c) => ("finding", flat(c)),
    };
    Ok(json!({ "which": which, "cards": [card] }))
}

fn word(v: &impl serde::Serialize) -> String {
    serde_json::to_value(v).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

fn cards(p: &Project, which: &str, state: Option<&str>) -> Result<Value, Stop> {
    let none = Papers::default();
    let x = p.papers.as_deref().unwrap_or(&none);
    let fits = |s: String| state.is_none_or(|w| s.eq_ignore_ascii_case(w.trim()));
    let list: Vec<Value> = match which {
        "footage" => x.footage.iter().map(|c| flat(&**c)).collect(),
        "scenes" => x.scenes.iter().filter(|c| fits(word(&c.state))).map(|c| flat(&**c)).collect(),
        "cast" => x.cast.iter().map(|c| flat(&**c)).collect(),
        "findings" => x.findings.iter().filter(|c| fits(word(&c.state))).map(|c| flat(&**c)).collect(),
        other => return Err(format!("There is no list '{other}'. Use overview, treatment, footage, scenes, cast, findings or rights.").into()),
    };
    let mut v = json!({ "which": which, "count": list.len(), "cards": list });
    if which == "footage" {
        let open: Vec<Value> = p.media.iter().filter(|m| !x.footage.iter().any(|c| c.media == m.id)).map(|m| json!({ "id": m.id, "name": m.name })).collect();
        if !open.is_empty() {
            v["without_card"] = open.into();
        }
    }
    Ok(v)
}

/// Shots without footage or a drawing.
fn hollow(c: &SceneCard) -> usize {
    c.shots.iter().filter(|s| s.from.is_none() && matches!(s.body, None | Some(Body::Picture { media: None, .. }))).count()
}

pub(crate) fn overview(app: &App, p: &Project) -> Value {
    let none = Papers::default();
    let x = p.papers.as_deref().unwrap_or(&none);
    let mut v = json!({ "sequence": if x.sequence == 0 { p.active_sequence } else { x.sequence } });
    v["answers"] = if app.session.person_present() { true.into() } else { "Nobody can answer here, because no person is at this film. Do what needs no yes, and write what is open on the treatment, under open.".into() };
    if x.run.stage > 0 {
        v["stage"] = x.run.stage.into();
    }
    if x.treatment != Treatment::default() {
        v["treatment"] = json!({ "request": clip_text(&x.treatment.request, 600), "says": clip_text(&x.treatment.says, 400), "seconds": x.treatment.seconds, "recipe": x.treatment.recipe, "open": x.treatment.open.iter().take(10).map(|t| clip_text(t, 160)).collect::<Vec<_>>(), "rev": x.treatment.mark.rev });
    }
    v["footage"] = json!({ "files": p.media.len(), "cards": x.footage.len() });
    // The list of a long film stays short enough to read at every start.
    let longest = if x.scenes.len() > 60 { 20 } else { 40 };
    let scene = |c: &SceneCard| {
        let mut v = json!({ "id": c.id, "name": c.name.chars().take(longest).collect::<String>(), "state": c.state, "seconds": round(c.seconds), "rev": c.mark.rev });
        if hollow(c) > 0 {
            v["empty"] = hollow(c).into();
        }
        v
    };
    v["scenes"] = x.scenes.iter().map(|c| scene(c)).collect();
    v["seconds"] = round(x.seconds()).into();
    if !x.cast.is_empty() {
        v["cast"] = x.cast.iter().take(30).map(|c| json!({ "id": c.id, "name": clip_text(&c.name, 32), "what": c.what })).collect();
    }
    let open = x.findings.iter().filter(|f| f.state == FindingState::Open).count();
    if open > 0 {
        v["open_findings"] = open.into();
    }
    let planned: Vec<Id> = x.scenes.iter().filter(|c| c.state == SceneState::Planned).map(|c| c.id).collect();
    v["next"] = if x.treatment.says.trim().is_empty() {
        "Write the treatment with paper_edit: what the film says, for whom, how long.".into()
    } else if x.scenes.is_empty() {
        "Write the scene cards with paper_edit: script, quote or set.".into()
    } else if let Some(id) = planned.first() {
        format!("{} of {} scenes are planned. scene_lay lays {id}. Do not begin again.", planned.len(), x.scenes.len())
    } else if x.scenes.iter().any(|c| c.state == SceneState::Laid) {
        "Every scene is laid. Look at each with view_strip, change what is wrong, and set the state of its card to cut.".into()
    } else if open > 0 {
        "Every scene is cut. Repair the open findings: paper_get with which findings.".into()
    } else {
        "Every scene is cut. Look with view_strip, run film_check, and write what you find with paper_edit.".into()
    }
    .into();
    v
}

/// Who made what the film uses, and what is not known about it.
fn rights(p: &Project) -> Value {
    let film = p.papers.as_ref().and_then(|x| p.sequence(x.sequence)).unwrap_or(p.active());
    let ids = planners::publish::used_media(p, film.id);
    let mut lines: BTreeMap<String, ()> = BTreeMap::new();
    let mut open = vec![];
    let mut list = vec![];
    for m in ids.iter().filter_map(|id| p.media(*id)) {
        let mut v = json!({ "id": m.id, "name": m.name });
        match &m.credit {
            Some(c) => {
                (v["author"], v["license"], v["source"]) = (c.author.clone().into(), c.license.clone().into(), c.source.clone().into());
                if c.license.trim().is_empty() {
                    open.push(json!({ "id": m.id, "why": "No licence is noted." }));
                } else if let Some(line) = planners::publish::credit_line(m) {
                    lines.insert(line, ());
                }
            }
            None => {
                v["license"] = Value::Null;
                open.push(json!({ "id": m.id, "why": "A file from this computer. Nobody noted who made it." }));
            }
        }
        if let Some(r) = &m.rights {
            v["shows"] = json!(r.shows);
            let given = r.consent.and_then(|id| p.consents.iter().find(|c| c.id == id));
            if let Some(c) = given {
                v["consent"] = json!({ "person": c.person, "given": c.given, "until": c.until, "withdrawn": c.withdrawn });
            }
            if r.shows == Likeness::RealPerson && given.is_none_or(|c| c.withdrawn.is_some()) {
                open.push(json!({ "id": m.id, "why": if given.is_some() { "Shows or copies a real person who withdrew the consent." } else { "Shows or copies a real person, and no consent is noted." } }));
            }
        }
        list.push(v);
    }
    let known: HashSet<&String> = p.media.iter().flat_map(|m| std::iter::once(&m.path).chain(&m.proxy)).collect();
    let other: Vec<String> = files::named(p).into_iter().filter(|f| !known.contains(f) && !files::is_built_in(f)).collect();
    let mut v = json!({ "which": "rights", "sequence": film.id, "count": list.len(), "used": list, "credits": lines.into_keys().map(|t| json!({ "text": t })).collect::<Vec<_>>(), "open": open });
    if !other.is_empty() {
        v["other_files"] = other.into_iter().map(|f| json!({ "file": f })).collect();
    }
    v["note"] = "It lists what is noted in the project. It is no legal advice, and open names what somebody has to know. Typefaces of the app are not in it.".into();
    v
}

fn seen(card: &mut Map<String, Value>) -> Result<u32, Stop> {
    match card.remove("rev") {
        None | Some(Value::Null) => Ok(0),
        Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| "'rev' is the number that paper_get gave.".into()),
    }
}

/// A line of dialogue holds what is said at its place.
fn check_words(p: &Project, words: &[Said]) -> Result<(), Stop> {
    for w in words.iter().filter(|w| w.how == How::Dialogue) {
        for t in &w.takes {
            let Some(m) = p.media(t.media) else { continue };
            if m.transcript.is_none() {
                return Err(format!("'{}' has no transcript, so nobody can tell what is said there. Use media_transcribe first.", m.name).into());
            }
            let there = planners::said_at(m, t.from, t.to);
            if planners::alike(&there, &w.text) < 0.75 {
                let there = if there.is_empty() { "nobody speaks".into() } else { format!("the words are '{}'", clip_text(&there, 300)) };
                return Err(format!("Between {} and {} s of '{}' {there}. A quote has the words that are said at its place. Take those, or leave takes out.", round(t.from), round(t.to), m.name).into());
            }
        }
    }
    Ok(())
}

fn set(cx: &Cx, d: &mut Draft) -> Result<Vec<Id>, Stop> {
    let which = cx.args.need_text("which")?;
    let list = cx.args.list("cards");
    if list.is_empty() {
        return Err("'cards' is missing: a list with the fields to write.".into());
    }
    let mut ids = vec![];
    for (i, card) in list.iter().enumerate() {
        let mut o = card.as_object().cloned().ok_or("Each card is an object with the fields to write.")?;
        let rev = seen(&mut o)?;
        o.remove("by");
        let wrong = |e: serde_json::Error| Stop::Said(format!("Card {} was not understood: {e}. Nothing was written.", i + 1));
        if which == "treatment" {
            let patch: TreatmentPatch = serde_json::from_value(Value::Object(o)).map_err(wrong)?;
            d.run(Command::treatment(patch, rev))?;
            continue;
        }
        o.insert("which".into(), which.into());
        let patch: CardPatch = serde_json::from_value(Value::Object(o)).map_err(wrong)?;
        if let CardPatch::Scene(SceneCardPatch { words: Some(w), .. }) = &patch {
            check_words(d.project(), w)?;
        }
        ids.push(d.run(Command::card(patch, rev))?.first());
    }
    Ok(ids)
}

/// Lines from the footage as words and shots of a card. A line that stands on a card already is left out.
fn quote(cx: &Cx, d: &mut Draft, note: &mut Vec<String>) -> Result<(Vec<Id>, Vec<Value>), Stop> {
    let p = cx.project();
    let media = cx.args.ids("media");
    for id in &media {
        let m = p.media(*id).ok_or_else(|| format!("There is no media item {id}."))?;
        if !m.transcript.as_ref().is_some_and(|t| !t.words.is_empty()) {
            return Err(format!("'{}' has no words yet. Use media_transcribe first.", m.name).into());
        }
    }
    if !p.media.iter().any(|m| m.transcript.as_ref().is_some_and(|t| !t.words.is_empty())) {
        return Err("No file has a transcript with words. Use media_transcribe first.".into());
    }
    let lines: Vec<Line> = match cx.args.text("text").map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => vec![planners::find_line(&p, &media, t).ok_or("Nobody says that in the footage. Look with media_search, or write the line as dialogue without takes, and its card stays empty.")?],
        None => planners::best_quotes(&p, &media, cx.args.int("count").unwrap_or(5).clamp(1, 30) as usize, cx.session().toolbox()),
    };
    if lines.is_empty() {
        return Err("There is no line of two seconds or more in the talk.".into());
    }
    let card = match cx.args.maybe_id("card") {
        Some(id) => Some(p.papers.as_ref().and_then(|x| x.scene(id)).cloned().ok_or_else(|| format!("There is no scene card {id}. paper_get shows them."))?),
        None => None,
    };
    let taken: Vec<Quote> = p.papers.iter().flat_map(|x| &x.scenes).flat_map(|c| &c.words).flat_map(|w| w.takes.first().copied()).collect();
    let on = |q: &Quote| taken.iter().any(|t| t.media == q.media && t.from < q.to && t.to > q.from);
    let all = lines.len();
    let lines: Vec<Line> = lines.into_iter().filter(|l| !on(&l.takes[0])).collect();
    if lines.len() < all {
        note.push(format!("{} of {all} stand on a card already.", all - lines.len()));
    }
    if lines.is_empty() {
        return Ok((vec![], vec![]));
    }
    let cast = p.papers.as_ref().map(|x| x.cast.clone()).unwrap_or_default();
    let (mut words, mut shots, mut told) = (vec![], vec![], vec![]);
    for l in lines {
        let t = l.takes[0];
        let who = cast.iter().find(|c| !l.speaker.is_empty() && std::iter::once(&c.name).chain(&c.also).any(|n| n.eq_ignore_ascii_case(&l.speaker))).map(|c| c.id);
        let place = |t: &Quote| json!({ "media": t.media, "from": round(t.from), "to": round(t.to) });
        told.push(json!({ "text": l.text, "speaker": l.speaker, "takes": l.takes.iter().map(place).collect::<Vec<_>>() }));
        shots.push(ShotCard { text: l.text.clone(), size: "medium".into(), seconds: round(t.to - t.from), from: Some(Taken { media: t.media, at: t.from }), reason: "The words are said here.".into(), ..Default::default() });
        words.push(Said { who, text: l.text, how: How::Dialogue, takes: l.takes, why: l.why });
    }
    let more: f64 = shots.iter().map(|s| s.seconds).sum();
    let mut patch = SceneCardPatch::default();
    let mut rev = 0;
    match card {
        Some(c) => {
            (patch.id, rev) = (c.id, c.mark.rev);
            words.splice(0..0, c.words.iter().cloned());
            shots.splice(0..0, c.shots.iter().cloned());
            patch.seconds = Some(round(c.seconds + more));
        }
        None => (patch.name, patch.seconds) = (Some("What they say".into()), Some(round(more))),
    }
    (patch.words, patch.shots) = (Some(words), Some(shots));
    Ok((vec![d.run(Command::card(CardPatch::Scene(patch), rev))?.first()], told))
}

fn script(cx: &Cx, d: &mut Draft, note: &mut Vec<String>) -> Result<Vec<Id>, Stop> {
    let p = cx.project();
    let text = cx.args.need_text("script")?;
    let have = p.papers.as_ref().map_or(0, |x| x.scenes.len());
    if have > 0 {
        return Err(format!("The film has {have} scene cards already, so nothing was written twice. Change them with set, or remove them first.").into());
    }
    let seconds = cx.args.num("seconds").or(p.papers.as_ref().map(|x| x.treatment.seconds)).unwrap_or(0.0).clamp(0.0, 36_000.0);
    let made = if cx.args.is("drawn") {
        let (cards, notes) = planners::cards::write_cards(&p, "", text)?;
        note.extend(notes);
        cards
    } else {
        planners::script_cards(&p, text, seconds)
    };
    if made.is_empty() {
        return Err("The script has no words.".into());
    }
    let raw = p.media.iter().filter(|m| m.kind != vv_core::MediaKind::Audio && m.analysis.is_none()).count();
    if raw > 0 && !cx.args.is("drawn") {
        note.push(format!("{raw} files are not analysed, so shots from them may be missing. Use media_analyse before you write the cards."));
    }
    let mut ids = vec![];
    for c in made {
        let patch = SceneCardPatch { name: Some(c.name), seconds: Some(c.seconds), words: Some(c.words), shots: Some(c.shots), sound: Some(c.sound), ..Default::default() };
        ids.push(d.run(Command::card(CardPatch::Scene(patch), 0))?.first());
    }
    Ok(ids)
}

fn paper_edit(cx: &Cx) -> Out {
    let mut d = cx.draft()?;
    let mut note = vec![];
    let mut v = json!({});
    let ids = match cx.args.need_text("action")? {
        "set" => set(cx, &mut d)?,
        "quote" => {
            let (ids, told) = quote(cx, &mut d, &mut note)?;
            v["quotes"] = told.into();
            ids
        }
        "script" => script(cx, &mut d, &mut note)?,
        "remove" => {
            let mut gone = vec![];
            for c in cx.args.list("cards") {
                let mut o = c.as_object().cloned().ok_or("For remove, each card has an id and its rev.")?;
                let rev = seen(&mut o)?;
                let id = o.get("id").or(o.get("media")).and_then(Value::as_u64).ok_or("For remove, each card has an id and its rev.")?;
                gone.push((id as Id, rev));
            }
            gone.extend(cx.args.ids("ids").into_iter().map(|id| (id, 0)));
            if gone.is_empty() {
                return Err("Name the cards to remove, in cards or ids.".into());
            }
            for (id, seen) in &gone {
                d.run(Command::RemoveCard { id: *id, seen: *seen, sign: Default::default() })?;
            }
            v["removed"] = json!(gone.iter().map(|g| g.0).collect::<Vec<_>>());
            vec![]
        }
        "order" => {
            let ids = cx.args.need_ids("ids")?;
            d.run(Command::OrderScenes { ids: ids.clone(), sign: Default::default() })?;
            v["order"] = json!(ids);
            vec![]
        }
        other => return Err(format!("'{other}' is not an action. Use set, remove, order, quote or script.").into()),
    };
    let now = d.project().papers.clone().unwrap_or_default();
    let short = |id: &Id| match now.card(*id)? {
        Card::Scene(c) => {
            let shots: Vec<Id> = c.shots.iter().map(|s| s.id).collect();
            let mut v = json!({ "id": id, "name": clip_text(&c.name, 60), "seconds": round(c.seconds), "rev": c.mark.rev, "shots": shots });
            if hollow(c) > 0 {
                v["empty"] = hollow(c).into();
            }
            Some(v)
        }
        Card::Shot(c, _) => Some(json!({ "id": id, "card": c.id, "rev": c.mark.rev })),
        Card::Footage(c) => Some(json!({ "media": id, "rev": c.mark.rev })),
        Card::Cast(c) => Some(json!({ "id": id, "rev": c.mark.rev })),
        Card::Finding(c) => Some(json!({ "id": id, "rev": c.mark.rev })),
    };
    let done: Vec<Value> = ids.iter().filter_map(short).collect();
    if !done.is_empty() {
        v["written"] = done.into();
    }
    if cx.args.text("which") == Some("treatment") {
        v["written"] = json!([{ "treatment": true, "rev": now.treatment.mark.rev }]);
    }
    d.notes.extend(note);
    cx.finish("Write the papers", d, v)
}

fn scene_lay(cx: &Cx) -> Out {
    let p = cx.project();
    let papers = p.papers.as_ref().filter(|x| !x.scenes.is_empty()).ok_or("There are no scene cards yet. Write them with paper_edit.")?;
    let card = match cx.args.maybe_id("card") {
        Some(id) => id,
        None => papers.scenes.iter().find(|c| c.state == SceneState::Planned).map(|c| c.id).ok_or("Every scene card is laid. Name a card to add what is missing in it.")?,
    };
    let mut d = cx.draft()?;
    let how = LayScene { voice: cx.args.text("voice").unwrap_or_default().into(), speak: cx.args.flag("speak").unwrap_or(true), sketch: cx.args.is("dry_run") };
    cx.progress(0.1, "Laying the scene");
    let laid = planners::lay_scene(&p, card, &how, cx.session().toolbox())?;
    for c in laid.plan.steps.iter().flat_map(|s| &s.commands) {
        d.run(c.clone())?;
    }
    let s = d.project().papers.as_ref().and_then(|x| d.project().sequence(x.sequence)).ok_or("The film is gone.")?;
    let rate = s.settings.rate;
    let left = d.project().papers.as_ref().map_or(0, |x| x.scenes.iter().filter(|c| c.state == SceneState::Planned).count());
    let mut v = json!({
        "card": card,
        "scene": laid.scene,
        "start": round(rate.seconds(laid.start)),
        "end": round(rate.seconds(laid.end)),
        "shots": laid.shots,
        "kept": laid.kept,
        "spoken": laid.spoken,
        "empty": laid.empty.iter().map(|t| json!({ "text": clip_text(t, 120) })).collect::<Vec<_>>(),
        "warnings": laid.plan.warnings,
        "planned_left": left,
    });
    if laid.empty.is_empty() {
        v["empty"] = json!([]);
    }
    cx.finish("Lay a scene", d, v)
}
