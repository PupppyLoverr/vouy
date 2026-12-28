//! What the bottom line says in every state (`docs/design.md`, 3.10 and 10.3). Nothing here touches the window, so the
//! table of the design is tested word by word.

use crate::ai_state::WorkState;
use crate::asks::Question;
use crate::hand::{Hand, Take};
use crate::state::Tool;
use crate::trimming::Kind;

/// What the caret stands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typing {
    /// A number field.
    Value,
    /// One row of text, such as a name.
    Text,
    /// Several rows. Enter starts a new one.
    Rows,
    Search,
}

/// One row of the table of states, with the names that stand in its sentence.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Clip { name: String, long: String },
    Clips(usize),
    /// A transition, a gap, a marker, a scene, a track or a file: its name and what it is.
    Thing { name: String, what: String },
    Marker(String),
    Nothing,
    /// A tool of the timeline other than the selection is in the hand.
    InHand(Tool),
    Large,
    /// Groups of the timeline are open. `folded` of their tracks are not drawn because they are empty here.
    Group { names: Vec<&'static str>, folded: usize },
    Trim(Kind),
    Hand(Hand),
    /// Why something could not be done, while nothing is in the hand.
    Why(gpui::SharedString),
    /// A list of the left side. `enter` and `space` are what these keys do with the chosen thing.
    List { name: String, count: Option<usize>, enter: Option<String>, space: Option<String> },
    Field,
    /// The field has a chip with what is selected: a request to the AI.
    Asking { ai: String, about: bool },
    Note { ai: String },
    Menu(String),
    /// A sheet that asks something, and what its main answer says.
    Sheet { title: String, act: Option<String> },
    /// A popover with a name.
    Popover(String),
    Settings(String),
    Effects(String),
    Colour(String),
    Sound(usize),
    Movement(String),
    /// `any` is false while there are no words, and `chosen` is true when some of them are.
    Words { any: bool, chosen: bool },
    Correcting,
    Masks(String),
    /// `count` is 0 while no camera clip is there.
    Cameras { name: String, count: usize, plays: bool },
    Export,
    Library,
    /// A tool that has no row in the table.
    Tool(String),
    /// `planned` while the chosen scene has a card and is not in the film yet.
    WholeFilm { planned: bool },
    /// The settings of the program. `film` while a film is open under them.
    Program { film: bool },
    NewKey,
    HandOver(String),
    /// `plans` while its plan is not agreed to yet.
    Ai { name: String, gets: String, state: WorkState, plans: bool, away: bool, gone: bool, answers: Vec<String> },
    /// The sheet of an AI that asks.
    Asked(Question),
    Since(String),
    Empty,
    /// There is footage and nothing of it is in the film.
    NoClip,
    Start,
    Request,
}

/// How a hint names its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// The key of a command in the key set in use.
    Of(&'static str),
    /// The keys of two commands with one act.
    Two(&'static str, &'static str),
    /// The keys from the first command to the last: "1 to 4".
    To(&'static str, &'static str),
    /// The same key in every set.
    Fixed(&'static str),
    /// A key in every set that acts only while the place it belongs to has the keyboard.
    Place(&'static str),
    /// The same for a key that runs a command of that place: it acts only while the command does something.
    Runs(&'static str, &'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub key: Key,
    pub act: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub sentence: String,
    pub hints: Vec<Hint>,
}

const ANGLES: [&str; 9] = ["angle.1", "angle.2", "angle.3", "angle.4", "angle.5", "angle.6", "angle.7", "angle.8", "angle.9"];
const CHANGES: [&str; 9] =
    ["angle.change_1", "angle.change_2", "angle.change_3", "angle.change_4", "angle.change_5", "angle.change_6", "angle.change_7", "angle.change_8", "angle.change_9"];

fn of(command: &'static str, act: &str) -> Hint {
    Hint { key: Key::Of(command), act: act.into() }
}

fn fixed(key: &'static str, act: &str) -> Hint {
    Hint { key: Key::Fixed(key), act: act.into() }
}

fn place(key: &'static str, act: &str) -> Hint {
    Hint { key: Key::Place(key), act: act.into() }
}

fn runs(key: &'static str, command: &'static str, act: &str) -> Hint {
    Hint { key: Key::Runs(key, command), act: act.into() }
}

fn back() -> Hint {
    of("workspace.edit", "back to the timeline")
}

fn count(n: usize) -> String {
    const WORDS: [&str; 10] = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];
    WORDS.get(n).map_or_else(|| n.to_string(), |w| w.to_string())
}

/// "Voice", "Voice and Music", "Pictures, Voice and Music".
fn all_of(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// How many letters of a name stand in the sentence, so that a long one leaves room for the keys.
const NAME: usize = 38;

/// A long name cut after a whole word, or inside a word that is long itself, as the name of a file is.
fn brief(name: &str) -> String {
    if name.chars().count() <= NAME {
        return name.into();
    }
    // One letter more than there is room for tells whether the last word is whole.
    let start: String = name.chars().take(NAME).collect();
    let last = start.char_indices().next_back().map_or(0, |c| c.0);
    let whole = &start[..start.rfind(' ').filter(|&at| at > last / 2).unwrap_or(last)];
    format!("{}…", whole.trim_end_matches([' ', ',', '.', '-', '_']))
}

/// "Colour of Colosseum", or "Colour" while nothing is chosen.
fn about(tool: &str, name: &str) -> String {
    if name.is_empty() { format!("{tool}.") } else { format!("{tool} of {}.", brief(name)) }
}

/// The words of a button inside a hint: "Save the film" is "save the film", and "AI" stays.
fn small(text: &str) -> String {
    let mut c = text.chars();
    match (c.next(), text.chars().nth(1)) {
        (Some(a), Some(b)) if a.is_uppercase() && !b.is_uppercase() => a.to_lowercase().chain(c).collect(),
        _ => text.into(),
    }
}

/// A sentence ends with one sign, also when it is a question.
fn sentence(text: &str) -> String {
    if text.is_empty() || text.ends_with(['.', '?', '!', '…']) { text.into() } else { format!("{text}.") }
}

impl State {
    /// True for the states at rest, which also say how a closed side opens.
    pub fn at_rest(&self) -> bool {
        matches!(self, State::Clip { .. } | State::Clips(_) | State::Thing { .. } | State::Marker(_) | State::Nothing)
    }

    /// The sentence and the hints while the caret is in no field.
    fn rest(&self) -> Line {
        let (sentence, hints) = match self {
            State::Clip { name, long } => (
                format!("{}, {long}.", brief(name).trim_end_matches(['.', ','])),
                vec![of("edit.delete", "delete"), of("clip.cut", "cut at the playhead"), of("open.settings", "all settings")],
            ),
            State::Clips(n) => (
                format!("{n} clips selected."),
                vec![of("edit.delete", "delete"), of("clip.cut", "cut at the playhead"), of("open.settings", "all settings")],
            ),
            State::Thing { name, what } => (if what.is_empty() { sentence(&brief(name)) } else { format!("{}, {what}.", brief(name).trim_end_matches(['.', ','])) }, vec![of("edit.delete", "delete")]),
            State::Marker(name) => (sentence(&brief(name)), vec![of("mark.edit_marker", "edit"), of("edit.delete", "delete")]),
            State::Nothing => (
                "Nothing selected.".into(),
                vec![of("play.toggle", "play"), of("view.palette", "do or find anything"), of("view.whole_film", "the whole film")],
            ),
            State::InHand(tool) => (
                match tool {
                    Tool::Select => "Selection.",
                    Tool::Blade => "Blade. A click cuts the clip there.",
                    Tool::Ripple => "Ripple trim. The rest follows.",
                    Tool::Roll => "Roll. Only the cut moves.",
                    Tool::Slip => "Slip. The clip stays and shows another part.",
                    Tool::Slide => "Slide. The clip moves between its neighbours.",
                    Tool::Trim => "Smart trim. The place on the clip decides.",
                    Tool::Range => "Range. A drag marks a part of the film.",
                    Tool::Hand => "Hand. A drag moves the timeline.",
                    Tool::Zoom => "Zoom. A click comes closer.",
                }
                .into(),
                vec![of("tool.select", "back to the selection")],
            ),
            State::Large => ("Large picture.".into(), vec![of("view.maximise", "back")]),
            State::Group { names, folded } => (
                {
                    let open = format!("{} {} open.", all_of(names), if names.len() == 1 { "is" } else { "are" });
                    match folded {
                        0 => open,
                        1 => format!("{open} One empty track is folded away."),
                        n => format!("{open} {} empty tracks are folded away.", count(*n)),
                    }
                },
                vec![of("group.fold", "fold"), of("group.open", "open")],
            ),
            State::Trim(kind) => (
                match kind {
                    Kind::Trim { ripple: true, .. } => "Trim, the rest follows.",
                    Kind::Trim { ripple: false, .. } => "Trim, the rest stays.",
                    Kind::Roll => "Roll, only this cut moves.",
                    Kind::Slip => "Slip, the clip shows another part.",
                    Kind::Slide => "Slide, the clip moves between its neighbours.",
                }
                .into(),
                vec![fixed("Esc", "cancel")],
            ),
            State::Hand(Hand::Moving { clips }) => (if *clips == 1 { "Moving 1 clip.".into() } else { format!("Moving {clips} clips.") }, vec![fixed("Esc", "cancel")]),
            State::Hand(Hand::End { clip, start }) => (
                format!("The {} of {clip}.", if *start { "start" } else { "end" }),
                vec![Hint { key: Key::Two("clip.nudge_left", "clip.nudge_right"), act: "one frame".into() }, fixed("Esc", "leave")],
            ),
            State::Hand(Hand::Other(what)) => (sentence(what), vec![fixed("Esc", "cancel")]),
            State::Why(why) => (sentence(why), vec![]),
            State::List { name, count, enter, space } => (
                count.map_or_else(|| format!("{name}."), |n| format!("{name}, {n}.")),
                [enter.as_ref().map(|act| place("Enter", act)), space.as_ref().map(|act| place("Space", act)), Some(of("view.search_media", "search"))].into_iter().flatten().collect(),
            ),
            State::Field => ("Do or find anything.".into(), vec![]),
            State::Asking { .. } | State::Note { .. } => Default::default(),
            State::Menu(name) => (sentence(name), vec![fixed("Up Down", "choose"), fixed("Enter", "do it"), fixed("Esc", "close")]),
            State::Sheet { title, act } => (sentence(title), act.iter().map(|a| fixed("Enter", &small(a))).chain([fixed("Esc", "cancel")]).collect()),
            State::Popover(name) => (sentence(name), vec![fixed("Esc", "close")]),
            State::Settings(name) => (about("All settings", name), vec![of("edit.paste_attributes", "paste settings"), back()]),
            State::Effects(name) => (about("Effects", name), vec![of("edit.paste_attributes", "paste settings"), back()]),
            State::Colour(name) => (about("Colour", name), vec![of("colour.bypass", "before"), of("colour.compare", "split"), back()]),
            State::Sound(tracks) => (format!("Sound, {tracks} {}.", if *tracks == 1 { "track" } else { "tracks" }), vec![of("sound.record", "record a voice"), back()]),
            State::Movement(name) => (
                about("Movement", name),
                vec![
                    of("keys.toggle", "add a keyframe"),
                    Hint { key: Key::Two("keys.previous", "keys.next"), act: "keyframe before and next".into() },
                    back(),
                ],
            ),
            State::Words { any, chosen } => {
                let cuts = chosen.then(|| [of("edit.ripple_delete", "cut and close the gap"), of("edit.delete", "cut")]);
                ("Words.".into(), cuts.into_iter().flatten().chain(any.then(|| of("view.search_media", "search the words"))).chain([back()]).collect())
            }
            State::Correcting => ("Correcting the text.".into(), vec![]),
            State::Masks(name) => (about("Masks", name), vec![runs("Enter", "masks.track_on", "track on"), back()]),
            State::Cameras { count: 0, .. } => ("Cameras.".into(), vec![back()]),
            State::Cameras { name, count, plays } => {
                let last = (*count).clamp(1, 9) - 1;
                (
                    about("Cameras", name),
                    vec![
                        Hint { key: Key::To(ANGLES[0], ANGLES[last]), act: "cut to that camera".into() },
                        Hint { key: Key::To(CHANGES[0], CHANGES[last]), act: "change this part".into() },
                        of("play.toggle", if *plays { "stop" } else { "play" }),
                        back(),
                    ],
                )
            }
            State::Export => ("Export.".into(), vec![place("Enter", "export now"), runs("Shift Enter", "export.queue", "add to the queue"), back()]),
            State::Library => ("Library.".into(), vec![place("Enter", "add at the playhead"), place("Space", "try it"), back()]),
            State::Tool(name) => (sentence(name), vec![back()]),
            State::WholeFilm { planned: true } => (
                "A planned scene.".into(),
                vec![place("Left Right", "scene"), place("Enter", "write what it is for"), place("F2", "name"), of("view.whole_film", "back to the timeline")],
            ),
            State::WholeFilm { planned: false } => ("The whole film.".into(), vec![place("Left Right", "scene"), place("Enter", "open"), of("view.whole_film", "back to the timeline")]),
            State::Program { film } => ("Settings.".into(), vec![place("Up Down", "part"), if *film { back() } else { of("workspace.edit", "back to the start page") }]),
            State::NewKey => ("Press the new key.".into(), vec![fixed("Esc", "keep the old one")]),
            State::HandOver(what) => (format!("Handing over {what}."), vec![fixed("Left Right", "choose"), fixed("Enter", "hand over"), fixed("Esc", "cancel")]),
            State::Asked(q) => {
                let choose = q.choices.then(|| fixed("Left Right", "choose"));
                (q.sentence.to_string(), choose.into_iter().chain([fixed("Enter", q.yes), fixed("Esc", q.no)]).collect())
            }
            State::Ai { name, gets, state, plans, away, gone, answers } => {
                let (note, take) = (of("ai.note", "note"), of("ai.hand", "take back"));
                match state {
                    WorkState::Editing | WorkState::Asking if *away => (format!("{name} is not connected."), vec![take]),
                    WorkState::Editing if *gone => (format!("{name} holds {gets}."), vec![take]),
                    // Until its plan is agreed to it changes nothing.
                    WorkState::Editing if *plans => (format!("{name} plans {gets}."), vec![of("ai.pause", "pause"), note, take]),
                    WorkState::Editing => (format!("{name} edits {gets}. Edit there and it is yours again."), vec![of("ai.pause", "pause"), note, take]),
                    WorkState::Paused => (format!("{name} is paused."), vec![of("ai.pause", "resume"), note, take]),
                    WorkState::Asking => {
                        // Only words that are short enough to stand for the key.
                        let act = |i: usize, other: &str| answers.get(i).filter(|a| a.chars().count() <= 24).map_or_else(|| other.to_owned(), |a| small(a));
                        let mut hints = match answers.len() {
                            0 => vec![of("ai.yes", "answer it")],
                            1 => vec![of("ai.yes", &act(0, "the first answer"))],
                            _ => vec![of("ai.yes", &act(0, "the first answer")), of("ai.no", &act(1, "the second answer"))],
                        };
                        hints.extend([note, take]);
                        (format!("{name} asks. The question is at the right."), hints)
                    }
                    WorkState::Done => (format!("{name} is done."), vec![]),
                }
            }
            State::Since(from) => (
                format!("Since {from}."),
                vec![place("Up Down", "next change"), place("Enter", "keep"), of("since.undo", "undo"), place("Esc", "close"), of("since.play", "play what changed")],
            ),
            State::Empty => ("An empty film.".into(), vec![of("file.import", "add footage"), of("view.palette", "do or find anything")]),
            State::NoClip => ("No clip yet.".into(), vec![fixed("Enter", "put the footage in the film"), of("file.import", "add footage")]),
            State::Start => ("No film is open.".into(), vec![of("file.new", "new empty film"), of("file.open", "open a film")]),
            State::Request => ("Saying what the film should be.".into(), vec![]),
        };
        Line { sentence, hints }
    }

    /// The same while the caret is in a field. Most fields only say what the keys of a field do.
    fn typing(&self, typing: Typing) -> Line {
        let keep = || vec![fixed("Enter", "keep"), fixed("Esc", "restore")];
        let found = || vec![fixed("Down", "to the results"), fixed("Esc", "empty")];
        let (sentence, hints) = match (self, typing) {
            (State::Field, _) => ("Do or find anything.".into(), vec![fixed("Enter", "do it"), fixed("Up Down", "choose"), fixed("Esc", "leave")]),
            (State::Asking { ai, about }, _) => (format!("Asking {ai}{}.", if *about { " about what is selected" } else { "" }), vec![fixed("Enter", "send"), fixed("Esc", "leave")]),
            (State::Note { ai }, _) => (if ai.is_empty() { "Writing a note at this frame.".into() } else { format!("Writing a note to {ai} at this frame.") }, vec![fixed("Enter", "pin it"), fixed("Esc", "leave")]),
            (State::HandOver(_), _) => {
                (self.rest().sentence, vec![fixed("Enter", "hand over"), fixed("Shift Enter", "new line"), fixed("Tab", "to the settings"), fixed("Esc", "cancel")])
            }
            (State::Request, _) => (self.rest().sentence, vec![fixed("Enter", "start"), fixed("Shift Enter", "new line"), fixed("Esc", "leave")]),
            // The list of a choice has a field to search in it, seen or not.
            (State::NewKey | State::Menu(_), _) => return self.rest(),
            // What is typed in a sheet counts with its main answer and not before.
            (State::Sheet { act, .. }, _) => {
                let act = act.as_deref().map_or_else(|| "keep".into(), small);
                let enter = if typing == Typing::Rows { "Ctrl Enter" } else { "Enter" };
                (self.rest().sentence, vec![fixed(enter, &act), fixed("Tab", "next"), fixed("Esc", "cancel")])
            }
            (State::Correcting, _) => (self.rest().sentence, vec![of("edit.undo", "undo"), back()]),
            (State::List { name, .. }, Typing::Search) => (format!("Searching {}.", name.to_lowercase()), found()),
            (State::Library, Typing::Search) => ("Searching the library.".into(), found()),
            (State::Words { .. }, Typing::Search) => {
                ("Searching the words.".into(), vec![fixed("Enter", "next"), fixed("Shift Enter", "the one before"), fixed("Esc", "empty")])
            }
            (_, Typing::Search) => ("Searching.".into(), vec![fixed("Esc", "empty")]),
            (_, Typing::Value) => ("Typing a value.".into(), [keep(), vec![fixed("Tab", "next value")]].concat()),
            (State::Export, Typing::Text) => ("Naming the file.".into(), keep()),
            (_, Typing::Text) => ("Typing.".into(), keep()),
            (_, Typing::Rows) => ("Typing.".into(), vec![fixed("Tab", "keep"), fixed("Esc", "restore")]),
        };
        Line { sentence, hints }
    }

    /// What the line says. `closed` holds the commands that open the sides that are closed, and `takes` the keys that
    /// change what is in the hand.
    pub fn line(&self, typing: Option<Typing>, closed: Closed, takes: &[Take]) -> Line {
        if let Some(typing) = typing {
            return self.typing(typing);
        }
        let mut line = self.rest();
        if self.at_rest() || *self == State::Large {
            line.hints.extend(closed.left.map(|c| of(c, "left side")));
            line.hints.extend(closed.right.map(|c| of(c, "right side")));
        }
        if matches!(self, State::Trim(_) | State::Hand(_)) {
            line.hints.extend(takes.iter().map(|t| match *t {
                Take::Command(id, act) => of(id, act),
                Take::Key(key, act) => fixed(key, act),
            }));
        }
        line
    }
}

/// The commands that open the sides that are closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Closed {
    pub left: Option<&'static str>,
    pub right: Option<&'static str>,
}

/// What a hint asks the window: the key of a command as it is written, whether that key types something, and whether
/// the command does something now.
pub struct Keys<'a> {
    pub label: &'a dyn Fn(&str) -> Option<String>,
    pub types: &'a dyn Fn(&str) -> bool,
    pub works: &'a dyn Fn(&str) -> bool,
    /// The place with the keys of this state has the keyboard.
    pub place: bool,
}

/// "1 to 4", and "Alt 1 to 4" for keys that are held down with the same key.
fn first_and_last(first: &str, last: &str) -> String {
    let start = first.rfind(' ').map_or(0, |i| i + 1);
    match last.strip_prefix(&first[..start]) {
        _ if first == last => first.into(),
        Some(end) if !end.contains(' ') => format!("{first} to {end}"),
        _ => format!("{first} to {last}"),
    }
}

impl Line {
    /// The hints as they are drawn: the keys of the set in use, and only those that act now.
    pub fn shown(&self, typing: bool, keys: &Keys) -> Vec<(String, String)> {
        let one = |id: &str| (keys.label)(id).filter(|_| (keys.works)(id) && !(typing && (keys.types)(id)));
        self.hints
            .iter()
            .filter_map(|h| {
                let key = match &h.key {
                    Key::Of(id) => one(id)?,
                    Key::Two(a, b) => format!("{} {}", one(a)?, one(b)?),
                    Key::To(a, b) => first_and_last(&one(a)?, &one(b)?),
                    Key::Fixed(k) => k.to_string(),
                    Key::Place(k) => keys.place.then(|| k.to_string())?,
                    Key::Runs(k, id) => (keys.place && (keys.works)(id)).then(|| k.to_string())?,
                };
                Some((key, h.act.clone()))
            })
            .collect()
    }
}

/// The hint that ends or cancels what the hand does. It is the last one to be cut.
pub fn ending(hints: &[(String, String)]) -> Option<usize> {
    let at = |key: &str| hints.iter().position(|h| h.0 == key);
    at("Esc").or_else(|| at("Enter"))
}

/// Which hints fit into `room`, given how wide each is with the space before it. Whole hints go, from the end, and the
/// one that ends what the hand does goes last.
pub fn fit(widths: &[f32], ending: Option<usize>, room: f32) -> Vec<usize> {
    let mut kept: Vec<usize> = (0..widths.len()).collect();
    while kept.iter().map(|&i| widths[i]).sum::<f32>() > room {
        let Some(last) = kept.iter().rposition(|&i| Some(i) != ending || kept.len() == 1) else { break };
        kept.remove(last);
    }
    kept
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use vv_core::edit::Edge;

    use super::*;
    use crate::hand;
    use crate::keymap;

    const DESIGN: &str = include_str!("../../../docs/design.md");

    /// A row of table 10.3: the state, its sentence, its hints, and what shows while the caret is in a field.
    struct Told {
        state: &'static str,
        sentence: String,
        hints: String,
        field: String,
    }

    fn table() -> Vec<Told> {
        let from = DESIGN.find("### 10.3 ").expect("section 10.3");
        DESIGN[from..]
            .lines()
            .skip_while(|l| !l.starts_with("| State |"))
            .skip(2)
            .take_while(|l| l.starts_with('|'))
            .map(|l| {
                let c: Vec<&str> = l.trim_matches('|').split('|').map(str::trim).collect();
                // A key in the text stands between backticks, and the key of the backtick between two.
                let plain = |s: &str| s.replace("`` ` ``", "\u{1}").replace(['`', '"'], "").replace('\u{1}', "`");
                Told { state: c[0], sentence: plain(c[1]), hints: plain(c[2]).trim_end_matches('.').into(), field: c[3].replace('`', "") }
            })
            .collect()
    }

    struct Set(BTreeMap<String, Vec<String>>);

    impl Set {
        fn of(name: &str) -> Self {
            Self(keymap::preset(name))
        }

        fn show(&self, line: &Line, typing: bool) -> Vec<(String, String)> {
            let first = |id: &str| self.0.get(id).and_then(|k| k.first());
            line.shown(
                typing,
                &Keys {
                    label: &|id| first(id).map(|k| keymap::words(k)),
                    types: &|id| first(id).is_some_and(|k| keymap::key_types(k)),
                    works: &|_| true,
                    place: true,
                },
            )
        }

        fn says(&self, line: &Line, typing: bool) -> String {
            self.show(line, typing).iter().map(|(k, a)| format!("{k} {a}")).collect::<Vec<_>>().join(", ")
        }
    }

    const LEFT: Closed = Closed { left: Some("list.footage"), right: None };
    const RIGHT: Closed = Closed { left: None, right: Some("side.right") };
    const BOTH: Closed = Closed { left: LEFT.left, right: RIGHT.right };

    /// The state for each row of the table, with the names that its sentence has as an example.
    fn states() -> Vec<(&'static str, State)> {
        let ai = |state| State::Ai { name: "Claude".into(), gets: "scene 33".into(), state, plans: false, away: false, gone: false, answers: vec!["Start".into(), "Not yet".into()] };
        vec![
            ("Rest, a clip selected", State::Clip { name: "Osprey, turn".into(), long: "0:07".into() }),
            ("Rest, nothing selected", State::Nothing),
            ("Rest, a side closed", State::Nothing),
            ("Large picture", State::Large),
            ("A group is open", State::Group { names: vec!["Pictures"], folded: 2 }),
            ("Trim by a drag", State::Trim(Kind::Trim { edge: Edge::End, ripple: true })),
            ("An end selected", State::Hand(Hand::End { clip: "Osprey, turn".into(), start: false })),
            ("Moving clips", State::Hand(Hand::Moving { clips: 2 })),
            ("A list of the left side has the focus", State::List { name: "Footage".into(), count: Some(64), enter: Some("add at the playhead".into()), space: Some("try it".into()) }),
            ("The field", State::Field),
            ("A menu is open", State::Menu("the name of the menu".into())),
            ("All settings, Effects", State::Settings("Courtyard".into())),
            ("Colour", State::Colour("Colosseum".into())),
            ("Sound", State::Sound(6)),
            ("Movement", State::Movement("Wing".into())),
            ("Words, Cut the film", State::Words { any: true, chosen: true }),
            ("Words, Correct the text", State::Correcting),
            ("Masks and tracking", State::Masks("Osprey".into())),
            ("Cameras", State::Cameras { name: "The dune".into(), count: 4, plays: true }),
            ("Export", State::Export),
            ("Library", State::Library),
            ("The whole film", State::WholeFilm { planned: false }),
            ("The whole film, a planned scene", State::WholeFilm { planned: true }),
            ("Settings", State::Program { film: true }),
            ("Hand-over sheet", State::HandOver("scene 21".into())),
            ("An agent asks for a part", State::Asked(Question { sentence: "Codex asks for scene 12.".into(), yes: "give it", no: "not now", choices: true })),
            ("An AI edits", ai(WorkState::Editing)),
            ("The AI asks", ai(WorkState::Asking)),
            ("The AI is paused", ai(WorkState::Paused)),
            ("Writing a note", State::Note { ai: "Claude".into() }),
            ("Since", State::Since("14:06".into())),
            ("An empty film", State::Empty),
            ("The start page", State::Start),
        ]
    }

    fn state(name: &str) -> State {
        states().into_iter().find(|s| s.0 == name).map(|s| s.1).unwrap_or_else(|| panic!("the design has a state that the bottom line does not know: {name}"))
    }

    #[test]
    fn every_state_of_the_design_says_what_the_design_says() {
        let table = table();
        assert_eq!(table.len(), states().len(), "a state for every row of 10.3");
        let set = Set::of("vouy");
        for row in &table {
            let state = state(row.state);
            let line = state.line(None, Closed::default(), &[]);
            match row.state {
                "Rest, a side closed" => {
                    let rest = set.says(&line, false);
                    assert_eq!(set.says(&state.line(None, LEFT, &[]), false), format!("{rest}, Ctrl 1 left side"));
                    assert_eq!(set.says(&state.line(None, RIGHT, &[]), false), format!("{rest}, Ctrl 0 right side"));
                    assert_eq!(row.hints, "the hints above, then Ctrl 1 left side or Ctrl 0 right side");
                    continue;
                }
                "Writing a note" => {
                    assert_eq!(line, Line::default(), "a note is always written with the caret in the field");
                    continue;
                }
                "A menu is open" => assert_eq!(line.sentence, format!("{}.", row.sentence)),
                _ => assert_eq!(line.sentence, row.sentence, "{}", row.state),
            }
            let said = set.says(&if row.state == "Large picture" { state.line(None, BOTH, &[]) } else { line }, false);
            // The table names the keys of a drag by the place that lists them, and the second list of a sheet by the
            // place where the focus is.
            let want = row.hints.replace(", then the keys the drag takes (5.7)", "").replace("focus on a choice: ", "");
            let want = if want == "-" { String::new() } else { want };
            assert_eq!(said, want, "{}", row.state);
        }
    }

    /// The states with a field, and what they say while the caret is in it.
    fn fields() -> Vec<(&'static str, State, Typing)> {
        let s = |name| state(name);
        vec![
            ("Rest, a clip selected", s("Rest, a clip selected"), Typing::Value),
            ("A list of the left side has the focus", s("A list of the left side has the focus"), Typing::Search),
            ("The field", State::Field, Typing::Search),
            ("Words, Cut the film", s("Words, Cut the film"), Typing::Search),
            ("Words, Correct the text", State::Correcting, Typing::Rows),
            ("Export", State::Export, Typing::Text),
            ("Library", State::Library, Typing::Search),
            ("Settings", State::NewKey, Typing::Text),
            ("Hand-over sheet", s("Hand-over sheet"), Typing::Rows),
            ("Writing a note", s("Writing a note"), Typing::Search),
            ("The start page", State::Request, Typing::Rows),
        ]
    }

    #[test]
    fn a_field_has_a_second_list() {
        let set = Set::of("vouy");
        for (name, state, typing) in fields() {
            let row = table().into_iter().find(|r| r.state == name).unwrap();
            let line = state.line(Some(typing), BOTH, &[]);
            // In the table: what the field is, then the sentence in quotes, then the hints.
            let (sentence, hints) = match row.field.split_once('"').and_then(|(_, r)| r.split_once('"')) {
                Some((sentence, hints)) => (Some(sentence.to_string()), hints.trim()),
                None => (None, row.field.rsplit_once(": ").map_or(row.field.as_str(), |f| f.1)),
            };
            if let Some(s) = sentence {
                assert_eq!(line.sentence, s, "{name}");
            }
            assert_eq!(set.says(&line, true), hints.trim_start_matches(". "), "{name}");
        }
        // Every other row of the table has no field, or only the values that all tools share.
        let with: Vec<&str> = fields().iter().map(|f| f.0).collect();
        for row in table().iter().filter(|r| !with.contains(&r.state)) {
            assert!(matches!(row.field.as_str(), "-" | "as a value above"), "{}: {}", row.state, row.field);
        }
    }

    #[test]
    fn words_offer_a_cut_only_for_chosen_words() {
        let says = |any, chosen| Set::of("vouy").says(&State::Words { any, chosen }.line(None, Closed::default(), &[]), false);
        assert_eq!(says(true, false), "Ctrl F search the words, F5 back to the timeline");
        assert_eq!(says(false, false), "F5 back to the timeline");
    }

    #[test]
    fn no_hint_in_a_field_is_a_key_that_types() {
        // The keys that a text field uses itself, or that lead out of it. Everything else has to be held with Ctrl or
        // Alt, or be an F key.
        let of_a_field = ["Enter", "Shift Enter", "Esc", "Tab", "Up Down", "Down"];
        let kinds = [Typing::Value, Typing::Text, Typing::Rows, Typing::Search];
        let more = [State::Clips(3), State::Marker("Music".into()), State::InHand(Tool::Blade), State::Request, State::NewKey, State::Tool("Assistant".into())];
        for set in ["vouy", "finalcut", "premiere", "resolve"] {
            let keys = Set::of(set);
            for state in states().into_iter().map(|s| s.1).chain(more.clone()) {
                for typing in kinds {
                    for (key, act) in keys.show(&state.line(Some(typing), BOTH, &[hand::command("tool.roll", "only this cut")]), true) {
                        let held = key.contains("Ctrl") || key.contains("Alt") || key.contains("Cmd") || key.contains("Option") || key.trim_start_matches("Shift ").starts_with('F');
                        assert!(held || of_a_field.contains(&key.as_str()), "{set}, {state:?}, {typing:?}: {key} {act}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_command_that_types_or_does_nothing_is_no_hint() {
        let set = Set::of("vouy");
        let line = Line { sentence: String::new(), hints: vec![of("edit.delete", "delete"), of("tool.blade", "blade"), of("edit.undo", "undo")] };
        assert_eq!(set.says(&line, false), "Del delete, C blade, Ctrl Z undo");
        assert_eq!(set.says(&line, true), "Ctrl Z undo");
        let nothing = Keys { label: &|_| Some("X".into()), types: &|_| false, works: &|id| id == "edit.undo", place: false };
        assert_eq!(line.shown(false, &nothing), [("X".to_string(), "undo".to_string())]);
        let off = Keys { label: &|_| Some("X".into()), types: &|_| false, works: &|id| id != "masks.track_on", place: true };
        let masks = State::Masks("Osprey".into()).line(None, Closed::default(), &[]);
        assert_eq!(masks.shown(false, &off), [("X".to_string(), "back to the timeline".to_string())], "Enter is no hint while nothing can be tracked");
        let none = State::Cameras { name: String::new(), count: 0, plays: false }.line(None, Closed::default(), &[]);
        assert_eq!(none.hints.len(), 1, "no camera to cut to without a camera clip");
        // The keys of a place that does not have the keyboard are left out, the others stay.
        assert_eq!(State::Export.line(None, Closed::default(), &[]).shown(false, &Keys { works: &|_| true, ..nothing }).len(), 1);
    }

    #[test]
    fn a_drag_names_the_keys_that_change_it() {
        const KEYS: &[Take] = &[hand::command("tool.roll", "only this cut"), hand::key("Alt", "without snapping")];
        let set = Set::of("vouy");
        let trim = State::Trim(Kind::Trim { edge: Edge::End, ripple: true });
        assert_eq!(set.says(&trim.line(None, BOTH, KEYS), false), "Esc cancel, N only this cut, Alt without snapping", "a drag has no hint for the sides");
        assert_eq!(set.says(&State::Nothing.line(None, Closed::default(), KEYS), false), "Space play, Ctrl K do or find anything, Shift S the whole film");
    }

    #[test]
    fn hints_go_whole_from_the_end_and_the_one_that_cancels_goes_last() {
        let set = Set::of("vouy");
        const KEYS: &[Take] = &[hand::command("tool.roll", "only this cut"), hand::command("tool.slip", "slip")];
        let hints = set.show(&State::Trim(Kind::Roll).line(None, Closed::default(), KEYS), false);
        let widths = [60., 100., 50.];
        let kept = |room: f32| fit(&widths, ending(&hints), room).into_iter().map(|i| hints[i].0.clone()).collect::<Vec<_>>();
        assert_eq!(kept(210.), ["Esc", "N", "Y"]);
        assert_eq!(kept(209.), ["Esc", "N"]);
        assert_eq!(kept(159.), ["Esc"]);
        assert_eq!(kept(59.), [""; 0], "never a part of a hint");
        // Where the hint that ends it stands last, the others go before it.
        let menu = set.show(&State::Menu("Tools".into()).line(None, Closed::default(), &[]), false);
        assert_eq!(fit(&[10., 10., 10.], ending(&menu), 20.), [0, 2]);
        assert_eq!(fit(&[10., 10., 10.], ending(&menu), 10.), [2]);
        // At rest nothing ends, so they go from the end.
        let rest = set.show(&State::Nothing.line(None, Closed::default(), &[]), false);
        assert_eq!(fit(&[10., 10., 10.], ending(&rest), 25.), [0, 1]);
        assert_eq!(fit(&[], None, -5.), [0; 0]);
    }

    #[test]
    fn a_hint_says_what_the_key_does_here() {
        let set = Set::of("vouy");
        let says = |s: State, typing| set.says(&s.line(typing, Closed::default(), &[]), typing.is_some());
        let sheet = State::Sheet { title: "Save the film?".into(), act: Some("Save".into()) };
        assert_eq!(says(sheet.clone(), None), "Enter save, Esc cancel");
        assert_eq!(says(sheet, Some(Typing::Text)), "Enter save, Tab next, Esc cancel", "nothing of a sheet is kept before its main answer");
        let list = |enter: Option<&str>, space: Option<&str>| State::List { name: "Notes".into(), count: None, enter: enter.map(Into::into), space: space.map(Into::into) };
        assert_eq!(says(list(Some("go there"), Some("play")), None), "Enter go there, Space play, Ctrl F search");
        assert_eq!(says(list(None, None), None), "Ctrl F search", "with nothing chosen Enter adds nothing");
        assert!(says(State::Program { film: false }, None).ends_with("back to the start page"));
    }

    #[test]
    fn a_sentence_counts_and_ends_once() {
        let says = |s: State| s.line(None, Closed::default(), &[]).sentence;
        assert_eq!(says(State::Sheet { title: "Save your changes?".into(), act: None }), "Save your changes?");
        assert_eq!(says(State::Sheet { title: String::new(), act: None }), "", "a sheet without a name leaves no lone full stop");
        assert_eq!(says(State::Sound(1)), "Sound, 1 track.");
        assert_eq!(says(State::Colour(String::new())), "Colour.");
        assert_eq!(says(State::Hand(Hand::Moving { clips: 1 })), "Moving 1 clip.");
        assert_eq!(says(State::Group { names: vec!["Pictures", "Voice", "Music"], folded: 1 }), "Pictures, Voice and Music are open. One empty track is folded away.");
        assert_eq!(says(State::Group { names: vec!["Voice"], folded: 0 }), "Voice is open.");
    }

    #[test]
    fn a_caption_that_ends_with_a_full_stop_has_one_stop_before_its_length() {
        let said = State::Clip { name: "You have never seen the sun as it is.".into(), long: "0:02".into() }.rest().sentence;
        assert_eq!(said, "You have never seen the sun as it is, 0:02.");
    }

    #[test]
    fn a_long_name_leaves_room_for_the_keys() {
        let clip = |name: &str| State::Clip { name: name.into(), long: "0:06".into() }.rest().sentence;
        assert_eq!(clip("It left the surface of a star, and crossed a hundred"), "It left the surface of a star, and…, 0:06.");
        assert_eq!(clip("GX010432_harbour_morning_stabilised_final.mov"), "GX010432_harbour_morning_stabilised_f…, 0:06.");
        assert_eq!(clip("The bird that ate the fish."), "The bird that ate the fish, 0:06.");
        assert_eq!(State::Marker("Here the music must become very quiet again".into()).rest().sentence, "Here the music must become very quiet…");
    }
}
