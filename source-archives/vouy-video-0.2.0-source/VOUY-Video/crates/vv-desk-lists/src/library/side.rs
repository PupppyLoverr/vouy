//! The right side while the library is open: the words of a title, what is known about the chosen thing, and the button
//! that adds it.

use std::path::Path;
use std::time::Duration;

use gpui::{AnyElement, App, AppContext, Context, Entity, IntoElement, Render, SharedString, Task, Window, div, prelude::*, px};
use vv_core::Value;
use vv_engine::library;
use vv_engine::library::recipes::{Origin, Way};

use super::ears::ears;
use super::things::{Part, Thing, key_name, licence};
use super::{Current, Library, current};
use crate::names::length_name;
use crate::stars;
use crate::theme::{Sizes, Theme};
use crate::ui::{
    Choose, InputEvent, Phase, Scroller, TextInput, button, color_field, field, h, placeholder, property_row, scroll_area, select, to_hex, toggle, v,
};

enum Slot {
    Words(Entity<TextInput>),
    Colour([f32; 4]),
}

/// The words and colours of one title or template.
struct Form {
    id: String,
    slots: Vec<(String, String, Slot)>,
}

pub struct Side {
    of: Option<Entity<Library>>,
    form: Option<Form>,
    wait: Option<Task<()>>,
    scroller: Scroller,
}

/// The line under the name.
pub fn line(t: &Thing) -> String {
    let part = match t.part() {
        Part::Music => "Music",
        Part::Sounds => "Sound",
        Part::Titles => "Title",
        Part::Templates => "Template",
        Part::Recipes => "Recipe",
        Part::Own => "Own file",
    };
    match t {
        Thing::File(p) if t.part() == Part::Sounds => format!("Own sound, {}", p.file_name().unwrap_or_default().to_string_lossy()),
        Thing::File(p) => format!("{part}, {}", p.file_name().unwrap_or_default().to_string_lossy()),
        _ if t.words() == part || t.words().is_empty() => part.into(),
        _ => format!("{part}, {}", t.words().to_lowercase()),
    }
}

/// What is known about a thing. `heard` is its length and tempo once it was read.
pub fn facts(t: &Thing, heard: Option<(f64, Option<f64>)>) -> Vec<(&'static str, String)> {
    let mut out = vec![];
    let long = match t {
        Thing::Sound(a) => a.seconds.or(heard.map(|h| h.0)),
        Thing::Made(e) => e.seconds,
        Thing::Recipe(r) => {
            let needs = if r.needs.is_empty() { "Nothing".into() } else { r.needs.join(", ") };
            out.push(("Needs", needs));
            if r.way() != Way::Words {
                out.push(("Length", format!("{}, up to {}", length_name(r.seconds[1]), length_name(r.seconds[2]))));
            }
            None
        }
        Thing::File(_) => heard.map(|h| h.0),
    };
    if let Some(s) = long {
        out.push(("Length", if s < 10. { format!("{s:.1} s") } else { length_name(s) }));
    }
    if let Thing::Sound(a) = t {
        let spec = library::music_spec(&a.id);
        if let Some(k) = spec.as_ref().and_then(|m| m.key) {
            out.push(("Key", key_name(k).into()));
        }
        if let Some(b) = heard.and_then(|h| h.1).or(spec.and_then(|m| m.bpm)) {
            out.push(("Speed", format!("{b:.0} beats a minute")));
        }
    }
    let credit = match t {
        Thing::Sound(a) => Some(&a.credit),
        Thing::Made(e) => library::asset(&e.id).map(|a| &a.credit),
        Thing::Recipe(_) => None,
        Thing::File(p) => {
            out.push(("Folder", p.parent().map(|d| d.display().to_string()).unwrap_or_default()));
            None
        }
    };
    if let Some(c) = credit {
        out.push(("Made by", c.author.clone()));
        out.push(("Licence", licence(&c.license)));
    }
    out
}

impl Side {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        // The library is made after this side, and says so.
        cx.observe_global::<Current>(|_, cx| cx.notify()).detach();
        Self { of: None, form: None, wait: None, scroller: Scroller::new() }
    }

    fn library(&mut self, cx: &mut Context<Self>) -> Option<Entity<Library>> {
        let now = current(cx);
        if self.of != now {
            if let Some(l) = &now {
                cx.observe(l, |_, _, cx| cx.notify()).detach();
            }
            self.of = now.clone();
        }
        now
    }

    fn form(&mut self, id: &str, library: &Entity<Library>, cx: &mut Context<Self>) {
        if self.form.as_ref().is_some_and(|f| f.id == id) {
            return;
        }
        let typed = library.read(cx).values_of(id);
        let slots = library::fields(id)
            .into_iter()
            .map(|(key, label, text)| {
                let text = typed.iter().find(|v| v.0 == key).map_or(text, |v| v.1.clone());
                let slot = if key.starts_with("color") {
                    Slot::Colour(Value::from(text.as_str()).color())
                } else {
                    let many = text.contains('\n') || label.contains("line");
                    let input = cx.new(|cx| {
                        let i = TextInput::new(label.clone(), cx);
                        if many { i.multiline().rows(4).with_text(text) } else { i.with_text(text) }
                    });
                    cx.subscribe(&input, |s: &mut Self, _, e: &InputEvent, cx| match e {
                        InputEvent::Changed => s.later(cx),
                        InputEvent::Submit(_) | InputEvent::Cancel => s.leave(cx),
                    })
                    .detach();
                    Slot::Words(input)
                };
                (key, label, slot)
            })
            .collect();
        self.form = Some(Form { id: id.into(), slots });
        self.scroller = Scroller::new();
    }

    /// Enter in a field: back to the thing itself, so that the next Enter adds it.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.tell(cx);
        let (Some(l), Some(w)) = (self.of.clone(), cx.active_window()) else { return };
        cx.defer(move |cx| {
            w.update(cx, |_, window, cx| window.focus(&l.read(cx).desk.focus.clone(), cx)).ok();
        });
    }

    /// Waits for a pause in typing before the card is drawn with the new words.
    fn later(&mut self, cx: &mut Context<Self>) {
        self.wait = Some(cx.spawn(async move |me, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            me.update(cx, |s, cx| s.tell(cx)).ok();
        }));
    }

    fn tell(&mut self, cx: &mut Context<Self>) {
        self.wait = None;
        let (Some(l), Some(f)) = (self.of.clone(), &self.form) else { return };
        let values = f
            .slots
            .iter()
            .map(|(k, _, s)| {
                let v = match s {
                    Slot::Words(i) => i.read(cx).text().to_string(),
                    Slot::Colour(c) => to_hex(*c),
                };
                (k.clone(), v)
            })
            .collect::<Vec<_>>();
        let id = f.id.clone();
        if l.read(cx).values_of(&id) != values {
            l.update(cx, |l, cx| l.set_values(&id, values, cx));
        }
    }

    fn fields(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(f) = &self.form else { return vec![] };
        let me = cx.entity();
        let row = |(i, (key, label, slot)): (usize, &(String, String, Slot))| {
            let r = property_row(SharedString::from(key.clone()), label.clone());
            match slot {
                Slot::Words(input) => r.value(field(input)).above().into_any_element(),
                Slot::Colour(c) => {
                    let me = me.clone();
                    let edit = move |c: [f32; 4], p: Phase, _: &mut Window, cx: &mut App| {
                        me.update(cx, |s, cx| {
                            if let Some(f) = &mut s.form {
                                f.slots[i].2 = Slot::Colour(c);
                            }
                            if p == Phase::Done { s.tell(cx) } else { s.later(cx) }
                            cx.notify();
                        })
                    };
                    r.value(color_field(SharedString::from(format!("{key} field")), *c, edit)).into_any_element()
                }
            }
        };
        f.slots.iter().enumerate().map(row).collect()
    }
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let Some(l) = self.library(cx) else { return div().size_full() };
        let Some(thing) = l.read(cx).chosen().cloned() else {
            return div().size_full().child(placeholder("Choose something to see what it is.", None, cx));
        };
        let key = thing.key();
        match &thing {
            Thing::Made(e) => self.form(&e.id, &l, cx),
            _ => self.form = None,
        }
        if l.read(cx).fill_in {
            l.update(cx, |l, _| l.fill_in = false);
            if let Some(Slot::Words(i)) = self.form.as_ref().and_then(|f| f.slots.first()).map(|s| &s.2) {
                let i = i.clone();
                window.defer(cx, move |window, cx| i.update(cx, |i, cx| i.focus_all(window, cx)));
            }
        }
        let heard = thing.part().heard().then(|| ears(cx).update(cx, |e, cx| e.heard(&key, cx))).flatten().map(|h| (h.seconds, h.bpm));
        let value = |text: SharedString| z.body.on(div()).truncate().text_color(t.text).child(text);
        let mut facts: Vec<AnyElement> = facts(&thing, heard).into_iter().map(|(name, what)| property_row(name, name).value(value(what.into())).into_any_element()).collect();
        if let Thing::Sound(a) = &thing
            && let Some(about) = library::about(&a.id)
        {
            facts.insert(0, z.body.on(div()).pb(px(6.)).text_color(t.dim).child(about).into_any_element());
        }
        if let Thing::Recipe(r) = &thing {
            facts.insert(0, z.body.on(div()).pb(px(6.)).text_color(t.dim).child(r.about.clone()).into_any_element());
        }
        let template = thing.part() == Part::Templates;
        let where_to = template.then(|| {
            let l = l.clone();
            let on = l.read(cx).alone as usize;
            property_row("where", "Put it").value(select("where", vec![Choose::from("Into this film"), Choose::from("On its own")], Some(on), move |i, _, cx| {
                l.update(cx, |l, cx| {
                    l.alone = i == 1;
                    cx.notify()
                })
            }))
        });
        let (liked, star) = (l.read(cx).liked.contains(&key), key.clone());
        let favourite = property_row("favourite", "Favourite").value(toggle("favourite", liked).on_change(move |_, _, cx| stars::turn(&star, cx)));
        let (add, what) = (l.clone(), thing.clone());
        let gone = matches!(&thing, Thing::File(p) if !p.is_file());
        let act = button("add", if thing.part() == Part::Recipes { "Make a film" } else { "Add at the playhead" })
            .primary()
            .key("Enter")
            .off(gone.then(|| "The file is not there any more".into()))
            .on_click(move |_, _, cx| add.update(cx, |l, cx| l.put(&what, cx)));
        let more: Option<AnyElement> = match &thing {
            Thing::File(p) => {
                let (show, drop, l) = (p.clone(), p.clone(), l.clone());
                Some(
                    h().gap(px(4.))
                        .child(button("show", "Show in folder").ghost().off(gone.then(|| "The file is not there any more".into())).on_click(move |_, _, cx| cx.reveal_path(Path::new(&show))))
                        .child(button("drop", "Remove").ghost().tip("Remove it from the library. The file stays.").on_click(move |_, _, cx| l.update(cx, |l, cx| l.drop_own(&drop, cx))))
                        .into_any_element(),
                )
            }
            Thing::Sound(_) => {
                let used = l.read(cx).used.1.contains(&key);
                used.then(|| button("credits", "Copy the credits").ghost().command("library.credits").into_any_element())
            }
            Thing::Recipe(r) => match &r.origin {
                Origin::Own(p) => {
                    let p = p.clone();
                    Some(button("show-recipe", "Show in folder").ghost().on_click(move |_, _, cx| cx.reveal_path(&p)).into_any_element())
                }
                Origin::BuiltIn => None,
            },
            Thing::Made(_) => template
                .then(|| z.label.on(div()).text_color(t.dim).child("Files that are chosen in Footage are used for its pictures.").into_any_element()),
        };
        let has_fields = self.form.as_ref().is_some_and(|f| !f.slots.is_empty());
        let body = v()
            .w_full()
            .pr(px(8.))
            .pb(px(8.))
            .children(self.fields(cx))
            .children(where_to)
            .when(has_fields, |d| d.child(div().my(z.gap_rows).h(px(1.)).bg(t.line)))
            .children(facts)
            .child(favourite)
            .children(more.map(|m| div().pt(px(6.)).child(m)));
        // The main button stays in sight, however much there is to fill in.
        v().size_full()
            .child(div().flex_initial().min_h_0().mr(px(-8.)).flex().flex_col().child(scroll_area("library-side").track(&self.scroller).on(t.stage).child(body)))
            .child(h().flex_none().pt(px(8.)).child(act))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_thing_says_what_it_knows() {
        let music = library::assets().iter().find(|a| a.kind == library::Kind::Music).unwrap();
        let of = |f: &[(&str, String)], n: &str| f.iter().find(|x| x.0 == n).map(|x| x.1.clone());
        let f = facts(&Thing::Sound(music), Some((42., Some(72.))));
        assert_eq!(of(&f, "Speed").as_deref(), Some("72 beats a minute"));
        assert!(of(&f, "Key").is_some() && of(&f, "Licence").is_some());
        let f = facts(&Thing::File(PathBuf::from("/x/own/sting.wav")), None);
        assert_eq!(f, [("Folder", "/x/own".to_string())]);
        assert_eq!(line(&Thing::File(PathBuf::from("/x/own/sting.wav"))), "Own sound, sting.wav");
    }
}
