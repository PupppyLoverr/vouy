//! Which agent and model work, how hard they think, and how many work at once.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, Focusable, FontWeight, MouseButton, MouseDownEvent, Pixels, Role, SharedString, Window, canvas, div, prelude::*, px, relative,
};
use vouy_design_agents::{Agent, AgentId, MAX_TEAM, Model, ModelOption, ReasoningLevel};
use vouy_design_core::prefs::Starred;

use super::{Load, marks};
use crate::overlays::menus::Menu;
use crate::panels::right::Key;
use crate::theme::Theme;
use crate::ui::{self, Step, Tips};
use crate::workspace::Workspace;

/// What the panel of the model shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Small,
    List(Tab),
    /// The choices of one setting of the model.
    Option(String),
    Team,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Starred,
    Agent(AgentId),
    /// Agents that can be added.
    More,
}

const KNOB: f32 = 40.;

pub fn level_of(id: Option<&str>) -> Option<ReasoningLevel> {
    serde_json::from_value(id?.into()).ok()
}

fn level_id(level: ReasoningLevel) -> String {
    serde_json::to_value(level).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

pub fn level_name(level: ReasoningLevel) -> &'static str {
    use ReasoningLevel::*;
    match level {
        Minimal => "Minimal",
        Low => "Low",
        Medium => "Medium",
        High => "High",
        XHigh => "Extra high",
        Max => "Max",
        Ultra => "Ultra",
        Persistent => "Persistent",
        Ultracode => "Ultracode",
        Ultrathink => "Ultrathink",
    }
}

/// The option that makes a model answer faster, and its choice for it.
fn fast(options: &[ModelOption]) -> Option<(&ModelOption, String)> {
    let option = options.iter().find(|o| ["fastMode", "serviceTier", "speed"].contains(&o.id.as_str()))?;
    let choice = option.choices.iter().find(|c| ["on", "fast", "priority"].contains(&c.id.as_str()))?;
    Some((option, choice.id.clone()))
}

fn middle(model: &Model) -> Option<ReasoningLevel> {
    let levels = &model.reasoning_levels;
    levels.iter().find(|l| **l == ReasoningLevel::Medium).or(levels.get(levels.len() / 2)).copied()
}

impl Workspace {
    fn is_allowed(&self, id: AgentId) -> bool {
        self.ai.known(id).is_some_and(|a| a.locked) || self.prefs.ai.allowed.iter().any(|a| a == id.as_str())
    }

    fn model_list(&self, id: AgentId) -> &[Model] {
        match self.ai.models.get(&id) {
            Some(Load::Here(all)) => all,
            _ => &[],
        }
    }

    /// The model of the chat, once its agent has told which it has.
    fn model(&self) -> Option<&Model> {
        let all = self.model_list(self.ai.agent()?);
        match &self.ai.chat()?.model {
            Some(id) => all.iter().find(|m| m.id == *id),
            None => all.iter().find(|m| m.default).or(all.first()),
        }
    }

    pub(super) fn model_name(&self) -> String {
        let Some(chat) = self.ai.chat() else { return String::new() };
        let Some(agent) = self.ai.agent() else { return "Choose a model".into() };
        if let Some(model) = self.model() {
            return model.label.clone();
        }
        let last = &self.prefs.ai;
        match &chat.model {
            Some(id) if last.model.as_ref() == Some(id) && !last.label.is_empty() => last.label.clone(),
            Some(id) => id.clone(),
            None => vouy_design_agents::catalog::name(agent),
        }
    }

    pub(super) fn level(&self) -> Option<ReasoningLevel> {
        self.ai.chat()?.level
    }

    /// The agents on this computer were looked up.
    pub(super) fn met(&mut self, all: Vec<Agent>, cx: &mut Context<Self>) {
        self.ai.icons = all.iter().filter_map(|a| Some((a.id, marks::icon_of(a)?))).collect();
        self.ai.catalog = Some(all);
        self.find_agent();
        if self.menu.is_some_and(|(m, _)| m == Menu::Models) {
            self.want_models(cx);
        }
        if std::mem::take(&mut self.ai.eager) {
            self.ai_send(cx);
        }
    }

    /// A chat without an agent gets the first one that can start.
    pub(super) fn find_agent(&mut self) {
        let first = self.ai.catalog.iter().flatten().find(|a| a.installed && self.is_allowed(a.id)).map(|a| a.id);
        if self.ai.agent().is_none()
            && let Some(id) = first
            && let Some(chat) = self.ai.chat_mut()
        {
            chat.agent = id.as_str().into();
        }
    }

    /// Asks the agent that shows in the panel for its models, once.
    fn want_models(&mut self, cx: &mut Context<Self>) {
        let id = match self.ai.page {
            Page::List(Tab::Agent(id)) => Some(id),
            Page::List(_) => None,
            _ => self.ai.agent(),
        };
        let Some(id) = id.filter(|id| self.ai.known(*id).is_some_and(|a| a.installed) && self.is_allowed(*id)) else { return };
        if let std::collections::hash_map::Entry::Vacant(place) = self.ai.models.entry(id) {
            place.insert(Load::Wait);
            self.agents(cx).models(id);
        }
    }

    pub(super) fn models_came(&mut self, id: AgentId, models: Result<Vec<Model>, String>) {
        self.ai.models.insert(id, models.map_or_else(Load::Failed, Load::Here));
        // The level that shows must be one the model has.
        if self.ai.agent() == Some(id)
            && let Some(model) = self.model().cloned()
            && let Some(chat) = self.ai.chat_mut()
        {
            chat.level = chat.level.filter(|l| model.reasoning_levels.contains(l)).or_else(|| middle(&model));
            chat.options.retain(|k, _| model.options.iter().any(|o| o.id == *k));
        }
    }

    /// Whether a request can start. Says or shows what is missing.
    pub(super) fn agent_ready(&mut self, cx: &mut Context<Self>) -> bool {
        if self.ai.catalog.is_none() {
            self.ai.eager = true;
            self.ai_look(cx);
            self.hint("Looking for agents on this computer.", cx);
            return false;
        }
        let ready = self.ai.agent().is_some_and(|id| self.ai.known(id).is_some_and(|a| a.installed) && self.is_allowed(id));
        if !ready {
            self.fields.remove(&Key::ModelSearch);
            self.ai.page = Page::List(self.first_tab());
            self.menu = None;
            let right = self.ai.bar.right();
            self.ai_menu(Menu::Models, right, cx);
            self.want_models(cx);
        }
        ready
    }

    fn first_tab(&self) -> Tab {
        let any = || self.ai.catalog.iter().flatten().find(|a| a.installed).or(self.ai.catalog.iter().flatten().next());
        self.ai.agent().or_else(|| any().map(|a| a.id)).map_or(Tab::Starred, Tab::Agent)
    }

    pub(super) fn open_models(&mut self, cx: &mut Context<Self>) {
        self.fields.remove(&Key::ModelSearch);
        self.ai.page = if self.ai.agent().is_some_and(|id| self.is_allowed(id)) { Page::Small } else { Page::List(self.first_tab()) };
        let right = self.ai.bar.right();
        self.ai_menu(Menu::Models, right, cx);
        self.want_models(cx);
    }

    fn turn_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.fields.remove(&Key::ModelSearch);
        self.ai.page = page;
        if self.ai.page == Page::List(Tab::More) && !matches!(self.ai.registry, Some(Load::Wait | Load::Here(_))) {
            self.ai.registry = Some(Load::Wait);
            self.agents(cx).registry();
        }
        self.want_models(cx);
        cx.notify();
    }

    fn use_model(&mut self, agent: AgentId, id: String, label: String, cx: &mut Context<Self>) {
        if self.ai.run().is_some() && self.ai.agent() != Some(agent) {
            self.hint("The agent at work keeps this chat until it is done. Start a new chat for another one.", cx);
            return;
        }
        let model = self.model_list(agent).iter().find(|m| m.id == id).cloned();
        let Some(chat) = self.ai.chat_mut() else { return };
        chat.agent = agent.as_str().into();
        chat.model = Some(id);
        if let Some(model) = &model {
            chat.level = chat.level.filter(|l| model.reasoning_levels.contains(l)).or_else(|| middle(model));
            chat.options.retain(|k, _| model.options.iter().any(|o| o.id == *k));
        }
        self.prefs.ai.label = label;
        self.remember_model(cx);
        self.turn_page(Page::Small, cx);
    }

    /// New chats begin with what was chosen last.
    fn remember_model(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.ai.chat() else { return };
        let (agent, model, level) = (chat.agent.clone(), chat.model.clone(), chat.level.map(level_id));
        let options = chat.options.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
        let ai = &mut self.prefs.ai;
        (ai.agent, ai.model, ai.level, ai.options) = (agent, model, level, options);
        self.save_ai(cx);
        cx.notify();
    }

    fn set_level(&mut self, level: ReasoningLevel, cx: &mut Context<Self>) {
        if let Some(chat) = self.ai.chat_mut().filter(|c| c.level != Some(level)) {
            chat.level = Some(level);
            cx.notify();
        }
    }

    fn set_option(&mut self, id: &str, choice: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.ai.chat_mut() {
            chat.options.insert(id.into(), choice.into());
        }
        self.remember_model(cx);
    }

    fn choice_of(&self, option: &ModelOption) -> String {
        let chosen = self.ai.chat().and_then(|c| c.options.get(&option.id)).and_then(|v| v.as_str());
        chosen.filter(|c| option.choices.iter().any(|o| o.id == **c)).unwrap_or(&option.default_choice).into()
    }

    fn star(&mut self, agent: AgentId, model: &str, label: &str, cx: &mut Context<Self>) {
        let all = &mut self.prefs.ai.starred;
        let before = all.len();
        all.retain(|s| s.agent != agent.as_str() || s.model != model);
        if all.len() == before {
            all.push(Starred { agent: agent.as_str().into(), model: model.into(), label: label.into() });
        }
        self.save_ai(cx);
        cx.notify();
    }

    /// The models of a tab that fit the search.
    fn found_models(&self, tab: Tab, cx: &gpui::App) -> Vec<(AgentId, String, String)> {
        let wanted = self.draft_text(Key::ModelSearch, cx).to_lowercase();
        let all: Vec<(AgentId, String, String)> = match tab {
            Tab::Starred => self.prefs.ai.starred.iter().filter_map(|s| Some((AgentId::from_slug(&s.agent)?, s.model.clone(), s.label.clone()))).collect(),
            Tab::Agent(id) => self.model_list(id).iter().map(|m| (id, m.id.clone(), m.label.clone())).collect(),
            Tab::More => Vec::new(),
        };
        all.into_iter().filter(|(_, id, label)| id.to_lowercase().contains(&wanted) || label.to_lowercase().contains(&wanted)).collect()
    }

    /// Enter in the search takes the first model.
    pub fn take_model(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Page::List(tab) = self.ai.page
            && let Some((agent, id, label)) = self.found_models(tab, cx).into_iter().next()
        {
            self.use_model(agent, id, label, cx);
        }
    }

    // The panel

    pub fn models_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.ai.page.clone() {
            Page::Small => self.model_panel(cx),
            Page::List(tab) => self.model_tabs(tab, window, cx),
            Page::Option(id) => {
                let option = self.model().and_then(|m| m.options.iter().find(|o| o.id == id)).cloned();
                let Some(option) = option else { return self.model_panel(cx) };
                let now = self.choice_of(&option);
                let rows = option.choices.iter().enumerate().map(|(i, c)| {
                    let (id, choice) = (option.id.clone(), c.id.clone());
                    ui::menu_row(("choice", i), c.label.clone(), None, c.id == now, true, cx).h(px(32.)).debug_selector(|| format!("choice-{i}")).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.set_option(&id, &choice, cx);
                            this.turn_page(Page::Small, cx);
                        }),
                    )
                });
                let rows: Vec<_> = rows.collect();
                div().flex().flex_col().child(self.page_head(option.label.clone(), cx)).children(rows).into_any_element()
            }
            Page::Team => {
                let now = self.team();
                let rows = (1..=MAX_TEAM).map(|n| {
                    let label = if n == 1 { "1 agent".into() } else { format!("Up to {n}") };
                    ui::menu_row(("team", n), label, None, n == now, true, cx).debug_selector(|| format!("team-{n}")).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.prefs.ai.team = n as u8;
                            this.save_ai(cx);
                            this.turn_page(Page::Small, cx);
                        },
                    ))
                });
                let rows: Vec<_> = rows.collect();
                let t = Theme::get(cx);
                let note = div()
                    .px(px(9.))
                    .pb(px(5.))
                    .text_size(px(11.5))
                    .text_color(t.faint)
                    .child("The first agent calls others when the work can be shared out. More agents use more of your plan.");
                div().flex().flex_col().child(self.page_head("Agents at once".into(), cx)).child(note).children(rows).into_any_element()
            }
        }
    }

    fn page_head(&self, title: String, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        ui::stop(div().id("model-back"))
            .debug_selector(|| "model-back".into())
            .role(Role::Button)
            .aria_label("Back")
            .h(px(32.))
            .px(px(7.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .child(ui::icon("chevron-left", 10., t.muted))
            .child(div().font_weight(FontWeight::MEDIUM).text_size(px(13.)).child(title))
            .on_click(cx.listener(|this, _, _, cx| this.turn_page(Page::Small, cx)))
            .into_any_element()
    }

    fn model_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let model = self.model().cloned();
        let (levels, options) = model.map(|m| (m.reasoning_levels, m.options)).unwrap_or_default();
        let quick = fast(&options).map(|(o, choice)| (o.id.clone(), o.default_choice.clone(), self.choice_of(o) == choice, choice));
        let name = self.model_name();
        let name = ui::stop(div().id("all-models"))
            .debug_selector(|| "all-models".into())
            .role(Role::Button)
            .tip("Choose another model")
            .h(px(32.))
            .px(px(8.))
            .flex()
            .min_w_0()
            .flex_1()
            .items_center()
            .gap(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .children(self.ai.agent().map(|id| self.ai.mark(id, 15., &t)))
            .children(
                self.level()
                    .filter(|_| !levels.is_empty())
                    .map(|l| div().flex_none().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(level_name(l))),
            )
            .child(div().min_w_0().truncate().text_size(px(12.5)).text_color(t.muted).child(name))
            .child(ui::icon("chevron-right", 9., t.faint))
            .on_click(cx.listener(|this, _, _, cx| {
                let tab = this.first_tab();
                this.turn_page(Page::List(tab), cx);
            }));
        let bolt = quick.map(|(id, normal, on, choice)| {
            ui::tool("fast", "bolt", on, true, cx)
                .size(px(32.))
                .rounded(px(9.))
                .debug_selector(|| "fast".into())
                .tip(if on { "Fast mode is on. It uses more of your plan." } else { "Fast mode" })
                .on_click(cx.listener(move |this, _, _, cx| this.set_option(&id, if on { &normal } else { &choice }, cx)))
        });
        let slow = fast(&options).map(|(o, _)| o.id.clone());
        let row = |id: SharedString, label: String, value: String, page: Page, cx: &mut Context<Self>| {
            let mark = id.to_string();
            ui::menu_row(id, label, Some(value), false, true, cx)
                .debug_selector(move || mark)
                .h(px(32.))
                .text_size(px(13.))
                .child(ui::icon("chevron-right", 9., t.faint))
                .on_click(cx.listener(move |this, _, _, cx| this.turn_page(page.clone(), cx)))
        };
        let mut rows = Vec::new();
        for o in options.iter().filter(|o| Some(&o.id) != slow.as_ref() && o.choices.len() > 1) {
            let now = self.choice_of(o);
            let value = o.choices.iter().find(|c| c.id == now).map(|c| c.label.clone()).unwrap_or_default();
            rows.push(row(format!("option-{}", o.id).into(), o.label.clone(), value, Page::Option(o.id.clone()), cx));
        }
        let team = match self.team() {
            1 => "1".to_string(),
            n => format!("Up to {n}"),
        };
        rows.push(row("at-once".into(), "Agents at once".into(), team, Page::Team, cx));
        let state = match self.ai.agent().and_then(|id| self.ai.models.get(&id)) {
            Some(Load::Wait) => Some(div().px(px(9.)).pb(px(6.)).child(super::chat::shimmer("models-wait", "Loading models", 12.5, cx)).into_any_element()),
            Some(Load::Failed(why)) => Some(self.models_failed(why.clone(), cx)),
            _ => None,
        };
        let slider = (levels.len() > 1).then(|| self.level_slider(levels, cx));
        div().flex().flex_col().child(div().flex().items_center().child(name).children(bolt)).children(state).children(slider).children(rows).into_any_element()
    }

    fn models_failed(&self, why: String, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let again = ui::button("models-again", "Try again", false, cx).on_click(cx.listener(|this, _, _, cx| {
            let id = if let Page::List(Tab::Agent(id)) = this.ai.page { Some(id) } else { this.ai.agent() };
            if let Some(id) = id {
                this.ai.models.remove(&id);
            }
            this.want_models(cx);
            cx.notify();
        }));
        div()
            .px(px(9.))
            .py(px(8.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.))
            .text_size(px(12.5))
            .text_color(t.muted)
            .child(why)
            .child(again)
            .into_any_element()
    }

    /// The levels of thought, from left to right, with a knob to pull.
    fn level_slider(&self, levels: Vec<ReasoningLevel>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let last = levels.len() - 1;
        let at = self.level().and_then(|l| levels.iter().position(|x| *x == l)).unwrap_or(0);
        let part = at as f32 / last as f32;
        let fill = if t.dark { gpui::hsla(0., 0., 1., 0.34) } else { gpui::hsla(0., 0., 0., 0.28) };
        let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = area.clone();
        let name = self.level().map_or("", level_name);
        let dots = (0..=last).filter(|i| *i != at).map(|i| {
            let tone = if i < at { gpui::white().opacity(0.7) } else { t.faint.opacity(0.6) };
            div().absolute().top(px(11.)).left(relative(i as f32 / last as f32)).ml(px(-2.)).size(px(4.)).rounded_full().bg(tone)
        });
        let steps = levels.clone();
        let step = move |this: &mut Self, by: isize, cx: &mut Context<Self>| {
            this.set_level(steps[at.saturating_add_signed(by).min(last)], cx);
            this.remember_model(cx);
        };
        let less = step.clone();
        ui::stop(div().id("level"))
            .debug_selector(|| "level".into())
            .role(Role::Slider)
            .aria_label(format!("Thinking: {name}"))
            .help("How long the agent thinks")
            .relative()
            .mx(px(6.))
            .mt(px(4.))
            .mb(px(9.))
            .h(px(28.))
            .rounded_full()
            .bg(t.field)
            .border_1()
            .border_color(t.ring)
            .cursor_pointer()
            .child(canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {}).absolute().size_full())
            .child(
                // It ends under the middle of the knob.
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .right(px(KNOB))
                    .child(div().absolute().left_0().top_0().bottom_0().w(px(KNOB / 2.)).rounded_l_full().bg(fill))
                    .child(div().absolute().left(px(KNOB / 2.)).top_0().bottom_0().w(relative(part)).bg(fill)),
            )
            .child(div().absolute().top_0().bottom_0().left(px(KNOB / 2.)).right(px(KNOB / 2.)).children(dots))
            .child(
                div().absolute().top_0().bottom_0().left_0().right(px(KNOB)).child(
                    div()
                        .absolute()
                        .left(relative(part))
                        .top(px(-2.))
                        .w(px(KNOB))
                        .h(px(30.))
                        .rounded_full()
                        .bg(gpui::white())
                        .border_1()
                        .border_color(gpui::black().opacity(0.08))
                        .shadow(t.shadow()),
                ),
            )
            .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, _, cx| {
                match e.keystroke.key.as_str() {
                    "left" => less(this, -1, cx),
                    "right" => step(this, 1, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let (area, levels) = (area.get(), levels.clone());
                    let set = move |this: &mut Self, x: Pixels, cx: &mut Context<Self>| {
                        let part = f32::from(x - area.left() - px(KNOB / 2.)) / f32::from(area.size.width - px(KNOB)).max(1.);
                        this.set_level(levels[((part.clamp(0., 1.) * last as f32).round() as usize).min(last)], cx);
                    };
                    set(this, e.position.x, cx);
                    this.remember_model(cx);
                    this.pull(e.position, move |this, pull, step, cx| match step {
                        Step::Move => set(this, pull.at.x, cx),
                        _ => this.remember_model(cx),
                    });
                }),
            )
            .into_any_element()
    }

    fn model_tabs(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let sign = |id: SharedString, on: bool, there: bool, tip: String, to: Tab, mark: AnyElement, cx: &mut Context<Self>| {
            let name = id.to_string();
            ui::stop(div().id(id))
                .debug_selector(move || name)
                .role(Role::Tab)
                .aria_selected(on)
                .tip(tip)
                .relative()
                .size(px(32.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(9.))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .child(div().when(!there, |d| d.opacity(0.4)).child(mark))
                .when(on, |d| d.child(div().absolute().left(px(7.)).right(px(7.)).bottom(px(-4.)).h(px(2.)).rounded_full().bg(t.text)))
                .on_click(cx.listener(move |this, _, _, cx| this.turn_page(Page::List(to), cx)))
        };
        // The agents that are here come first.
        let mut all: Vec<Agent> = self.ai.catalog.clone().unwrap_or_default();
        all.sort_by_key(|a| !a.installed);
        let mut tabs =
            vec![sign("tab-starred".into(), tab == Tab::Starred, true, "Starred".into(), Tab::Starred, ui::icon("star", 15., t.soft).into_any_element(), cx)];
        for a in &all {
            let mark = self.ai.mark(a.id, 17., &t);
            let tip = if a.installed { a.name.clone() } else { format!("{}, not installed", a.name) };
            tabs.push(sign(format!("tab-{}", a.id.as_str()).into(), tab == Tab::Agent(a.id), a.installed, tip, Tab::Agent(a.id), mark, cx));
        }
        tabs.push(sign("tab-more".into(), tab == Tab::More, true, "More agents".into(), Tab::More, ui::icon("plus", 14., t.muted).into_any_element(), cx));
        let scroll = self.ai.scrolls.entry("tabs").or_default().clone();
        let bar = div()
            .id("tabs")
            .role(Role::TabList)
            .flex()
            .gap(px(1.))
            .pb(px(4.))
            .mb(px(5.))
            .border_b_1()
            .border_color(t.ring)
            .overflow_x_scroll()
            .track_scroll(&scroll)
            .children(tabs);
        let body = match tab {
            Tab::More => self.more_agents(cx),
            Tab::Agent(id) if !self.ai.known(id).is_some_and(|a| a.installed) || !self.is_allowed(id) => self.agent_notice(id, cx),
            Tab::Agent(id) if !matches!(self.ai.models.get(&id), Some(Load::Here(_))) => match self.ai.models.get(&id) {
                Some(Load::Failed(why)) => self.models_failed(why.clone(), cx),
                _ => div().p(px(9.)).child(super::chat::shimmer("models-wait", "Loading models", 12.5, cx)).into_any_element(),
            },
            _ => self.model_rows(tab, window, cx),
        };
        div().flex().flex_col().child(bar).child(body).into_any_element()
    }

    /// The most height a list in the panel may take.
    fn list_room(&self) -> f32 {
        let room = if self.home { self.area.size.height - self.ai.bar.bottom() } else { self.ai.bar.top() };
        (f32::from(room) - 130.).clamp(90., 288.)
    }

    fn model_rows(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let hint = match tab {
            Tab::Agent(id) => format!("Search {} models", vouy_design_agents::catalog::name(id)),
            _ => "Search starred models".into(),
        };
        let fresh = !self.fields.contains_key(&Key::ModelSearch);
        let field = self.draft(Key::ModelSearch, "Search models", window, cx);
        field.update(cx, |f, _| f.set_placeholder(hint));
        if fresh {
            window.focus(&field.focus_handle(cx), cx);
        }
        let chat = self.ai.chat().map(|c| (c.agent.clone(), c.model.clone()));
        let shown = self.model().map(|m| m.id.clone());
        let found = self.found_models(tab, cx);
        let none = found.is_empty().then(|| {
            let text = if tab == Tab::Starred && self.prefs.ai.starred.is_empty() { "Models with a star stand here." } else { "No model with this name" };
            div().px(px(9.)).py(px(8.)).text_size(px(12.5)).text_color(t.faint).child(text)
        });
        let rows: Vec<_> = found
            .into_iter()
            .enumerate()
            .map(|(i, (agent, id, label))| {
                let on = chat.as_ref().is_some_and(|c| c.0 == agent.as_str() && c.1.as_ref().or(shown.as_ref()) == Some(&id));
                let starred = self.prefs.ai.starred.iter().any(|s| s.agent == agent.as_str() && s.model == id);
                let (model, name) = (id.clone(), label.clone());
                let star = ui::stop(div().id(("star", i)))
                    .debug_selector(|| format!("star-{i}"))
                    .role(Role::Button)
                    .tip(if starred { "Remove the star" } else { "Star" })
                    .size(px(24.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .hover(|s| s.bg(t.hover))
                    .child(ui::icon("star", 14., if starred { t.text } else { t.faint.opacity(0.55) }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.star(agent, &model, &name, cx);
                    }));
                ui::reachable(ui::list_row(("model", i), on, cx), cx)
                    .debug_selector(|| format!("model-{i}"))
                    .role(Role::MenuItem)
                    .aria_label(label.clone())
                    .h(px(32.))
                    .flex_none()
                    .pl(px(8.))
                    .pr(px(4.))
                    .gap(px(8.))
                    .text_size(px(13.))
                    .child(self.ai.mark(agent, 15., &t))
                    .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                    .children(on.then(|| ui::icon("check", 13., t.soft)))
                    .child(star)
                    .on_click(cx.listener(move |this, _, _, cx| this.use_model(agent, id.clone(), label.clone(), cx)))
            })
            .collect();
        let scroll = self.ai.scrolls.entry("models").or_default().clone();
        let list = div()
            .relative()
            .child(ui::scrolls(div().id("models"), &scroll).max_h(px(self.list_room())).flex().flex_col().children(rows).children(none))
            .child(ui::scroll_bar(&scroll, cx));
        div().flex().flex_col().gap(px(4.)).child(ui::search_box("model-search", field, cx)).child(list).into_any_element()
    }

    /// Why an agent cannot be used yet, and what to do about it.
    fn agent_notice(&self, id: AgentId, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let Some(agent) = self.ai.known(id).cloned() else {
            return div().p(px(9.)).child(super::chat::shimmer("agents-wait", "Looking for agents", 12.5, cx)).into_any_element();
        };
        let body = div().px(px(9.)).py(px(8.)).flex().flex_col().items_start().gap(px(9.)).text_size(px(12.5)).line_height(px(18.)).text_color(t.soft);
        let code = |text: String| {
            div().w_full().px(px(10.)).py(px(7.)).rounded(px(8.)).bg(t.field).font_family("Geist Mono").text_size(px(11.5)).line_height(px(17.)).child(text)
        };
        if agent.installed {
            let text = format!(
                "{} brings tools of its own, and nothing forces it to leave them alone. It is told to use only the design tools, and what it asks for beyond them is refused.",
                agent.name
            );
            let on = ui::button("allow-agent", "Use it all the same", true, cx).debug_selector(|| "allow-agent".into()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.prefs.ai.allowed.push(id.as_str().into());
                    this.save_ai(cx);
                    this.want_models(cx);
                    cx.notify();
                },
            ));
            return body.child(text).child(on).into_any_element();
        }
        if self.ai.installing.contains(id.as_str()) {
            return body.child(super::chat::shimmer("installing", format!("Installing {}", agent.name), 12.5, cx)).into_any_element();
        }
        let body = body.child(format!("{} is not on this computer.", agent.name));
        match agent.install {
            Some(command) => {
                let go =
                    ui::button("install-agent", "Install", true, cx).debug_selector(|| "install-agent".into()).on_click(cx.listener(move |this, _, _, cx| {
                        this.ai.installing.insert(id.as_str().into());
                        this.agents(cx).install(id);
                        cx.notify();
                    }));
                body.child("Install runs this command:").child(code(command)).child(go).into_any_element()
            }
            None => body.children(agent.hint.map(code)).into_any_element(),
        }
    }

    /// Agents of the public list that can be added.
    fn more_agents(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let entries = match &self.ai.registry {
            Some(Load::Here(all)) => all.clone(),
            Some(Load::Failed(why)) => return div().px(px(9.)).py(px(8.)).text_size(px(12.5)).text_color(t.muted).child(why.clone()).into_any_element(),
            _ => return div().p(px(9.)).child(super::chat::shimmer("registry-wait", "Loading the list of agents", 12.5, cx)).into_any_element(),
        };
        let here: Vec<&str> = self.ai.catalog.iter().flatten().filter(|a| a.installed).map(|a| a.id.as_str()).collect();
        let rows: Vec<_> = entries
            .into_iter()
            .enumerate()
            .map(|(i, entry)| {
                let slug = format!("acp.{}", entry.id);
                let busy = self.ai.installing.contains(&slug);
                let added = here.contains(&slug.as_str());
                let text = if entry.description.is_empty() { entry.id.clone() } else { entry.description.clone() };
                let words = div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(px(13.)).child(entry.name.clone()))
                    .child(div().truncate().text_size(px(11.5)).text_color(t.faint).child(text.clone()));
                let row = div().id(("entry", i)).help(text).px(px(9.)).py(px(5.)).flex().flex_none().items_center().gap(px(8.)).child(words);
                if busy {
                    row.child(super::chat::shimmer(format!("adding-{i}"), "Adding", 12., cx))
                } else if added {
                    row.child(div().text_size(px(12.)).text_color(t.faint).child("Added"))
                } else {
                    row.child(ui::button(("add-entry", i), "Add", false, cx).on_click(cx.listener(move |this, _, _, cx| {
                        this.ai.installing.insert(format!("acp.{}", entry.id));
                        this.agents(cx).install_entry(entry.clone());
                        cx.notify();
                    })))
                }
            })
            .collect();
        let scroll = self.ai.scrolls.entry("registry").or_default().clone();
        let note = div()
            .px(px(9.))
            .pb(px(4.))
            .text_size(px(11.5))
            .text_color(t.faint)
            .child("From the public list of the Agent Client Protocol. Add downloads the program of its maker.");
        let list = div()
            .relative()
            .child(ui::scrolls(div().id("registry"), &scroll).max_h(px(self.list_room())).flex().flex_col().children(rows))
            .child(ui::scroll_bar(&scroll, cx));
        div().flex().flex_col().child(note).child(list).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_keep_their_names() {
        for level in ["minimal", "low", "medium", "high", "xhigh", "max", "ultra"] {
            assert_eq!(level_id(level_of(Some(level)).unwrap()), level);
        }
        assert_eq!(level_of(Some("much")), None);
    }
}
