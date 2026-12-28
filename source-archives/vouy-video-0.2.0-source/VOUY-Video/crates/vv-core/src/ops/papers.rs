//! Commands that write the papers. What the app fills in itself is refused from outside, never dropped in silence.

use super::invalid;
use crate::edit::Command;
use crate::editor::{EditError, EditResult, Outcome, PERSON};
use crate::model::*;
use crate::papers::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Fields that the app writes, under every kind of card.
const APP: &[&str] = &["mark", "rev", "time", "by", "found", "also_edited", "before", "after", "round", "version"];

const LONGEST_CARD: f64 = 100.0 * 3600.0;

fn person(who: &str) -> bool {
    who == PERSON || who.is_empty()
}

fn named(who: &str) -> String {
    if who == PERSON { "The person".into() } else { format!("'{who}'") }
}

fn check_others(others: &Others, of: &str, fields: &str) -> EditResult<()> {
    let own = others.keys().find(|k| APP.contains(&k.as_str()));
    match own.or(others.keys().next()) {
        None => Ok(()),
        Some(k) if own.is_some() => invalid(app_only(k)),
        Some(k) => invalid(format!("{of} has no field '{k}'. It has: {fields}.")),
    }
}

fn counted(n: usize) -> String {
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            o.push(',');
        }
        o.push(c);
    }
    o
}

fn fits(text: &str, field: &str, most: usize) -> EditResult<()> {
    let n = text.chars().count();
    if n > most { invalid(format!("'{field}' holds up to {} characters. This has {}. Make it shorter.", counted(most), counted(n))) } else { Ok(()) }
}

fn short(text: &str, field: &str) -> EditResult<()> {
    fits(text, field, LONGEST_FIELD)
}

fn few(n: usize, what: &str, most: usize) -> EditResult<()> {
    if n > most { invalid(format!("There is room for {} {what}. These are {}.", counted(most), counted(n))) } else { Ok(()) }
}

fn texts(list: &[String], field: &str) -> EditResult<()> {
    few(list.len(), &format!("entries in '{field}'"), MOST_ENTRIES)?;
    list.iter().try_for_each(|t| short(t, field))
}

fn length(v: f64, field: &str) -> EditResult<()> {
    if (0.0..=LONGEST_CARD).contains(&v) { Ok(()) } else { invalid(format!("'{field}' needs a number of seconds from 0 to 360,000.")) }
}

fn range(from: f64, to: f64, what: &str) -> EditResult<()> {
    length(from, "from")?;
    length(to, "to")?;
    if to < from { invalid(format!("{what} ends before it begins: from {from} to {to}.")) } else { Ok(()) }
}

fn is_media(p: &Project, id: Id) -> EditResult<()> {
    p.media(id).map(|_| ()).ok_or(EditError::NotFound { what: "media item", id })
}

fn is_cast(papers: &Papers, id: Id) -> EditResult<()> {
    papers.cast.iter().any(|c| c.id == id).then_some(()).ok_or(EditError::NotFound { what: "cast card", id })
}

fn check_body(p: &Project, body: &Body) -> EditResult<()> {
    match body {
        Body::Statement | Body::Step { .. } => Ok(()),
        Body::List { items } => texts(items, "items"),
        Body::Number { value, label } => short(value, "value").and_then(|_| short(label, "label")),
        Body::Quote { who } => short(who, "who"),
        Body::Compare { left, right } => short(left, "left").and_then(|_| short(right, "right")),
        Body::Map { places } => texts(places, "places"),
        Body::End { call, handle } => short(call, "call").and_then(|_| short(handle, "handle")),
        Body::Picture { media, crop } => {
            if let Some(m) = media {
                is_media(p, *m)?;
            }
            match crop {
                Some(c) if !c.iter().all(|v| (0.0..=1.0).contains(v)) || c[2] <= 0.0 || c[3] <= 0.0 => invalid("'crop' is x, y, width and height, each from 0 to 1."),
                _ => Ok(()),
            }
        }
        Body::Chart { chart } => {
            [&chart.title, &chart.unit, &chart.source].iter().try_for_each(|t| short(t, "chart"))?;
            texts(&chart.labels, "labels")?;
            few(chart.series.len(), "series in a chart", MOST_ENTRIES)?;
            for s in &chart.series {
                short(&s.name, "name")?;
                if s.values.len() != chart.labels.len() {
                    return invalid(format!("The chart has {} labels, but '{}' has {} values. Give one value for each label.", chart.labels.len(), s.name, s.values.len()));
                }
                if s.values.iter().any(|v| !v.is_finite()) {
                    return invalid("Every value of a chart needs to be a number.");
                }
            }
            match chart.highlight.filter(|h| *h >= chart.labels.len()) {
                Some(h) => invalid(format!("'highlight' is {h}, but the chart has {} labels. They count from 0.", chart.labels.len())),
                None => Ok(()),
            }
        }
    }
}

fn check_shot(p: &Project, papers: &Papers, s: &ShotCard) -> EditResult<()> {
    for (t, f) in [(&s.text, "text"), (&s.size, "size"), (&s.movement, "movement"), (&s.prompt, "prompt"), (&s.reason, "reason")] {
        short(t, f)?;
    }
    length(s.seconds, "seconds")?;
    few(s.cast.len(), "cast on a shot", MOST_CAST)?;
    s.cast.iter().try_for_each(|c| is_cast(papers, *c))?;
    if let Some(b) = &s.body {
        check_body(p, b)?;
    }
    if let Some(t) = &s.from {
        is_media(p, t.media)?;
        length(t.at, "at")?;
        if s.reason.trim().is_empty() {
            return invalid("A shot from the footage needs a 'reason' that names what the footage shows. Leave 'from' out when nothing fits.");
        }
    }
    match s.clip.filter(|c| p.find_clip(*c).is_none()) {
        Some(id) => Err(EditError::NotFound { what: "clip", id }),
        None => Ok(()),
    }
}

fn check_scene(p: &Project, papers: &Papers, c: &SceneCard) -> EditResult<()> {
    for (t, f) in [(&c.name, "name"), (&c.chapter, "chapter"), (&c.purpose, "purpose")] {
        short(t, f)?;
    }
    length(c.seconds, "seconds")?;
    let words: usize = c.words.iter().map(|w| w.text.chars().count()).sum();
    if words > LONGEST_WORDS {
        return invalid(format!("The words of a scene hold up to {} characters. These are {}. Split the scene.", counted(LONGEST_WORDS), counted(words)));
    }
    few(c.words.len(), "entries in 'words'", MOST_ENTRIES)?;
    few(c.sound.len(), "entries in 'sound'", MOST_ENTRIES)?;
    if c.shots.len() > MOST_SHOTS {
        return invalid(format!("A scene card holds up to {MOST_SHOTS} shots. These are {}. Split the scene.", c.shots.len()));
    }
    for w in &c.words {
        short(&w.why, "why")?;
        if let Some(who) = w.who {
            is_cast(papers, who)?;
        }
        few(w.takes.len(), "takes of one line", MOST_ENTRIES)?;
        for t in &w.takes {
            is_media(p, t.media)?;
            range(t.from, t.to, "A take")?;
        }
    }
    for s in &c.sound {
        short(&s.mood, "mood")?;
        short(&s.theme, "theme")?;
        range(s.from, s.to, "A piece of music")?;
        if let Some(m) = s.media {
            is_media(p, m)?;
        }
    }
    few(c.cast.len(), "cast on a scene", MOST_CAST)?;
    c.cast.iter().try_for_each(|x| is_cast(papers, *x))?;
    c.shots.iter().try_for_each(|s| check_shot(p, papers, s))?;
    if let Some(id) = c.scene {
        if p.sequence(papers.sequence).is_none_or(|s| !s.scenes.iter().any(|x| x.id == id)) {
            return Err(EditError::NotFound { what: "scene", id });
        }
        if let Some(o) = papers.scenes.iter().find(|o| o.id != c.id && o.scene == Some(id)) {
            return invalid(format!("That scene already has the card '{}'. A scene has one card.", o.name));
        }
    } else if c.state != SceneState::Planned {
        return invalid(format!("The card '{}' has no scene in the film yet, so it is only planned.", c.name));
    }
    Ok(())
}

/// The card is still the one that the writer read, or everything since is their own.
fn check_seen(mark: &Mark, seen: u32, sign: &Sign, what: &str) -> EditResult<()> {
    let same = mark.rev == 0 || mark.rev == seen || mark.by == sign.who && seen >= mark.read;
    if same || person(&sign.who) && seen == 0 {
        return Ok(());
    }
    invalid(format!("{} changed {what} after you read it. Nothing was written. Read it again with paper_get.", named(&mark.by)))
}

fn next(papers: &Papers, sign: &Sign, old: &Mark) -> Mark {
    let rev = sign.rev.max(papers.newest().saturating_add(1));
    let read = if old.by == sign.who && old.rev > 0 { old.read } else { old.rev };
    Mark { by: sign.who.clone(), rev, time: sign.time, read }
}

macro_rules! set {
    ($to:ident, $from:ident, $($f:ident),*) => { $(if let Some(v) = &$from.$f { $to.$f = v.clone(); })* };
}

pub(super) fn run(p: &mut Project, command: &Command, out: &mut Outcome) -> EditResult<()> {
    let mut papers = match &p.papers {
        Some(a) => (**a).clone(),
        None => Papers { sequence: p.active_sequence, ..Default::default() },
    };
    match command {
        Command::SetTreatment { patch, seen, app, sign } => treatment(&mut papers, patch, *seen, app.as_deref(), sign)?,
        Command::SetCard { card, seen, app, sign } => {
            let app = app.as_deref();
            let id = match &**card {
                CardPatch::Footage(c) => footage(p, &mut papers, c, *seen, app, sign)?,
                CardPatch::Scene(c) => scene(p, &mut papers, c, *seen, app, sign)?,
                CardPatch::Shot(c) => shot(p, &mut papers, c, *seen, app, sign)?,
                CardPatch::Cast(c) => cast(p, &mut papers, c, *seen, app, sign)?,
                CardPatch::Finding(c) => finding(p, &mut papers, c, *seen, app, sign)?,
            };
            out.created.push(id);
        }
        Command::RemoveCard { id, seen, sign } => remove(p, &mut papers, *id, *seen, sign)?,
        Command::OrderScenes { ids, .. } => {
            let (asked, there): (BTreeSet<Id>, BTreeSet<Id>) = (ids.iter().copied().collect(), papers.scenes.iter().map(|c| c.id).collect());
            if let Some(id) = asked.difference(&there).next() {
                return Err(EditError::NotFound { what: "scene card", id: *id });
            }
            if ids.len() != there.len() || asked != there {
                return invalid(format!("Name every scene card once, in the new order. There are {} cards, and {} were named.", there.len(), asked.len()));
            }
            papers.scenes.sort_by_key(|c| ids.iter().position(|i| *i == c.id));
        }
        Command::MovePapers { sequence } => move_to(p, &mut papers, *sequence, out)?,
        _ => return invalid("That is not a command for papers."),
    }
    p.papers = Some(Arc::new(papers)).filter(|x| !x.is_empty());
    Ok(())
}

/// Names the things of another sequence instead: a scene by its name, a clip by its place and what it shows. Both only where
/// one alone can be meant.
fn move_to(p: &Project, papers: &mut Papers, sequence: Id, out: &mut Outcome) -> EditResult<()> {
    let to = p.sequence(sequence).ok_or(EditError::NotFound { what: "sequence", id: sequence })?;
    if to.title {
        return invalid("A title has no papers of its own. Choose the sequence of a film.");
    }
    if p.papers.is_none() {
        return invalid("There are no papers yet. The first ones belong to the sequence that is open.");
    }
    if papers.sequence == sequence {
        return Ok(());
    }
    let from = p.sequence(papers.sequence);
    fn only<'a, T>(mut it: impl Iterator<Item = &'a T>) -> Option<&'a T> {
        it.next().filter(|_| it.next().is_none())
    }
    let scene = |id: Id| {
        let name = &from?.scene(id)?.name;
        only(from?.scenes.iter().filter(|x| x.name == *name))?;
        only(to.scenes.iter().filter(|x| x.name == *name)).map(|x| x.id)
    };
    let clip = |id: Id| {
        let Some((_, c)) = from.and_then(|s| s.find_clip(id)) else { return Some(id) };
        let same = |o: &&Clip| o.content == c.content && (o.start, o.duration, o.src_in) == (c.start, c.duration, c.src_in);
        only(to.clips().map(|(_, o)| &**o).filter(same)).map(|o| o.id)
    };
    let mut lost = 0;
    for c in &mut papers.scenes {
        let new = c.scene.and_then(scene);
        if c.scene.is_none() && c.shots.iter().all(|s| s.clip.is_none()) {
            continue;
        }
        let c = Arc::make_mut(c);
        if c.scene.is_some() && new.is_none() {
            c.state = SceneState::Planned;
            lost += 1;
        }
        c.scene = new;
        c.shots.iter_mut().for_each(|s| s.clip = s.clip.and_then(clip));
    }
    papers.sequence = sequence;
    if lost > 0 {
        out.notes.push(format!("{lost} of {} cards have no scene of that name in '{}', so they are planned again.", papers.scenes.len(), to.name));
    }
    Ok(())
}

fn treatment(papers: &mut Papers, patch: &TreatmentPatch, seen: u32, app: Option<&ByApp>, sign: &Sign) -> EditResult<()> {
    check_others(&patch.others, "The treatment", "says, audience, seconds, recipe, language, style, tone, sources, order, open")?;
    let old = papers.treatment.mark.clone();
    if app.is_none() {
        check_seen(&old, seen, sign, "the treatment")?;
        if patch.request.is_some() && !person(&sign.who) {
            return invalid(app_only("request"));
        }
    }
    let t = &mut papers.treatment;
    set!(t, patch, request, says, audience, seconds, recipe, language, style, tone, sources, order, open);
    if let Some(r) = app.and_then(|a| a.request.as_ref()) {
        t.request = r.clone();
    }
    for (v, f) in [(&t.request, "request"), (&t.says, "says"), (&t.audience, "audience"), (&t.recipe, "recipe"), (&t.language, "language"), (&t.style, "style"), (&t.tone, "tone"), (&t.order, "order")] {
        fits(v, f, LONGEST_TREATMENT)?;
    }
    length(t.seconds, "seconds")?;
    few(t.sources.len(), "sources", MOST_ENTRIES)?;
    t.sources.iter().try_for_each(|s| short(&s.what, "what").and_then(|_| short(&s.note, "note")))?;
    texts(&t.open, "open")?;
    if app.is_none() || old.rev == 0 {
        papers.treatment.mark = next(papers, sign, &old);
    }
    Ok(())
}

fn footage(p: &Project, papers: &mut Papers, patch: &FootagePatch, seen: u32, app: Option<&ByApp>, sign: &Sign) -> EditResult<Id> {
    check_others(&patch.others, "A footage card", "media, worth, about, parts, looked")?;
    let m = p.media(patch.media).ok_or(EditError::NotFound { what: "media item", id: patch.media })?;
    let at = papers.footage.iter().position(|c| c.media == patch.media);
    let mut c = at.map(|i| (*papers.footage[i]).clone()).unwrap_or(Footage { media: patch.media, ..Default::default() });
    if app.is_none() {
        check_seen(&c.mark, seen, sign, &format!("the card of '{}'", m.name))?;
    }
    set!(c, patch, worth, about, parts, looked);
    short(&c.about, "about")?;
    few(c.parts.len(), "parts on a footage card", MOST_ENTRIES)?;
    for s in &c.parts {
        short(&s.shows, "shows")?;
        short(&s.good_for, "good_for")?;
        range(s.from, s.to, "A part")?;
    }
    if app.is_none() || at.is_none() {
        c.mark = next(papers, sign, &c.mark);
    }
    match at {
        Some(i) => papers.footage[i] = Arc::new(c),
        None => papers.footage.push(Arc::new(c)),
    }
    Ok(patch.media)
}

fn scene(p: &mut Project, papers: &mut Papers, patch: &SceneCardPatch, seen: u32, app: Option<&ByApp>, sign: &Sign) -> EditResult<Id> {
    check_others(&patch.others, "A scene card", "id, ahead_of, scene, name, chapter, purpose, seconds, words, sound, shots, cast, state")?;
    let at = match patch.id {
        0 => None,
        id => Some(papers.scenes.iter().position(|c| c.id == id).ok_or(EditError::NotFound { what: "scene card", id })?),
    };
    let mut c = at.map(|i| (*papers.scenes[i]).clone()).unwrap_or_default();
    if at.is_none() {
        few(papers.scenes.len() + 1, "scene cards in a film", MOST_SCENES)?;
        c.id = p.new_id();
    } else if app.is_none() {
        check_seen(&c.mark, seen, sign, &format!("the card '{}'", c.name))?;
    }
    if let Some(s) = patch.scene {
        c.scene = s;
        if s.is_none() && patch.state.is_none() {
            c.state = SceneState::Planned;
        }
    }
    set!(c, patch, name, chapter, purpose, seconds, words, sound, cast, state);
    if let Some(shots) = &patch.shots {
        few(shots.len(), "shots on a scene card", MOST_SHOTS)?;
        let mine: BTreeSet<Id> = c.shots.iter().map(|s| s.id).collect();
        let mut used = BTreeSet::new();
        c.shots = shots.clone();
        for s in &mut c.shots {
            if s.id == 0 {
                s.id = p.new_id();
            } else if !mine.contains(&s.id) {
                return Err(EditError::NotFound { what: "shot on this card", id: s.id });
            }
            if !used.insert(s.id) {
                return invalid(format!("The shot {} is named twice. Give a new shot the id 0.", s.id));
            }
        }
    }
    if let Some(v) = app.and_then(|a| a.version) {
        c.version = v;
    }
    if c.name.trim().is_empty() {
        c.name = format!("Scene {}", at.unwrap_or(papers.scenes.len()) + 1);
    }
    check_scene(p, papers, &c)?;
    if app.is_none() || at.is_none() {
        c.mark = next(papers, sign, &c.mark);
    }
    let id = c.id;
    let before = match patch.ahead_of {
        Some(o) => Some(papers.scenes.iter().position(|x| x.id == o).ok_or(EditError::NotFound { what: "scene card", id: o })?),
        None => None,
    };
    match (at, before) {
        (Some(_), Some(_)) => return invalid("'ahead_of' is for a new card. Change the order with order_scenes."),
        (Some(i), None) => papers.scenes[i] = Arc::new(c),
        (None, i) => papers.scenes.insert(i.unwrap_or(papers.scenes.len()), Arc::new(c)),
    }
    Ok(id)
}

fn shot(p: &mut Project, papers: &mut Papers, patch: &ShotPatch, seen: u32, app: Option<&ByApp>, sign: &Sign) -> EditResult<Id> {
    check_others(&patch.others, "A shot", "id, card, at, text, size, movement, seconds, cast, prompt, body, from, reason, clip")?;
    let i = match patch.id {
        0 => {
            let id = patch.card.ok_or_else(|| EditError::Invalid("A new shot needs 'card', the id of its scene card.".into()))?;
            papers.scenes.iter().position(|c| c.id == id).ok_or(EditError::NotFound { what: "scene card", id })?
        }
        id => papers.scenes.iter().position(|c| c.shots.iter().any(|s| s.id == id)).ok_or(EditError::NotFound { what: "shot", id })?,
    };
    let mut c = (*papers.scenes[i]).clone();
    if let Some(card) = patch.card.filter(|x| *x != c.id) {
        return invalid(format!("The shot {} is on the card {}, not on {card}.", patch.id, c.id));
    }
    if app.is_none() {
        check_seen(&c.mark, seen, sign, &format!("the card '{}'", c.name))?;
    }
    let mut s = match c.shots.iter().position(|s| s.id == patch.id) {
        Some(k) if patch.at.is_some() => c.shots.remove(k),
        Some(k) => c.shots[k].clone(),
        None => ShotCard { id: p.new_id(), ..Default::default() },
    };
    set!(s, patch, text, size, movement, seconds, cast, prompt, body, from, reason, clip);
    let id = s.id;
    match c.shots.iter().position(|o| o.id == id) {
        Some(k) => c.shots[k] = s,
        None => c.shots.insert(patch.at.unwrap_or(usize::MAX).min(c.shots.len()), s),
    }
    check_scene(p, papers, &c)?;
    if app.is_none() {
        c.mark = next(papers, sign, &c.mark);
    }
    papers.scenes[i] = Arc::new(c);
    Ok(id)
}

fn cast(p: &mut Project, papers: &mut Papers, patch: &CastPatch, seen: u32, app: Option<&ByApp>, sign: &Sign) -> EditResult<Id> {
    check_others(&patch.others, "A cast card", "id, what, name, also, looks, pictures, voice")?;
    let at = match patch.id {
        0 => None,
        id => Some(papers.cast.iter().position(|c| c.id == id).ok_or(EditError::NotFound { what: "cast card", id })?),
    };
    let mut c = at.map(|i| (*papers.cast[i]).clone()).unwrap_or_default();
    if at.is_none() {
        few(papers.cast.len() + 1, "cast in a film", MOST_CAST)?;
        c.id = p.new_id();
    } else if app.is_none() {
        check_seen(&c.mark, seen, sign, &format!("the card '{}'", c.name))?;
    }
    set!(c, patch, what, name, also, looks, pictures, voice);
    if c.name.trim().is_empty() {
        return invalid("A cast card needs a 'name'.");
    }
    short(&c.name, "name")?;
    short(&c.looks, "looks")?;
    texts(&c.also, "also")?;
    few(c.pictures.len(), "pictures on a cast card", MOST_ENTRIES)?;
    c.pictures.iter().try_for_each(|m| is_media(p, *m))?;
    if let Some(v) = &c.voice {
        short(&v.id, "voice")?;
        if v.consent.is_some_and(|n| !p.consents.iter().any(|k| k.id == n && k.withdrawn.is_none())) {
            return invalid("Nobody has allowed this voice yet. Only the person can record it, in the window.");
        }
    }
    if app.is_none() || at.is_none() {
        c.mark = next(papers, sign, &c.mark);
    }
    let id = c.id;
    match at {
        Some(i) => papers.cast[i] = Arc::new(c),
        None => papers.cast.push(Arc::new(c)),
    }
    Ok(id)
}

fn finding(p: &mut Project, papers: &mut Papers, patch: &FindingPatch, seen: u32, app: Option<&ByApp>, sign: &Sign) -> EditResult<Id> {
    check_others(&patch.others, "A finding", "id, card, from, to, kind, text, weight, fix, state, why")?;
    let at = match patch.id {
        0 => None,
        id => Some(papers.findings.iter().position(|c| c.id == id).ok_or(EditError::NotFound { what: "finding", id })?),
    };
    let mut c = at.map(|i| (*papers.findings[i]).clone()).unwrap_or_default();
    let boss = person(&sign.who) || app.is_some();
    if at.is_none() {
        few(papers.findings.len() + 1, "findings in a film", MOST_FINDINGS)?;
        c.id = p.new_id();
        c.by = sign.who.clone();
        c.found = match app {
            Some(a) if a.measured => Found::Measured,
            _ if sign.who == PERSON => Found::Person,
            _ => Found::Critic,
        };
    } else {
        if app.is_none() {
            check_seen(&c.mark, seen, sign, "the finding")?;
        }
        if !boss && c.state == FindingState::Refused {
            return invalid("The person refused this finding, so it stays as it is.");
        }
        let judged = patch.card.is_some() || patch.from.is_some() || patch.to.is_some() || patch.kind.is_some() || patch.text.is_some() || patch.weight.is_some();
        if !boss && judged && (c.by != sign.who || c.found == Found::Measured) {
            let by = if c.found == Found::Measured { "measured".into() } else { format!("made by {}", if c.by == PERSON { "the person".into() } else { format!("'{}'", c.by) }) };
            return invalid(format!("This finding was {by}. You can change its 'state', 'why' and 'fix'."));
        }
    }
    if !boss && patch.state == Some(FindingState::Refused) {
        return invalid("Only the person refuses a finding. Leave it with 'state' left and a reason in 'why'.");
    }
    set!(c, patch, card, from, to, kind, text, weight, fix, state, why);
    if let Some(a) = app {
        c.before = a.before.or(c.before);
        c.after = a.after.or(c.after);
        c.round = a.round.unwrap_or(c.round);
        if a.refused {
            c.state = FindingState::Refused;
        }
    }
    for (t, f) in [(&c.kind, "kind"), (&c.text, "text"), (&c.fix, "fix"), (&c.why, "why")] {
        short(t, f)?;
    }
    if c.text.trim().is_empty() {
        return invalid("A finding needs 'text' that says what is wrong.");
    }
    range(c.from, c.to, "A finding")?;
    if let Some(id) = c.card.filter(|id| papers.scene(*id).is_none()) {
        return Err(EditError::NotFound { what: "scene card", id });
    }
    if c.state == FindingState::Left && c.why.trim().is_empty() {
        return invalid("A finding that is left needs a reason in 'why'.");
    }
    if [c.before, c.after].into_iter().flatten().any(|v| !v.is_finite()) {
        return invalid("A measured value needs to be a number.");
    }
    if app.is_none() || at.is_none() {
        c.mark = next(papers, sign, &c.mark);
    }
    let id = c.id;
    match at {
        Some(i) => papers.findings[i] = Arc::new(c),
        None => papers.findings.push(Arc::new(c)),
    }
    Ok(id)
}

fn remove(p: &Project, papers: &mut Papers, id: Id, seen: u32, sign: &Sign) -> EditResult<()> {
    let (mark, what) = match papers.card(id).ok_or(EditError::NotFound { what: "card", id })? {
        Card::Footage(c) => (&c.mark, format!("the card of '{}'", p.media(c.media).map_or("", |m| &m.name))),
        Card::Scene(c) | Card::Shot(c, _) => (&c.mark, format!("the card '{}'", c.name)),
        Card::Cast(c) => (&c.mark, format!("the card '{}'", c.name)),
        Card::Finding(c) => {
            if !person(&sign.who) && (c.by != sign.who || c.found == Found::Measured) {
                return invalid("Only the person can take away a finding of someone else. Give it the 'state' fixed, or left with a reason in 'why'.");
            }
            (&c.mark, "the finding".into())
        }
    };
    // Without a number an agent can take away what no person wrote.
    if seen != 0 || mark.by == PERSON {
        check_seen(mark, seen, sign, &what)?;
    }
    if let Some(i) = papers.scenes.iter().position(|c| c.id != id && c.shots.iter().any(|s| s.id == id)) {
        let mut c = (*papers.scenes[i]).clone();
        c.shots.retain(|s| s.id != id);
        c.mark = next(papers, sign, &c.mark);
        papers.scenes[i] = Arc::new(c);
        return Ok(());
    }
    papers.scenes.retain(|c| c.id != id);
    papers.footage.retain(|c| c.media != id);
    papers.cast.retain(|c| c.id != id);
    papers.findings.retain(|c| c.id != id);
    Ok(())
}

/// Gives every card an id that nothing else has, keeps one card for each scene and each file, and forgets what is gone. For
/// a file that something else wrote, and for papers that meet another state of the film.
pub(crate) fn mend(p: &mut Project) {
    let Some(papers) = p.papers.clone() else { return };
    let mut taken: BTreeSet<Id> = BTreeSet::from([0]);
    taken.extend(p.media.iter().map(|m| m.id).chain(p.bins.iter().map(|b| b.id)).chain(p.multicams.iter().map(|m| m.id)));
    for s in &p.sequences {
        taken.insert(s.id);
        taken.extend(s.chapters.iter().map(|c| c.id).chain(s.scenes.iter().map(|x| x.id)).chain(s.notes.iter().map(|n| n.id)));
        for t in &s.tracks {
            taken.insert(t.id);
            taken.extend(t.transitions.iter().map(|x| x.id));
            for c in &t.clips {
                taken.insert(c.id);
                taken.extend(c.effects.iter().chain(&c.audio.effects).map(|e| e.id).chain(c.masks.iter().map(|m| m.id)));
            }
        }
    }
    let used = papers.ids().max().unwrap_or(0);
    if used < 1 << 53 {
        p.next_id = p.next_id.max(used + 1);
    }
    let mut q = (*papers).clone();
    // Old and new ids of cards that others name. A number that two cards had stays with the first one.
    let mut own: BTreeSet<Id> = BTreeSet::new();
    let mut new: BTreeMap<Id, Id> = BTreeMap::new();
    let mut fresh = |id: Id, p: &mut Project| {
        let first = own.insert(id);
        if taken.insert(id) {
            return id;
        }
        let n = p.new_id();
        if first && id != 0 {
            new.insert(id, n);
        }
        n
    };
    let mut bound = BTreeSet::new();
    for c in &mut q.scenes {
        let c = Arc::make_mut(c);
        c.id = fresh(c.id, p);
        c.shots.iter_mut().for_each(|s| s.id = fresh(s.id, p));
        if c.scene.is_some_and(|s| !bound.insert(s)) {
            (c.scene, c.state) = (None, SceneState::Planned);
        }
    }
    q.cast.iter_mut().for_each(|c| Arc::make_mut(c).id = fresh(c.id, p));
    q.findings.iter_mut().for_each(|c| Arc::make_mut(c).id = fresh(c.id, p));
    if !new.is_empty() {
        let to = |id: &mut Id| *id = new.get(id).copied().unwrap_or(*id);
        for c in &mut q.scenes {
            let c = Arc::make_mut(c);
            c.cast.iter_mut().for_each(to);
            c.words.iter_mut().filter_map(|w| w.who.as_mut()).for_each(to);
            c.shots.iter_mut().flat_map(|s| &mut s.cast).for_each(to);
        }
        q.findings.iter_mut().filter_map(|f| Arc::make_mut(f).card.as_mut()).for_each(to);
        q.run.card.iter_mut().for_each(to);
    }
    let mut files = BTreeSet::new();
    q.footage.retain(|c| files.insert(c.media));
    let q = repaired(&q, p).unwrap_or(q);
    if q != *papers {
        p.papers = Some(Arc::new(q)).filter(|x| !x.is_empty());
    }
}
