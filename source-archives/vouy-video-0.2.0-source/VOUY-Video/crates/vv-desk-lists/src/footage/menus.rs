//! What a right click offers in the list of footage: on a file, on a folder, on the ground.

use std::path::Path;

use gpui::{App, Pixels, Point, SharedString, Window};
use vv_core::edit::MediaPatch;
use vv_core::model::MediaKind;
use vv_core::{Command, Id, query};

use super::Footage;
use super::list::{Filter, Folder, Sort, folders};
use crate::state::app;
use crate::ui::{Item, Look, Place, answer, command_item, dialog, item, open_menu, submenu};
use crate::{files, forms, prefs};

type Patch = Box<MediaPatch>;

/// How many labels a file can have. A label is a number and has no colour.
pub const LABEL_COUNT: u8 = 8;

/// The same change for several files, as one step.
pub fn change(label: &str, ids: &[Id], patch: impl Fn() -> MediaPatch, cx: &mut App) {
    let list = ids.iter().map(|id| Command::UpdateMedia { id: *id, patch: Patch::new(patch()) }).collect();
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, list, cx));
}

pub fn move_to(folder: Option<Id>, ids: &[Id], cx: &mut App) {
    change("Move to a folder", ids, || MediaPatch { bin: Some(folder.unwrap_or(0)), ..Default::default() }, cx);
}

/// Makes a folder, puts these files in it, and goes there: a list of many files would hide it at its end.
pub fn new_folder(parent: Option<Id>, files: Vec<Id>, window: &mut Window, cx: &mut App) {
    forms::ask("New folder", "Name", "", "Make the folder", window, cx, move |name, _, cx| {
        let id = app(cx).read(cx).project.next_id;
        let list = folder_of(id, name, parent, &files);
        app(cx).update(cx, |s, cx| _ = s.edit_all("New folder", list, cx));
        if let Some(me) = super::footage(cx) {
            me.update(cx, |f, cx| f.show_folder(id, cx));
        }
    });
}

/// The edits for a folder that will get this id.
fn folder_of(id: Id, name: String, parent: Option<Id>, files: &[Id]) -> Vec<Command> {
    let into = |m: &Id| Command::UpdateMedia { id: *m, patch: Patch::new(MediaPatch { bin: Some(id), ..Default::default() }) };
    std::iter::once(Command::AddBin { name, parent }).chain(files.iter().map(into)).collect()
}

pub fn rename_selected(window: &mut Window, cx: &mut App) {
    let Some((id, now)) = app(cx).read(cx).primary_media().map(|m| (m.id, m.name.clone())) else { return };
    forms::ask("Rename the file", "Name", &now, "Rename", window, cx, move |name, _, cx| {
        change("Rename", &[id], || MediaPatch { name: Some(name.clone()), ..Default::default() }, cx);
    });
}

/// Takes the chosen files out of the film. Asks first when clips of them are in it.
pub fn remove_selected(window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let ids = s.selection.media.clone();
    if ids.is_empty() {
        return;
    }
    let unused = query::unused_media(&s.project);
    let used = ids.iter().filter(|id| !unused.contains(id)).count();
    let remove = move |cx: &mut App| {
        let list = ids.iter().map(|id| Command::RemoveMedia { id: *id }).collect();
        app(cx).update(cx, |s, cx| {
            s.selection.media.clear();
            s.edit_all("Remove footage", list, cx);
        });
    };
    if used == 0 {
        return remove(cx);
    }
    let (title, note) = if used == 1 {
        ("Remove this file and its clips?", "The film uses it. Its clips go too. The file stays on your disk.")
    } else {
        ("Remove these files and their clips?", "The film uses some of them. Their clips go too. The files stay on your disk.")
    };
    dialog(title, note, vec![answer("Cancel", Look::Ghost, |_, _| {}), answer("Remove", Look::Danger, move |_, cx| remove(cx))], window, cx);
}

pub fn file(id: Id, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let state = app(cx);
    if !state.read(cx).selection.media.contains(&id) {
        state.update(cx, |s, cx| s.select_media(vec![id], cx));
    }
    let s = state.read(cx);
    let ids = s.selection.media.clone();
    let Some(m) = s.project.media(id).cloned() else { return };
    let session = s.session.clone();
    let missing = session.is_offline(id);
    let away = missing.then(|| SharedString::from("The file is missing"));
    let set = |label: &'static str, patch: MediaPatch| {
        let ids = ids.clone();
        move |_: &mut Window, cx: &mut App| change(label, &ids, || patch.clone(), cx)
    };
    let mut items: Vec<Item> = ["clip.insert", "clip.overwrite", "clip.append", "clip.on_top"].map(|c| command_item(c, cx)).into();
    if ids.len() > 1 {
        items.push(command_item("cameras.make", cx));
    }
    items.push(Item::Line);
    items.push(item("Rename", rename_selected).into());
    let label = |n: u8| set("Change the label", MediaPatch { label: Some(n), ..Default::default() });
    let mut labels: Vec<Item> = vec![item("No label", label(0)).checked(m.label == 0).into()];
    labels.extend((1..=LABEL_COUNT).map(|n| item(format!("Label {n}"), label(n)).checked(m.label == n).into()));
    items.push(submenu("Label", None, labels));
    let rate = |n: u8| set("Change the rating", MediaPatch { rating: Some(n), ..Default::default() });
    let stars = ["No rating", "1 star", "2 stars", "3 stars", "4 stars", "5 stars"];
    items.push(submenu("Rating", None, stars.iter().enumerate().map(|(n, name)| item(*name, rate(n as u8)).checked(m.rating as usize == n).into()).collect()));
    let mut places: Vec<Item> = vec![item("No folder", set("Move to a folder", MediaPatch { bin: Some(0), ..Default::default() })).checked(m.bin.is_none()).into()];
    places.extend(
        folders(&s.project).into_iter().map(|f| item(f.path, set("Move to a folder", MediaPatch { bin: Some(f.id), ..Default::default() })).checked(m.bin == Some(f.id)).into()),
    );
    let into_new = ids.clone();
    places.extend([Item::Line, item("New folder", move |window, cx| new_folder(None, into_new.clone(), window, cx)).into()]);
    items.push(submenu("Move to a folder", None, places));
    items.push(Item::Line);
    let work = |list: Vec<Id>, run: fn(&vv_engine::Session, Id)| {
        let session = session.clone();
        move |_: &mut Window, _: &mut App| list.iter().for_each(|id| run(&session, *id))
    };
    let of = |fits: &dyn Fn(&vv_core::model::MediaItem) -> bool| -> Vec<Id> { ids.iter().copied().filter(|id| s.project.media(*id).is_some_and(|m| fits(m))).collect() };
    let videos = of(&|m| m.kind == MediaKind::Video);
    let copied = !videos.is_empty() && videos.iter().all(|id| session.light_copy(*id).is_some());
    let why = |yes: bool, words: &'static str| away.clone().or_else(|| yes.then(|| words.into()));
    items.push(
        item("Make light copies", work(videos.clone(), |s, id| _ = s.make_proxy(id)))
            .off(why(videos.is_empty(), "Only video needs a light copy").or_else(|| copied.then(|| "The light copy is there".into())))
            .into(),
    );
    let looks = of(&|m| m.kind != MediaKind::Image);
    items.push(item("Look for shots and silence", work(looks.clone(), |s, id| _ = s.analyse(id))).off(why(looks.is_empty(), "A picture has no shots")).into());
    let sound = of(&|m| m.info.has_audio);
    items.push(item("Write down the speech", work(sound.clone(), |s, id| _ = s.transcribe(id, None))).off(why(sound.is_empty(), "This file has no sound")).into());
    items.push(Item::Line);
    let path = m.path.clone();
    items.push(item("Show in folder", move |_, cx| cx.reveal_path(Path::new(&path))).off(away.clone()).into());
    items.push(item("Find the file again", move |window, cx| files::relink(id, window, cx)).off((!missing).then(|| "The file is where it was".into())).into());
    items.push(Item::Line);
    items.push(item("Remove from the film", remove_selected).danger().into());
    open_menu(Place::At(at), items, window, cx);
}

pub fn folder(f: &Folder, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let id = f.id;
    let name = app(cx).read(cx).project.bins.iter().find(|b| b.id == id).map(|b| b.name.clone()).unwrap_or_default();
    let items = vec![
        item("New folder in it", move |window, cx| new_folder(Some(id), vec![], window, cx)).into(),
        item("Rename", move |window, cx| {
            forms::ask("Rename the folder", "Name", &name, "Rename", window, cx, move |name, _, cx| {
                app(cx).update(cx, |s, cx| _ = s.edit(Command::RenameBin { id, name }, cx));
            })
        })
        .into(),
        Item::Line,
        item("Remove the folder, keep its files", move |_, cx| app(cx).update(cx, |s, cx| _ = s.edit(Command::RemoveBin { id }, cx))).into(),
    ];
    open_menu(Place::At(at), items, window, cx);
}

/// What the list shows, in which order and how.
pub fn options(place: Place, window: &mut Window, cx: &mut App) {
    let Some(me) = super::footage(cx) else { return };
    let want = me.read(cx).want;
    let set = |f: fn(&mut Footage, usize), n: usize| {
        let me = me.clone();
        move |_: &mut Window, cx: &mut App| {
            me.update(cx, |s, cx| {
                f(s, n);
                cx.notify();
            })
        }
    };
    let mut items: Vec<Item> = vec![Item::Heading("Show".into())];
    items.extend(Filter::ALL.iter().enumerate().map(|(i, f)| item(f.1, set(|s, n| s.want.filter = Filter::ALL[n].0, i)).checked(want.filter == f.0).into()));
    items.extend([Item::Line, Item::Heading("Order".into())]);
    items.extend(Sort::ALL.iter().enumerate().map(|(i, f)| item(f.1, set(|s, n| s.want.sort = Sort::ALL[n].0, i)).checked(want.sort == f.0).into()));
    items.push(item("The other way round", set(|s, _| s.want.down = !s.want.down, 0)).checked(want.down).into());
    items.extend([Item::Line, Item::Heading("As".into())]);
    let (rows, size) = (prefs::get(cx).browser_list, prefs::get(cx).browser_size);
    items.extend([("Small pictures", 90.), ("Pictures", 116.), ("Large pictures", 210.)].map(|(name, to)| {
        let now = !rows && across(size) == across(to);
        item(name, move |_, cx| prefs::set(cx, |p| (p.browser_size, p.browser_list) = (to, false))).checked(now).into()
    }));
    items.push(item("Rows", |_, cx| prefs::set(cx, |p| p.browser_list = true)).checked(rows).into());
    items.extend([Item::Line, item("New folder", |window, cx| new_folder(None, vec![], window, cx)).into()]);
    open_menu(place, items, window, cx);
}

/// How many cards more or fewer than usual stand beside each other for a size of 0.1.0.
pub fn across(size: f32) -> isize {
    match size {
        s if s < 105. => 1,
        s if s < 160. => 0,
        _ => -1,
    }
}

pub fn ground(at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let more = |place: Place| move |window: &mut Window, cx: &mut App| options(place.clone(), window, cx);
    let items = vec![
        command_item("file.import", cx),
        command_item("file.import_folder", cx),
        item("New folder", |window, cx| new_folder(None, vec![], window, cx)).into(),
        Item::Line,
        item("Show and order", more(Place::At(at))).into(),
        item("Look for missing files in a folder", files::relink_folder).off(no_missing(cx)).into(),
        command_item("assistant.generate", cx),
    ];
    open_menu(Place::At(at), items, window, cx);
}

fn no_missing(cx: &App) -> Option<SharedString> {
    let s = app(cx).read(cx);
    let any = s.project.media.iter().any(|m| s.session.is_offline(m.id));
    (!any).then(|| "No file is missing".into())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_new_folder_holds_the_files_that_were_chosen_for_it() {
        let mut p = vv_core::model::Project::new("Film");
        let ids: Vec<Id> = (0..3)
            .map(|n| {
                let id = p.new_id();
                p.media.push(Arc::new(crate::sample::file(id, &format!("Take {n}"), MediaKind::Video, 10.)));
                id
            })
            .collect();
        for c in folder_of(p.next_id, "Birds".into(), None, &ids[..2]) {
            vv_core::ops::apply(&mut p, &c).unwrap();
        }
        let bin = p.bins[0].id;
        assert_eq!(p.media.iter().map(|m| m.bin).collect::<Vec<_>>(), [Some(bin), Some(bin), None]);
    }
}
