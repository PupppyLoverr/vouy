//! Understands plain requests such as "cut the silences and add cinematic music" without a network.

mod edits;
mod film;
mod guide;
mod help;
mod kinds;
mod layers;
mod looks;
mod names;
mod order;
mod repair;
mod scope;
mod words;

use crate::planners::kit::Draft;
use crate::planners::text::{capital, shorten, stem, words_of};
use crate::planners::footage::name_words;
use crate::{AiError, Focus, Plan, Result, Toolbox};
use crate::planners::Brief;
use edits::Rule;
use scope::{Did, Talk};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use vv_core::{Command, Id, Project, ops, query};
use vv_library::recipes::{Book, Recipe};
use words::{Kind, Phrase};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    /// Ready to preview and apply.
    Plan { plan: Plan },
    /// Something to say with no edit.
    Answer { text: String },
    /// The request was unclear. `options` are requests that would work.
    Question { text: String, options: Vec<String> },
}

/// Tried in this order. The first one that knows the words wins.
const RULES: &[Rule] = &[
    guide::about,
    help::answer,
    guide::find_said,
    guide::mark_best,
    looks::named,
    looks::hide,
    film::total,
    order::order,
    layers::marks,
    order::bleep,
    repair::fix,
    film::speech,
    film::words,
    film::highlights,
    film::planner,
    film::matching,
    film::voiceover,
    film::captions,
    order::music_time,
    film::music,
    film::aspect,
    film::frame_rate,
    film::rename,
    looks::strip,
    film::title,
    looks::transition,
    layers::blank,
    layers::logo,
    layers::over,
    order::pan,
    edits::marker,
    edits::gaps,
    edits::keep,
    edits::freeze,
    edits::fade,
    order::level,
    edits::volume,
    looks::clicks,
    looks::loudness,
    looks::sound_effect,
    edits::split,
    edits::trim,
    edits::shift,
    edits::copy,
    order::boomerang,
    edits::speed,
    edits::arrange,
    edits::zoom,
    edits::frame,
    looks::correct,
    looks::selective,
    looks::color,
    looks::effect,
    looks::motion,
    looks::look,
    looks::generator,
    edits::insert,
    looks::library_sound,
    edits::delete,
    film::quoted,
    guide::vague,
];

/// Turns a request into a plan. Several requests in one sentence run in order.
pub fn ask(project: &Project, focus: &Focus, request: &str, tools: &dyn Toolbox) -> Result<Reply> {
    answer(project, focus, request, tools, false, Book::built_in())
}

/// Like [`ask`], but a film is only sketched: its music is not composed and its mix is not measured until [`crate::finish`] runs on the plan.
pub fn ask_sketch(project: &Project, focus: &Focus, request: &str, tools: &dyn Toolbox) -> Result<Reply> {
    answer(project, focus, request, tools, true, Book::built_in())
}

/// Like [`ask`] or [`ask_sketch`], with the recipes of the person.
pub fn ask_with(project: &Project, focus: &Focus, request: &str, tools: &dyn Toolbox, sketch: bool, book: &Book) -> Result<Reply> {
    answer(project, focus, request, tools, sketch, book)
}

/// Makes a film from a recipe. `words` holds what there is to say or show: a script, points, rows of a table, or lines such as "Headline: ...".
/// Zero seconds in the brief take the usual length of the recipe.
pub fn make(project: &Project, recipe: &Recipe, brief: &Brief, words: &str, tools: &dyn Toolbox) -> Result<Plan> {
    if kinds::lacks(project, recipe, words) {
        return Err(AiError::Invalid(if recipe.lacks.is_empty() { format!("This recipe needs {}, and something of that is missing.", recipe.needs.join(" and ")) } else { recipe.lacks.clone() }));
    }
    kinds::make(project, recipe, brief, words, &[], tools)
}

/// What a recipe needs from the project and this one does not have. Words and tables come with the request.
pub fn missing(project: &Project, recipe: &Recipe) -> Vec<String> {
    kinds::missing(project, recipe)
}

fn answer(project: &Project, focus: &Focus, request: &str, tools: &dyn Toolbox, sketch: bool, book: &Book) -> Result<Reply> {
    let reply = understand(project, focus, request, tools, sketch, book)?;
    if let Reply::Question { text, options } = &reply
        && options.is_empty()
    {
        return Ok(Reply::Question { text: text.clone(), options: suggestions(project, focus, request, tools) });
    }
    Ok(reply)
}

/// "Make a social ad" means an advert. Elsewhere "ad" is a slip for "add". Quotes and what stands below the first line stay as they are.
fn with_adverts(request: &str) -> String {
    let end = request.find(['\n', '"', '“']).unwrap_or(request.len());
    let mut before = String::new();
    let mut out = String::new();
    for word in request[..end].split_inclusive(' ') {
        let bare = word.trim_end().trim_end_matches([',', '.', '!', '?', ':']);
        let plain = bare.to_lowercase();
        if plain == "ad" && matches!(before.as_str(), "a" | "an" | "social" | "video" | "short" | "bumper" | "second" | "product") {
            out.push_str("advert");
            out.push_str(&word[bare.len()..]);
        } else {
            out.push_str(word);
        }
        before = plain;
    }
    out + &request[end..]
}

/// "Make a wedding film for Ines and Jon": the names are the title.
fn couple(request: &str) -> String {
    const PLACES: &str = " youtube instagram tiktok facebook vimeo whatsapp monday tuesday wednesday thursday friday saturday sunday january february march april may june july august september october november december ";
    let end = request.find('\n').unwrap_or(request.len());
    let (line, below) = request.split_at(end);
    let low = line.to_lowercase();
    if !["wedding", "engagement", "anniversary"].iter().any(|w| low.contains(w)) || line.contains(['"', '“']) || [" called ", " titled ", " named "].iter().any(|w| low.contains(w)) {
        return request.into();
    }
    let words: Vec<&str> = line.split(' ').collect();
    let bare = |w: &str| w.trim_end_matches([',', '.', ';', ':', '!', '?']).trim_end_matches("'s").trim_end_matches("’s").to_string();
    let name = |i: usize| words.get(i).is_some_and(|w| w.starts_with(char::is_uppercase) && bare(w).chars().all(|c| c.is_alphabetic() || c == '-' || c == '\'') && !PLACES.contains(&format!(" {} ", bare(w).to_lowercase())));
    let closed = |i: usize| words[i] != bare(words[i]);
    let Some(mid) = (1..words.len()).find(|i| matches!(words[*i], "and" | "&" | "und" | "et") && name(i - 1) && !closed(i - 1) && name(i + 1)) else { return request.into() };
    let mut from = mid - 1;
    // The first word of a request is a verb unless the names begin it.
    while from > 1 && name(from - 1) && !closed(from - 1) {
        from -= 1;
    }
    let mut to = mid + 1;
    while !closed(to) && name(to + 1) {
        to += 1;
    }
    let last = bare(words[to]);
    let mark = words[to].strip_prefix(&last).unwrap_or("").trim_start_matches("'s").trim_start_matches("’s");
    let title = format!("{} {last}", words[from..to].join(" "));
    let lead = from > 0 && matches!(words[from - 1].to_lowercase().as_str(), "for" | "of");
    let mut out: Vec<String> = words[..from - usize::from(lead)].iter().map(|w| w.to_string()).collect();
    let rest = words[to + 1..].iter().map(|w| w.to_string());
    if lead {
        out.push(format!("called \"{title}\"{mark}"));
        out.extend(rest);
    } else {
        out.extend(rest);
        out.push(format!("called \"{title}\""));
    }
    out.join(" ") + below
}

/// "Make a wedding film called Ines and Jon and add captions": a name with a capital goes into quotes, so its words are not read as wishes.
fn name_in_quotes(request: &str) -> String {
    const THINGS: &str = " clip shot sequence track title marker folder song file photo picture caption text version scene ";
    let end = request.find('\n').unwrap_or(request.len());
    let line = &request[..end];
    let Some((at, lead)) = [" called ", " titled ", " named "].iter().filter_map(|w| line.find(w).map(|i| (i + w.len(), i))).min() else { return request.into() };
    let head = line[..lead].to_lowercase();
    let mut before = head.split_whitespace();
    if !before.next().is_some_and(|w| matches!(w, "make" | "create" | "build" | "edit" | "cut" | "produce" | "i" | "please" | "give"))
        || before.next_back().is_some_and(|w| THINGS.contains(&format!(" {} ", w.trim_end_matches('s'))))
        || line.contains(['"', '“'])
        || !line[at..].starts_with(char::is_uppercase)
    {
        return request.into();
    }
    let words: Vec<&str> = line[at..].split(' ').collect();
    let low = |i: usize| words.get(i).map(|w| w.to_lowercase()).unwrap_or_default();
    let mut n = 0;
    let mut name = String::new();
    while n < words.len() {
        let next = low(n + 1);
        let stop = match low(n).as_str() {
            "with" | "using" | "lasting" | "that" | "which" | "then" | "about" => true,
            "and" => matches!(next.as_str(), "add" | "make" | "use" | "put" | "export" | "cut" | "remove" | "include" | "give" | "set" | "render" | "keep" | "show" | "then" | "no" | "with"),
            "for" | "from" => matches!(next.as_str(), "my" | "our" | "the" | "these" | "those" | "all" | "youtube" | "instagram" | "tiktok"),
            "in" => next.starts_with(|c: char| c.is_ascii_digit()) || matches!(next.as_str(), "vertical" | "portrait" | "landscape"),
            w => w.starts_with(|c: char| c.is_ascii_digit()) && (next.starts_with("sec") || next.starts_with("min")),
        };
        if stop && n > 0 {
            break;
        }
        name.push_str(if n > 0 { " " } else { "" });
        name.push_str(words[n]);
        n += 1;
        if words[n - 1].ends_with([',', '.', ';', ':', '!', '?']) {
            break;
        }
    }
    let bare = name.trim_end_matches([',', '.', ';', ':', '!', '?']);
    if n > 9 || bare.is_empty() {
        return request.into();
    }
    format!("{}\"{bare}\"{}", &request[..at], &request[at + bare.len()..])
}

fn understand(project: &Project, focus: &Focus, request: &str, tools: &dyn Toolbox, sketch: bool, book: &Book) -> Result<Reply> {
    // A pasted script can be long, but a request without an end is a mistake.
    let request: String = name_in_quotes(&couple(&with_adverts(&request.chars().take(60_000).collect::<String>())));
    let mut known = own_words(project);
    known.extend(book.iter().filter(|r| r.is_own()).flat_map(|r| r.words.iter().flat_map(|w| words_of(w)).chain(words_of(&r.name))));
    let mut phrases = words::clauses(words::read(&request, &known));
    // What stands below or after a request for a film is what the film says, not more requests.
    let mut given = String::new();
    if let Some((head, body)) = kinds::apart(&request) {
        let first = words::clauses(words::read(head, &known));
        if first.iter().any(|p| kinds::recipe(p, book).is_some_and(|r| kinds::takes_words(r))) {
            (phrases, given) = (first, body.to_string());
        } else if kinds::brings_text(head) && first.iter().any(|p| film::wants_film(p, false)) {
            (phrases, given) = (first, body.to_string());
        } else if first.iter().any(|p| kinds::recipe(p, book).is_some_and(|r| r.way() == vv_library::recipes::Way::Cut)) {
            // "Price: 480,000" is about the film. What is left are wishes as before.
            let (facts, rest) = kinds::facts(body, true);
            if !facts.is_empty() {
                given = facts.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n");
                phrases = words::clauses(words::read(&format!("{head}\n{rest}"), &known));
            }
        }
    }
    if phrases.is_empty() {
        return Ok(Reply::Question { text: "What should happen to the film?".into(), options: vec![] });
    }
    // A kind of video the rules cannot make gets a plain answer instead of a film of another kind.
    if let Some((text, options)) = kinds::answer(project, focus, &phrases, &given, tools, book) {
        return Ok(if options.is_empty() { Reply::Answer { text } } else { Reply::Question { text, options } });
    }
    let mut t = Talk { d: Draft::new(project, ""), focus: focus.clone(), tools, last: vec![], sketch };
    let empty = t.seq().is_ok_and(|s| s.clips().next().is_none());
    let mut said: Vec<String> = vec![];
    let mut asked: Vec<(String, Vec<String>)> = vec![];
    let mut lost: Vec<String> = vec![];
    // First step of every clause.
    let mut parts: Vec<usize> = vec![];

    let film = phrases.iter().position(|p| film::wants_film(p, empty) || kinds::recipe(p, book).is_some());
    let mut used = vec![false; phrases.len()];
    if let Some(i) = film {
        used[i] = true;
        for (k, p) in phrases.iter().enumerate().skip(i + 1) {
            if !film::film_detail(p) {
                break;
            }
            used[k] = true;
        }
        // "Take my beach clips and make a film of them"
        for (k, p) in phrases[..i].iter().enumerate() {
            used[k] = p.has("take|use|look at|i have|here is|here are|with|i want|i need|for|its for|using") && !p.has("add|remove|cut");
        }
    }
    let details: Vec<Phrase> = phrases.iter().zip(&used).filter(|p| *p.1).map(|p| p.0.clone()).collect();
    for i in 0..phrases.len() {
        let p = &phrases[i].clone();
        let whole = Some(i) == film;
        if used[i] && !whole {
            continue;
        }
        let before = (t.d.project.clone(), t.d.plan.clone(), t.focus.clone(), t.last.clone());
        let first = t.d.plan.steps.len();
        let result = if whole { film::film(&mut t, &details, &given, book) } else { apply_rules(&mut t, p) };
        let changed = t.d.plan.steps[first..].iter().any(|s| !s.commands.is_empty());
        let back = |t: &mut Talk| (t.d.project, t.d.plan, t.focus, t.last) = before.clone();
        match result {
            Ok(Some(Did::Edit)) if changed => {
                t.d.plan.steps.retain(|s| !s.commands.is_empty());
                parts.push(first);
            }
            Ok(Some(Did::Edit)) => {
                back(&mut t);
                said.push("Nothing needs to change for that.".into());
            }
            Ok(Some(Did::Say(text))) => {
                back(&mut t);
                said.push(text);
            }
            Ok(Some(Did::Ask(text, options))) => {
                back(&mut t);
                asked.push((text, options));
            }
            Ok(None) => {
                back(&mut t);
                if let Some(next) = phrases.get_mut(i + 1).filter(|_| !used[i + 1])
                    && t.lead_into(p, next)
                {
                    continue;
                }
                // "The colours look dull, fix them" was done by the first half.
                let pointless = first > 0 && p.toks.iter().all(|k| k.is("fix|correct|change|improve|solve|do|it|them|that|this|something|about|please|for|me"));
                if !pointless {
                    lost.push(p.raw());
                }
            }
            // The user can do something about these, and the rest of the request still counts.
            Err(AiError::Invalid(text) | AiError::Failed(text)) => {
                back(&mut t);
                said.push(text);
            }
            Err(e) => return Err(e),
        }
        // What follows was meant for the film that could not be made.
        if whole && parts.is_empty() {
            break;
        }
    }
    said.dedup();
    if t.d.plan.steps.is_empty() {
        if !said.is_empty() {
            return Ok(Reply::Answer { text: said.join("\n") });
        }
        // "It is too long, make it 20 seconds": the later part knows more.
        if let Some((text, options)) = asked.into_iter().next_back() {
            return Ok(Reply::Question { text, options });
        }
        let what = shorten(request.trim(), 60);
        return Ok(Reply::Question { text: format!("I am not sure what to do with '{what}'. Did you mean one of these?"), options: vec![] });
    }
    // What was left undone comes before the notes of the planners.
    let notes = std::mem::take(&mut t.d.plan.warnings);
    for l in &lost {
        t.d.warn(format!("This part was not understood: '{}'. Say it in other words.", shorten(l, 60)));
    }
    for s in said.into_iter().chain(asked.into_iter().map(|a| a.0)).chain(notes) {
        t.d.warn(s);
    }
    if parts.len() > 1 {
        depend(&mut t.d.plan, &parts);
    }
    protect(project, &mut t.d.plan, &parts);
    if t.d.plan.title.is_empty() {
        t.d.plan.title = capital(shorten(request.trim().trim_end_matches(['.', '!', '?', ' ']), 70).as_str());
    }
    if t.d.plan.summary.is_empty() || film.is_none() {
        t.d.plan.summary = summary(&t.d.plan);
    }
    let text = t.d.plan.summary.clone();
    Ok(Reply::Plan { plan: t.d.finish(text) })
}

fn apply_rules(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let timed = match t.when_said(p) {
        Some(Err(text)) => return Ok(Some(Did::Say(text))),
        Some(Ok(p)) => Some(p),
        None => None,
    };
    let p = timed.as_ref().unwrap_or(p);
    for rule in RULES {
        let (project, steps) = (t.d.project.clone(), t.d.plan.steps.len());
        match rule(t, p)? {
            None => {
                // A rule may look around before it gives up.
                if t.d.plan.steps.len() != steps {
                    t.d.plan.steps.truncate(steps);
                    t.d.project = project;
                }
            }
            did => return Ok(did),
        }
    }
    Ok(None)
}

/// Titles of the steps in one or two sentences.
fn summary(plan: &Plan) -> String {
    let n = plan.steps.len();
    let mut out = plan.steps.iter().take(3).map(|s| s.title.clone()).collect::<Vec<_>>().join(". ");
    match n {
        0 => return String::new(),
        1..=3 => {}
        4 => out.push_str(". And 1 more step"),
        _ => out.push_str(&format!(". And {} more steps", n - 3)),
    }
    out.push('.');
    out
}

/// Words of the project, which are never seen as typing mistakes.
fn own_words(p: &Project) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut add = |text: &str| {
        for w in words_of(text).into_iter().chain(name_words(text)) {
            out.insert(stem(&w));
            out.insert(w);
        }
    };
    add(&p.name);
    for m in p.media.iter().take(20_000) {
        add(&m.name);
        m.tags.iter().take(40).for_each(|t| add(t));
        if let Some(a) = &m.analysis {
            a.shots.iter().take(200).flat_map(|s| s.tags.iter()).for_each(|t| add(t));
        }
    }
    let s = p.active();
    add(&s.name);
    for (_, c) in s.clips().take(20_000) {
        add(&c.name);
    }
    s.markers.iter().for_each(|m| add(&m.name));
    out
}

/// Edits that move other clips in time must stay when a later part of the request was planned on the result.
fn depend(plan: &mut Plan, parts: &[usize]) {
    let shifts = |c: &Command| {
        matches!(
            c,
            Command::Extract { .. } | Command::InsertSpace { .. } | Command::CloseGap { .. } | Command::RemoveClips { ripple: true, .. } | Command::Trim { ripple: true, .. } | Command::SetSpeed { ripple: true, .. } | Command::MoveClips { .. } | Command::SetSequenceSettings { .. }
        )
    };
    let places = |c: &Command| {
        matches!(
            c,
            Command::AddClip { .. } | Command::AddMediaClip { .. } | Command::SetCaptions { .. } | Command::AddMarker { .. } | Command::Split { .. } | Command::Extract { .. } | Command::Lift { .. } | Command::MoveClips { .. } | Command::SetKey { .. } | Command::SetStripParam { frame: Some(_), .. } | Command::InsertSpace { .. }
        )
    };
    let last = *parts.last().unwrap_or(&0);
    let Some(end) = (parts.get(1).copied().unwrap_or(0)..plan.steps.len()).rev().find(|i| plan.steps[*i].commands.iter().any(places)) else { return };
    // Only steps of parts before the one that places something.
    let part = parts.iter().rev().find(|p| **p <= end).copied().unwrap_or(last);
    for s in &mut plan.steps[..part] {
        s.required |= s.commands.iter().any(shifts);
    }
}

/// Marks steps as required that others cannot do without: by the ids they use, and for plans of a usual size by leaving each one out on a copy.
fn protect(project: &Project, plan: &mut Plan, parts: &[usize]) {
    let steps = plan.steps.len();
    if steps < 2 {
        return;
    }
    let mut starts = vec![];
    let mut p = project.clone();
    for s in &plan.steps {
        starts.push(p.next_id);
        for c in &s.commands {
            let _ = ops::apply(&mut p, c);
        }
    }
    // Planners keep their own steps apart, so only later parts of a request can lean on earlier ones.
    if let Some(second) = parts.get(1).copied() {
        for i in second..steps {
            let mut ids = vec![];
            for c in &plan.steps[i].commands {
                used_ids(&serde_json::to_value(c).unwrap_or_default(), false, &mut ids);
            }
            let part = parts.iter().rev().find(|x| **x <= i).copied().unwrap_or(second);
            for id in ids.into_iter().filter(|id| *id >= starts[0] && *id < starts[part]) {
                let by = starts.partition_point(|s| *s <= id) - 1;
                plan.steps[by].required = true;
            }
        }
    }
    let commands: usize = plan.steps.iter().map(|s| s.commands.len()).sum();
    if steps * commands > 6000 {
        return;
    }
    let known = query::problems(&p).len();
    for off in 0..steps - 1 {
        if plan.steps[off].required {
            continue;
        }
        let mut p = project.clone();
        let fine = plan.steps.iter().enumerate().filter(|(i, _)| *i != off).all(|(i, s)| {
            p.next_id = p.next_id.max(starts[i]);
            s.commands.iter().all(|c| ops::apply(&mut p, c).is_ok())
        });
        if !fine || query::problems(&p).len() > known {
            plan.steps[off].required = true;
        }
    }
}

/// Every id a command names.
fn used_ids(v: &serde_json::Value, named: bool, out: &mut Vec<Id>) {
    use serde_json::Value as V;
    match v {
        V::Object(m) => m.iter().for_each(|(k, v)| {
            let named = matches!(k.as_str(), "id" | "ids" | "clip" | "track" | "media" | "effect" | "left" | "right" | "mask" | "masks" | "sequence" | "bin" | "parent" | "multicam") || k == "to" && v.is_array();
            used_ids(v, named, out);
        }),
        V::Array(a) => a.iter().for_each(|v| used_ids(v, named, out)),
        V::Number(n) if named => out.extend(n.as_u64()),
        _ => {}
    }
}

/// Requests close to the words, tried on the project so that each one works.
fn suggestions(project: &Project, focus: &Focus, request: &str, tools: &dyn Toolbox) -> Vec<String> {
    let mine: HashSet<String> = words::read(request, &HashSet::new()).into_iter().filter(|t| t.kind == Kind::Word && !crate::planners::text::is_stop(&t.low)).map(|t| t.w).collect();
    let score = |e: &str| words_of(e).iter().filter(|w| mine.contains(&stem(w))).count();
    let empty = project.active().clips().next().is_none();
    let first: &[&str] = if project.media.is_empty() {
        &["What can you do?", "Add a title saying \"My film\"", "Make it vertical"]
    } else if empty {
        &["Make a one minute film", "Put all my footage on the timeline", "Make a 30 second trailer"]
    } else {
        &["Remove the silences", "Add calm music", "Make it look cinematic", "Add captions", "Check the film for problems"]
    };
    let mut list: Vec<&str> = EXAMPLES.to_vec();
    list.sort_by_key(|e| std::cmp::Reverse(score(e)));
    list.retain(|e| score(e) > 0);
    list.truncate(5);
    list.extend(first);
    let big = project.active().clips().count() > 2000;
    let mut out: Vec<String> = vec![];
    for e in list {
        if out.len() >= 4 {
            break;
        }
        let works = || matches!(understand(project, focus, e, tools, true, Book::built_in()), Ok(Reply::Plan { .. })) || e.ends_with('?');
        if !out.iter().any(|o| o == e) && (big || works()) {
            out.push(e.to_string());
        }
    }
    out
}

const EXAMPLES: &[&str] = &[
    "Turn this footage into a cinematic two-minute documentary with emotional music",
    "Make a 30 second trailer",
    "Make a vertical video for TikTok from my best shots",
    "Remove the silences and filler words",
    "Cut the part where I say \"let me start again\"",
    "Cut to the beat",
    "Find the 3 best moments",
    "Add captions",
    "Add bold captions in yellow",
    "Add calm piano music",
    "Lower the music while people talk",
    "Add sound design",
    "Add a voiceover saying \"Welcome to the coast\"",
    "Add cutaways that fit what is said",
    "Add a title saying \"The Coast\" at the start",
    "Add a lower third saying \"Anna Smith, Director\"",
    "Change the title to \"A new day\"",
    "Make the title bigger and yellow",
    "Add a cross dissolve between all clips",
    "Add a whip pan between the first and second clip",
    "Split this clip in half",
    "Trim 2 seconds from the end of this clip",
    "Remove the first 5 seconds",
    "Delete the second clip",
    "Move the last clip to the start",
    "Play this clip at half speed",
    "Reverse this clip",
    "Freeze the frame here for 2 seconds",
    "Speed ramp the first clip",
    "Turn the music down by 6 dB",
    "Mute this clip",
    "Fade out at the end",
    "Zoom in slowly on the first clip",
    "Make it warmer",
    "Make it look cinematic",
    "Make it black and white",
    "Balance the colours",
    "Match the colours to the first clip",
    "Add film grain and a vignette",
    "Blur the background",
    "Remove the background noise",
    "Add black bars",
    "Add a whoosh at every cut",
    "Make it vertical for TikTok",
    "Change the frame rate to 24 fps",
    "Add a marker here called \"Chorus\"",
    "Make the title bounce in",
    "Add confetti at the end",
    "Set the loudness to -14 LUFS",
    "Check the film for problems",
    "Best export settings for YouTube?",
];

/// Example requests that work, for the help panel.
pub fn examples() -> &'static [&'static str] {
    EXAMPLES
}
