use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, KeyDownEvent, KeyUpEvent, ParentElement, Pixels, Point, ScrollStrategy, SharedString, Styled, Subscription, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list};

use crate::app::VouyApp;
use crate::config::{self, CustomProvider, Kind, PROTOCOLS, Provider};
use crate::i18n::tr;
use crate::model_catalog::{self, Live};
use crate::theme::Theme;
use crate::ui::text_input::{InputEvent, PickDown, PickEnter, PickUp, TextInput};
use crate::ui::{button, field, icon, menu_row, pick_box, spacer, spinner, toggle};

const ROW: f32 = 28.;
const MOST_ROWS: f32 = 6.5;

#[derive(Clone, Copy, PartialEq)]
enum Check {
    Find,
    Test,
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Model(String),
    Add(Vec<String>),
}

#[derive(Debug, PartialEq)]
enum Typed {
    Clear,
    Keep,
    Done,
}

#[derive(Default)]
struct Models {
    chosen: Vec<String>,
    on_top: Vec<String>,
    found: Vec<String>,
    at: Option<usize>,
    switched: bool,
}

fn typed_ids(typed: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    typed.split(|c: char| c == ',' || c.is_whitespace()).filter(|id| config::valid_model_id(id) && seen.insert(*id)).map(str::to_string).collect()
}

impl Models {
    fn has(&self, id: &str) -> bool {
        self.chosen.iter().any(|m| m == id)
    }

    fn missing(&self, typed: &str) -> Vec<String> {
        typed_ids(typed).into_iter().filter(|id| !self.has(id)).collect()
    }

    fn rows(&self, typed: &str) -> Vec<Row> {
        let query = typed.trim().to_lowercase();
        let on_top: HashSet<&String> = self.on_top.iter().collect();
        let listed: Vec<&String> = self.on_top.iter().chain(self.found.iter().filter(|id| !on_top.contains(id))).collect();
        let mut rows: Vec<Row> = listed.iter().filter(|id| id.to_lowercase().contains(&query)).map(|id| Row::Model(id.to_string())).collect();
        let missing = self.missing(typed);
        if missing.len() > 1 || missing.iter().any(|id| rows.is_empty() || !listed.contains(&id)) {
            rows.push(Row::Add(missing));
        }
        rows
    }

    fn aim(&self, rows: &[Row], typed: &str) -> Option<usize> {
        if let Some(at) = self.at.filter(|_| !rows.is_empty()) {
            return Some(at.min(rows.len() - 1));
        }
        let typed = typed.trim();
        if typed.is_empty() {
            return None;
        }
        if let Some(exact) = rows.iter().position(|r| matches!(r, Row::Model(id) if id == typed)) {
            return (!self.has(typed)).then_some(exact);
        }
        let open = rows.iter().position(|r| matches!(r, Row::Model(id) if !self.has(id))).filter(|_| !self.found.is_empty());
        open.or_else(|| rows.iter().position(|r| matches!(r, Row::Add(_))))
    }

    fn flip(&mut self, id: &str) {
        self.switched = true;
        match self.chosen.iter().position(|m| m == id) {
            Some(at) => {
                self.chosen.remove(at);
            }
            None => self.chosen.push(id.to_string()),
        }
    }

    fn add(&mut self, ids: &[String]) {
        for id in ids {
            if !self.has(id) {
                self.chosen.push(id.clone());
            }
        }
        self.settle();
    }

    fn settle(&mut self) {
        self.on_top = self.chosen.clone();
        self.at = None;
    }

    fn typed_anew(&mut self) {
        self.settle();
        self.switched = false;
    }

    fn step(&mut self, typed: &str, down: bool) -> Option<usize> {
        let rows = self.rows(typed);
        let last = rows.len().checked_sub(1)?;
        self.at = Some(match (self.aim(&rows, typed), down) {
            (None, true) => 0,
            (None, false) => last,
            (Some(at), true) => if at == last { 0 } else { at + 1 },
            (Some(at), false) => if at == 0 { last } else { at - 1 },
        });
        self.at
    }

    fn enter(&mut self, typed: &str) -> Typed {
        let rows = self.rows(typed);
        match self.aim(&rows, typed).map(|at| &rows[at]) {
            Some(Row::Add(ids)) => {
                self.add(ids);
                Typed::Clear
            }
            Some(Row::Model(id)) => {
                self.flip(id);
                if self.at.is_some() { Typed::Keep } else { Typed::Clear }
            }
            None if typed.trim().is_empty() => Typed::Done,
            None => Typed::Clear,
        }
    }

    fn may_be_a_search(&self, typed: &str) -> bool {
        let rows = self.rows(typed);
        let whole = |id: &String| rows.contains(&Row::Model(id.clone()));
        !self.left_in_field(typed).iter().all(whole) && rows.iter().any(|row| matches!(row, Row::Model(_)))
    }

    fn left_in_field(&self, typed: &str) -> Vec<String> {
        if self.switched {
            return vec![];
        }
        let missing = self.missing(typed);
        let rows = self.rows(typed);
        let exact = |row: &Row| matches!(row, Row::Model(id) if missing.contains(id));
        let filters = !self.found.is_empty() && rows.iter().any(|r| matches!(r, Row::Model(_)));
        if filters && !rows.iter().any(exact) { vec![] } else { missing }
    }
}

struct Before {
    protocol: usize,
    needs_key: bool,
    key_from_env: bool,
    key_hint: Option<String>,
    address: String,
    models: Vec<String>,
}

pub struct Form {
    pub open: bool,
    editing: Option<String>,
    before: Option<Before>,
    in_use: Option<String>,
    protocol: usize,
    needs_key: bool,
    models: Models,
    address: String,
    checking: Option<Check>,
    round: u64,
    status: Option<(bool, String)>,
    connected: bool,
    limits: Vec<(String, &'static str)>,
    enter_held: bool,
    place: Option<Point<Pixels>>,
    list: UniformListScrollHandle,
    name: Entity<TextInput>,
    url: Entity<TextInput>,
    key: Entity<TextInput>,
    model: Entity<TextInput>,
}

impl Form {
    pub fn new(cx: &mut Context<VouyApp>) -> (Self, Vec<Subscription>) {
        let name = cx.new(|cx| TextInput::new("openrouter", cx).tab_stop().submits_empty());
        let url = cx.new(|cx| TextInput::new("http(s)://api.example.com/v1", cx).tab_stop().submits_empty());
        let key = cx.new(|cx| TextInput::new("Paste API key", cx).translated().masked().tab_stop().submits_empty());
        let model = cx.new(|cx| TextInput::new("Search or type a model ID", cx).translated().tab_stop());
        let subs = vec![
            cx.subscribe(&name, |this, _, ev: &InputEvent, cx| match ev {
                InputEvent::Submit(_) => this.save_provider_form(cx),
                _ => {
                    this.prefs.form.status = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&url, |this, url, ev: &InputEvent, cx| match ev {
                InputEvent::Submit(_) => this.save_provider_form(cx),
                _ => {
                    let typed = url.read(cx).text().trim().to_string();
                    if this.prefs.form.address != typed {
                        this.prefs.form.address = typed;
                        this.forget_found_models(cx);
                        this.hint_at_key(cx);
                    }
                    cx.notify();
                }
            }),
            cx.subscribe(&key, |this, _, ev: &InputEvent, cx| match ev {
                InputEvent::Submit(_) => this.save_provider_form(cx),
                _ => this.forget_found_models(cx),
            }),
            cx.subscribe(&model, |this, model, _: &InputEvent, cx| {
                if !model.read(cx).is_empty() {
                    this.prefs.form.enter_held = false;
                }
                this.prefs.form.models.typed_anew();
                this.prefs.form.list.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }),
        ];
        let form = Self {
            open: false,
            editing: None,
            before: None,
            in_use: None,
            protocol: 0,
            needs_key: true,
            models: Models::default(),
            address: String::new(),
            checking: None,
            round: 0,
            status: None,
            connected: false,
            limits: vec![],
            enter_held: false,
            place: None,
            list: UniformListScrollHandle::new(),
            name,
            url,
            key,
            model,
        };
        (form, subs)
    }

    fn stop_check(&mut self) {
        self.round += 1;
        self.checking = None;
        self.status = None;
        self.connected = false;
    }

    pub(crate) fn edits(&self, name: &str) -> bool {
        self.open && self.editing.as_deref() == Some(name)
    }

    fn keeps_server(&self) -> bool {
        self.editing.as_deref().is_some_and(|name| config::same_server(name, &self.address))
    }

    fn cuts_off_chats(&self, new_key: bool) -> bool {
        let Some(before) = &self.before else { return false };
        let same_address = self.address == before.address || config::clean_base_url(&self.address, PROTOCOLS[self.protocol].0).is_ok_and(|url| url == before.address);
        self.protocol != before.protocol || self.needs_key != before.needs_key || !same_address || (self.needs_key && before.key_from_env && new_key)
    }

    fn same_models(&self) -> bool {
        self.before.as_ref().is_some_and(|before| before.models.len() == self.models.chosen.len() && before.models.iter().all(|id| self.models.has(id)))
    }
}

fn focus_later(handle: FocusHandle, cx: &mut Context<VouyApp>) {
    cx.defer(move |cx| {
        if let Some(window) = cx.windows().into_iter().find_map(|w| w.downcast::<VouyApp>()) {
            let _ = window.update(cx, |_, window, cx| window.focus(&handle, cx));
        }
    });
}

fn working(el: gpui::Stateful<gpui::Div>, id: &'static str, on: bool, t: &Theme) -> gpui::Div {
    div()
        .relative()
        .flex_none()
        .child(el.when(on, |d| d.opacity(0.)))
        .when(on, |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().child(spinner(id, 14., t.muted))))
}

fn with_the_one_in_use(mut models: Vec<String>, in_use: Option<&String>) -> Vec<String> {
    if let Some(id) = in_use.filter(|id| config::valid_model_id(id) && !models.contains(id)) {
        models.push(id.clone());
    }
    models
}

fn reachable(el: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    el.tab_index(0).focus_visible(|s| s.opacity(0.7))
}

impl VouyApp {
    pub(crate) fn open_provider_form(&mut self, saved: Option<&Provider>, cx: &mut Context<Self>) {
        let f = &mut self.prefs.form;
        f.stop_check();
        if !f.open {
            f.place = saved.map(|_| self.prefs.scroll.offset());
        }
        f.open = true;
        f.limits.clear();
        f.enter_held = false;
        f.editing = saved.map(|p| p.name.clone());
        f.in_use = saved.and_then(|p| p.model.clone());
        f.protocol = saved.and_then(|p| PROTOCOLS.iter().position(|x| Some(x.0) == p.protocol.as_deref())).unwrap_or(0);
        f.needs_key = saved.is_none_or(|p| p.kind != Kind::Local);
        f.address = saved.and_then(|p| p.base_url.clone()).unwrap_or_default();
        f.models = Models::default();
        f.before = saved.map(|p| Before {
            protocol: f.protocol,
            needs_key: f.needs_key,
            key_from_env: p.kind == Kind::Key && p.connected && p.key_hint.is_none(),
            key_hint: p.key_hint.clone(),
            address: f.address.clone(),
            models: with_the_one_in_use(config::declared_models(&p.name), p.model.as_ref()),
        });
        if let Some(before) = &f.before {
            f.models.add(&before.models);
        }
        f.list.scroll_to_item(0, ScrollStrategy::Top);
        let address = f.address.clone();
        f.name.update(cx, |i, cx| i.clear(cx));
        f.url.update(cx, |i, cx| i.set_text(address, cx));
        f.model.update(cx, |i, cx| i.clear(cx));
        f.key.update(cx, |i, cx| i.clear(cx));
        let first = if saved.is_some() { &f.model } else { &f.name };
        focus_later(first.focus_handle(cx), cx);
        self.prefs.key_for = None;
        self.prefs.status = None;
        self.hint_at_key(cx);
        self.prefs.scroll.scroll_to_bottom();
        cx.notify();
    }

    fn hint_at_key(&mut self, cx: &mut Context<Self>) {
        let f = &self.prefs.form;
        let saved = f.before.as_ref().and_then(|before| before.key_hint.as_ref()).filter(|_| f.keeps_server());
        let hint = saved.map_or_else(|| "Paste API key".into(), |hint| crate::tf!("Saved key {hint}", hint = hint));
        f.key.clone().update(cx, |i, cx| i.set_placeholder(hint, cx));
    }

    pub(crate) fn close_provider_form(&mut self, cx: &mut Context<Self>) {
        let f = &mut self.prefs.form;
        f.stop_check();
        f.open = false;
        f.key.update(cx, |i, cx| i.clear(cx));
        if let Some(place) = f.place.take() {
            self.prefs.scroll.set_offset(place);
        }
        focus_later(self.root_focus.clone(), cx);
        cx.notify();
    }

    fn provider_form_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let f = &self.prefs.form;
        match ev.keystroke.key.as_str() {
            "escape" if f.model.focus_handle(cx).is_focused(window) && !f.model.read(cx).is_empty() => self.clear_typed_model(cx),
            "escape" => self.close_provider_form(cx),
            "tab" if ev.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn clear_typed_model(&mut self, cx: &mut Context<Self>) {
        let f = &mut self.prefs.form;
        f.models.typed_anew();
        f.list.scroll_to_item(0, ScrollStrategy::Top);
        f.model.update(cx, |i, cx| i.clear(cx));
        cx.notify();
    }

    fn forget_found_models(&mut self, cx: &mut Context<Self>) {
        let f = &mut self.prefs.form;
        f.stop_check();
        f.limits.clear();
        f.models.found.clear();
        f.models.settle();
        cx.notify();
    }

    fn models_changed(&mut self, cx: &mut Context<Self>) {
        let f = &mut self.prefs.form;
        if f.checking == Some(Check::Find) {
            f.status = None;
        } else {
            f.stop_check();
        }
        cx.notify();
    }

    fn pick_model(&mut self, row: &Row, cx: &mut Context<Self>) {
        match row {
            Row::Model(id) => self.prefs.form.models.flip(id),
            Row::Add(ids) => {
                self.prefs.form.models.add(ids);
                self.clear_typed_model(cx);
            }
        }
        self.models_changed(cx);
    }

    fn enter_model(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.prefs.form.enter_held, true) {
            return;
        }
        let typed = self.prefs.form.model.read(cx).text().to_string();
        match self.prefs.form.models.enter(&typed) {
            Typed::Done => return self.save_provider_form(cx),
            Typed::Clear => self.clear_typed_model(cx),
            Typed::Keep => {}
        }
        self.models_changed(cx);
    }

    fn step_model(&mut self, down: bool, cx: &mut Context<Self>) {
        let f = &mut self.prefs.form;
        let typed = f.model.read(cx).text().to_string();
        if let Some(at) = f.models.step(&typed, down) {
            f.list.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn take_typed_model(&mut self, cx: &mut Context<Self>) {
        let typed = self.prefs.form.model.read(cx).text().to_string();
        let ids = self.prefs.form.models.left_in_field(&typed);
        if !ids.is_empty() {
            self.prefs.form.models.add(&ids);
            self.clear_typed_model(cx);
        }
    }

    fn provider_problem(&mut self, text: &str, at: Option<Entity<TextInput>>, cx: &mut Context<Self>) {
        self.prefs.form.stop_check();
        self.prefs.form.status = Some((false, tr(text)));
        if let Some(at) = at {
            focus_later(at.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn check_provider(&mut self, kind: Check, cx: &mut Context<Self>) {
        if self.prefs.form.checking == Some(kind) {
            return;
        }
        if kind == Check::Test {
            self.take_typed_model(cx);
        }
        let f = &self.prefs.form;
        let (url, key) = (f.url.clone(), f.key.clone());
        let protocol = PROTOCOLS[f.protocol].0;
        let base = match config::custom_base_url(f.editing.as_deref(), url.read(cx).text(), protocol) {
            Ok(base) => base,
            Err(e) => return self.provider_problem(&e, Some(url), cx),
        };
        let secret = if f.needs_key {
            let typed = Some(key.read(cx).text().trim().to_string()).filter(|k| !k.is_empty());
            let saved = || f.editing.as_deref().filter(|name| config::same_server(name, &base)).and_then(config::saved_key);
            let Some(secret) = typed.or_else(saved) else {
                return self.provider_problem("Enter the API key first", Some(key), cx);
            };
            if let Err(e) = config::check_key(&secret) {
                return self.provider_problem(&e, Some(key), cx);
            }
            Some(secret)
        } else {
            None
        };
        let model = f.in_use.as_ref().filter(|id| f.models.has(id)).or(f.models.chosen.first()).cloned().filter(|_| kind == Check::Test);
        let limit = model.as_deref().map(|model| config::limit_field(f.editing.as_deref(), &base, protocol, model));
        let f = &mut self.prefs.form;
        f.stop_check();
        f.checking = Some(kind);
        let round = f.round;
        if f.address != base {
            f.address = base.clone();
            url.update(cx, |i, cx| i.set_text(base.clone(), cx));
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let asked = model.clone();
            let found = cx
                .background_executor()
                .spawn(async move {
                    match (&model, limit) {
                        (Some(model), Some(limit)) => model_catalog::try_model(&base, protocol, secret.as_deref(), model, limit).map(|limit| (vec![], Some(limit))),
                        _ => model_catalog::find_models(&base, protocol, secret.as_deref()).map(|ids| (ids, None)),
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let f = &mut app.prefs.form;
                if f.round != round {
                    return;
                }
                f.checking = None;
                match (found, asked) {
                    (Ok((_, limit)), Some(model)) => {
                        f.limits.retain(|(tested, _)| *tested != model);
                        f.limits.extend(limit.map(|limit| (model, limit)));
                        f.connected = true;
                    }
                    (Ok((ids, _)), None) => {
                        f.status = ids.is_empty().then(|| (true, tr("Connected, but no chat models were listed.")));
                        f.models.found = ids;
                        f.models.settle();
                        f.list.scroll_to_item(0, ScrollStrategy::Top);
                        app.prefs.scroll.scroll_to_bottom();
                    }
                    (Err(e), _) => f.status = Some((false, tr(&e))),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_provider_form(&mut self, cx: &mut Context<Self>) {
        let f = &self.prefs.form;
        if f.editing.is_some() && f.models.may_be_a_search(f.model.read(cx).text()) {
            return self.provider_problem("Type a model ID and press Enter. Add as many as you like.", Some(f.model.clone()), cx);
        }
        self.take_typed_model(cx);
        let f = &self.prefs.form;
        let (editing, protocol, needs_key, models) = (f.editing.clone(), PROTOCOLS[f.protocol].0, f.needs_key, f.models.chosen.clone());
        let name = editing.clone().unwrap_or_else(|| f.name.read(cx).text().trim().to_string());
        let key = f.key.read(cx).text().trim().to_string();
        if editing.is_none()
            && let Err(e) = config::check_custom_name(&name)
        {
            return self.provider_problem(&e, Some(f.name.clone()), cx);
        }
        let base_url = match config::custom_base_url(editing.as_deref(), f.url.read(cx).text(), protocol) {
            Ok(url) => url,
            Err(e) => return self.provider_problem(&e, Some(f.url.clone()), cx),
        };
        let new_key = needs_key && !key.is_empty();
        if new_key && let Err(e) = config::check_key(&key) {
            return self.provider_problem(&e, Some(f.key.clone()), cx);
        }
        if needs_key && !new_key && editing.as_deref().is_some_and(|name| config::saved_key(name).is_some() && !config::same_server(name, &base_url)) {
            return self.provider_problem("Enter the API key first", Some(f.key.clone()), cx);
        }
        let same_models = f.same_models();
        if models.is_empty() && !same_models {
            return self.provider_problem("Add at least one model", Some(f.model.clone()), cx);
        }
        let limits: Vec<_> = f.limits.iter().filter(|(model, _)| f.models.has(model)).map(|(model, limit)| (model.as_str(), *limit)).collect();
        let provider = CustomProvider { name: &name, base_url: &base_url, protocol, models: (!same_models).then_some(models.as_slice()), needs_key, limits: &limits };
        if let Err(e) = config::save_custom_provider(&provider, editing.is_some(), new_key.then_some(key.as_str())) {
            return self.provider_problem(&e, None, cx);
        }
        self.catalog_at = None;
        self.prefs.key_for.take_if(|asked| *asked == name);
        let started = config::use_if_default_cannot_start(&name, self.needs_provider);
        self.close_provider_form(cx);
        let word = if editing.is_some() { crate::tf!("Saved {name}", name = name) } else { tr("Provider added") };
        self.done(Ok(()), &word, true, cx);
        if let Err(e) = started {
            self.prefs.status = Some((false, e));
        }
        let Some(p) = self.prefs.providers.iter().find(|p| p.name == name) else { return };
        let picked = p.connected.then(|| p.models.clone()).unwrap_or_default();
        cx.update_global::<Live, _>(|live, _| live.replace(&name, picked));
        if editing.is_none() {
            if !p.connected {
                self.prefs.key_for = Some(name.clone());
                self.prefs.key.update(cx, |i, cx| i.clear(cx));
                focus_later(self.prefs.key.focus_handle(cx), cx);
            }
            self.prefs.provider_search.update(cx, |i, cx| i.clear(cx));
            self.prefs.scroll.set_offset(Default::default());
        }
        cx.notify();
    }

    fn model_rows(&self, rows: &[Row], aim: Option<usize>, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = *Theme::get(cx);
        let f = &self.prefs.form;
        range
            .filter_map(|i| Some((i, rows.get(i)?.clone())))
            .map(|(i, row)| {
                let (id, on, lead, label) = match &row {
                    Row::Model(id) => {
                        let on = f.models.has(id);
                        (SharedString::from(format!("provider-model-{id}")), on, div().flex_none().child(pick_box(on, cx)), id.clone())
                    }
                    Row::Add(ids) => ("provider-add-model".into(), false, div().w(px(17.)).flex().flex_none().justify_center().child(icon("plus", 14., t.muted)), crate::tf!("Add {name}", name = ids.join(", "))),
                };
                let line = menu_row(id, Some(lead.into_any_element()), label, aim == Some(i), cx).when(on, |d| d.text_color(t.text)).on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                    if ev.click_count() < 2 {
                        this.pick_model(&row, cx);
                    }
                }));
                line.w_full().into_any_element()
            })
            .collect()
    }

    fn model_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *Theme::get(cx);
        let f = &self.prefs.form;
        let typed = f.model.read(cx).text().to_string();
        let rows = Rc::new(f.models.rows(&typed));
        if rows.is_empty() {
            return None;
        }
        let aim = f.models.aim(&rows, &typed);
        let height = (rows.len() as f32).min(MOST_ROWS) * ROW;
        let list = uniform_list("provider-models", rows.len(), cx.processor(move |this, range: Range<usize>, _, cx| this.model_rows(&rows, aim, range, cx))).track_scroll(&f.list).size_full();
        let inner = f.list.0.borrow().base_handle.clone();
        let drawn_at = inner.offset();
        let list = div()
            .id("provider-model-list")
            .h(px(height))
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_scroll(move |_, _, cx| {
                if inner.offset() != drawn_at {
                    cx.stop_propagation();
                }
            })
            .child(list);
        Some(div().p(px(5.)).rounded(px(14.)).bg(t.field).child(list).into_any_element())
    }

    pub(crate) fn render_provider_form(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let f = &self.prefs.form;
        let label = |text: &str| div().text_size(px(12.)).text_color(t.muted).child(tr(text));
        let labeled = |text: &str, input: &Entity<TextInput>, cx: &Context<Self>| div().flex_1().min_w_0().flex().flex_col().gap(px(6.)).child(label(text)).child(field(input, cx));
        let mut formats = div().flex().p(px(3.)).gap(px(2.)).rounded(px(16.)).bg(t.field);
        for (i, (_, name)) in PROTOCOLS.iter().enumerate() {
            let on = f.protocol == i;
            let choice = div()
                .id(("provider-format", i))
                .flex_1()
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(if on { t.text } else { t.muted })
                .when(on, |d| d.bg(t.selected))
                .when(!on, |d| d.hover(|s| s.text_color(t.text)))
                .child(tr(name));
            formats = formats.child(reachable(choice).on_click(cx.listener(move |this, _, _, cx| {
                if this.prefs.form.protocol != i {
                    this.prefs.form.protocol = i;
                    this.forget_found_models(cx);
                }
            })));
        }
        let find = reachable(div().id("provider-find").cursor_pointer().text_size(px(12.)).text_color(t.soft).hover(|s| s.text_color(t.text)).child(tr("Find models"))).on_click(cx.listener(|this, _, window, cx| {
            window.focus(&this.prefs.form.model.focus_handle(cx), cx);
            this.check_provider(Check::Find, cx);
        }));
        let find = working(find, "provider-finding", f.checking == Some(Check::Find), &t);
        let models = div()
            .key_context("Picker")
            .on_action(cx.listener(|this, _: &PickUp, _, cx| this.step_model(false, cx)))
            .on_action(cx.listener(|this, _: &PickDown, _, cx| this.step_model(true, cx)))
            .on_action(cx.listener(|this, _: &PickEnter, _, cx| this.enter_model(cx)))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().flex().items_center().child(label("Models")).child(spacer()).child(find))
            .child(field(&f.model, cx))
            .children(self.model_list(cx));
        let line = |text: String, color| div().text_size(px(12.5)).line_height(px(18.)).text_color(color).child(text);
        let new_key = !f.key.read(cx).text().trim().is_empty();
        let warning = f.cuts_off_chats(new_key).then(|| line(tr("Older chats with this provider cannot continue after this change. New tasks will use it."), t.muted));
        let status = f.status.as_ref().map(|(ok, words)| line(words.clone(), if *ok { t.muted } else { t.danger }));
        let test = reachable(button("provider-test", tr(if f.connected { "Connected" } else { "Test" }), false, cx)).on_click(cx.listener(|this, _, _, cx| this.check_provider(Check::Test, cx)));
        let switch = reachable(toggle("needs-key", f.needs_key, cx)).on_click(cx.listener(|this, _, window, cx| {
            let f = &mut this.prefs.form;
            f.needs_key = !f.needs_key;
            if !f.needs_key && f.key.focus_handle(cx).is_focused(window) {
                window.focus(&f.model.focus_handle(cx), cx);
            }
            this.forget_found_models(cx);
        }));
        let foot = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .child(switch)
            .child(div().text_size(px(13.)).text_color(t.soft).child(tr("Needs an API key")))
            .child(spacer())
            .child(working(test, "provider-testing", f.checking == Some(Check::Test), &t))
            .child(reachable(button("provider-cancel", tr("Cancel"), false, cx)).on_click(cx.listener(|this, _, _, cx| this.close_provider_form(cx))))
            .child(reachable(button("provider-save", tr(if f.editing.is_some() { "Save changes" } else { "Add provider" }), true, cx)).on_click(cx.listener(|this, _, _, cx| this.save_provider_form(cx))));
        let title = f.editing.as_ref().map_or_else(|| tr("Add a provider"), |name| crate::tf!("Edit {name}", name = name));
        div()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.provider_form_key(ev, window, cx)))
            .on_key_up(cx.listener(|this, ev: &KeyUpEvent, _, _| {
                if ev.keystroke.key == "enter" {
                    this.prefs.form.enter_held = false;
                }
            }))
            .flex()
            .flex_col()
            .gap(px(12.))
            .pb(px(26.))
            .child(div().text_size(px(14.)).text_color(t.text).child(title))
            .child(div().flex().flex_col().gap(px(6.)).child(label("Format")).child(formats))
            .child(div().flex().gap(px(10.)).when(f.editing.is_none(), |d| d.child(labeled("Name", &f.name, cx))).child(labeled("Base URL", &f.url, cx)))
            .when(f.needs_key, |d| d.child(labeled("API key", &f.key, cx)))
            .child(models)
            .children(status)
            .children(warning)
            .child(foot)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| id.to_string()).collect()
    }

    fn models(chosen: &[&str], found: &[&str]) -> Models {
        let mut m = Models { found: ids(found), ..Models::default() };
        m.add(&ids(chosen));
        m
    }

    fn row(id: &str) -> Row {
        Row::Model(id.into())
    }

    fn add(list: &[&str]) -> Row {
        Row::Add(ids(list))
    }

    fn aimed(m: &Models, typed: &str) -> Option<Row> {
        let rows = m.rows(typed);
        m.aim(&rows, typed).map(|at| rows[at].clone())
    }

    #[test]
    fn the_model_in_use_is_always_in_the_list() {
        let used = "b".to_string();
        assert_eq!(with_the_one_in_use(ids(&["a"]), Some(&used)), ["a", "b"]);
        assert_eq!(with_the_one_in_use(ids(&["b", "a"]), Some(&used)), ["b", "a"]);
        assert_eq!(with_the_one_in_use(ids(&["a"]), None), ["a"]);
        assert_eq!(with_the_one_in_use(ids(&["a"]), Some(&String::new())), ["a"]);
    }

    #[test]
    fn typed_text_that_matches_saved_models_may_be_a_search() {
        let saved = models(&["gpt-5-mini", "o4"], &[]);
        assert!(saved.may_be_a_search("mini"));
        for typed in ["", "o4", "qwen3"] {
            assert!(!saved.may_be_a_search(typed), "{typed}");
        }
        assert!(!models(&["gpt-5-mini"], &["gpt-5-mini", "o4"]).may_be_a_search("mini"));
        assert!(!models(&["o4"], &["gpt-5", "gpt-5-mini"]).may_be_a_search("gpt-5"));
    }

    #[test]
    fn typed_text_becomes_model_ids() {
        assert_eq!(typed_ids(" gpt-5, org/model\nqwen3:8b  gpt-5 ,"), ["gpt-5", "org/model", "qwen3:8b"]);
        assert!(typed_ids(" , ").is_empty());
        assert!(typed_ids(&"x".repeat(1025)).is_empty());
    }

    #[test]
    fn several_models_are_added_by_typing() {
        let mut m = models(&[], &[]);
        assert_eq!(m.rows(""), []);
        assert_eq!(m.rows("gpt-5"), [add(&["gpt-5"])]);
        assert_eq!(m.enter("gpt-5"), Typed::Clear);
        assert_eq!(m.enter("gpt-6, org/model"), Typed::Clear);
        assert_eq!(m.chosen, ["gpt-5", "gpt-6", "org/model"]);
        assert_eq!(m.rows("gpt"), [row("gpt-5"), row("gpt-6"), add(&["gpt"])]);
        assert_eq!(aimed(&m, "gpt"), Some(add(&["gpt"])));
        assert_eq!(m.enter("gpt-5"), Typed::Clear);
        assert_eq!(m.chosen.len(), 3);
        assert_eq!(m.enter(" "), Typed::Done);
    }

    #[test]
    fn found_models_are_searched_and_picked() {
        let mut m = models(&["mine"], &["gpt-5", "gpt-5-mini", "mine", "o4"]);
        assert_eq!(m.rows(""), [row("mine"), row("gpt-5"), row("gpt-5-mini"), row("o4")]);
        assert_eq!(aimed(&m, ""), None);
        assert_eq!(aimed(&m, "GPT"), Some(row("gpt-5")));
        assert_eq!(aimed(&m, "gpt-5-mini"), Some(row("gpt-5-mini")));
        assert_eq!(m.enter("gpt"), Typed::Clear);
        assert_eq!(aimed(&m, "gpt"), Some(row("gpt-5-mini")));
        assert_eq!(aimed(&m, "new-one"), Some(add(&["new-one"])));
        m.flip("mine");
        assert_eq!(m.chosen, ["gpt-5"]);
        assert_eq!(m.rows("")[0], row("mine"));
        m.settle();
        assert_eq!(m.rows("")[0], row("gpt-5"));
    }

    #[test]
    fn arrows_walk_the_list_and_enter_switches_a_row() {
        let mut m = models(&[], &["a", "b", "c"]);
        assert_eq!(m.step("", true), Some(0));
        assert_eq!(m.step("", true), Some(1));
        assert_eq!(m.enter(""), Typed::Keep);
        assert_eq!((m.chosen.clone(), m.at), (ids(&["b"]), Some(1)));
        assert_eq!(m.enter(""), Typed::Keep);
        assert!(m.chosen.is_empty());
        assert_eq!(m.step("", true), Some(2));
        assert_eq!(m.step("", true), Some(0));
        assert_eq!(m.step("", false), Some(2));
        m.settle();
        assert_eq!(m.step("", false), Some(2));
        assert_eq!(models(&[], &[]).step("", true), None);
        m.at = Some(9);
        assert_eq!(aimed(&m, "a"), Some(row("a")));
    }

    #[test]
    fn one_new_id_among_typed_ones_is_kept() {
        let mut m = models(&["gpt-5"], &["gpt-5", "o4"]);
        assert_eq!(m.rows("gpt-5, o4"), [add(&["o4"])]);
        assert_eq!(m.enter("gpt-5, o4"), Typed::Clear);
        assert_eq!(m.chosen, ["gpt-5", "o4"]);
        assert_eq!(m.rows("gpt-5, o4"), []);
    }

    #[test]
    fn a_switched_model_is_not_added_back_from_the_field() {
        let mut m = models(&["gpt-5", "gpt-6"], &[]);
        m.flip("gpt-5");
        assert_eq!(m.left_in_field("gpt-5"), ids(&[]));
        assert_eq!(m.chosen, ["gpt-6"]);

        let mut m = models(&["gpt-5", "gpt-5-mini"], &[]);
        m.step("mini", true);
        assert_eq!(m.enter("mini"), Typed::Keep);
        assert_eq!(m.left_in_field("mini"), ids(&[]));

        let mut m = models(&[], &["gpt-5", "gpt-5-mini"]);
        m.flip("gpt-5-mini");
        assert_eq!(m.left_in_field("gpt-5"), ids(&[]));
        m.typed_anew();
        assert_eq!(m.left_in_field("gpt-5"), ["gpt-5"]);
    }

    #[test]
    fn saving_keeps_a_typed_id_but_not_a_search() {
        assert_eq!(models(&[], &[]).left_in_field("gpt-5 o4"), ["gpt-5", "o4"]);
        assert_eq!(models(&["gpt-5"], &[]).left_in_field("gpt-5"), ids(&[]));
        let m = models(&[], &["gpt-5", "o4"]);
        assert_eq!(m.left_in_field("gpt"), ids(&[]));
        assert_eq!(m.left_in_field("gpt-5"), ["gpt-5"]);
        assert_eq!(m.left_in_field("my-own"), ["my-own"]);
    }
}
