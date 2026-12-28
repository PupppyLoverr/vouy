//! "The built-in AI" in the settings: the connections a person has, and the form that sets one up with a key of their own.

use std::collections::HashSet;

use gpui::{AnyElement, App, AppContext, Context, Entity, ExternalPaths, FocusHandle, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_connect::ai::{Entry, Group, LinkOptions, ModelInfo, Next, Preset, SignIn, State, presets};

use super::super::{Sign, opened, opens, state};
use super::form::{self, Doing, Form, Place, Step, Typed};
use super::setup::{self, Setup, setup};
use super::{Links, called, links, stays, whereto};
use crate::commands::complain;
use crate::file_dialog::Want;
use crate::files;
use crate::state::{Page, app};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{Choose, InputEvent, Look, TextInput, Tone, answer, busy_line, button, command_key, dialog, field, focus_ring, h, icon, nth, number, peak_dot, scroll_area, search_field, section, select, spacer, tip, toast, v};

/// Width of the names in front of the controls.
const NAMES: f32 = 84.;

pub struct Own {
    links: Entity<Links>,
    setup: Entity<Setup>,
    /// The subject the fields belong to.
    id: u64,
    key: Entity<TextInput>,
    /// The key can be read while it is typed.
    plain: bool,
    name: Entity<TextInput>,
    address: Entity<TextInput>,
    search: Entity<TextInput>,
    open: HashSet<&'static str>,
    /// The form that was looked at last, and where its caret was to be.
    caret: (u64, Option<Place>),
    /// The one bright button. It has the keyboard when the field before it is done.
    next: FocusHandle,
    asked: bool,
}

/// A sentence of the page.
fn words(text: impl Into<SharedString>, dim: bool, cx: &App) -> gpui::Div {
    let t = Theme::get(cx);
    div().text_color(if dim { t.dim } else { t.text }).child(text.into())
}

/// A name in front of a control.
fn line(name: &'static str, control: impl IntoElement, cx: &App) -> gpui::Div {
    let s = Sizes::get(cx);
    h().w_full()
        .items_start()
        .gap(px(12.))
        .child(h().flex_none().w(px(NAMES)).h(s.h_field).text_color(Theme::get(cx).dim).child(name))
        .child(div().flex_1().min_w_0().child(control))
}

/// Words that line up with the controls.
fn below(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
    words(text, true, cx).pl(px(NAMES + 12.))
}

fn busy(f: &Form) -> Option<SharedString> {
    f.doing.is_some().then(|| "It is being tried now".into())
}

/// The state of a connection in the list, in a few words.
fn stands(e: &Entry) -> &'static str {
    if e.trouble.is_none() && e.reached() {
        if e.ready().is_ok() { "Connected" } else { "No budget yet" }
    } else {
        e.status()
    }
}

/// Puts the caret in a field.
fn write_in(field: &Entity<TextInput>, window: &mut Window, cx: &mut App) {
    window.focus(&gpui::Focusable::focus_handle(field.read(cx), cx), cx);
}

/// The hint of the name where the address gives one.
const OWN_NAME: &str = "The host, unless you give it a name";

impl Own {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (links, setup) = (links(cx), setup(cx));
        cx.observe(&links, |_, _, cx| cx.notify()).detach();
        cx.observe_in(&setup, window, |p, _, window, cx| {
            p.follow(window, cx);
            let now = p.setup.read(cx).form.as_ref().map_or((0, None), |f| (f.id, f.caret()));
            if std::mem::replace(&mut p.caret, now) != now {
                match now.1 {
                    Some(Place::Address) => write_in(&p.address, window, cx),
                    Some(Place::Key) => write_in(&p.key, window, cx),
                    Some(Place::Model) => write_in(&p.search, window, cx),
                    None => {}
                }
            }
            // The button was away while the service was asked.
            let busy = p.setup.read(cx).form.as_ref().is_some_and(|f| f.doing.is_some());
            if std::mem::replace(&mut p.asked, busy) && !busy && now.1.is_none() && !crate::ui::typing(window) {
                window.focus(&p.next, cx);
            }
            cx.notify();
        })
        .detach();
        let mut p = Self {
            links,
            setup,
            id: u64::MAX,
            key: Self::input("Paste your API key", true, "", window, cx),
            plain: false,
            name: Self::input("Its name in the list", false, "", window, cx),
            address: Self::input("", false, "", window, cx),
            search: Self::input("Search, or type a name", false, "", window, cx),
            open: HashSet::new(),
            caret: (0, None),
            next: cx.focus_handle(),
            asked: false,
        };
        p.setup.update(cx, |s, cx| {
            s.look(false, cx);
            s.from_before(cx);
        });
        p.follow(window, cx);
        p
    }

    fn input(hint: &str, masked: bool, text: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextInput> {
        let (hint, text) = (hint.to_owned(), text.to_owned());
        let e = cx.new(|cx| {
            let i = TextInput::new(hint, cx).with_text(text);
            if masked { i.masked() } else { i }
        });
        cx.subscribe_in(&e, window, |p: &mut Self, from, e: &InputEvent, window, cx| match e {
            InputEvent::Submit(_) if *from == p.search => {
                let typed = p.search.read(cx).text().to_owned();
                let list = p.setup.read(cx).form.as_ref().and_then(|f| f.models.clone()).unwrap_or_default();
                if let Some(name) = form::meant(&list, &typed) {
                    p.pick(&name, window, cx);
                }
            }
            InputEvent::Submit(_) => p.press(window, cx),
            InputEvent::Changed if *from == p.name => p.not_a_key(window, cx),
            _ => cx.notify(),
        })
        .detach();
        e
    }

    /// Makes the fields fit the subject of the form when it is another one.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.setup.read(cx).form.as_ref().map(|f| {
            let address = if f.asks_address() { f.entry.as_ref().map(|e| e.connection.address.clone()).or_else(|| f.preset.map(|p| p.connection.address.clone())).unwrap_or_default() } else { String::new() };
            let hint = f.preset.map(|p| if p.address_hint.is_empty() { p.connection.base() } else { p.address_hint.clone() }).unwrap_or_default();
            (f.id, address, hint, f.name(), f.entry.is_some(), f.preset.is_some_and(|p| p.needs_address() && p.address_form.is_empty()))
        });
        let id = now.as_ref().map_or(0, |n| n.0);
        if id == self.id {
            return;
        }
        self.id = id;
        self.plain = false;
        self.open.clear();
        self.key = Self::input("Paste your API key", true, "", window, cx);
        self.search = Self::input("Search, or type a name", false, "", window, cx);
        let Some((_, address, hint, name, kept, own)) = now else { return };
        self.address = Self::input(&hint, false, &address, window, cx);
        // An address of one's own is named by its host unless the person says more.
        let taken: Vec<String> = self.links.read(cx).list().iter().map(|e| e.connection.name.clone()).collect();
        let name = if kept { name } else if own { String::new() } else { setup::free_name(&name, &taken) };
        self.name = Self::input(if own { OWN_NAME } else { "Its name in the list" }, false, &name, window, cx);
    }

    /// A key that was pasted into the name goes to the field that hides it, or nowhere when a key is kept already.
    fn not_a_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.name.read(cx).text().trim().to_owned();
        if !form::is_like_a_key(&text) {
            return cx.notify();
        }
        // Another field, so that nothing of it stays in the history of this one.
        let own = self.setup.read(cx).form.as_ref().and_then(|f| f.preset).is_some_and(|p| p.needs_address() && p.address_form.is_empty());
        self.name = Self::input(if own { OWN_NAME } else { "Its name in the list" }, false, "", window, cx);
        let takes = self.setup.read(cx).form.as_ref().is_some_and(|f| f.takes_key() && (!f.has_key() || f.changing));
        if takes {
            self.key = Self::input("Paste your API key", true, &text, window, cx);
            self.plain = false;
            write_in(&self.key, window, cx);
        }
        toast(Tone::Info, if takes { "That looks like an API key, so it stands in the field for the key now." } else { "That looks like an API key, so it was taken out of the name." }, cx);
        cx.notify();
    }

    fn typed(&self, cx: &App) -> Typed {
        Typed { address: self.address.read(cx).text().trim().to_owned(), key: !self.key.read(cx).text().trim().is_empty() }
    }

    fn press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        let used = self.used(cx);
        let Some((step, enabled)) = self.setup.read(cx).form.as_ref().map(|f| {
            let step = f.step(&typed, used);
            (step, f.main(step, used, &typed.address).is_some_and(|m| m.1) && f.doing.is_none())
        }) else {
            return;
        };
        if !enabled {
            return;
        }
        let key = self.key.read(cx).text().trim().to_owned();
        let mut name = self.name.read(cx).text().trim().to_owned();
        if name.is_empty() {
            let taken: Vec<String> = self.links.read(cx).list().iter().map(|e| e.connection.name.clone()).collect();
            name = setup::free_name(&super::host(&typed.address), &taken);
        }
        self.setup.update(cx, |s, cx| s.press(&name, &typed.address, &key, cx));
        if step == Step::Ask && !key.is_empty() {
            // It is never shown again, not even as dots, and nothing of it stays in the history of the field.
            self.key = Self::input("Paste your API key", true, "", window, cx);
            self.plain = false;
        }
        window.focus(&self.next, cx);
    }

    fn pick(&mut self, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.setup.update(cx, |s, cx| s.edit(cx, |f| f.pick(model)));
        self.search.clone().update(cx, |i, cx| i.clear(cx));
        // The list goes away. Enter goes on with what comes next.
        window.focus(&self.next, cx);
    }

    fn used(&self, cx: &App) -> bool {
        self.setup.read(cx).form.as_ref().is_some_and(|f| f.entry.is_some() && self.links.read(cx).is_used(&f.name()))
    }

    fn flip(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if !self.open.remove(id) {
            self.open.insert(id);
        }
        cx.notify();
    }

    /// Takes a file that describes a connection. Nothing in it is tried by itself.
    fn link(paths: &[std::path::PathBuf], cx: &mut App) {
        let Some(path) = paths.first() else { return };
        let book = links(cx).read(cx).book().clone();
        let done = book.link(&path.display().to_string(), &LinkOptions::default());
        links(cx).update(cx, |l, cx| l.reload(cx));
        match done {
            Ok(e) => {
                setup(cx).update(cx, |s, cx| s.open(&e.connection.name, cx));
                if std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).is_some_and(|v| form::carries_a_key(&v)) {
                    let file = path.file_name().unwrap_or_default().to_string_lossy();
                    toast(Tone::Info, format!("The key is kept by the app now. It is also still in {file}, so take care who can read that file."), cx);
                }
            }
            Err(e) => complain(e.to_string(), cx),
        }
    }

    // The list

    fn row(&self, i: usize, e: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let name = e.connection.name.clone();
        let used = self.links.read(cx).is_used(&name);
        let open = self.setup.read(cx).is_open(&name);
        let fine = e.ready().is_ok() && e.trouble.is_none();
        // The list was read with a new key, so what an older key met says nothing any more.
        let listed = open && self.setup.read(cx).form.as_ref().is_some_and(|f| f.models.is_some() && f.found.as_ref().is_none_or(|x| x.state.is_none()));
        let wrong = !listed && (e.trouble.is_some() || (e.tried.is_some() && !e.reached()));
        let (flip, choose) = (name.clone(), name.clone());
        let under = match (e.connection.model.is_empty(), whereto(&e.connection)) {
            (false, _) => e.connection.model.clone(),
            (true, at) if at == name => "No model yet".into(),
            (true, at) => at,
        };
        let said = if used && fine { "Connected, in use" } else if listed && !e.reached() { "Not tried yet" } else { stands(e) };
        let sign = if wrong { Sign::Wrong } else if fine { Sign::Good } else { Sign::Quiet };
        let take = (!used && fine && !open).then(|| {
            button(nth("use", i as u64), "Use it").on_click(move |_, _, cx| {
                cx.stop_propagation();
                if let Err(why) = super::choose(&choose, cx) {
                    complain(why, cx);
                }
            })
        });
        let head = opens(
            nth("own", i as u64),
            name,
            under,
            open,
            h().flex_none().gap(px(8.)).children(take).child(state(said, sign, cx)),
            cx.listener(move |p, _, _, cx| p.setup.update(cx, |s, cx| if s.is_open(&flip) { s.close(cx) } else { s.open(&flip, cx) })),
            cx,
        );
        let body = open.then(|| self.form(cx)).flatten();
        v().child(head).children(body.map(|b| opened().child(b))).into_any_element()
    }

    /// Choosing a service, and the form of one that is not set up yet.
    fn add(&self, some: bool, cx: &mut Context<Self>) -> AnyElement {
        let form = self.setup.read(cx).form.as_ref().filter(|f| f.entry.is_none() || !some);
        let at = form.and_then(|f| f.preset).and_then(|p| presets().iter().position(|x| x.name() == p.name()));
        let setup = self.setup.clone();
        let choices = presets()
            .iter()
            .map(|p| Choose {
                label: p.name().to_owned().into(),
                group: Some(
                    match p.group {
                        Group::Cloud => "With your API key",
                        Group::ThisComputer => "On this computer",
                        Group::OwnAddress => "Your own address",
                    }
                    .into(),
                ),
                ..Default::default()
            })
            .collect();
        let pick = select("service", choices, at, move |i, _, cx| setup.update(cx, |s, cx| s.fresh(&presets()[i], cx))).placeholder("Choose a service").wide();
        let fresh = form.is_some();
        v().gap(px(8.))
            .py(px(8.))
            .child(
                h().gap(px(12.))
                    .child(div().flex_none().w(px(NAMES)).text_color(Theme::get(cx).dim).child(if some { "Add one" } else { "Service" }))
                    .child(div().w(px(280.)).child(pick)),
            )
            .when(fresh, |d| d.children(self.form(cx)))
            .into_any_element()
    }

    // The form

    fn form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.setup.read(cx).form.clone()?;
        let typed = self.typed(cx);
        let used = self.used(cx);
        let step = f.step(&typed, used);
        let busy = f.doing.is_some();
        let moves = f.found.as_ref().is_some_and(|x| x.next == Next::Address);
        let twin = f.entry.is_none() && self.links.read(cx).list().iter().any(|e| e.connection.name.eq_ignore_ascii_case(&f.name()));
        let about = f.preset.filter(|_| f.entry.is_none()).map(|p| [p.about.as_str(), p.note.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" "));
        let own = f.preset.is_some_and(|p| p.needs_address() && p.address_form.is_empty());
        let models = !f.is_app() && f.entry.is_some() && (f.models.is_some() || !f.model.is_empty());
        // With another address in the field, what the old one answered says nothing.
        let moved = f.moved(&typed);
        let answered = f.answered() && !busy && !moved;
        let above = !busy && models && f.found.as_ref().is_some_and(|x| x.next == Next::Model && x.state.is_some());
        Some(
            v().gap(px(10.))
                .children(about.filter(|a| !a.is_empty()).map(|a| below(a, cx)))
                .when(f.asks_address() || moves, |d| d.child(line("Address", field(&self.address), cx)))
                .when(f.entry.is_none() && (own || twin), |d| d.child(line("Name", field(&self.name), cx)))
                .when(f.takes_key(), |d| d.child(self.key_row(&f, &typed, cx)))
                .when(!f.takes_key() && !f.is_app(), |d| {
                    let said = f.key.as_ref().filter(|_| f.connection().is_some_and(|c| c.sign_in != SignIn::None)).map(|k| k.place.clone());
                    d.children(said.map(|s| line("API key", words(s, true, cx).pt(px(4.)), cx)))
                })
                // What is wrong with a model stands above the list to choose another from.
                .children(self.stands(&f, cx).filter(|_| above))
                .when(models, |d| d.child(self.model_row(&f, cx)))
                .when(answered && !f.is_app(), |d| d.child(self.budget_rows(&f, cx)))
                .children(self.stands(&f, cx).filter(|_| !above && (busy || !moved || !f.answered())))
                .children(self.main_row(&f, &typed, step, used, cx))
                .child(self.more(&f, &typed, answered, cx))
                .into_any_element(),
        )
    }

    fn key_row(&self, f: &Form, typed: &Typed, cx: &mut Context<Self>) -> AnyElement {
        let page = f.preset.map(|p| p.key_page.clone()).filter(|p| !p.is_empty());
        let get = |id: &'static str| page.clone().map(|url| button(id, "Get a key").icon("external-link").ghost().tip(format!("Opens {url}")).on_click(move |_, _, cx| cx.open_url(&url)));
        let name = "API key";
        if f.has_key() && !f.changing && !typed.key {
            let k = f.key.as_ref();
            let said = if k.is_some_and(|k| k.waiting) { "Saved on this computer. A model has to answer with it before it counts." } else { "Saved on this computer." };
            let also = k.filter(|k| !k.also_for.is_empty()).map(|k| format!("Also used by {}.", k.also_for.join(" and ")));
            // Where keys lie is said once, below the list.
            let usual = self.links.read(cx).book().store().backend();
            let place = k.map(|k| k.place.clone()).filter(|p| !p.is_empty() && *p != usual);
            let setup = self.setup.clone();
            let row = h()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().pt(px(4.)).child(words(said, false, cx)))
                .child(button("change-key", "Change").off(busy(f)).on_click(move |_, _, cx| setup.update(cx, |s, cx| s.edit(cx, |f| f.changing = true))));
            return line(name, v().gap(px(3.)).child(row).children([place, also].into_iter().flatten().map(|x| words(x, true, cx))), cx).into_any_element();
        }
        let back = f.has_key().then(|| {
            let (setup, key) = (self.setup.clone(), self.key.clone());
            button("keep-key", "Keep the old one").ghost().on_click(move |_, _, cx| {
                key.update(cx, |k, cx| k.clear(cx));
                setup.update(cx, |s, cx| s.edit(cx, |f| f.changing = false));
            })
        });
        let show = button("show-key", if self.plain { "Hide" } else { "Show" }).ghost().on_click(cx.listener(|p, _, window, cx| {
            p.plain = !p.plain;
            let text = p.key.read(cx).text().to_owned();
            p.key = Self::input("Paste your API key", !p.plain, &text, window, cx);
            write_in(&p.key, window, cx);
            cx.notify();
        }));
        let refused = f.found.as_ref().is_some_and(|x| x.next == Next::Key);
        let hint = (!f.needs_key() && !refused && !f.has_key()).then(|| words("Only if it needs one.", true, cx));
        let row = h()
            .gap(px(6.))
            .child(div().flex_1().min_w_0().child(if typed.key { field(&self.key).icon("key").trailing(show) } else { field(&self.key).icon("key") }))
            .children(back)
            .children(get("get-key"));
        line(name, v().gap(px(3.)).child(row).children(hint), cx).into_any_element()
    }

    fn model_row(&self, f: &Form, cx: &mut Context<Self>) -> AnyElement {
        if !f.picking && !f.model.is_empty() {
            let info = f.models.iter().flatten().find(|m| m.id == f.model).cloned();
            let said = info.map(|i| i.line()).or_else(|| f.entry.as_ref().filter(|e| e.connection.model == f.model).map(|e| ModelInfo { id: f.model.clone(), abilities: e.connection.abilities.clone(), prices: e.connection.prices.clone() }.line()));
            let setup = self.setup.clone();
            let row = h()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().pt(px(4.)).truncate().child(f.model.clone()))
                .child(button("change-model", "Change").off(busy(f)).on_click(move |_, _, cx| setup.update(cx, |s, cx| s.list_models(cx))));
            return line("Model", v().gap(px(3.)).child(row).children(said.filter(|s| !s.is_empty()).map(|s| words(s, true, cx))), cx).into_any_element();
        }
        let t = *Theme::get(cx);
        let typed = self.search.read(cx).text().trim().to_owned();
        let all = f.models.clone().unwrap_or_default();
        let (hits, more) = form::found(&all, &typed);
        let known = all.iter().any(|m| m.id == typed);
        let mut rows: Vec<AnyElement> = vec![];
        let (mut above, mut tall) = ("", 8.);
        let mut sorted: Vec<&ModelInfo> = hits;
        sorted.sort_by_key(|m| match m.fits() {
            Some(true) => 0,
            None => 1,
            Some(false) if !m.cannot_edit() => 2,
            Some(false) => 3,
        });
        for (i, m) in sorted.into_iter().enumerate() {
            let group = form::group(m);
            if group != above {
                above = group;
                tall += if i == 0 { 22. } else { 30. };
                rows.push(Sizes::get(cx).label.on(div()).px(px(8.)).pt(px(if i == 0 { 2. } else { 10. })).pb(px(3.)).text_color(t.faint).child(group).into_any_element());
            }
            // One that cannot use tools or reads too little cannot edit, so it cannot be taken.
            let off = m.cannot_edit();
            let id = m.id.clone();
            let said = m.line();
            // As high as its lines, and a list is as high as its rows until it has to scroll.
            tall += if said.is_empty() { 30. } else { 28. + 16. * (said.chars().count() as f32 / 74.).ceil() };
            rows.push(
                h().id(nth("model", i as u64))
                    .min_h(px(30.))
                    .px(px(8.))
                    .py(px(4.))
                    .gap(px(8.))
                    .rounded(R_BTN)
                    .child(
                        v().flex_1()
                            .min_w_0()
                            .child(div().truncate().text_color(if off { t.faint } else { t.text }).child(m.id.clone()))
                            .when(!said.is_empty(), |d| d.child(Sizes::get(cx).label.on(div()).line_height(px(16.)).text_color(if off { t.faint } else { t.dim }).child(said))),
                    )
                    .when(m.id == f.model, |d| d.child(icon("check", 14., t.text)))
                    .map(|d| {
                        if off {
                            let why = if m.abilities.tools == Some(false) { "It cannot use tools, so it cannot edit" } else { "It reads too little at once to edit" };
                            d.tooltip(tip(why, None))
                        } else {
                            d.hover(|s| s.bg(t.hover))
                                .tab_index(0)
                                .focus_visible(|s| s.shadow(focus_ring(t.focus)))
                                .on_click(cx.listener(move |p, _, window, cx| p.pick(&id, window, cx)))
                        }
                    })
                    .into_any_element(),
            );
        }
        if more > 0 {
            rows.push(words(format!("{more} more. Type a part of the name to find them."), true, cx).px(px(8.)).pt(px(6.)).into_any_element());
        }
        let own = (!typed.is_empty() && !known).then(|| {
            let name = typed.clone();
            button("typed-model", format!("Use the name \"{typed}\"")).wide().align_start().on_click(cx.listener(move |p, _, window, cx| p.pick(&name, window, cx)))
        });
        let none = all.is_empty().then(|| words("There is no list. Type the name of a model and press Enter.", true, cx));
        let nothing = (rows.is_empty() && !all.is_empty()).then(|| words("No name in the list has this in it.", true, cx).px(px(8.)));
        let list = v()
            .gap(px(6.))
            .child(search_field(&self.search))
            .children(none)
            .children(nothing)
            .when(!rows.is_empty(), |d| {
                d.child(div().h(px((tall + if more > 0 { 28. } else { 0. }).min(270.))).rounded(R_BTN).bg(t.pop).child(scroll_area("own-models").child(v().p(px(4.)).children(rows))))
            })
            .children(own);
        line("Model", list, cx).into_any_element()
    }

    fn budget_rows(&self, f: &Form, cx: &mut Context<Self>) -> AnyElement {
        let set = |act: fn(&mut Form, f64)| {
            let setup = self.setup.clone();
            move |x: f64, _, _: &mut Window, cx: &mut App| setup.update(cx, |s, cx| s.edit(cx, |f| act(f, x)))
        };
        let limits = self.open.contains("limits");
        let small = |text: &'static str, cx: &App| div().flex_none().text_color(Theme::get(cx).dim).child(text);
        let pair = |field: crate::ui::NumberField, name: &'static str, cx: &App| h().gap(px(8.)).child(field).child(small(name, cx));
        let money = f.prices.known() || f.money > 0.;
        let zero = "Zero sets no limit of that kind.";
        let rows = v()
            .gap(px(6.))
            .child(
                h().flex_wrap()
                    .min_h(px(30.))
                    .gap_x(px(16.))
                    .gap_y(px(6.))
                    .child(pair(number("own-tokens", f.tokens as f64).range(0., 1e10).step(10_000.).decimals(0).width(px(104.)).on_change(set(|f, x| f.tokens = x as u64)), "tokens", cx))
                    .when(money, |d| {
                        let unit = f.prices.currency().to_owned();
                        d.child(h().gap(px(8.)).child(number("own-money", f.money).range(0., 100_000.).step(0.5).decimals(2).width(px(84.)).on_change(set(|f, x| f.money = x))).child(div().text_color(Theme::get(cx).dim).child(unit)))
                    }),
            )
            .when(limits, |d| {
                d.child(
                    h().flex_wrap()
                        .gap_x(px(16.))
                        .gap_y(px(6.))
                        .child(pair(number("own-steps", f64::from(f.steps)).range(1., 10_000.).step(10.).decimals(0).width(px(84.)).on_change(set(|f, x| f.steps = x as u32)), "requests", cx))
                        .child(pair(number("own-minutes", f64::from(f.minutes)).range(1., 10_000.).step(5.).decimals(0).width(px(84.)).on_change(set(|f, x| f.minutes = x as u32)), "minutes", cx)),
                )
                .child(words("At these the job stops and asks you whether it goes on.", true, cx))
            })
            .child(
                h().gap(px(8.)).child(words(if f.stays() { "It runs on this computer, so this can stay at zero." } else { zero }, true, cx).flex_1().min_w_0()).child(
                    button("limits", if limits { "Fewer limits" } else { "More limits" }).ghost().on_click(cx.listener(|p, _, _, cx| p.flip("limits", cx))),
                ),
            )
            .children(f.at_most().map(|x| words(x, true, cx)));
        line("One job", rows, cx).into_any_element()
    }

    /// What goes on, or what the last step found, with the act that puts it right.
    fn stands(&self, f: &Form, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *Theme::get(cx);
        if let Some(doing) = f.doing {
            let setup = self.setup.clone();
            let text = match doing {
                Doing::Listing => format!("Asking {} for its models", f.name()),
                Doing::Trying => format!("Trying {}", f.name()),
            };
            return Some(
                h().pl(px(NAMES + 12.))
                    .gap(px(8.))
                    .child(busy_line(text, None, cx).flex_1().min_w_0())
                    .child(button("stop-trying", "Stop").on_click(move |_, _, cx| setup.update(cx, |s, cx| s.stop(cx))))
                    .into_any_element(),
            );
        }
        let found = f.found.as_ref()?;
        let good = found.state == Some(State::Answers) && f.answered();
        // Nothing is wrong when a model still has to be chosen.
        let calm = good || (found.state.is_none() && found.next == Next::Model) || found.state == Some(State::Stopped);
        let sign = if good { icon("check", 16., t.text).into_any_element() } else if calm { icon("info", 14., t.dim).into_any_element() } else { peak_dot(cx).mt(px(4.)).into_any_element() };
        let title = match found.state {
            Some(State::Answers) if good => Some("Connected"),
            Some(s) if !calm => Some(s.words()),
            _ => None,
        };
        // Too many requests is told with its wait already.
        let wait = found.wait.filter(|_| found.state != Some(State::TooMany)).map(|s| format!("It asks to wait {s} {}.", if s == 1 { "second" } else { "seconds" }));
        let page = f.preset.map(|p| p.key_page.clone()).filter(|p| !p.is_empty() && found.next == Next::Service);
        Some(
            h().pl(px(NAMES + 12.))
                .items_start()
                .gap(px(8.))
                .child(div().flex_none().w(px(16.)).pt(px(1.)).flex().justify_center().child(sign))
                .child(
                    v().flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .children(title.map(|x| words(x, false, cx)))
                        .child(words(found.said.clone(), good || calm, cx))
                        .children(wait.map(|w| words(w, true, cx)))
                        .children(page.map(|url| h().pt(px(4.)).child(button("service-page", format!("Open the page of {}", f.name())).icon("external-link").on_click(move |_, _, cx| cx.open_url(&url))))),
                )
                .into_any_element(),
        )
    }

    fn main_row(&self, f: &Form, typed: &Typed, step: Step, used: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if f.doing.is_some() {
            return None;
        }
        let kept = f.entry.as_ref().map(|e| e.connection.name.clone());
        let main = f.main(step, used, &typed.address);
        let ready = f.entry.as_ref().is_some_and(|e| used && e.ready().is_ok() && e.trouble.is_none()) && step == Step::Done;
        let again = f.answered() && !matches!(step, Step::Ask | Step::Try);
        // A request needs a film, so on the start page the way there is told and not offered.
        let film = app(cx).read(cx).page == Page::Editor;
        let how = (ready && !film).then(|| {
            let keys = command_key("view.palette", cx).map(|k| format!(" ({k})")).unwrap_or_default();
            format!("Open or make a film, then write what it should do into the field below{keys}.")
        });
        Some(
            v().pl(px(NAMES + 12.))
                .gap(px(6.))
                .child(
                    h().flex_wrap()
                        .gap(px(6.))
                        .children(main.as_ref().map(|(label, on, why)| button("own-main", *label).focus(&self.next).primary().off((!on).then(|| why.clone().into())).on_click(cx.listener(|p, _, window, cx| p.press(window, cx)))))
                        .when(ready && film, |d| d.child(button("ask-it", "Ask it something").on_click(|_, window, cx| {
                            crate::asks::settings::close(window, cx);
                            super::super::super::assistant::write(None, window, cx);
                        })))
                        .when(again, |d| {
                            let setup = self.setup.clone();
                            d.child(button("again", "Try it again").ghost().tip("Sends a few short messages to see that it still answers").on_click(move |_, _, cx| setup.update(cx, |s, cx| s.again(cx))))
                        })
                        .child(spacer())
                        .children(kept.map(|name| {
                            let name = name.clone();
                            button("remove", "Remove").ghost().on_click(move |_, window, cx| ask_remove(&name, window, cx))
                        })),
                )
                .children(main.map(|m| words(m.2, true, cx)))
                .children(how.map(|w| words(w, true, cx)))
                .into_any_element(),
        )
    }

    /// What is sent, and what it costs. Both open with a click.
    fn more(&self, f: &Form, typed: &Typed, answered: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(c) = f.aimed(&typed.address) else { return div().into_any_element() };
        let to = if c.base().is_empty() && !f.is_app() { "the address you enter".to_owned() } else { whereto(&c) };
        let here = stays(&c);
        let sent = self.open.contains("sent").then(|| {
            let mut list = vec![
                format!("Everything goes to {to} and to nobody else. V-O-U-Y VIDEO has no server of its own in between."),
                "Sent are: what you write, the instructions and the tools of the AI, what the tools answer about the film (names, times, words that are spoken), and small pictures of the frames the AI asks to see.".to_owned(),
                "Whole files of footage and sound are not sent.".to_owned(),
            ];
            if !here {
                list.push(format!("What {} does with it is written in its own terms.", c.name));
            }
            list.extend(f.preset.map(|p| p.note.clone()).filter(|n| !n.is_empty() && f.entry.is_some()));
            v().gap(px(6.)).children(list.into_iter().map(|x| words(x, true, cx)))
        });
        let costs = self.open.contains("costs").then(|| {
            let price = |output: bool, cx: &mut Context<Self>| {
                let setup = self.setup.clone();
                let now = if output { f.prices.output } else { f.prices.input };
                h().gap(px(8.))
                    .child(number(if output { "price-out" } else { "price-in" }, now.unwrap_or(0.)).range(0., 10_000.).step(0.1).decimals(2).width(px(84.)).on_change(move |x, _, _, cx| setup.update(cx, |s, cx| s.edit(cx, |f| f.price(output, x)))))
                    .child(words(if output { "written" } else { "read" }, true, cx))
            };
            let source = match (f.prices.known(), f.prices.source.as_str()) {
                (false, _) => "The prices are not known. Enter them from the page of the service, or leave them. The cost then shows as unknown.".to_owned(),
                (true, "you") => "These are the prices you entered.".into(),
                (true, s) => format!("These prices come from {}. They can change.", if s.is_empty() { "the service" } else { s }),
            };
            let free = f.preset.map(|p| p.free.clone()).filter(|x| !x.text.is_empty()).map(|x| if x.read_on.is_empty() { x.text } else { format!("{} Read on {}.", x.text, x.read_on) });
            v().gap(px(6.))
                .child(words(if here { "It runs on this computer. Nobody is paid.".to_owned() } else { format!("{} charges you directly, for what goes in and what comes out. V-O-U-Y VIDEO takes nothing.", c.name) }, true, cx))
                .children(free.map(|x| words(x, true, cx)))
                .when(!here && f.entry.is_some(), |d| {
                    let (read, written) = (price(false, cx), price(true, cx));
                    d.child(words(source, true, cx)).child(h().gap(px(16.)).child(read).child(written).child(words(format!("{} for a million tokens", f.prices.currency()), true, cx)))
                })
                .when(answered && !here, |d| d.child(words("Each answer of the AI is a request that carries the whole talk, so a long talk costs more with each step.", true, cx)))
        });
        let me = cx.entity();
        let part = |id: &'static str, name: &'static str, body: Option<gpui::Div>| {
            let me = me.clone();
            section(id, name).open(body.is_some()).on_toggle(move |_, _, cx| me.update(cx, |p, cx| p.flip(id, cx))).children(body.map(|b| b.pl(px(18.)).pb(px(6.))))
        };
        v().pl(px(NAMES + 12.)).child(part("sent", "What is sent", sent).first()).when(!f.is_app(), |d| d.child(part("costs", "What it costs", costs).first())).into_any_element()
    }
}

/// Asks once before a connection goes, and says what becomes of its key.
fn ask_remove(name: &str, window: &mut Window, cx: &mut App) {
    let key = links(cx).read(cx).book().key(name).ok();
    let text = match key {
        Some(k) if !k.also_for.is_empty() => format!("Its API key stays, because it is also used by {}.", k.also_for.join(" and ")),
        Some(k) if k.kept || k.waiting => format!("Its API key is deleted from this computer. It stays valid at {name} until you delete it there."),
        _ => "It has no API key here.".into(),
    };
    let gone = name.to_owned();
    let answers = vec![answer("Cancel", Look::Soft, |_, _| {}), answer("Remove", Look::Danger, move |_, cx| setup(cx).update(cx, |s, cx| s.remove(&gone, cx)))];
    dialog(format!("Remove {name}?"), text, answers, window, cx);
}

impl Render for Own {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let l = self.links.read(cx);
        let list: Vec<Entry> = l.list().to_vec();
        let problem = l.problem().map(str::to_owned);
        let any = !list.is_empty();
        let now = l.answers().map(|e| (called(e), e.ready().is_ok() && e.trouble.is_none()));
        let store = l.book().store().clone();
        let s = self.setup.read(cx);
        let looking = s.looking;
        let answered = s.form.as_ref().is_some_and(|f| f.answered());
        let open_form = s.form.is_some();
        let open: Option<&'static Preset> = s.form.as_ref().filter(|f| f.entry.is_none()).and_then(|f| f.preset);
        let offers: Vec<setup::Here> = setup::offers(&s.here, &list).into_iter().filter(|h| open.is_none_or(|p| p.name() != h.preset.name())).cloned().collect();
        let mut rows: Vec<AnyElement> = list.iter().enumerate().map(|(i, e)| self.row(i, e, cx)).collect();
        rows.push(self.add(any, cx));
        let intro = match &now {
            Some((name, true)) => format!("It answers what you ask in the field below. It works with {name}."),
            Some((name, false)) => format!("{name} cannot answer now. The row below says why."),
            // The step that is left stands in the form below.
            None if answered => "It answers. Press \"Use it\" below, and it takes your requests.".into(),
            None if any && open_form => "Fill in the form below and try it. Then the AI is ready.".into(),
            None if any => "None of these is in use. Open one and try it.".into(),
            None => "The built-in AI needs a model. Choose a service and paste its key. You pay the service for what you use, and nothing is sent before you try it.".into(),
        };
        let setup = self.setup.clone();
        v().id("own-keys")
            .gap(px(4.))
            .rounded(R_BTN)
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(t.raise))
            .on_drop(|paths: &ExternalPaths, _, cx| Self::link(paths.paths(), cx))
            .child(words(intro, true, cx))
            .children(problem.map(|p| h().items_start().gap(px(8.)).child(peak_dot(cx).mt(px(4.))).child(words(p, false, cx).flex_1().min_w_0())))
            .children(rows)
            .children(offers.into_iter().enumerate().map(|(i, x)| {
                let setup = setup.clone();
                let models = match x.models {
                    0 => "no model yet".to_owned(),
                    1 => "one model".into(),
                    n => format!("{n} models"),
                };
                h().min_h(Sizes::get(cx).h_row)
                    .gap(px(12.))
                    .child(words(format!("{} answers on this computer, with {models}. It needs no key.", x.preset.name()), false, cx).flex_1().min_w_0())
                    .child(button(nth("offer", i as u64), "Set it up").on_click(move |_, _, cx| setup.update(cx, |s, cx| {
                        // It is on this computer and needs no key, so its models can be shown at once.
                        s.fresh(x.preset, cx);
                        s.press("", &x.preset.connection.address, "", cx)
                    })))
            }))
            .child(
                h().flex_wrap()
                    .gap(px(8.))
                    .py(px(4.))
                    .child(button("link-file", "Open a link file").tip("A file that describes a connection. It can also be dropped here").on_click(|_, window, cx| {
                        files::pick(Want::file("A file that describes a connection", vec!["json"]), window, cx, |paths, _, cx| Self::link(&paths, cx));
                    }))
                    .child(button("look-again", if looking { "Looking" } else { "Look for programs on this computer" }).off(looking.then(|| "It is looking already".into())).on_click(cx.listener(|p, _, _, cx| {
                        p.setup.update(cx, |s, cx| s.look(true, cx));
                    }))),
            )
            .child(words(store.backend(), true, cx))
            .children(store.problem().map(|p| words(p, false, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_what_was_reached_reads_as_connected() {
        let entry = |v: serde_json::Value| -> Entry {
            let mut all = json!({"name": "A", "protocol": "chat_completions", "address": "https://a.example/v1", "model": "m", "origin": "person"});
            all.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
            serde_json::from_value(all).unwrap()
        };
        let good = json!({"at": 1, "state": "answers", "said": "It answers."});
        assert_eq!(stands(&entry(json!({}))), "Not tried yet");
        assert_eq!(stands(&entry(json!({"tried": good}))), "No budget yet");
        assert_eq!(stands(&entry(json!({"tried": good, "budget": {"tokens": 5}}))), "Connected");
        let bad = json!({"at": 2, "state": "no_money", "said": "No credit is left."});
        assert_eq!(stands(&entry(json!({"tried": good, "budget": {"tokens": 5}, "trouble": bad}))), "No credit left");
    }
}
