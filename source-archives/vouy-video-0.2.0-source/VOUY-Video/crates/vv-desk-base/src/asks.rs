//! What one part of the window asks of another without depending on it.
//!
//! Every group below belongs to one part. That part gives all its answers once, in its `register`:
//!
//! ```ignore
//! asks::timeline::answer(asks::timeline::Answers { reveal_playhead, zoom, .. });
//! ```
//!
//! Everybody else calls the group's functions, such as `asks::timeline::zoom(cx, 1.6)`. In a program built without
//! that part nothing happens, and a question gets the answer written after `=`, or the empty value of its type.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyElement, AnyView, App, Bounds, IntoElement, Pixels, SharedString, Window};
use vv_core::model::{Clip, TrackRole};
use vv_core::registry::ParamDef;
use vv_core::Id;

use crate::stage::Stage;

/// What an AI asks on an open sheet, for the bottom line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// "Codex asks for scene 12."
    pub sentence: SharedString,
    /// What Enter does, and what Esc does.
    pub yes: &'static str,
    pub no: &'static str,
    /// Left and Right change something on it.
    pub choices: bool,
}

macro_rules! asks {
    ($( $(#[$about:meta])* $part:ident { $( $(#[$doc:meta])* fn $name:ident($($arg:ident: $kind:ty),*) $(-> $back:ty)? $(= $empty:expr)?; )* } )*) => {
        $(
            $(#[$about])*
            pub mod $part {
                #[allow(unused_imports)]
                use super::*;

                /// The answers of this part.
                #[derive(Clone, Copy)]
                pub struct Answers {
                    $( pub $name: fn($($kind),*) $(-> $back)?, )*
                }

                static ANSWERS: std::sync::OnceLock<Answers> = std::sync::OnceLock::new();

                /// Gives the answers. The first call counts.
                pub fn answer(answers: Answers) {
                    ANSWERS.set(answers).ok();
                }

                pub fn answered() -> bool {
                    ANSWERS.get().is_some()
                }

                $(
                    $(#[$doc])*
                    pub fn $name($($arg: $kind),*) $(-> $back)? {
                        match ANSWERS.get() {
                            Some(a) => (a.$name)($($arg),*),
                            None => asks!(@empty $($empty)?),
                        }
                    }
                )*
            }
        )*

        /// The parts nobody has answered for. Empty in the whole program.
        pub fn unanswered() -> Vec<&'static str> {
            let mut parts = Vec::new();
            $( if !$part::answered() { parts.push(stringify!($part)); } )*
            parts
        }
    };
    (@empty) => { Default::default() };
    (@empty $empty:expr) => { $empty };
}

asks! {
    /// The timeline.
    timeline {
        /// Scrolls to the playhead when it is out of sight.
        fn reveal_playhead(cx: &mut App);
        fn zoom(cx: &mut App, factor: f64);
        /// Shows the whole film.
        fn fit(cx: &mut App);
        /// The same, once the next picture of the window is drawn.
        fn fit_soon(cx: &mut App);
        fn fit_selection(cx: &mut App);
        /// Shows this stretch from edge to edge, in frames with their fractions. The strip scrolls and zooms with it.
        fn show(cx: &mut App, from: f64, to: f64);
        fn scale_tracks(cx: &mut App, factor: f32);
        /// The height the rows have to share.
        fn room(cx: &App) -> Option<f32>;
        /// How long the last drawing took, in milliseconds.
        fn draw_time(cx: &App) -> Option<f32>;
        /// Puts the cursor into the text of a title or a caption.
        fn edit_words(clip: Id, window: &mut Window, cx: &mut App);
        /// Opens the name of the selected track or clip for typing, where it stands. False when none is there.
        fn rename(window: &mut Window, cx: &mut App) -> bool;
        /// The group of tracks under the pointer.
        fn pointed(cx: &App) -> Option<TrackRole>;
        /// Holds a trim in the hand as a drag does, so far that the end of this clip has gone by `frames`. The rest
        /// follows it. For the pictures of the design. False when the clip is not there.
        fn hold_trim(cx: &mut App, clip: Id, frames: i64) -> bool;
    }

    /// The picture with its time row.
    monitor {
        fn type_timecode(cx: &mut App);
        /// `None` fits the picture into its room.
        fn zoom_to(cx: &mut App, zoom: Option<f32>);
    }

    /// The list of footage.
    browser {
        fn remove_selected(window: &mut Window, cx: &mut App);
        fn select_all(cx: &mut App);
        fn rename_selected(window: &mut Window, cx: &mut App);
        fn focus_search(window: &mut Window, cx: &mut App);
        /// What is tried from a list or the library, drawn over the picture: "Trying:" and its name.
        fn over_picture(cx: &mut App) -> Option<AnyView>;
    }

    /// Trying a thing before it is in the film.
    trying {
        /// Plays a stretch of a file in the picture, between two seconds of it. False when that is not possible.
        fn part(media: Id, from: f64, to: f64, window: &mut Window, cx: &mut App) -> bool;
    }

    /// The field "Do or find anything" in the bottom line.
    palette {
        /// Puts the caret into it.
        fn open(window: &mut Window, cx: &mut App);
        /// The same with what is selected as a chip, for a request about it.
        fn ask(window: &mut Window, cx: &mut App);
        /// The same with a chip for a note at the playhead.
        fn note(window: &mut Window, cx: &mut App);
        /// The same with a chip that names one thing, such as a change of an AI. The first text is the chip, the second
        /// stands in the empty field, and the words go to `send`.
        fn about(words: (SharedString, SharedString), send: Rc<dyn Fn(String, &mut Window, &mut App)>, window: &mut Window, cx: &mut App);
    }

    /// Cameras.
    cameras {
        /// The frame at which a cut to another camera lands, when that is not the playhead.
        fn lands(cx: &App) -> Option<i64>;
    }

    /// Export.
    export {
        /// The frame at the playhead in the size and shape of the format, drawn over the picture.
        fn over_picture(cx: &mut App) -> Option<AnyView>;
    }

    /// The settings. They take the place of everything between the top bar and the bottom line.
    settings {
        /// Opens them, at a page if one is named.
        fn open(page: Option<&str>, window: &mut Window, cx: &mut App);
        /// Their view while they are open.
        fn view(cx: &App) -> Option<AnyView>;
        fn close(window: &mut Window, cx: &mut App);
        fn flip_appearance(window: &mut Window, cx: &mut App);
    }

    /// The settings of what is selected.
    inspector {
        /// Selects a title or a caption and puts the cursor into its text.
        fn type_text(clip: Id, cx: &mut App);
        /// The same for a clip that was just made: what is typed next replaces its text.
        fn type_over(clip: Id, cx: &mut App);
        /// True while the scale changes width and height together.
        fn keeps_shape(cx: &App) -> bool = true;
        fn show_effects(sound: bool, cx: &mut App);
        /// Asks which settings of the copied clip go to the selected ones, and puts them there.
        fn paste_settings(window: &mut Window, cx: &mut App);
        /// The effects of what is selected as columns, for the inside of the tool Effects.
        fn effect_columns(window: &mut Window, cx: &mut App) -> Option<gpui::AnyView> = None;
        /// The settings of the effect that is chosen in those columns, for the right side.
        fn effect_side(window: &mut Window, cx: &mut App) -> Option<AnyView> = None;
        /// The rows of some settings of clips, as All settings has them: value, keyframe, menu. `of` names them, each with
        /// the clip, the path and the name to show, and is asked again with every change.
        fn rows(of: fn(&App) -> Vec<(Id, String, Option<&'static str>)>, window: &mut Window, cx: &mut App) -> Option<AnyView> = None;
    }

    /// The assistant.
    assistant {
        /// Begins to listen to agents. Needs the window.
        fn start(window: &mut Window, cx: &mut App);
        /// Who is at work or asks something, for the top bar.
        fn badge(cx: &App) -> Option<AnyView>;
        /// True while a connection answers requests.
        fn connected(cx: &mut App) -> bool;
        /// Sends a request to the built-in AI and shows its answer. `selection` says whether what is selected goes along
        /// with it. False when it could not be sent; then the text stands in the field of the assistant.
        fn send(text: String, selection: bool, window: &mut Window, cx: &mut App) -> bool;
    }

    /// Who edits the film: the hand-over, the steps of an AI and the talk with it.
    control {
        /// Opens the hand-over sheet, or takes the part back. With more than one AI at work: the menu with each of them.
        fn hand(window: &mut Window, cx: &mut App);
        /// Stops the AI at work after the change it is writing, or lets it go on.
        fn pause(window: &mut Window, cx: &mut App);
        /// The row over the head of the right side: the AI at work, or while its steps show what is selected.
        fn above_side(window: &mut Window, cx: &mut App) -> Option<AnyElement>;
        /// The title of the right side and what stands under it, while that is the steps of an AI and not the settings of
        /// what is selected.
        fn side(window: &mut Window, cx: &mut App) -> Option<(SharedString, AnyView)>;
        /// The whole talk, drawn over the picture while it is open.
        fn over_picture(cx: &mut App) -> Option<AnyView>;
        /// What the built-in AI gets for a request in the field: "scene 33". With `about` also what is selected.
        fn goes_to(about: bool, cx: &App) -> Option<SharedString>;
        /// Closes the talk over the picture. False when it was not open.
        fn close_talk(cx: &mut App) -> bool = false;
        /// Opens the choice of what it gets, over the chip.
        fn choose_part(chip: Bounds<Pixels>, window: &mut Window, cx: &mut App);
        /// Whether the next request gets less than the whole film, although it could have all of it.
        fn less_than_film(cx: &App) -> bool = false;
        /// The next request gets the whole film.
        fn ask_film(cx: &mut App);
        /// The question on an open sheet that an AI asks.
        fn question(cx: &App) -> Option<Question>;
        /// Opens the hand-over sheet for a whole film in stages with these words in it. `done` runs once the work begins.
        /// False when the AI that is connected cannot work in stages.
        fn hand_film(words: String, done: std::rc::Rc<dyn Fn(&mut App)>, window: &mut Window, cx: &mut App) -> bool = false;
        /// Rows for films that agents made while no window was open, and the copies of unsaved work that they name.
        fn offers(cx: &mut App) -> (Vec<AnyElement>, Vec<PathBuf>);
    }

    /// Since: what an AI changed while the person was not looking.
    since {
        /// Opens it, or closes it.
        fn turn(window: &mut Window, cx: &mut App);
        fn is_open(cx: &App) -> bool;
        /// The time of the hand-over that it shows: "14:06".
        fn from(cx: &App) -> Option<SharedString>;
        /// Plays what changed, or stops it.
        fn play(window: &mut Window, cx: &mut App);
        fn keep(window: &mut Window, cx: &mut App);
        fn undo(window: &mut Window, cx: &mut App);
        fn ask(window: &mut Window, cx: &mut App);
        /// Why nothing can be played now. None when it can.
        fn no_play(cx: &App) -> Option<SharedString> = Some("This version cannot show what changed".into());
        /// Why no change can be answered now. None when one is chosen.
        fn no_change(cx: &App) -> Option<SharedString> = Some("This version cannot show what changed".into());
    }

    /// The tool Effects.
    effects {
        /// The film without the effects of the clip, or one step of its graph, over the picture.
        fn over_picture(cx: &mut App) -> Option<AnyView>;
        /// What that picture is, for its corner: "Before".
        fn words(cx: &App) -> Option<SharedString>;
        /// What stands in the time row in the place of the switches, while a graph is open: "Picture shows".
        fn beside_time(window: &mut Window, cx: &mut App) -> Option<AnyElement>;
        /// True while the clip is shown without its effects.
        fn before(cx: &App) -> bool;
        fn turn_before(cx: &mut App);
        /// Why there is no picture before the effects. None when there is one.
        fn no_before(cx: &App) -> Option<SharedString>;
    }

    /// The tool Masks and tracking.
    masks {
        /// The mask alone, white on black, over the picture.
        fn over_picture(cx: &mut App) -> Option<AnyView>;
        /// The masks of the clip with their handles, over the picture. Nothing while the tool is closed.
        fn handles(stage: Stage, window: &mut Window, cx: &mut App) -> Option<AnyElement>;
    }

    /// Colour.
    colour {
        /// True while a frame to compare with is being picked in the picture.
        fn is_picking(cx: &App) -> bool;
        /// What lies over the picture while two pictures are compared.
        fn over_picture(cx: &mut App) -> Option<AnyView>;
    }

    /// Keyframes and paths.
    keyframes {
        /// The path of the selected clip, drawn over the picture.
        fn path_overlay(stage: Stage, window: &mut Window, cx: &mut App) -> Option<AnyElement>;
        /// Adds or removes a keyframe at the playhead, for one parameter or for all that are shown.
        fn toggle_here(only: Option<(Id, String)>, cx: &mut App);
        /// The frames, counted from the start of the clip, at which a parameter has keyframes.
        fn key_times(clip: &Clip, path: &str) -> Vec<i64>;
        /// True when the value is not the one the parameter begins with.
        fn touched(clip: Id, path: &str, def: &ParamDef, cx: &App) -> bool;
        fn reset(clip: Id, path: &str, def: &'static ParamDef, cx: &mut App);
        /// The control for one parameter at the playhead.
        fn control(clip: Id, path: &str, def: &'static ParamDef, wide: bool, cx: &App) -> AnyElement = gpui::Empty.into_any_element();
    }

    /// The form for a new project and for the settings of the open one.
    new_project {
        fn open(window: &mut Window, cx: &mut App);
        fn open_settings(window: &mut Window, cx: &mut App);
    }

    /// The start page.
    dashboard {
        /// Opens a project among the files, or makes one from the media.
        fn drop_files(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App);
    }

    /// The recipes: the kinds of film the program can make.
    recipes {
        /// Asks what the film of this recipe is made from, and makes it after a yes.
        fn open(id: String, window: &mut Window, cx: &mut App);
    }

    /// Tables, such as CSV files.
    tables {
        /// Asks for the chart of each file, one after the other.
        fn open(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App);
    }
}

#[cfg(test)]
mod tests {
    asks! {
        #[allow(dead_code)]
        nobody {
            fn word() -> String;
            fn sure() -> bool = true;
        }
        somebody {
            fn double(n: i64) -> i64;
        }
    }

    #[test]
    fn an_ask_without_an_answer_gets_the_empty_value() {
        assert_eq!((nobody::word(), nobody::sure()), (String::new(), true));
        assert!(unanswered().contains(&"nobody"));
    }

    #[test]
    fn the_first_answer_counts() {
        somebody::answer(somebody::Answers { double: |n| n * 2 });
        somebody::answer(somebody::Answers { double: |n| n * 3 });
        assert_eq!(somebody::double(21), 42);
    }
}
