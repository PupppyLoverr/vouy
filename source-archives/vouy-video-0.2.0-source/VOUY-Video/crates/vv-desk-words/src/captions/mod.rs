//! The tool Words, the lists Captions and Notes, and what their commands do.

pub mod acts;
pub mod clean;
pub mod form;
pub mod make;
pub mod notes;
pub mod page;
pub mod publish;
pub mod sheet;
pub mod side;
pub mod style;
pub mod text;

use gpui::{App, AppContext, Context, Entity, Global, SharedString, WeakEntity, Window, div, prelude::*, px};
use vv_core::edit::TrackPatch;
use vv_core::{Command, Id};

use self::acts::{shown, tracks};
use self::make::languages;
use self::page::{From, Words};
use crate::commands::command;
use crate::registry::{self, ListDef, MarkKind, Registry, StripMark, TimeSwitch, ToolDef};
use crate::state::{Selection, app};
use crate::ui::{Choose, Item, Place, ToolHead, button, choice, command_item, icon_button, item, open_menu, search_field, segmented, select, submenu};
use crate::{files, forms, layout};

/// The name of the tool, kept with the film.
const TOOL: &str = "words";

struct Current(WeakEntity<Words>);
impl Global for Current {}

fn set_current(cx: &mut Context<Words>) {
    let me = cx.weak_entity();
    cx.set_global(Current(me));
}

/// The page of the tool, once it was open.
pub fn current(cx: &App) -> Option<Entity<Words>> {
    cx.try_global::<Current>()?.0.upgrade()
}

fn is_open(cx: &App) -> bool {
    app(cx).read(cx).frame.tool.as_deref() == Some(TOOL)
}

/// The caption track that the lists and the rows speak of: the one in the tool, else the one that is seen.
fn track_now(cx: &App) -> Option<Id> {
    let q = app(cx).read(cx).sequence();
    let page = current(cx).and_then(|w| if let From::Track(id) = w.read(cx).from { Some(id) } else { None });
    page.filter(|id| tracks(q).any(|t| t.id == *id)).or_else(|| shown(q).map(|t| t.id))
}

/// Shows a caption track, in the tool and on the picture.
fn show_track(id: Id, cx: &mut App) {
    acts::show_only(id, cx);
    if let Some(w) = current(cx) {
        w.update(cx, |w, cx| w.set_from(From::Track(id), cx));
    }
}

/// Opens the tool and does something in it. It is made when it is shown first, so this waits for that.
fn with(window: &mut Window, cx: &mut App, run: impl FnOnce(&mut Words, &mut Window, &mut Context<Words>) + 'static) {
    app(cx).update(cx, |s, cx| s.show_tool(TOOL, cx));
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            if let Some(w) = current(cx) {
                w.update(cx, |w, cx| run(w, window, cx));
            }
        })
    });
}

fn has_captions(cx: &App) -> bool {
    tracks(app(cx).read(cx).sequence()).next().is_some()
}

pub fn register(r: &mut Registry) {
    r.list(ListDef { id: "captions", name: "Captions", icon: "subtitles", key: "list.captions", make: |w, cx| cx.new(|cx| style::Styles::new(w, cx)).into() });
    r.list(ListDef { id: "notes", name: "Notes", icon: "flag", key: "list.notes", make: |w, cx| cx.new(|cx| notes::Notes::new(w, cx)).into() });
    r.tool(ToolDef {
        id: TOOL,
        name: "Words",
        key: "open.words",
        list: Some("captions"),
        head: |cx| registry::ToolHead { on: current(cx).map(|w| w.read(cx).about()).unwrap_or_default().into(), facts: Default::default() },
        make: |w, cx| cx.new(|cx| Words::new(w, cx)).into(),
        side: Some(|_, cx| cx.new(side::Side::new).into()),
    });
    r.tool_head(TOOL, dress);
    r.time_switch(TimeSwitch { tool: Some(TOOL), command: "view.captions" });
    r.strip_marks(hits);

    r.command(command("captions.show", "Show the spoken words", "Captions", "message", |w, cx| with(w, cx, |p, _, cx| p.show_words(cx))).in_film());
    r.command(
        command("captions.list", "Show the captions", "Captions", "captions", |w, cx| {
            with(w, cx, |p, _, cx| {
                p.show_words(cx);
                if let Some(id) = shown(app(cx).read(cx).sequence()).map(|t| t.id) {
                    p.set_from(From::Track(id), cx);
                }
            })
        })
        .in_film(),
    );
    r.command(
        command("captions.style", "Change how captions look", "Captions", "palette", |_, cx| {
            app(cx).update(cx, |s, cx| {
                s.show_list("captions", cx);
                s.show_side(true, cx);
            })
        })
        .in_film(),
    );
    r.command(command("captions.make", "Make captions from speech", "Captions", "subtitles", |w, cx| with(w, cx, |p, _, cx| p.ask(cx))).in_film());
    r.command(command("captions.add", "Add a caption at the playhead", "Captions", "plus", |w, cx| with(w, cx, |p, _, cx| p.add(cx))).in_film());
    r.command(command("captions.find", "Find and replace in the text", "Captions", "replace", |w, cx| with(w, cx, |p, w, cx| p.find_and_replace(w, cx))).in_film());
    r.command(command("captions.clean", "Clean up the speech", "Captions", "wand", |w, cx| with(w, cx, |p, _, cx| p.clean_up(cx))).in_film());
    r.command(command("captions.publish", "For the upload", "Captions", "clipboard-list", |w, cx| with(w, cx, |p, _, cx| p.for_the_upload(cx))).in_film());
    r.command(command("captions.split", "Split the caption", "Captions", "scissors", |w, cx| with(w, cx, |p, _, cx| p.split(cx))).needs(has_captions, "The film has no captions yet"));
    r.command(
        command("captions.merge", "Merge with the next caption", "Captions", "link", |w, cx| with(w, cx, |p, _, cx| p.merge(cx)))
            .needs(has_captions, "The film has no captions yet"),
    );
    r.command(
        command("view.captions", "Captions", "View", "subtitles", |_, cx| acts::turn(track_now(cx), cx))
            .needs(has_captions, "The film has no captions yet")
            .checked(|cx| tracks(app(cx).read(cx).sequence()).any(|t| !t.hidden)),
    );
}

/// The places on the strip where the search found something.
fn hits(cx: &App) -> Vec<StripMark> {
    let Some(w) = current(cx).filter(|_| is_open(cx)) else { return vec![] };
    w.read(cx).starts().into_iter().map(|f| StripMark { from: f, to: f, kind: MarkKind::Point }).collect()
}

fn dress(head: ToolHead, _: &mut Window, cx: &mut App) -> ToolHead {
    let Some(page) = current(cx) else { return head };
    let wide = f32::from(layout::now(cx).timeline.w);
    let p = page.read(cx);
    let (correct, from, count, search) = (p.correct, p.from, p.count(cx), p.search.clone());
    let fast = if p.words_stand() { p.too_fast() } else { 0 };
    let q = app(cx).read(cx).sequence();
    let all: Vec<(Id, SharedString, bool)> = tracks(q).map(|t| (t.id, t.name.clone().into(), t.hidden)).collect();
    let at = match from {
        From::Track(id) => all.iter().position(|t| t.0 == id),
        From::Heard => Some(all.len()),
    };
    let mut choices: Vec<Choose> =
        all.iter().map(|t| Choose { label: t.1.clone(), note: t.2.then(|| "Hidden".into()), ..Default::default() }).collect();
    choices.push(Choose::from("As it was heard"));
    let ids: Vec<Id> = all.iter().map(|t| t.0).collect();
    let (a, b, c, d) = (page.clone(), page.clone(), page.clone(), page.clone());
    let ways = if wide < 1250. { ["Cut", "Correct"] } else { ["Cut the film", "Correct the text"] };
    let ways = segmented("way", ways.into_iter().map(choice).collect(), correct as usize, move |i, _, cx| a.update(cx, |p, cx| p.set_correct(i == 1, cx)));
    let field = search_field(&search).command("view.search_media").trailing(
        crate::theme::Sizes::get(cx).label.number().on(div()).flex_none().text_color(crate::theme::Theme::get(cx).dim).children(count),
    );
    let head = head.choices(crate::ui::h().gap(px(12.)).child(ways).child(div().w(px(if wide < 1250. { 190. } else { 250. })).child(field)));
    let head = if fast > 0 {
        let text = if wide < 1250. { format!("{fast} fast") } else { format!("{fast} too fast") };
        let tip = "Captions that are gone before most people have read them. Goes to the next one";
        head.fact(button("fast", text).ghost().tip(tip).on_click(move |_, _, cx| b.update(cx, |p, cx| p.next_fast(cx))))
    } else {
        head
    };
    head.fact(select("source", choices, at, move |i, _, cx| match ids.get(i) {
        Some(id) => show_track(*id, cx),
        None => c.update(cx, |p, cx| p.set_from(From::Heard, cx)),
    }))
    .fact(icon_button("words-more", "dots").tip("Languages, and captions from or to a file").on_open(move |b, window, cx| {
        let items = menu(&d, cx);
        open_menu(Place::BelowEnd(b), items, window, cx);
    }))
}

/// Everything that can be done with the captions as a whole.
fn menu(page: &Entity<Words>, cx: &mut App) -> Vec<Item> {
    let q = app(cx).read(cx).sequence();
    let track = track_now(cx).and_then(|id| tracks(q).find(|t| t.id == id).cloned());
    let mut items: Vec<Item> = ["captions.make", "captions.clean", "captions.find", "captions.add", "captions.publish"].map(|c| command_item(c, cx)).into();
    let why = page.read(cx).text.words.is_empty().then(|| SharedString::from("There are no words yet"));
    let me = page.clone();
    items.push(item("Copy all as text", move |_, cx| me.update(cx, |p, cx| p.copy_all(cx))).off(why).into());
    items.push(Item::Line);
    items.push(item("Add captions from a file", |window, cx| files::import_captions(window, cx)).into());
    let Some(t) = track else { return items };
    let (id, name) = (t.id, t.name.clone());
    items.push(item("Export captions", move |window, cx| files::export_captions(id, window, cx)).note("SRT, VTT, ASS, TXT").into());
    let copies = languages().iter().map(|(_, name)| {
        item(*name, move |_, cx| {
            if let Some(new) = acts::copy_for(id, name, cx) {
                show_track(new, cx);
            }
        })
        .into()
    });
    items.push(submenu("Copy to translate into", None, copies.collect()));
    items.push(Item::Line);
    items.push(
        item("Rename", move |window, cx| {
            forms::ask("Rename the captions", "Name", &name, "Rename", window, cx, move |name, _, cx| {
                app(cx).update(cx, |s, cx| _ = s.edit(Command::UpdateTrack { id, patch: TrackPatch { name: Some(name), ..Default::default() } }, cx));
            })
        })
        .into(),
    );
    items.push(
        item("All settings of the captions", move |window, cx| {
            app(cx).update(cx, |s, cx| s.set_selection(Selection { track: Some(id), ..Default::default() }, cx));
            crate::commands::run("open.settings", window, cx);
        })
        .into(),
    );
    items.push(Item::Line);
    items.push(item("Delete all of these captions", move |_, cx| app(cx).update(cx, |s, cx| _ = s.edit(Command::RemoveTrack { id }, cx))).danger().into());
    items
}
