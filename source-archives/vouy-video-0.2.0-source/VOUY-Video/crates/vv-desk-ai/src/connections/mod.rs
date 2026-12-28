//! Two parts of the settings (6.12): Connections, which is everything that joins the editor with other programs and
//! services, and Control.
//!
//! - `own`: the built-in AI with a key of the person's own
//! - `agents`: programs that work in the open project
//! - `servers`: MCP servers the editor uses
//! - `services`: services that make media, with their keys
//! - `control`: what an AI gets, how often it asks, and what it may do outside the film

mod agents;
mod control;
pub mod own;
mod question;
mod servers;
mod services;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, App, AppContext, ClickEvent, Context, Div, ElementId, Entity, Global, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_connect::Status;
use vv_connect::permissions::{Policy, Rule, Scope};
use vv_connect::providers::{Provider, ProviderInfo, Task};
use vv_core::control::Defaults;

use super::assistant::desk;
use crate::registry::{PanelDef, Registry, SettingsPage};
use crate::commands::command;
use crate::prefs;
use crate::kit::{chapter, column, says};
use crate::theme::{BW, R_BTN, R_FIELD, Sizes, Theme, mono};
use crate::ui::{Reachable, Scroller, h, heading, icon, icon_button, peak_dot, scroll_area, v};
pub use question::{Asked, ask};
use services::Check;

/// The saved rules for everybody, and those for single agents.
const POLICY: &str = "agents.policy";
const RULES: &str = "agents.rules";
/// What an AI gets and how often it asks, when a hand-over does not say it.
const DEFAULTS: &str = "control.defaults";
/// Results of the last check of each service.
const CHECKS: &str = "connections.checks";

pub fn register(r: &mut Registry) {
    r.panel(PanelDef {
        id: "connections",
        name: "Connections",
        icon: "plug",
        min: (340., 260.),
        bare: false,
        make: |window, cx| Connections::new(window, cx).into(),
    });
    r.settings_page(SettingsPage { id: "connections", name: "Connections", icon: "plug", make: |window, cx| Connections::new(window, cx).into() });
    r.settings_page(SettingsPage { id: "control", name: "Control", icon: "shield-check", make: |window, cx| control::Control::new(window, cx).into() });
    for (name, page) in NAMES {
        r.setting(name, page);
    }
    r.command(command("connections.agents", "Connect an agent", "Connections", "robot", |w, cx| open(Page::Agents, w, cx)));
    r.command(command("connections.servers", "MCP servers", "Connections", "server", |w, cx| open(Page::Servers, w, cx)));
    r.command(command("connections.providers", "Services that make pictures and sound", "Connections", "key", |w, cx| open(Page::Providers, w, cx)));
    r.command(command("connections.model", "The built-in AI and your API keys", "Connections", "wand", |w, cx| open(Page::Model, w, cx)));
    r.command(command("connections.permissions", "Permissions of agents", "Connections", "shield-check", |w, cx| open(Page::Permissions, w, cx)));
}

/// Every setting of these parts by name, for "Do or find anything".
const NAMES: [(&str, &str); 13] = [
    ("Let agents connect", "connections"),
    ("Set up Claude Code, Codex or another program", "connections"),
    ("Keys of agents", "connections"),
    ("API key of the built-in AI", "connections"),
    ("Model of the built-in AI", "connections"),
    ("Servers and services the AI may use", "connections"),
    ("What an AI gets", "control"),
    ("How often an AI asks", "control"),
    ("What an AI may do outside the film", "control"),
    ("Budget of the built-in AI", "control"),
    ("Rules for one agent", "control"),
    ("Folders an AI may use", "control"),
    ("Network and spending", "control"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Agents,
    Servers,
    Providers,
    Model,
    Permissions,
}

/// The sections in their order, with their titles. The services stand in the list of the servers.
const PAGES: [(Page, &str); 4] =
    [(Page::Agents, "Agents on this computer"), (Page::Model, "The built-in AI"), (Page::Servers, "Servers and services the AI may use"), (Page::Providers, "")];

/// The section that was asked for last. The part goes there when it is drawn next.
struct At(Entity<Page>);

impl Global for At {}

fn at(cx: &mut App) -> Entity<Page> {
    if !cx.has_global::<At>() {
        let page = cx.new(|_| Page::Agents);
        cx.set_global(At(page));
    }
    cx.global::<At>().0.clone()
}

/// Opens the settings at one of the pages.
pub fn open(page: Page, window: &mut Window, cx: &mut App) {
    if page == Page::Permissions {
        return crate::asks::settings::open(Some("control"), window, cx);
    }
    at(cx).update(cx, |p, cx| {
        *p = page;
        cx.notify();
    });
    crate::asks::settings::open(Some("connections"), window, cx);
}

/// Gives the engine the saved rules, and what an AI gets by default. Runs once at the start.
pub fn load_rules(cx: &App) {
    let approvals = &crate::agents::app(cx).approvals;
    if let Some(policy) = prefs::get(cx).note::<Policy>(POLICY) {
        approvals.set_policy(policy);
    }
    for (who, rules) in saved_rules(cx) {
        approvals.set_agent_rules(&who, rules);
    }
    if let Some(d) = prefs::get(cx).note::<Defaults>(DEFAULTS) {
        crate::agents::app(cx).session.set_control_defaults(d);
    }
}

/// Sets and keeps what an AI gets and how often it asks.
fn set_defaults(d: Defaults, cx: &mut App) {
    crate::agents::app(cx).session.set_control_defaults(d);
    prefs::set(cx, |p| p.remember(DEFAULTS, d));
    cx.refresh_windows();
}

type Rules = BTreeMap<String, BTreeMap<Scope, Rule>>;

fn saved_rules(cx: &App) -> Rules {
    prefs::get(cx).note(RULES).unwrap_or_default()
}

fn set_policy(policy: Policy, cx: &mut App) {
    crate::agents::app(cx).approvals.set_policy(policy.clone());
    prefs::set(cx, |p| p.remember(POLICY, policy));
}

/// Sets and keeps the rules of one agent. Without rules the general ones hold for it again.
fn set_rules(who: &str, rules: BTreeMap<Scope, Rule>, cx: &mut App) {
    crate::agents::app(cx).approvals.set_agent_rules(who, rules.clone());
    let mut all = saved_rules(cx);
    if rules.is_empty() {
        _ = all.remove(who)
    } else {
        _ = all.insert(who.to_owned(), rules)
    }
    prefs::set(cx, |p| p.remember(RULES, all));
}

fn checks(cx: &App) -> BTreeMap<String, Check> {
    prefs::get(cx).note(CHECKS).unwrap_or_default()
}

/// A service can be used when it has what it needs and the last check, if there was one, went well.
fn is_ready(p: &dyn Provider, names: &[String], checks: &BTreeMap<String, Check>) -> bool {
    let info = p.info();
    let check = checks.get(&info.id);
    // Without a key nothing but a check can tell that a server is there.
    if needs_key(&info) { names.contains(&info.credential) && check.is_none_or(|c| c.ok) } else { check.is_some_and(|c| c.ok) }
}

/// Servers of one's own may have a key, but work without one.
fn needs_key(info: &ProviderInfo) -> bool {
    !info.credential.is_empty() && !info.local && info.id != "compatible"
}

/// Services for media that can be used now.
pub fn ready_providers(cx: &App) -> Vec<Arc<dyn Provider>> {
    let tools = crate::agents::app(cx);
    let (names, checks) = (tools.credentials.names(), checks(cx));
    tools.providers.iter().filter(|p| makes_media(p.info().tasks.as_slice()) && is_ready(&***p, &names, &checks)).cloned().collect()
}

fn makes_media(tasks: &[Task]) -> bool {
    tasks.iter().any(|t| *t != Task::Chat)
}

/// The state of a server in words.
pub fn status_name(s: Status) -> &'static str {
    match s {
        Status::Off => "Off",
        Status::Connecting => "Connecting",
        Status::Connected => "Connected",
        Status::NeedsSignIn => "Sign in needed",
        Status::NeedsApproval => "Look at it first",
        Status::Failed => "Not connected",
    }
}

/// How something stands, by the mark before the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sign {
    Good,
    Quiet,
    Wrong,
}

/// How something stands, at the right end of its row. A connection that works is a check and never a white square.
fn state(text: impl Into<SharedString>, sign: Sign, cx: &App) -> Div {
    let t = *Theme::get(cx);
    h().flex_none()
        .gap(px(6.))
        .text_color(t.dim)
        .when(sign == Sign::Good, |d| d.child(icon("check", 16., t.text)))
        .when(sign == Sign::Wrong, |d| d.child(peak_dot(cx)))
        .child(text.into())
}

/// The name of a group of rows inside a section.
fn block(text: &'static str, cx: &App) -> Div {
    div().w_full().pt(px(20.)).pb(px(4.)).child(heading(text, cx))
}

/// Text to copy, in the type of code.
fn text_box(id: impl Into<ElementId>, text: String, what: &'static str, cx: &App) -> Div {
    let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
    let copied = text.clone();
    let words = s.label.on(div()).p(px(8.)).pr(px(40.)).line_height(px(18.)).font_family(mono()).text_color(t.dim).child(text);
    div()
        .relative()
        .w_full()
        .rounded(R_FIELD)
        .border(BW)
        .border_color(t.line2)
        .child(words)
        .child(div().absolute().top(px(4.)).right(px(4.)).child(icon_button(id, "copy").tip("Copy").on_click(move |_, _, cx| agents::copy(copied.clone(), what, cx))))
}

/// The head of a row that opens in its place: a name, a fact in `faint`, and how it stands.
fn opens(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    fact: impl Into<SharedString>,
    open: bool,
    stands: impl IntoElement,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
    let head = h()
        .id(id)
        .h(s.h_row)
        .px(px(8.))
        .gap(px(8.))
        .rounded(R_BTN)
        .hover(move |d| d.bg(t.raise))
        .active(move |d| d.bg(t.hover))
        .reachable(&t)
        .aria_expanded(open)
        .child(icon(if open { "chevron-down" } else { "chevron-right" }, 14., t.dim))
        .child(div().flex_none().max_w(px(280.)).truncate().child(name.into()))
        .child(div().flex_1().min_w_0().truncate().text_color(t.faint).child(fact.into()))
        .child(stands)
        .on_click(click);
    div().mx(px(-8.)).child(head)
}

/// What a row shows once it is open, in line with its name.
fn opened() -> Div {
    v().pl(px(22.)).pt(px(4.)).pb(px(16.)).gap(px(8.))
}

/// The introduction of a section, in one or two sentences.
fn intro(text: impl Into<SharedString>, cx: &App) -> Div {
    says(text, cx).pb(px(4.))
}

/// A sentence with a sign in front.
fn note(sign: Sign, text: impl Into<SharedString>, cx: &App) -> Div {
    let t = *Theme::get(cx);
    let mark = match sign {
        Sign::Good => icon("check", 16., t.text).into_any_element(),
        Sign::Quiet => icon("info", 14., t.dim).into_any_element(),
        Sign::Wrong => peak_dot(cx).mt(px(2.)).into_any_element(),
    };
    h().w_full().items_start().gap(px(8.)).child(h().flex_none().w(px(16.)).h(px(18.)).justify_center().child(mark)).child(says(text, cx).flex_1().min_w_0())
}

/// A name in front of a control.
fn line(name: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> Div {
    h().min_h(Sizes::get(cx).h_field)
        .gap(px(12.))
        .child(div().flex_none().w(px(84.)).text_color(Theme::get(cx).dim).child(name.into()))
        .child(div().flex_1().min_w_0().child(control))
}

struct Connections {
    /// The section to go to, and since when. The rows above it are still read then and push it down.
    go: Option<(Page, Instant)>,
    scroll: Scroller,
    own: Entity<own::Own>,
    agents: Entity<agents::Agents>,
    servers: Entity<servers::Servers>,
    providers: Entity<services::Services>,
}

impl Connections {
    fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        super::assistant::start(window, cx);
        let page = at(cx);
        let desk = desk::desk(cx);
        cx.new(|cx| {
            cx.observe(&page, |c: &mut Self, page, cx| {
                c.go = Some((*page.read(cx), Instant::now()));
                cx.notify();
            })
            .detach();
            cx.observe(&desk, |_, _, cx| cx.notify()).detach();
            Self {
                go: Some((*page.read(cx), Instant::now())),
                scroll: Scroller::new(),
                own: cx.new(|cx| own::Own::new(window, cx)),
                agents: cx.new(agents::Agents::new),
                servers: cx.new(servers::Servers::new),
                providers: cx.new(|cx| services::Services::new(window, cx)),
            }
        })
    }

    fn body(&self, page: Page) -> AnyElement {
        match page {
            Page::Model => self.own.clone().into_any_element(),
            Page::Agents => self.agents.clone().into_any_element(),
            Page::Servers => self.servers.clone().into_any_element(),
            Page::Providers | Page::Permissions => self.providers.clone().into_any_element(),
        }
    }
}

/// By then every row is read.
const SETTLES: Duration = Duration::from_secs(2);

impl Render for Connections {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.go = self.go.filter(|g| g.1.elapsed() < SETTLES);
        if let Some((page, _)) = self.go {
            self.scroll.handle.scroll_to_top_of_item(PAGES.iter().position(|p| p.0 == page).unwrap_or(0));
        }
        let sections = PAGES.iter().enumerate().map(|(i, (page, name))| {
            column().flex_none().when(!name.is_empty(), |d| d.child(chapter(*name, i == 0, cx))).child(self.body(*page))
        });
        let stay = cx.listener(|c: &mut Self, _: &gpui::ScrollEvent, _, _| c.go = None);
        let press = cx.listener(|c: &mut Self, _: &gpui::MouseDownEvent, _, _| c.go = None);
        div().size_full().on_scroll(stay).capture_any_mouse_down(press).child(scroll_area("connections").track(&self.scroll).children(sections).child(div().flex_none().h(px(72.))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_survive_being_saved() {
        let policy = Policy { rules: BTreeMap::from([(Scope::Files, Rule::Allow), (Scope::Run, Rule::Deny)]), folders: vec!["/tmp/a".into()] };
        let back: Policy = serde_json::from_value(serde_json::to_value(&policy).unwrap()).unwrap();
        assert_eq!((back.rules, back.folders), (policy.rules, policy.folders));
        let rules: Rules = BTreeMap::from([("Codex".into(), BTreeMap::from([(Scope::Spend, Rule::Ask)]))]);
        let back: Rules = serde_json::from_value(serde_json::to_value(&rules).unwrap()).unwrap();
        assert_eq!(back, rules);
    }
}
