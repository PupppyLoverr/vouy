//! The list Sound of the left side and everything that starts there: better speech, music and sounds, recordings, and
//! reading aloud.
//!
//! - `list`: the list itself, and the pages that open in it
//! - `speech`: cleans up voices, and takes out pauses and fillers
//! - `mix`: tasks that look at several clips
//! - `music`, `effects`: made by the app, to listen to before adding
//! - `record`, `capture`: a voice recorded while the film plays
//! - `read`: text to speech
//! - `review`: shows a plan before it is carried out
//! - `place`: puts sounds into the film
//! - `audition`: plays a sound that is not in the film

mod audition;
mod capture;
mod effects;
mod list;
mod mix;
mod music;
pub mod place;
mod read;
mod record;
mod review;
pub mod speech;

use gpui::{AnyElement, App, Div, IntoElement, SharedString, div, prelude::*, px};

use crate::commands::command;
use crate::registry::Registry;
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{Scroller, property_row, scroll_area, v};
use list::{Page, go};

const PICK: &str = "Select a clip with sound first";
const TWO: &str = "Select two clips with sound first";
const NO_SOUND: &str = "The film has no sound yet";

pub fn register(r: &mut Registry) {
    list::register(r);
    r.command(command("sound.speech", "Take out pauses and fillers", "Sound", "microphone-2", |_, cx| go(Page::Speech, cx)).needs(place::has_sounds, NO_SOUND));
    r.command(command("sound.mix", "Match, duck and put sounds in step", "Sound", "adjustments", |_, cx| go(Page::Mix, cx)).needs(place::has_sounds, NO_SOUND));
    r.command(command("sound.music", "Make music", "Sound", "music", |_, cx| go(Page::Music, cx)).in_film());
    r.command(command("sound.effects", "Make a sound", "Sound", "wave-saw-tool", |_, cx| go(Page::Effects, cx)).in_film());
    r.command(command("sound.record", "Record a voice", "Sound", "microphone", |_, cx| go(Page::Record, cx)).in_film());
    r.command(command("sound.read", "Read text aloud", "Sound", "speakerphone", |_, cx| go(Page::Read, cx)).in_film());
    r.command(
        command("sound.record_now", "Start or stop recording", "Sound", "microphone", |_, cx| {
            go(Page::Record, cx);
            record::record_now(cx);
        })
        .in_film(),
    );
    r.command(command("sound.clean", "Clean up the speech of the selected clips", "Sound", "wand", |_, cx| speech::clean_now(cx)).needs(|cx| picked(cx) > 0, PICK));
    r.command(command("sound.match", "Match the loudness of the selected clips", "Sound", "equal", |_, cx| mix::match_now(cx)).needs(|cx| picked(cx) > 1, TWO));
    r.command(command("sound.line_up", "Line up the selected clips by their sound", "Sound", "arrows-horizontal", |_, cx| mix::sync(cx)).needs(|cx| picked(cx) > 1, TWO));
    r.command(command("sound.beats", "Mark the beats of the music", "Sound", "activity", |_, cx| mix::mark_now(cx)).needs(place::has_sounds, NO_SOUND));
    r.command(command("sound.cut_to_beat", "Cut to the beat", "Sound", "activity", |_, cx| mix::cut_now(cx)).needs(place::has_sounds, NO_SOUND));
}

fn picked(cx: &App) -> usize {
    place::chosen(app(cx).read(cx)).len()
}

/// A page that scrolls, with a foot that stays.
fn sheet(id: &'static str, scroll: &Scroller, body: Div, foot: Option<AnyElement>, cx: &App) -> Div {
    let t = Theme::get(cx);
    v().size_full()
        .child(div().flex_1().min_h_0().mx(px(-8.)).child(scroll_area(id).track(scroll).on(t.stage).child(body.w_full().px(px(8.)).pb(px(12.)))))
        .children(foot.map(|f| div().flex_none().pt(px(8.)).child(f)))
}

/// A name on the left and its control on the right.
fn setting(name: &'static str, control: impl IntoElement) -> impl IntoElement {
    property_row(name, name).value(control)
}

/// A sentence that says what to do or why something is not possible.
fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    let (t, z) = (Theme::get(cx), Sizes::get(cx));
    z.label.on(div()).text_color(t.dim).child(text.into())
}

/// "1:05" for 65 seconds, "4.2 s" for short times.
fn length(seconds: f64) -> String {
    if seconds < 60. { format!("{seconds:.1} s") } else { format!("{}:{:02}", seconds as i64 / 60, seconds as i64 % 60) }
}

/// "lo fi" as "Lo fi".
fn capital(word: &str) -> String {
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
