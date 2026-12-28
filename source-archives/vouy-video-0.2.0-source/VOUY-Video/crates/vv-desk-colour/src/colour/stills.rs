//! Stills: frames kept with their grade, to compare with, to match to and to take the grade from.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext, Context, Entity, Global, RenderImage, SharedString, Window};
use serde::{Deserialize, Serialize};
use vv_engine::Session;
use vv_engine::render::Options;

use super::super::looks::store::Stack;
use super::{compare, grade, matching};
use crate::state::app;
use crate::ui::{Item, Place, item, open_menu, to_image, toast_with};
use crate::{commands, forms, ui};

/// Stills are kept no larger than this.
const LARGEST: f32 = 1920.;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Still {
    pub id: u64,
    pub name: String,
    /// The film it came from.
    pub film: String,
    pub frame: i64,
    /// The grade of its clip.
    #[serde(default)]
    pub grade: Stack,
}

pub struct Stills {
    list: Vec<Still>,
    images: HashMap<u64, Arc<RenderImage>>,
    loading: bool,
}

struct Shared(Entity<Stills>);

impl Global for Shared {}

fn folder(session: &Session) -> PathBuf {
    session.folders().data.join("stills")
}

/// The picture of a still.
pub fn file(session: &Session, id: u64) -> PathBuf {
    folder(session).join(format!("{id}.png"))
}

pub fn stills(cx: &mut App) -> Entity<Stills> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let e = cx.new(|cx| {
        let mut s = Stills { list: vec![], images: HashMap::new(), loading: false };
        s.load(cx);
        s
    });
    cx.set_global(Shared(e.clone()));
    e
}

pub fn name(id: u64, cx: &App) -> Option<SharedString> {
    cx.try_global::<Shared>()?.0.read(cx).list.iter().find(|s| s.id == id).map(|s| s.name.clone().into())
}

/// The next free number for a still of a clip: "Harbour dawn", "Harbour dawn 2" and so on.
fn next_name(base: &str, taken: &[Still]) -> String {
    let free = |n: &String| !taken.iter().any(|s| s.name == *n);
    std::iter::once(base.to_string()).chain((2..).map(|i| format!("{base} {i}"))).find(free).expect("the numbers never end")
}

impl Stills {
    fn load(&mut self, cx: &mut Context<Self>) {
        let session = app(cx).read(cx).session.clone();
        self.loading = true;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let list: Vec<Still> =
                        std::fs::read(folder(&session).join("stills.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
                    // Pictures of stills that were removed.
                    for e in std::fs::read_dir(folder(&session)).into_iter().flatten().flatten() {
                        let id = e.path().file_stem().and_then(|n| n.to_str()).and_then(|n| n.parse::<u64>().ok());
                        if e.path().extension().is_some_and(|x| x == "png") && id.is_some_and(|id| !list.iter().any(|s| s.id == id)) {
                            std::fs::remove_file(e.path()).ok();
                        }
                    }
                    let mut out = vec![];
                    for s in list {
                        // A still without its picture is of no use.
                        if let Ok(f) = vv_engine::media_io::read_image(&file(&session, s.id), Some((320, 180)), Default::default()) {
                            out.push((s, to_image(&f)));
                        }
                    }
                    out
                })
                .await;
            this.update(cx, |s, cx| {
                s.loading = false;
                for (still, image) in found {
                    s.images.extend(image.map(|i| (still.id, i)));
                    s.list.push(still);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Writes the list. The pictures have files of their own.
    fn save(&self, cx: &mut Context<Self>) {
        let (list, dir) = (self.list.clone(), folder(&app(cx).read(cx).session));
        let done = cx
            .background_executor()
            .spawn(async move { vv_core::persist::write_atomic(&dir.join("stills.json"), &serde_json::to_vec_pretty(&list).unwrap_or_default()) });
        cx.spawn(async move |_, cx| {
            if let Err(e) = done.await {
                cx.update(|cx| commands::complain(format!("The list of kept frames could not be saved: {e}."), cx));
            }
        })
        .detach();
    }

    fn get(&self, id: u64) -> Option<&Still> {
        self.list.iter().find(|s| s.id == id)
    }

    fn rename(&mut self, id: u64, name: String, cx: &mut Context<Self>) {
        let name = name.trim().to_string();
        if let Some(s) = self.list.iter_mut().find(|s| s.id == id).filter(|_| !name.is_empty()) {
            s.name = name;
            self.save(cx);
            cx.notify();
        }
    }

    /// Takes a still out of the list. Its picture stays on the disk, so that this can be undone.
    fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(i) = self.list.iter().position(|s| s.id == id) else { return };
        let gone = self.list.remove(i);
        self.save(cx);
        cx.notify();
        let me = cx.entity();
        toast_with(
            ui::Tone::Info,
            format!("{} was removed.", gone.name),
            "Undo",
            move |_, cx| {
                me.update(cx, |s, cx| {
                    if s.get(gone.id).is_none() {
                        s.list.insert(i.min(s.list.len()), gone.clone());
                        s.save(cx);
                        cx.notify();
                    }
                })
            },
            cx,
        );
    }
}

/// Keeps the frame at the playhead.
pub fn grab(cx: &mut App) {
    let me = stills(cx);
    let state = app(cx);
    let s = state.read(cx);
    let clip = grade::targets(s).into_iter().next();
    let set = &s.sequence().settings;
    let (sequence, frame) = (s.project.active_sequence, s.playhead());
    let base = clip.as_ref().map_or_else(|| set.rate.timecode(frame), |c| crate::names::clip_name(&s.project, c));
    let base = std::path::Path::new(&base).file_stem().and_then(|n| n.to_str()).unwrap_or(&base).to_string();
    let still = Still {
        id: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
        name: next_name(&base, &me.read(cx).list),
        film: s.project.name.clone(),
        frame,
        grade: clip.map(|c| grade::copy(&c)).unwrap_or_default(),
    };
    let options = Options { scale: (LARGEST / set.width as f32).min(1.), draft: false, transparent: false, sdr_preview: true };
    let id = still.id;
    grade::work(
        cx,
        move |session| {
            let f = session.render_frame(sequence, frame, options);
            let path = file(session, id);
            std::fs::create_dir_all(folder(session)).map_err(|e| e.to_string())?;
            vv_engine::media_io::write_image(&path, &f).map_err(|e| e.to_string())?;
            let (w, h) = vv_engine::frame::Frame::fit_size(f.width(), f.height(), (320, 180));
            Ok::<_, String>(to_image(&f.resized(w, h)))
        },
        move |r, cx| match r {
            Ok(image) => me.update(cx, |s, cx| {
                s.images.extend(image.map(|i| (still.id, i)));
                s.list.insert(0, still);
                s.save(cx);
                cx.notify();
            }),
            Err(e) => commands::complain(format!("The frame could not be saved: {e}"), cx),
        },
    );
}

pub fn menu(id: u64, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    let all = stills(cx);
    let Some(still) = all.read(cx).get(id).cloned() else { return };
    let mut items: Vec<Item> = vec![];
    if compare::is_ready() {
        items.push(
            item("Split the picture with it", move |_, cx| compare::compare(cx).update(cx, |c, cx| c.toggle(compare::With::Still(id), cx)))
                .icon("layout-columns")
                .checked(compare::still_on(cx) == Some(id))
                .into(),
        );
    }
    items.push(item("Match clips to it", move |_, cx| matching::refer_to_still(id, cx)).icon("target").into());
    let stack = still.grade.clone();
    items.push(
        item("Use its colour settings", move |_, cx| {
            let stack = stack.clone();
            grade::slide("Use the colour of a kept frame", ui::Phase::Done, cx, move |c, _, _| grade::paste(&stack, c));
        })
        .icon("clipboard-plus")
        .off(still.grade.is_empty().then(|| "Its clip had no colour settings".into()))
        .into(),
    );
    items.push(Item::Line);
    let (list, now) = (all.clone(), still.name.clone());
    items.push(
        item("Rename", move |window, cx| {
            let list = list.clone();
            forms::ask("Rename the kept frame", "Name", &now, "Rename", window, cx, move |name, _, cx| list.update(cx, |s, cx| s.rename(id, name, cx)));
        })
        .icon("pencil")
        .into(),
    );
    items.push(
        item("Remove", move |_, cx| {
            if compare::still_on(cx) == Some(id) {
                compare::compare(cx).update(cx, |c, cx| c.stop(cx));
            }
            all.update(cx, |s, cx| s.remove(id, cx));
        })
        .icon("trash")
        .danger()
        .into(),
    );
    open_menu(Place::At(at), items, window, cx);
}

/// The kept stills with their names, for the list Looks.
pub fn names(cx: &App) -> Vec<(u64, SharedString)> {
    cx.try_global::<Shared>().map(|s| s.0.read(cx).list.iter().map(|s| (s.id, s.name.clone().into())).collect()).unwrap_or_default()
}

/// The small picture of a still.
pub fn image(id: u64, cx: &App) -> Option<Arc<RenderImage>> {
    cx.try_global::<Shared>()?.0.read(cx).images.get(&id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_count_up() {
        let s = |n: &str| Still { id: 1, name: n.into(), film: String::new(), frame: 0, grade: vec![] };
        assert_eq!(next_name("Pier", &[]), "Pier");
        assert_eq!(next_name("Pier", &[s("Pier"), s("Pier 2")]), "Pier 3");
    }

    #[test]
    fn a_still_survives_the_disk() {
        let s = Still { id: 7, name: "Pier".into(), film: "Harbour".into(), frame: 12, grade: vec![("color".into(), Default::default())] };
        assert_eq!(serde_json::from_slice::<Still>(&serde_json::to_vec(&s).unwrap()).unwrap(), s);
    }
}
