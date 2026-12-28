//! A film from a recipe: the sheet that asks what it is made from. The film is the one that the tool `film_make` makes.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext, Context, Entity, FocusHandle, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use serde_json::{Value as Json, json};
use vv_core::Id;
use vv_core::model::SequenceSettings;
use vv_engine::library::recipes::{Book, Recipe, Way};

use crate::file_dialog::Want;
use crate::names::{length_name, ratio_name};
use crate::state::{Page, app};
use crate::theme::{BW, R_POP, Sizes, Theme};
use crate::ui::{
    Accept, Choose, Kind, Phase, Place, TextInput, Tone, act_top, button, close_top, field, h, name_top, number, open_layer, property_row, select, spacer, toast,
    toast_with, v,
};
use crate::{agents, asks, dashboard, files, new_project, tool_call};

/// The recipes that stand on the start page before all are shown, after the person's own.
const FIRST: [&str; 8] = ["explainer", "vlog", "interview", "trailer", "social", "slideshow", "data_story", "narrated"];

/// The recipes that are offered, those of the person first. Reads files, so not on the thread of the window.
pub fn offered(session: &vv_engine::Session) -> Vec<Arc<Recipe>> {
    let mut all = tool_call::recipes(session);
    all.sort_by_key(|r| (!r.is_own(), FIRST.iter().position(|f| *f == r.id).unwrap_or(FIRST.len())));
    all
}

/// How many of them stand there at first.
pub fn few(all: &[Arc<Recipe>]) -> usize {
    FIRST.len().min(all.len())
}

/// Whether the film can use words of the person.
fn takes_words(r: &Recipe) -> bool {
    r.way() != Way::Words && (r.way() == Way::Cards || r.needs.iter().chain(&r.takes).any(|n| matches!(n.as_str(), "words" | "script" | "table")))
}

fn needs(r: &Recipe, what: &[&str]) -> bool {
    r.needs.iter().any(|n| what.contains(&n.as_str()))
}

fn takes_files(r: &Recipe) -> bool {
    let files = ["footage", "photos", "recording", "sound", "speech", "music", "logo"];
    r.needs.iter().chain(&r.takes).any(|n| files.contains(&n.as_str()))
}

/// What is asked for by name: the fields of its template, or what its words for an AI leave open.
fn blanks(r: &Recipe) -> Vec<(String, String, bool)> {
    match r.way() {
        Way::Words => r.blanks.iter().map(|b| (b.key.clone(), if b.about.is_empty() { capital(&b.key) } else { b.about.clone() }, b.needed)).collect(),
        _ => r.template.iter().flat_map(|t| &t.with).map(|f| (capital(f), capital(f), false)).collect(),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// "Headline: Ferry stops" for each filled field, then the words.
fn script(slots: &[(String, String)], words: &str) -> String {
    let lines = slots.iter().filter(|s| !s.1.trim().is_empty()).map(|(k, t)| format!("{k}: {}", t.split_whitespace().collect::<Vec<_>>().join(" ")));
    lines.chain((!words.trim().is_empty()).then(|| words.trim().to_string())).collect::<Vec<_>>().join("\n")
}

fn arguments(r: &Recipe, script: &str, seconds: Option<f64>) -> Json {
    let mut a = json!({ "recipe": r.id });
    if !script.is_empty() {
        a["script"] = script.into();
    }
    if let Some(s) = seconds {
        a["seconds"] = s.into();
    }
    a
}

/// What is missing before the film can be made. `files` counts the footage of the film and what was chosen here.
fn off(r: &Recipe, files: usize, words: &str, blank: Option<&str>, model: bool) -> Option<String> {
    if r.way() == Way::Words {
        return if let Some(b) = blank { Some(format!("Fill in: {b}")) } else { (!model).then(|| "Connect a model first".into()) };
    }
    if needs(r, &["footage", "photos", "recording", "sound", "speech"]) && files == 0 {
        return Some("Add the files first".into());
    }
    if needs(r, &["table"]) && words.trim().is_empty() {
        return Some("Add the table first".into());
    }
    let pictures = r.parts.iter().any(|p| p.cards.first().is_some_and(|c| c == "picture"));
    (needs(r, &["words"]) && words.split_whitespace().count() < 2 && !(pictures && files > 0)).then(|| "Write the words first".into())
}

/// The size of a new film in a shape such as 9 to 16.
fn in_shape([a, b]: [u32; 2]) -> SequenceSettings {
    let (a, b) = (a.max(1) as f64, b.max(1) as f64);
    let long = |r: f64| ((1080. * r / 2.).round() * 2.) as u32;
    let (width, height) = if a >= b { (long(a / b), 1080) } else { (1080, long(b / a)) };
    SequenceSettings { width, height, ..new_project::plain() }
}

pub struct Sheet {
    recipe: Arc<Recipe>,
    /// A film of its own is made for it, from the start page.
    fresh: bool,
    files: Vec<PathBuf>,
    slots: Vec<(String, String, bool, Entity<TextInput>)>,
    words: Entity<TextInput>,
    shape: usize,
    seconds: Option<f64>,
    focus: FocusHandle,
}

/// Opens the sheet of a recipe.
pub fn open(id: String, window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let (session, fresh) = (s.session.clone(), s.page == Page::Start);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let read = id.clone();
        let found = cx.background_executor().spawn(async move { Book::with(&session.folders().data.join("recipes")).get(&read).cloned() }).await;
        handle
            .update(cx, |_, window, cx| match found {
                Some(r) => show(r, fresh, window, cx),
                None => toast(Tone::Warn, "This recipe is not there any more.", cx),
            })
            .ok();
    })
    .detach();
}

fn show(recipe: Arc<Recipe>, fresh: bool, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let slots = blanks(&recipe).into_iter().map(|(key, label, needed)| (key, label, needed, cx.new(|cx| TextInput::new("", cx)))).collect::<Vec<_>>();
        let hint = if needs(&recipe, &["table"]) { "Kenya, 12\nPeru, 9" } else { "One paragraph for each idea" };
        let words = cx.new(|cx| TextInput::new(hint, cx).multiline().rows(6));
        for i in slots.iter().map(|s| &s.3).chain([&words]) {
            cx.observe(i, |_, _, cx| cx.notify()).detach();
        }
        Sheet { recipe, fresh, files: vec![], slots, words, shape: 0, seconds: None, focus: cx.focus_handle() }
    });
    let s = view.read(cx);
    let (focus, name) = (s.focus.clone(), s.recipe.name.clone());
    let first = s.slots.first().map(|x| x.3.clone()).or_else(|| takes_words(&s.recipe).then(|| s.words.clone()));
    let act = s.act();
    open_layer(Kind::Dialog, Place::Upper, view, focus, window, cx);
    name_top(name, cx);
    act_top(act, cx);
    if let Some(i) = first {
        i.update(cx, |i, cx| i.focus_all(window, cx));
    }
}

impl Sheet {
    fn act(&self) -> &'static str {
        if self.recipe.way() == Way::Words { "Ask the AI" } else { "Make the film" }
    }

    fn off(&self, cx: &mut App) -> Option<String> {
        let model = asks::assistant::connected(cx);
        let files = self.files.len() + if self.fresh { 0 } else { app(cx).read(cx).project.media.len() };
        let blank = self.slots.iter().find(|s| s.2 && s.3.read(cx).text().trim().is_empty()).map(|s| s.1.as_str());
        off(&self.recipe, files, self.words.read(cx).text(), blank, model)
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.off(cx).is_some() {
            return;
        }
        let slots: Vec<(String, String)> = self.slots.iter().map(|s| (s.0.clone(), s.3.read(cx).text().to_string())).collect();
        let (r, fresh, paths) = (self.recipe.clone(), self.fresh, self.files.clone());
        let words = script(&slots, self.words.read(cx).text());
        let seconds = self.seconds;
        let settings = r.shapes.get(self.shape).map_or_else(new_project::plain, |s| in_shape(*s));
        let handle = window.window_handle();
        window.defer(cx, move |window, cx| {
            close_top(window, cx);
            // Later, because the film is still being changed when the files are in.
            let act = move |cx: &mut App| {
                if r.way() != Way::Words {
                    return make(&r, arguments(&r, &words, seconds), fresh, cx);
                }
                let text = format!("Use the recipe {} (\u{201c}{}\u{201d}).\n{words}", r.id, r.name);
                handle.update(cx, |_, window, cx| asks::assistant::send(text.trim().into(), false, window, cx)).ok();
            };
            let then = move |cx: &mut App| cx.defer(act);
            if fresh {
                dashboard::begin(paths, settings, then, cx)
            } else if paths.is_empty() {
                then(cx)
            } else {
                app(cx).update(cx, |s, cx| s.import(paths, None, move |_, _, cx| then(cx), cx))
            }
        });
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        files::pick(Want::media("Add footage"), window, cx, move |paths, _, cx| {
            me.update(cx, |s, cx| {
                for p in paths {
                    if !s.files.contains(&p) {
                        s.files.push(p);
                    }
                }
                cx.notify();
            })
        });
    }

    /// Puts the rows of a file into the field, where they can be seen and changed.
    fn read_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        files::pick(Want::file("Read a table", vec!["csv", "tsv"]), window, cx, move |paths, _, cx| {
            let Some(p) = paths.first() else { return };
            let small = std::fs::metadata(p).is_ok_and(|m| m.len() < 256 * 1024);
            match std::fs::read_to_string(p).ok().filter(|_| small) {
                Some(t) => me.update(cx, |s, cx| s.words.update(cx, |w, cx| w.set_text(t, cx))),
                None => toast(Tone::Warn, format!("{} cannot be read here. Use a small CSV file in UTF-8.", crate::state::file_name(p)), cx),
            }
        });
    }

    fn files_line(&self, cx: &App) -> String {
        let count = |n: usize| if n == 1 { "1 file".to_string() } else { format!("{n} files") };
        let there = if self.fresh { 0 } else { app(cx).read(cx).project.media.len() };
        match (there, self.files.len()) {
            (0, 0) => "None yet".into(),
            (0, n) => count(n),
            (n, 0) => format!("{} in this film", count(n)),
            (n, m) => format!("{} in this film, {m} new", count(n)),
        }
    }
}

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let r = self.recipe.clone();
        let (off, me) = (self.off(cx), cx.entity());
        let dim = |text: SharedString| z.body.on(div()).text_color(t.dim).child(text);
        let mut rows = v().gap(z.gap_rows);
        if takes_files(&r) {
            let choose = button("files", "Add footage").on_click(cx.listener(|s, _, window, cx| s.choose(window, cx)));
            rows = rows.child(property_row("files", "Footage").value(h().flex_1().gap(px(8.)).child(div().flex_1().min_w_0().truncate().child(self.files_line(cx))).child(choose)));
        }
        rows = rows.children(self.slots.iter().map(|(_, label, _, input)| v().gap(px(4.)).child(dim(label.clone().into())).child(field(input))));
        if takes_words(&r) {
            let table = needs(&r, &["table"]);
            let ask = r.ask.join(" ");
            let label = if table { "The rows of the table" } else { "Your words" };
            rows = rows.child(
                v().gap(px(4.))
                    .child(
                        h().min_h(z.h_btn).child(dim(label.into())).child(spacer()).when(table, |d| {
                            d.child(button("table", "Read a CSV file").on_click(cx.listener(|s, _, window, cx| s.read_table(window, cx))))
                        }),
                    )
                    .child(field(&self.words))
                    .when(!ask.is_empty(), |d| d.child(z.label.on(div()).text_color(t.dim).child(ask))),
            );
        }
        if self.fresh && r.shapes.len() > 1 {
            let to = me.clone();
            let shapes = r.shapes.iter().map(|[a, b]| Choose::from(ratio_name(*a, *b))).collect();
            rows = rows.child(property_row("shape", "Shape").value(select("shape", shapes, Some(self.shape), move |i, _, cx| {
                to.update(cx, |s, cx| {
                    s.shape = i;
                    cx.notify();
                })
            })));
        }
        if r.way() != Way::Words {
            let [least, usual, most] = r.seconds;
            let to = me.clone();
            let length = number("length", self.seconds.unwrap_or(usual)).range(least, most).decimals(0).unit("s").width(px(88.)).on_change(move |n, phase, _, cx| {
                to.update(cx, |s, cx| {
                    s.seconds = (phase != Phase::Cancel).then_some(n);
                    cx.notify();
                })
            });
            let range = match r.way() {
                Way::Cards if self.seconds.is_none() => "Your words decide it until you set one".into(),
                _ => format!("{} to {}", length_name(least), length_name(most)),
            };
            rows = rows.child(property_row("length", "Length").value(h().gap(px(8.)).child(length).child(z.label.on(div()).text_color(t.dim).child(range))));
        }
        let connect = r.way() == Way::Words && !asks::assistant::connected(cx);
        v().key_context("Dialog")
            .track_focus(&self.focus)
            .on_action(cx.listener(|s, _: &Accept, window, cx| s.go(window, cx)))
            .w(px(480.))
            .p(px(20.))
            .gap(px(8.))
            .rounded(R_POP)
            .bg(t.pop)
            .border(BW)
            .border_color(t.line2)
            .shadow(t.shadow_pop.boxes())
            .text_color(t.text)
            .child(z.title.on(div()).child(r.name.clone()))
            .child(dim(r.about.clone().into()))
            .child(rows.pt(px(8.)))
            .child(
                h().pt(px(12.))
                    .gap(px(8.))
                    .when(connect, |d| {
                        d.child(button("connect", "Connect a model").on_click(|_, window, cx| {
                            window.defer(cx, |window, cx| {
                                close_top(window, cx);
                                crate::commands::run("connections.model", window, cx);
                            })
                        }))
                    })
                    .child(spacer())
                    .child(button("cancel", "Cancel").on_click(|_, window, cx| window.defer(cx, |window, cx| _ = close_top(window, cx))))
                    .child(button("make", self.act()).primary().key(if takes_words(&r) { "Ctrl Enter" } else { "Enter" }).off(off.map(Into::into)).on_click(cx.listener(|s, _, window, cx| s.go(window, cx)))),
            )
    }
}

fn make(r: &Recipe, arguments: Json, fresh: bool, cx: &mut App) {
    let before = app(cx).read(cx).project.clone();
    let back = before.active_sequence;
    let film = agents::app(cx).session.project_id();
    tool_call::run(
        &format!("Making {}", if r.called.is_empty() { &r.name } else { &r.called }),
        "film_make",
        arguments,
        move |s, out, cx| {
            let out = match out {
                Ok(v) => v,
                Err(why) if why.is_empty() => return,
                Err(why) => return toast(Tone::Warn, why, cx),
            };
            let note = out["warnings"][0].as_str().map(str::to_string);
            if out["applied"] != true {
                return toast(Tone::Info, note.or_else(|| out["summary"].as_str().map(str::to_string)).unwrap_or_else(|| "Nothing was made.".into()), cx);
            }
            if s.session.project_id() != film {
                return;
            }
            let new: Vec<(Id, String)> = s.project.sequences.iter().filter(|q| !q.title && before.sequence(q.id).is_none()).map(|q| (q.id, q.name.clone())).collect();
            let with = |text: String| note.map_or(text.clone(), |n| format!("{text} {n}"));
            let Some((id, name)) = new.first().cloned() else { return toast(Tone::Good, with("The film is made.".into()), cx) };
            s.open_sequence(id, cx);
            s.set_selection(Default::default(), cx);
            s.leave_tool(cx);
            if fresh {
                return toast(Tone::Good, with("The first cut is there.".into()), cx);
            }
            let text = with(format!("\u{201c}{name}\u{201d} is a new sequence. The other one is as it was."));
            toast_with(Tone::Good, text, "Go back", move |_, cx| app(cx).update(cx, |s, cx| s.open_sequence(back, cx)), cx);
        },
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(id: &str) -> Arc<Recipe> {
        Book::built_in().get(id).unwrap().clone()
    }

    #[test]
    fn a_recipe_says_what_it_lacks() {
        let why = |id: &str, files, words: &str| off(&recipe(id), files, words, None, false);
        assert_eq!(why("vlog", 0, "").as_deref(), Some("Add the files first"));
        assert_eq!(why("vlog", 1, ""), None, "footage needs no model");
        assert_eq!(why("explainer", 0, "").as_deref(), Some("Write the words first"));
        assert_eq!(why("explainer", 0, "Tides follow the moon."), None);
        assert_eq!(why("data_story", 0, "").as_deref(), Some("Add the table first"));
        assert_eq!(why("launch_video", 0, "").as_deref(), Some("Connect a model first"));
        assert_eq!(off(&recipe("launch_video"), 0, "", Some("Name of the product"), true).as_deref(), Some("Fill in: Name of the product"));
    }

    #[test]
    fn the_tool_gets_what_was_filled_in() {
        let news = recipe("news");
        let names: Vec<String> = blanks(&news).into_iter().map(|b| b.1).collect();
        assert_eq!(names, ["Headline", "Detail", "Place", "Name"]);
        let text = script(&[("Headline".into(), "Ferry\nstops".into()), ("Place".into(), " ".into())], "The storm came at six.\n");
        assert_eq!(text, "Headline: Ferry stops\nThe storm came at six.");
        assert_eq!(arguments(&news, &text, Some(30.)), json!({ "recipe": "news", "script": text, "seconds": 30.0 }));
        assert_eq!(arguments(&news, "", None), json!({ "recipe": "news" }), "the usual length is left to the recipe");
    }

    #[test]
    fn every_first_recipe_is_there_and_can_be_offered() {
        assert!(FIRST.iter().all(|id| recipe(id).id == *id));
        let s = in_shape([9, 16]);
        assert_eq!((s.width, s.height), (1080, 1920));
        let s = in_shape([16, 9]);
        assert_eq!((s.width, s.height), (1920, 1080));
    }
}
