//! Reads from the window which state it is in.

use std::sync::Arc;

use gpui::{App, KeyContext};
use vv_core::Project;
use vv_core::model::{Content, TrackKind, TrackRole};

use crate::ai_state::{self, About, WorkState};
use crate::hand::{self, Hand, place};
use crate::names::length_name;
use crate::registry::{self, Selected};
use crate::state::{AppState, Page, Selection, app, transport};
use crate::shelf::{ENTER_DOES, SPACE_DOES};
use crate::ui::{GRID, Kind, top_act, top_layer};
use crate::words::{Closed, State, Typing};
use crate::{asks, commands, trimming};

/// Where the keyboard is: what the key contexts from the window to the focused element say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keyboard {
    names: Vec<String>,
    typing: Option<Typing>,
    /// What Enter and Space do with the chosen thing of a list.
    enter: Option<String>,
    space: Option<String>,
}

impl Keyboard {
    pub fn of(stack: &[KeyContext]) -> Self {
        let has = |name: &str| stack.iter().any(|c| c.contains(name));
        let text = stack.iter().rev().find(|c| c.contains("TextInput"));
        let typing = text.map(|c| match c.get("text").map(|k| k.as_ref()) {
            _ if has("Number") => Typing::Value,
            Some("search") => Typing::Search,
            Some("rows") => Typing::Rows,
            _ => Typing::Text,
        });
        let known = [place::LEFT, place::CORRECTING, place::SINCE, place::HAND_OVER, place::SETTINGS, place::NEW_KEY, place::REQUEST, place::TOOL, place::PLANNED, GRID];
        let does = |key: &str| stack.iter().rev().find_map(|c| c.get(key)).map(|v| v.to_string()).filter(|v| !v.is_empty());
        Self { names: known.into_iter().filter(|n| has(n)).map(String::from).collect(), typing, enter: does(ENTER_DOES), space: does(SPACE_DOES) }
    }

    fn in_(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }
}

/// What is selected, with its name and length. Finding it looks through the film, so it is kept until the film or the
/// selection changes.
#[derive(Default)]
pub struct Chosen {
    of: Option<(Arc<Project>, Selection, bool)>,
    kind: Option<Selected>,
    name: String,
    what: String,
    long: String,
    angles: usize,
}

impl Chosen {
    fn update(&mut self, s: &AppState) {
        let media = s.area == "media";
        if self.of.as_ref().is_some_and(|(p, sel, m)| Arc::ptr_eq(p, &s.project) && *sel == s.selection && *m == media) {
            return;
        }
        let (kind, name, what) = s.selected();
        let main = s.primary().map(|(_, c)| c.clone());
        let rate = s.sequence().settings.rate;
        self.long = main.as_ref().map(|c| length_name(rate.seconds(c.duration))).unwrap_or_default();
        self.angles = match main.as_ref().map(|c| &c.content) {
            Some(Content::Multicam { multicam, .. }) => s.project.multicams.iter().find(|m| m.id == *multicam).map_or(0, |m| m.angles.len()),
            _ => 0,
        };
        (self.kind, self.name, self.what) = (Some(kind), name, what);
        self.of = Some((s.project.clone(), s.selection.clone(), media));
    }

    /// The name of what a tool works on: a clip, or nothing.
    fn clip(&self) -> String {
        match self.kind {
            Some(Selected::Nothing | Selected::File | Selected::Track) | None => String::new(),
            _ => self.name.clone(),
        }
    }

    fn state(&self) -> State {
        match self.kind {
            None | Some(Selected::Nothing) => State::Nothing,
            Some(Selected::Several) => State::Clips(self.of.as_ref().map_or(0, |o| o.1.clips.len())),
            Some(Selected::Marker) => State::Marker(self.name.clone()),
            Some(Selected::Transition | Selected::Gap | Selected::Track | Selected::File | Selected::Scene) => {
                let kind = if self.kind == Some(Selected::File) { "in the footage".into() } else { self.what.clone() };
                State::Thing { name: self.name.clone(), what: kind }
            }
            Some(_) => State::Clip { name: self.name.clone(), long: self.long.clone() },
        }
    }
}

/// The command that opens this list of the left side.
fn list_command(list: &str, cx: &App) -> Option<&'static str> {
    commands::all(cx).iter().map(|c| c.id).find(|id| id.strip_prefix("list.") == Some(list))
}

/// What the field of the bottom line is used for while it has the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Find,
    Ask,
    Note,
}

/// Everything the line needs from the window at this moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Now {
    pub state: State,
    pub typing: Option<Typing>,
    pub closed: Closed,
    /// The place that the hints speak of has the keyboard.
    pub place: bool,
}

/// Reads the state, from what lies on top to what lies under it. `stack` are the key contexts from the window to what
/// has the keyboard.
pub fn now(field: Option<Use>, stack: &[KeyContext], chosen: &mut Chosen, cx: &App) -> Now {
    let keys = Keyboard::of(stack);
    let s = app(cx).read(cx);
    let start = s.page == Page::Start;
    if !start {
        chosen.update(s);
    }
    let typing = keys.typing;
    let state = on_top(field, &keys, cx).unwrap_or_else(|| if start { State::Start } else { editor(&keys, chosen, s, cx) });
    let f = &s.frame;
    let large = f.large.is_some();
    let closed = Closed {
        left: (if large { !f.pin_left } else { !f.left }).then(|| list_command(&f.list, cx)).flatten(),
        right: (if large { !f.pin_right } else { !f.right }).then_some("side.right"),
    };
    let place = match state {
        State::List { .. } | State::Library => keys.in_(GRID),
        State::Program { .. } => keys.in_(place::SETTINGS),
        State::Since(_) => keys.in_(place::SINCE),
        _ => keys.in_(place::TOOL),
    };
    Now { state, typing, closed, place }
}

/// The AI that holds the frame of the playhead, and so reads a note there. Empty when nobody does.
fn note_reader(cx: &App) -> String {
    let s = app(cx).read(cx);
    ai_state::current(cx).holder_at(s.sequence(), s.playhead()).map(|a| a.name.clone()).unwrap_or_default()
}

/// What lies over the window or holds the keyboard wherever it is.
fn on_top(field: Option<Use>, keys: &Keyboard, cx: &App) -> Option<State> {
    match top_layer(cx) {
        Some((Kind::Dialog, _)) if asks::control::question(cx).is_some() => return asks::control::question(cx).map(State::Asked),
        Some((Kind::Menu, name)) => return Some(State::Menu(name.map_or_else(|| "Menu".into(), |n| n.to_string()))),
        Some((Kind::Dialog, name)) if !keys.in_(place::HAND_OVER) && !keys.in_(place::NEW_KEY) => return Some(State::Sheet { title: name.unwrap_or_default().to_string(), act: top_act(cx).map(|a| a.to_string()) }),
        Some((Kind::Popover, Some(name))) => return Some(State::Popover(name.to_string())),
        _ => {}
    }
    match field {
        Some(Use::Find) => return Some(State::Field),
        Some(Use::Ask) => return Some(State::Asking { ai: ai_state::built_in(cx).to_string(), about: app(cx).read(cx).selected().0 != registry::Selected::Nothing }),
        Some(Use::Note) => return Some(State::Note { ai: note_reader(cx) }),
        None => {}
    }
    if keys.in_(place::HAND_OVER) {
        let name = top_layer(cx).and_then(|l| l.1).unwrap_or_else(|| "a part of the film".into());
        // The name of the sheet is a label; here it stands inside a sentence.
        let mut rest = name.chars();
        return Some(State::HandOver(rest.next().map_or_else(String::new, |c| c.to_lowercase().chain(rest).collect())));
    }
    [(place::REQUEST, State::Request), (place::NEW_KEY, State::NewKey), (place::SETTINGS, State::Program { film: app(cx).read(cx).page == Page::Editor })].into_iter().find(|(name, _)| keys.in_(name)).map(|x| x.1)
}

fn editor(keys: &Keyboard, chosen: &Chosen, s: &AppState, cx: &App) -> State {
    if let Some(why) = hand::stopped(cx) {
        return if crate::ui::dragging(cx) { State::Hand(Hand::Other(why.clone())) } else { State::Why(why.clone()) };
    }
    // With a selected end the keys trim, and its own line names them.
    if let Some(t) = trimming::now(cx).filter(|_| trimming::end(cx).is_none()) {
        return State::Trim(t.kind);
    }
    let hand = hand::now(cx).cloned();
    if let Some(h @ (Hand::Moving { .. } | Hand::Other(_))) = hand {
        return State::Hand(h);
    }
    if keys.in_(place::LEFT) && (keys.typing == Some(Typing::Search) || keys.in_(GRID)) {
        let list = &s.frame.list;
        return State::List { name: registry::lists(cx).into_iter().find(|l| l.id == list.as_ref()).map_or_else(|| "The left side".into(), |l| l.name.into()), count: registry::count(list, cx), enter: keys.enter.clone(), space: keys.space.clone() };
    }
    let ai = ai_state::current(cx);
    if keys.in_(place::SINCE)
        && let Some(from) = asks::since::from(cx).map(|f| f.to_string()).or_else(|| ai.since.as_ref().map(|x| x.from.clone()))
    {
        return State::Since(from);
    }
    let f = &s.frame;
    if f.whole_film {
        return State::WholeFilm { planned: keys.in_(place::PLANNED) };
    }
    if let Some(tool) = &f.tool {
        return tool_state(tool, keys, chosen, s, cx);
    }
    if f.large.is_some() {
        return State::Large;
    }
    if s.sequence().duration() == 0 {
        return if s.project.media.is_empty() { State::Empty } else { State::NoClip };
    }
    if let Some(h) = hand {
        return State::Hand(h);
    }
    if s.tool != Default::default() {
        return State::InHand(s.tool);
    }
    // With two of them it is the one in whose part the person stands.
    let working = ai.holder_at(s.sequence(), s.playhead()).or_else(|| ai.agents.iter().find(|a| a.state != WorkState::Done));
    if let Some(a) = working {
        return State::Ai { name: a.name.clone(), gets: a.gets.words(s.sequence()), state: a.state, plans: a.plans, away: a.away, gone: a.gone(s.sequence()), answers: a.question.as_ref().map(|q| if matches!(q.about, About::Outside(_)) { vec![] } else { q.answers.clone() }).unwrap_or_default() };
    }
    let rest = chosen.state();
    match open_groups(s) {
        names if rest == State::Nothing && !names.is_empty() => State::Group { names, folded: registry::count(hand::FOLDED_TRACKS, cx).unwrap_or(0) },
        _ => rest,
    }
}

fn open_groups(s: &AppState) -> Vec<&'static str> {
    let Some(open) = &s.frame.groups else { return vec![] };
    TrackRole::ORDER.into_iter().filter(|r| open.iter().any(|g| g == r.key())).map(TrackRole::name).collect()
}

/// How many cameras the clip under the playhead has. The tool works on that clip, also when nothing is selected.
fn angles_here(s: &AppState) -> Option<usize> {
    let at = s.playhead();
    s.sequence().tracks_of(TrackKind::Video).rev().find_map(|t| match &t.clip_at(at)?.content {
        Content::Multicam { multicam, .. } => s.project.multicams.iter().find(|m| m.id == *multicam).map(|m| m.angles.len()),
        _ => None,
    })
}

fn tool_state(tool: &str, keys: &Keyboard, chosen: &Chosen, s: &AppState, cx: &App) -> State {
    let name = || registry::chosen(tool, cx).map_or_else(|| chosen.clip(), |c| c.0.to_string());
    match tool {
        "settings" => State::Settings(name()),
        "effects" => State::Effects(name()),
        "colour" => State::Colour(name()),
        "sound" => State::Sound(s.sequence().tracks_of(TrackKind::Audio).count()),
        "movement" => State::Movement(name()),
        "words" if keys.in_(place::CORRECTING) || registry::count(place::CORRECTING, cx) == Some(1) => State::Correcting,
        "words" => {
            let count = |name| registry::count(name, cx).unwrap_or(0) > 0;
            State::Words { any: count(place::WORDS), chosen: count(place::CHOSEN_WORDS) }
        }
        // The name in the registry is that of the mask, and the line speaks of the clip.
        "masks" => State::Masks(chosen.clip()),
        "cameras" => State::Cameras { name: name(), count: angles_here(s).unwrap_or(chosen.angles), plays: transport(cx).read(cx).playing },
        "export" => State::Export,
        "library" => State::Library,
        other => State::Tool(registry::tool(other, cx).map_or_else(|| other.to_string(), |t| t.name.to_string())),
    }
}
