//! Flock: Vouy's 4-tab multi-model, multi-provider, multi-CLI swarm interface.
//!
//! Strictly follows Vouy Section 7 design rules:
//! - Pure neutral luminance surfaces (zero borders on cards/search bars, zero shadows)
//! - Consistent `rounded_full()` pill buttons & inputs
//! - Crisp `Geist` typography for metadata, tokens, and sequence numbers
//! - 4x4 kinetic dot-matrix loader (`ui::working_indicator`) with NO seconds counter
//! - Cute animated Vouy characters (`crew::faces::face`) across all 4 tabs

use std::collections::HashSet;

use gpui::{
    AnyElement, AppContext, Bounds, Context, Entity, FontWeight, Hsla, IntoElement, ParentElement,
    PathBuilder, Pixels, SharedString, Styled, Subscription, canvas, div, point, prelude::*, px,
};

use crate::app::VouyApp;
use crate::crew::faces::{self, face};
use crate::flock::{
    self, FlockMember, FlockPost, FlockProviderInfo, FlockRole, FlockSession, FlockState,
    FlockStatus,
};
use crate::i18n::tr;
use crate::theme::Theme;
use crate::ui::text_input::{InputEvent, TextInput};
use crate::ui::{button, icon, working_indicator};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlockTab {
    Overview,
    Board,
    Members,
    Graph,
}

impl FlockTab {
    const ALL: [FlockTab; 4] = [
        FlockTab::Overview,
        FlockTab::Board,
        FlockTab::Members,
        FlockTab::Graph,
    ];

    fn label(self) -> &'static str {
        match self {
            FlockTab::Overview => "Overview",
            FlockTab::Board => "Board",
            FlockTab::Members => "Members",
            FlockTab::Graph => "Graph",
        }
    }

    fn id(self) -> &'static str {
        match self {
            FlockTab::Overview => "flock-tab-overview",
            FlockTab::Board => "flock-tab-board",
            FlockTab::Members => "flock-tab-members",
            FlockTab::Graph => "flock-tab-graph",
        }
    }
}

pub struct FlockUiState {
    pub open: bool,
    pub tab: FlockTab,
    pub sessions: Vec<FlockSession>,
    pub active_id: Option<String>,
    pub providers: Vec<FlockProviderInfo>,
    pub board_filter: Option<String>,
    pub selected_node: Option<String>,
    pub adding_member: bool,
    pub new_member_role: FlockRole,
    pub new_member_provider_idx: usize,
    pub new_member_model_idx: usize,
    pub picker_member: Option<String>,
    pub session_menu_open: bool,
    pub goal_input: Entity<TextInput>,
    pub board_input: Entity<TextInput>,
    pub member_name_input: Entity<TextInput>,
    pub member_brief_input: Entity<TextInput>,
    pub notice: Option<String>,
    pub running_members: HashSet<String>,
    loaded: bool,
}

impl FlockUiState {
    pub fn new(cx: &mut Context<VouyApp>) -> (Self, Vec<Subscription>) {
        let goal_input = cx.new(|cx| {
            TextInput::new("Describe a goal to launch a multi-agent Flock...", cx).translated()
        });
        let board_input = cx.new(|cx| {
            TextInput::new("Message @member or @all on the board...", cx).translated()
        });
        let member_name_input =
            cx.new(|cx| TextInput::new("Agent name (e.g. designer, auditor)", cx).translated());
        let member_brief_input = cx.new(|cx| {
            TextInput::new("What this agent owns and what done looks like...", cx).translated()
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe(&goal_input, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Submit(_)) {
                this.flock_launch_from_input(cx);
            }
            cx.notify();
        }));
        subs.push(cx.subscribe(&board_input, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Submit(_)) {
                this.flock_send_board_message(cx);
            }
            cx.notify();
        }));
        for inp in [&member_name_input, &member_brief_input] {
            subs.push(cx.subscribe(inp, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Submit(_)) && this.flock.adding_member {
                    this.flock_submit_new_member(cx);
                }
                cx.notify();
            }));
        }

        let state = Self {
            open: false,
            tab: FlockTab::Overview,
            sessions: Vec::new(),
            active_id: None,
            providers: Vec::new(),
            board_filter: None,
            selected_node: None,
            adding_member: false,
            new_member_role: FlockRole::Worker,
            new_member_provider_idx: 0,
            new_member_model_idx: 0,
            picker_member: None,
            session_menu_open: false,
            goal_input,
            board_input,
            member_name_input,
            member_brief_input,
            notice: None,
            running_members: HashSet::new(),
            loaded: false,
        };
        (state, subs)
    }

    pub fn active_session(&self) -> Option<&FlockSession> {
        let id = self.active_id.as_deref()?;
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut FlockSession> {
        let id = self.active_id.clone()?;
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    /// Number of currently running Flocks (for the subtle sidebar active count pill).
    pub fn active_running_count(&self) -> usize {
        self.sessions
            .iter()
            .filter(|s| s.status == FlockStatus::Running)
            .count()
    }
}

fn format_tokens(n: u64) -> String {
    match n {
        0..1_000 => format!("{n}"),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1_000.0),
        _ => format!("{:.2}M", n as f64 / 1_000_000.0),
    }
}

fn short_model(model: &str) -> String {
    let tail = model.rsplit('/').next().unwrap_or(model);
    if tail.chars().count() > 26 {
        let clipped: String = tail.chars().take(24).collect();
        format!("{clipped}..")
    } else {
        tail.to_string()
    }
}

fn status_color(status: FlockStatus, t: &Theme) -> Hsla {
    match status {
        FlockStatus::Running => t.accent,
        FlockStatus::Done => t.good,
        FlockStatus::Paused => t.info,
        FlockStatus::Stopped => t.danger,
        FlockStatus::Idle => t.muted,
    }
}

fn state_color(state: FlockState, t: &Theme) -> Hsla {
    match state {
        FlockState::Working => t.accent,
        FlockState::Done => t.good,
        FlockState::Error => t.danger,
        FlockState::Stopped => t.danger,
        FlockState::Waiting => t.muted,
    }
}

impl VouyApp {
    pub fn open_flock(&mut self, cx: &mut Context<Self>) {
        self.finish_dictation(false, cx);
        self.menu = None;
        self.settings_open = false;
        self.attention_open = false;
        self.tides.open = false;
        self.crew.open = false;
        self.glide.open = false;
        self.ext.open = false;
        self.flock.open = true;
        self.flock.session_menu_open = false;
        self.flock.providers = flock::available_providers();
        if !self.flock.loaded {
            self.flock.sessions = flock::load();
            self.flock.loaded = true;
            if self.flock.active_id.is_none() {
                self.flock.active_id = self.flock.sessions.first().map(|s| s.id.clone());
            }
        }
        cx.notify();
    }

    fn default_flock_provider_model(&self) -> (String, String) {
        if let Some(p) = self.flock.providers.iter().find(|p| p.connected) {
            return (p.id.clone(), p.default_model.clone());
        }
        if let Some(p) = self.flock.providers.first() {
            return (p.id.clone(), p.default_model.clone());
        }
        ("claude-code".to_string(), "claude-sonnet-4-5".to_string())
    }

    /// Creates and launches a new Flock with `goal`, then navigates directly to the Flock view.
    pub fn launch_flock_with_goal(&mut self, goal: String, cx: &mut Context<Self>) {
        let trimmed = goal.trim().to_string();
        self.open_flock(cx);
        if trimmed.is_empty() {
            self.flock.tab = FlockTab::Overview;
            cx.notify();
            return;
        }
        let (provider, model) = self.default_flock_provider_model();
        let session = flock::create_flock(&trimmed, &provider, &model);
        let session_id = session.id.clone();
        self.flock.sessions.insert(0, session);
        self.flock.active_id = Some(session_id.clone());
        self.flock.board_filter = None;
        self.flock.selected_node = None;
        self.flock.notice = None;
        self.flock.tab = FlockTab::Overview;
        self.save_flocks();
        self.pump_flock_turns(session_id, cx);
        cx.notify();
    }

    fn save_flocks(&mut self) {
        if let Err(err) = flock::save(&self.flock.sessions) {
            self.flock.notice = Some(err);
        }
    }

    fn flock_launch_from_input(&mut self, cx: &mut Context<Self>) {
        let goal = self.flock.goal_input.read(cx).text().trim().to_string();
        if goal.is_empty() {
            return;
        }
        self.flock.goal_input.update(cx, |i, cx| i.clear(cx));
        self.launch_flock_with_goal(goal, cx);
    }

    fn flock_send_board_message(&mut self, cx: &mut Context<Self>) {
        let text = self.flock.board_input.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(session_id) = self.flock.active_id.clone() else {
            return;
        };
        if let Some(session) = self.flock.active_session_mut() {
            flock::post_message(session, "user", "You", &text);
            if matches!(session.status, FlockStatus::Idle | FlockStatus::Done) {
                session.status = FlockStatus::Running;
            }
        }
        self.flock.board_input.update(cx, |i, cx| i.clear(cx));
        self.flock.notice = None;
        self.save_flocks();
        self.pump_flock_turns(session_id, cx);
        cx.notify();
    }

    fn flock_toggle_pause(&mut self, cx: &mut Context<Self>) {
        let Some(session_id) = self.flock.active_id.clone() else {
            return;
        };
        let mut should_pump = false;
        if let Some(session) = self.flock.active_session_mut() {
            if session.status == FlockStatus::Running {
                flock::pause(session);
            } else {
                flock::resume(session);
                should_pump = true;
            }
        }
        self.save_flocks();
        if should_pump {
            self.pump_flock_turns(session_id, cx);
        }
        cx.notify();
    }

    fn flock_stop(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.flock.active_session_mut() {
            flock::stop(session);
        }
        self.flock.running_members.clear();
        self.save_flocks();
        cx.notify();
    }

    fn flock_submit_new_member(&mut self, cx: &mut Context<Self>) {
        let name = self.flock.member_name_input.read(cx).text().trim().to_string();
        if name.is_empty() {
            self.flock.notice = Some(tr("Enter an agent name first."));
            cx.notify();
            return;
        }
        let brief = self.flock.member_brief_input.read(cx).text().trim().to_string();
        let role = self.flock.new_member_role;
        let (provider, model) = self
            .flock
            .providers
            .get(self.flock.new_member_provider_idx)
            .map(|p| {
                let m = p
                    .models
                    .get(self.flock.new_member_model_idx)
                    .cloned()
                    .unwrap_or_else(|| p.default_model.clone());
                (p.id.clone(), m)
            })
            .unwrap_or_else(|| self.default_flock_provider_model());

        if let Some(session) = self.flock.active_session_mut() {
            flock::add_member(session, &name, role, &provider, &model, &brief);
        }
        self.flock.member_name_input.update(cx, |i, cx| i.clear(cx));
        self.flock.member_brief_input.update(cx, |i, cx| i.clear(cx));
        self.flock.adding_member = false;
        self.flock.notice = None;
        self.save_flocks();
        cx.notify();
    }

    fn flock_remove_member(&mut self, member_id: String, cx: &mut Context<Self>) {
        if let Some(session) = self.flock.active_session_mut() {
            flock::remove_member(session, &member_id);
        }
        self.flock.running_members.remove(&member_id);
        if self.flock.selected_node.as_deref() == Some(member_id.as_str()) {
            self.flock.selected_node = None;
        }
        if self.flock.board_filter.as_deref() == Some(member_id.as_str()) {
            self.flock.board_filter = None;
        }
        self.save_flocks();
        cx.notify();
    }

    fn flock_set_member_model(
        &mut self,
        member_id: String,
        provider: String,
        model: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.flock.active_session_mut() {
            flock::set_member_model(session, &member_id, &provider, &model);
        }
        self.flock.picker_member = None;
        self.save_flocks();
        cx.notify();
    }

    fn pump_flock_turns(&mut self, session_id: String, cx: &mut Context<Self>) {
        let pending = {
            let Some(session) = self.flock.sessions.iter().find(|s| s.id == session_id) else {
                return;
            };
            if session.status != FlockStatus::Running {
                return;
            }
            flock::next_pending_members(session)
        };

        let cwd = Some(self.active_cwd()).filter(|c| !c.is_empty());

        for member_id in pending {
            if self.flock.running_members.contains(&member_id) {
                continue;
            }
            let Some(session_clone) = self.flock.sessions.iter_mut().find(|s| s.id == session_id).map(|s| {
                if let Some(m) = s.members.iter_mut().find(|m| m.id == member_id) {
                    m.state = FlockState::Working;
                }
                s.clone()
            }) else {
                continue;
            };

            self.flock.running_members.insert(member_id.clone());
            let (tx, rx) = futures::channel::oneshot::channel();
            let mid_for_dispatch = member_id.clone();
            flock::dispatch_flock_turn(session_clone, mid_for_dispatch, cwd.clone(), move |res| {
                let _ = tx.send(res);
            });

            let sid = session_id.clone();
            let mid = member_id.clone();
            cx.spawn(async move |this, cx| {
                let Ok(result) = rx.await else { return };
                let _ = this.update(cx, |app, cx| {
                    app.flock.running_members.remove(&mid);
                    match result {
                        Ok((updated_session, _outcome)) => {
                            if let Some(slot) = app.flock.sessions.iter_mut().find(|s| s.id == sid) {
                                // Preserve pause/stop if the user paused/stopped mid-turn.
                                let user_stopped = matches!(
                                    slot.status,
                                    FlockStatus::Paused | FlockStatus::Stopped
                                );
                                *slot = updated_session;
                                if user_stopped {
                                    slot.status = FlockStatus::Paused;
                                }
                            }
                            app.save_flocks();
                            app.pump_flock_turns(sid.clone(), cx);
                        }
                        Err((updated_session, err)) => {
                            if let Some(slot) = app.flock.sessions.iter_mut().find(|s| s.id == sid) {
                                *slot = updated_session;
                            }
                            app.flock.notice = Some(err);
                            app.save_flocks();
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub fn render_flock(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let session = self.flock.active_session().cloned();
        let tab = self.flock.tab;

        let body: AnyElement = match tab {
            FlockTab::Overview => self.render_flock_overview(session.as_ref(), cx),
            FlockTab::Board => self.render_flock_board(session.as_ref(), cx),
            FlockTab::Members => self.render_flock_members(session.as_ref(), cx),
            FlockTab::Graph => self.render_flock_graph(session.as_ref(), cx),
        };

        div()
            .id("flock-root")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(t.canvas)
            .font_family("Geist")
            .child(self.render_flock_header(session.as_ref(), cx))
            .children(self.flock.notice.as_ref().map(|msg| {
                div()
                    .mx(px(28.))
                    .mt(px(8.))
                    .px(px(14.))
                    .py(px(8.))
                    .rounded(px(12.))
                    .bg(t.danger.opacity(0.14))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(div().text_size(px(12.5)).text_color(t.danger).child(msg.clone()))
                    .child(
                        div()
                            .id("flock-notice-close")
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(t.muted)
                            .hover(|s| s.text_color(t.text))
                            .child(tr("Dismiss"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.flock.notice = None;
                                cx.notify();
                            })),
                    )
            }))
            .child(div().flex_1().min_h_0().w_full().flex().flex_col().child(body))
            .into_any_element()
    }

    fn render_flock_header(
        &self,
        session: Option<&FlockSession>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *Theme::get(cx);
        let title = session
            .map(|s| s.title.clone())
            .unwrap_or_else(|| tr("Flock"));
        let tokens = session.map(|s| s.total_tokens).unwrap_or(0);
        let is_running = session.is_some_and(|s| s.status == FlockStatus::Running);
        let is_paused = session.is_some_and(|s| s.status == FlockStatus::Paused);
        let has_session = session.is_some();

        let tabs = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .p(px(3.))
            .rounded_full()
            .bg(t.composer)
            .children(FlockTab::ALL.into_iter().map(|tab| {
                let active = self.flock.tab == tab;
                div()
                    .id(tab.id())
                    .h(px(28.))
                    .px(px(13.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active { t.text } else { t.muted })
                    .when(active, |d| d.bg(t.selected))
                    .when(!active, |d| d.hover(|s| s.bg(t.hover).text_color(t.text)))
                    .child(tr(tab.label()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.flock.tab = tab;
                        this.flock.session_menu_open = false;
                        cx.notify();
                    }))
            }));

        div()
            .w_full()
            .px(px(28.))
            .pt(px(12.))
            .pb(px(14.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        // Flock selector / title
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .id("flock-selector")
                                    .h(px(32.))
                                    .px(px(12.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .rounded_full()
                                    .bg(t.composer)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.hover))
                                    .child(icon("crew", 15., t.soft))
                                    .child(
                                        div()
                                            .max_w(px(260.))
                                            .truncate()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text)
                                            .child(title),
                                    )
                                    .when(!self.flock.sessions.is_empty(), |d| {
                                        d.child(icon("chevron-down", 12., t.muted))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.flock.sessions.is_empty() {
                                            this.flock.session_menu_open =
                                                !this.flock.session_menu_open;
                                            cx.notify();
                                        }
                                    })),
                            )
                            .when(self.flock.session_menu_open && !self.flock.sessions.is_empty(), |d| {
                                d.child(
                                    div()
                                        .id("flock-session-menu")
                                        .absolute()
                                        .top(px(38.))
                                        .left_0()
                                        .w(px(290.))
                                        .p(px(6.))
                                        .rounded(px(14.))
                                        .bg(t.menu)
                                        .occlude()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .children(self.flock.sessions.iter().enumerate().map(|(idx, s)| {
                                            let sid = s.id.clone();
                                            let selected = self.flock.active_id.as_deref() == Some(s.id.as_str());
                                            let st_col = status_color(s.status, &t);
                                            div()
                                                .id(("flock-pick", idx))
                                                .h(px(34.))
                                                .px(px(10.))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.))
                                                .rounded(px(10.))
                                                .cursor_pointer()
                                                .when(selected, |x| x.bg(t.selected))
                                                .hover(|x| x.bg(t.hover))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .truncate()
                                                        .text_size(px(13.))
                                                        .text_color(if selected { t.text } else { t.soft })
                                                        .child(s.title.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(st_col)
                                                        .child(s.status.label()),
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.flock.active_id = Some(sid.clone());
                                                    this.flock.session_menu_open = false;
                                                    this.flock.board_filter = None;
                                                    this.flock.selected_node = None;
                                                    cx.notify();
                                                }))
                                        })),
                                )
                            }),
                    )
                    .child(
                        // Right controls: compact token counter + New Flock + Pause/Resume + Stop
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when(has_session, |d| {
                                d.child(
                                    div()
                                        .h(px(28.))
                                        .px(px(10.))
                                        .flex()
                                        .items_center()
                                        .rounded_full()
                                        .bg(t.composer)
                                        .font_family("Geist")
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.muted)
                                        .child(format!("{} tokens", format_tokens(tokens))),
                                )
                            })
                            .child(
                                button("flock-new-btn", tr("New Flock"), true, cx).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.flock.tab = FlockTab::Overview;
                                        this.flock.session_menu_open = false;
                                        window.focus(
                                            &gpui::Focusable::focus_handle(
                                                this.flock.goal_input.read(cx),
                                                cx,
                                            ),
                                            cx,
                                        );
                                        cx.notify();
                                    }),
                                ),
                            )
                            .when(is_running || is_paused, |d| {
                                d.child(
                                    button(
                                        "flock-pause-btn",
                                        tr(if is_running { "Pause" } else { "Resume" }),
                                        false,
                                        cx,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.flock_toggle_pause(cx);
                                    })),
                                )
                                .child(
                                    button("flock-stop-btn", tr("Stop"), false, cx)
                                        .text_color(t.danger)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.flock_stop(cx);
                                        })),
                                )
                            }),
                    ),
            )
            .child(div().flex().items_center().justify_between().child(tabs))
    }

    // -------------------------------------------------------------------------
    // Tab 1: Overview
    // -------------------------------------------------------------------------
    fn render_flock_overview(
        &self,
        session: Option<&FlockSession>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);

        // Quick-launch goal composer (always available at top of Overview)
        let composer = div()
            .w_full()
            .p(px(14.))
            .rounded(px(16.))
            .bg(t.composer)
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(36.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(t.field)
                    .text_size(px(13.5))
                    .child(self.flock.goal_input.clone()),
            )
            .child(
                button("flock-launch-go", tr("Launch Flock"), true, cx)
                    .h(px(36.))
                    .px(px(16.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.flock_launch_from_input(cx);
                    })),
            );

        let mut content = div()
            .id("flock-overview-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(28.))
            .pb(px(32.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(composer);

        let Some(session) = session else {
            // Open empty state (zero boxed empty states per Section 2)
            return content
                .child(
                    div()
                        .pt(px(36.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(14.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    face(flock::character_look(0), 46.)
                                        .moving("flock-empty-0", "idle"),
                                )
                                .child(
                                    face(flock::character_look(1), 46.)
                                        .moving("flock-empty-1", "happy"),
                                )
                                .child(
                                    face(flock::character_look(2), 46.)
                                        .moving("flock-empty-2", "work"),
                                )
                                .child(
                                    face(flock::character_look(3), 46.)
                                        .moving("flock-empty-3", "idle"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text)
                                .child(tr("Coordinate multiple models and CLIs together")),
                        )
                        .child(
                            div()
                                .max_w(px(460.))
                                .text_center()
                                .text_size(px(13.))
                                .text_color(t.muted)
                                .child(tr(
                                    "Enter a goal above or type /flock anywhere in a chat message to spin up a Coordinator, Workers, and Verifier.",
                                )),
                        ),
                )
                .into_any_element();
        };

        let any_working = session
            .members
            .iter()
            .any(|m| m.state == FlockState::Working);

        // Goal & live status summary
        let summary = div()
            .w_full()
            .p(px(18.))
            .rounded(px(16.))
            .bg(t.composer)
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(15.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(session.title.clone()),
                    )
                    .child(if any_working {
                        working_indicator("flock-ov-working", tr("Working"), cx).into_any_element()
                    } else {
                        div()
                            .h(px(24.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(status_color(session.status, &t).opacity(0.16))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(status_color(session.status, &t))
                            .child(session.status.label())
                            .into_any_element()
                    }),
            )
            .child(
                div()
                    .text_size(px(13.5))
                    .text_color(t.soft)
                    .child(session.goal.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .pt(px(2.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.muted)
                    .child(format!("{} agents", session.members.len()))
                    .child(format!("{} board posts", session.board.len()))
                    .child(format!("{} threads", session.threads.len()))
                    .child(format!("{} tokens", format_tokens(session.total_tokens))),
            );

        content = content.child(summary);

        // Coordinator / Orchestrator spotlight card(s)
        let leads: Vec<&FlockMember> = session
            .members
            .iter()
            .filter(|m| matches!(m.role, FlockRole::Coordinator | FlockRole::Orchestrator))
            .collect();
        if !leads.is_empty() {
            content = content
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.muted)
                        .child(tr("Leadership")),
                )
                .child(div().flex().flex_wrap().gap(px(12.)).children(leads.into_iter().map(
                    |lead| {
                        let look = flock::character_look(lead.character_idx);
                        let key = SharedString::from(format!("flock-lead-{}", lead.id));
                        let prov = flock::provider_label(&lead.provider);
                        div()
                            .flex_1()
                            .min_w(px(280.))
                            .p(px(16.))
                            .rounded(px(16.))
                            .bg(t.composer)
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(face(look, 50.).moving(key, lead.state.face_motion()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(
                                                div()
                                                    .text_size(px(14.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(t.text)
                                                    .child(lead.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .h(px(20.))
                                                    .px(px(8.))
                                                    .flex()
                                                    .items_center()
                                                    .rounded_full()
                                                    .bg(t.hover)
                                                    .text_size(px(11.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(t.soft)
                                                    .child(lead.role.label()),
                                            )
                                            .child(
                                                div()
                                                    .h(px(20.))
                                                    .px(px(8.))
                                                    .flex()
                                                    .items_center()
                                                    .rounded_full()
                                                    .bg(t.field)
                                                    .text_size(px(11.))
                                                    .text_color(t.muted)
                                                    .child(format!(
                                                        "{prov} · {}",
                                                        short_model(&lead.model)
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(t.muted)
                                            .truncate()
                                            .child(if lead.current_task.is_empty() {
                                                lead.brief.clone()
                                            } else {
                                                lead.current_task.clone()
                                            }),
                                    )
                                    .when(lead.state == FlockState::Working, |d| {
                                        d.child(working_indicator(
                                            SharedString::from(format!("lead-wk-{}", lead.id)),
                                            tr("Working"),
                                            cx,
                                        ))
                                    }),
                            )
                    },
                )));
        }

        // Grouped Work Threads
        content = content.child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.muted)
                .child(tr("Work Threads")),
        );

        let threads_list = div().flex().flex_col().gap(px(10.)).children(
            session.threads.iter().enumerate().map(|(idx, th)| {
                let assigned: Vec<&FlockMember> = th
                    .member_ids
                    .iter()
                    .filter_map(|id| session.members.iter().find(|m| &m.id == id))
                    .collect();
                let done_count = assigned
                    .iter()
                    .filter(|m| m.state == FlockState::Done)
                    .count();
                let total_assigned = assigned.len().max(1);
                let pct = if th.done {
                    1.0_f32
                } else {
                    (done_count as f32 / total_assigned as f32).clamp(0.08, 1.0)
                };

                div()
                    .id(("flock-thread", idx))
                    .w_full()
                    .p(px(16.))
                    .rounded(px(16.))
                    .bg(t.composer)
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text)
                                    .child(th.title.clone()),
                            )
                            .child(
                                div()
                                    .h(px(22.))
                                    .px(px(9.))
                                    .flex()
                                    .items_center()
                                    .rounded_full()
                                    .bg(if th.done {
                                        t.good.opacity(0.16)
                                    } else {
                                        t.hover
                                    })
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if th.done { t.good } else { t.soft })
                                    .child(if th.done { tr("Done") } else { tr("Active") }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(t.muted)
                            .child(th.goal.clone()),
                    )
                    // Progress bar (luminance fill, zero borders)
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded_full()
                            .bg(t.field)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(pct))
                                    .rounded_full()
                                    .bg(if th.done { t.good } else { t.accent }),
                            ),
                    )
                    // Assigned character avatars
                    .child(div().flex().items_center().gap(px(8.)).children(
                        assigned.into_iter().map(|m| {
                            let look = flock::character_look(m.character_idx);
                            let key = SharedString::from(format!("th-{idx}-{}", m.id));
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .h(px(28.))
                                .pl(px(3.))
                                .pr(px(10.))
                                .rounded_full()
                                .bg(t.field)
                                .child(face(look, 22.).moving(key, m.state.face_motion()))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(t.soft)
                                        .child(m.name.clone()),
                                )
                        }),
                    ))
            }),
        );

        content.child(threads_list).into_any_element()
    }

    // -------------------------------------------------------------------------
    // Tab 2: Board
    // -------------------------------------------------------------------------
    fn render_flock_board(
        &self,
        session: Option<&FlockSession>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);
        let Some(session) = session else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.5))
                .text_color(t.muted)
                .child(tr("Launch a Flock on Overview to start the shared message board."))
                .into_any_element();
        };

        // Member filter pills (single horizontal bar)
        let filter_bar = div()
            .px(px(28.))
            .pb(px(10.))
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.))
            .child({
                let active = self.flock.board_filter.is_none();
                div()
                    .id("flock-bf-all")
                    .h(px(28.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if active { t.selected } else { t.composer })
                    .hover(|s| s.bg(t.hover))
                    .text_size(px(12.))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active { t.text } else { t.muted })
                    .child(format!("All ({})", session.board.len()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.flock.board_filter = None;
                        cx.notify();
                    }))
            })
            .children(session.members.iter().enumerate().map(|(idx, m)| {
                let mid = m.id.clone();
                let active = self.flock.board_filter.as_deref() == Some(m.id.as_str());
                let look = flock::character_look(m.character_idx);
                div()
                    .id(("flock-bf", idx))
                    .h(px(28.))
                    .pl(px(4.))
                    .pr(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if active { t.selected } else { t.composer })
                    .hover(|s| s.bg(t.hover))
                    .text_size(px(12.))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if active { t.text } else { t.soft })
                    .child(face(look, 20.))
                    .child(m.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.flock.board_filter =
                            if this.flock.board_filter.as_deref() == Some(mid.as_str()) {
                                None
                            } else {
                                Some(mid.clone())
                            };
                        cx.notify();
                    }))
            }));

        let filtered: Vec<&FlockPost> = session
            .board
            .iter()
            .filter(|p| match self.flock.board_filter.as_deref() {
                None => true,
                Some(mid) => {
                    if p.from_id == mid {
                        return true;
                    }
                    session
                        .members
                        .iter()
                        .find(|m| m.id == mid)
                        .is_some_and(|m| {
                            let low = m.name.to_lowercase();
                            p.mentions.iter().any(|x| x == &low || x == "all")
                        })
                }
            })
            .collect();

        let posts = div()
            .id("flock-board-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(28.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(filtered.into_iter().map(|post| {
                let sender = session.members.iter().find(|m| m.id == post.from_id);
                let look = sender
                    .map(|m| flock::character_look(m.character_idx))
                    .unwrap_or("vouy");
                let role_label = sender.map(|m| m.role.label()).unwrap_or("You");
                let prov_badge = sender.map(|m| {
                    format!(
                        "{} · {}",
                        flock::provider_label(&m.provider),
                        short_model(&m.model)
                    )
                });
                let dark = t.is_dark();
                let name_tint = faces::ink(look, dark);

                div()
                    .id(("flock-post", post.seq as usize))
                    .w_full()
                    .p(px(14.))
                    .rounded(px(16.))
                    .bg(t.composer)
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .child(face(look, 34.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.faint)
                                            .child(format!("#{}", post.seq)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if sender.is_some() {
                                                name_tint
                                            } else {
                                                t.text
                                            })
                                            .child(post.from_name.clone()),
                                    )
                                    .child(
                                        div()
                                            .h(px(19.))
                                            .px(px(7.))
                                            .flex()
                                            .items_center()
                                            .rounded_full()
                                            .bg(t.hover)
                                            .text_size(px(11.))
                                            .text_color(t.muted)
                                            .child(role_label),
                                    )
                                    .children(prov_badge.map(|pb| {
                                        div()
                                            .h(px(19.))
                                            .px(px(8.))
                                            .flex()
                                            .items_center()
                                            .rounded_full()
                                            .bg(t.field)
                                            .text_size(px(11.))
                                            .text_color(t.muted)
                                            .child(pb)
                                    }))
                                    .when(post.is_done, |d| {
                                        d.child(
                                            div()
                                                .h(px(19.))
                                                .px(px(8.))
                                                .flex()
                                                .items_center()
                                                .rounded_full()
                                                .bg(t.good.opacity(0.18))
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.good)
                                                .child("[done]"),
                                        )
                                    }),
                            )
                            .when(!post.mentions.is_empty(), |d| {
                                d.child(div().flex().items_center().flex_wrap().gap(px(5.)).children(
                                    post.mentions.iter().map(|m| {
                                        div()
                                            .h(px(19.))
                                            .px(px(7.))
                                            .flex()
                                            .items_center()
                                            .rounded_full()
                                            .bg(t.info.opacity(0.14))
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(t.info)
                                            .child(format!("@{m}"))
                                    }),
                                ))
                            })
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .text_color(t.text)
                                    .child(post.text.clone()),
                            ),
                    )
            }));

        // Quick @mention chips + bottom input bar
        let mention_chips = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.))
            .child(
                div()
                    .id("flock-ins-all")
                    .h(px(22.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(t.hover)
                    .hover(|s| s.bg(t.selected).text_color(t.text))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(t.soft)
                    .child("@all")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let cur = this.flock.board_input.read(cx).text().to_string();
                        let next = if cur.is_empty() {
                            "@all ".to_string()
                        } else {
                            format!("{cur} @all ")
                        };
                        this.flock.board_input.update(cx, |i, cx| i.set_text(next, cx));
                        cx.notify();
                    })),
            )
            .children(session.members.iter().enumerate().map(|(idx, m)| {
                let tag = format!("@{}", m.name.to_lowercase());
                let tag_click = tag.clone();
                div()
                    .id(("flock-ins-m", idx))
                    .h(px(22.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(t.hover)
                    .hover(|s| s.bg(t.selected).text_color(t.text))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(t.soft)
                    .child(tag)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let cur = this.flock.board_input.read(cx).text().to_string();
                        let next = if cur.is_empty() {
                            format!("{tag_click} ")
                        } else {
                            format!("{cur} {tag_click} ")
                        };
                        this.flock.board_input.update(cx, |i, cx| i.set_text(next, cx));
                        cx.notify();
                    }))
            }));

        let bottom_bar = div()
            .px(px(28.))
            .pb(px(20.))
            .pt(px(8.))
            .child(
                div()
                    .w_full()
                    .p(px(12.))
                    .rounded(px(16.))
                    .bg(t.composer)
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(mention_chips)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(36.))
                                    .px(px(14.))
                                    .flex()
                                    .items_center()
                                    .rounded_full()
                                    .bg(t.field)
                                    .text_size(px(13.))
                                    .child(self.flock.board_input.clone()),
                            )
                            .child(
                                button("flock-board-send", tr("Send"), true, cx)
                                    .h(px(36.))
                                    .px(px(16.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.flock_send_board_message(cx);
                                    })),
                            ),
                    ),
            );

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(filter_bar)
            .child(posts)
            .child(bottom_bar)
            .into_any_element()
    }

    // -------------------------------------------------------------------------
    // Tab 3: Members
    // -------------------------------------------------------------------------
    fn render_flock_members(
        &self,
        session: Option<&FlockSession>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);
        let Some(session) = session else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.5))
                .text_color(t.muted)
                .child(tr("Launch a Flock on Overview to configure your agent roster."))
                .into_any_element();
        };

        let mut scroll = div()
            .id("flock-members-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(28.))
            .pb(px(32.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.muted)
                            .child(format!("{} agents in this Flock", session.members.len())),
                    )
                    .child(
                        button(
                            "flock-add-agent-toggle",
                            tr(if self.flock.adding_member {
                                "Cancel"
                            } else {
                                "Add Agent"
                            }),
                            !self.flock.adding_member,
                            cx,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.flock.adding_member = !this.flock.adding_member;
                            cx.notify();
                        })),
                    ),
            );

        if self.flock.adding_member {
            let selected_prov = self.flock.providers.get(self.flock.new_member_provider_idx);
            let models: Vec<String> = selected_prov
                .map(|p| {
                    if p.models.is_empty() {
                        vec![p.default_model.clone()]
                    } else {
                        p.models.clone()
                    }
                })
                .unwrap_or_else(|| vec!["claude-sonnet-4-5".to_string()]);

            scroll = scroll.child(
                div()
                    .w_full()
                    .p(px(16.))
                    .rounded(px(16.))
                    .bg(t.composer)
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(tr("New Agent")),
                    )
                    .child(
                        div()
                            .h(px(36.))
                            .px(px(14.))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(t.field)
                            .text_size(px(13.))
                            .child(self.flock.member_name_input.clone()),
                    )
                    .child(
                        div()
                            .h(px(36.))
                            .px(px(14.))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(t.field)
                            .text_size(px(13.))
                            .child(self.flock.member_brief_input.clone()),
                    )
                    // Role pills
                    .child(div().flex().items_center().flex_wrap().gap(px(6.)).children(
                        FlockRole::ALL.into_iter().map(|role| {
                            let active = self.flock.new_member_role == role;
                            div()
                                .id(SharedString::from(format!("flock-nr-{}", role.as_str())))
                                .h(px(26.))
                                .px(px(10.))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .cursor_pointer()
                                .bg(if active { t.selected } else { t.field })
                                .hover(|s| s.bg(t.hover))
                                .text_size(px(12.))
                                .text_color(if active { t.text } else { t.muted })
                                .child(role.label())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.flock.new_member_role = role;
                                    cx.notify();
                                }))
                        }),
                    ))
                    // Provider/CLI pills
                    .child(div().flex().items_center().flex_wrap().gap(px(6.)).children(
                        self.flock.providers.iter().enumerate().map(|(idx, p)| {
                            let active = self.flock.new_member_provider_idx == idx;
                            div()
                                .id(("flock-np", idx))
                                .h(px(26.))
                                .px(px(10.))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .cursor_pointer()
                                .bg(if active { t.selected } else { t.field })
                                .hover(|s| s.bg(t.hover))
                                .text_size(px(12.))
                                .text_color(if active { t.text } else { t.muted })
                                .child(p.label.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.flock.new_member_provider_idx = idx;
                                    this.flock.new_member_model_idx = 0;
                                    cx.notify();
                                }))
                        }),
                    ))
                    // Model pills
                    .child(div().flex().items_center().flex_wrap().gap(px(6.)).children(
                        models.iter().enumerate().map(|(idx, m)| {
                            let active = self.flock.new_member_model_idx == idx;
                            div()
                                .id(("flock-nm", idx))
                                .h(px(24.))
                                .px(px(9.))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .cursor_pointer()
                                .bg(if active { t.selected } else { t.hover })
                                .text_size(px(11.5))
                                .text_color(if active { t.text } else { t.muted })
                                .child(short_model(m))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.flock.new_member_model_idx = idx;
                                    cx.notify();
                                }))
                        }),
                    ))
                    .child(
                        div().flex().justify_end().child(
                            button("flock-add-agent-save", tr("Add to Flock"), true, cx).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.flock_submit_new_member(cx);
                                }),
                            ),
                        ),
                    ),
            );
        }

        // Roster cards
        for (idx, m) in session.members.iter().enumerate() {
            let look = flock::character_look(m.character_idx);
            let face_key = SharedString::from(format!("flock-mem-{}", m.id));
            let mid_pick = m.id.clone();
            let mid_rem = m.id.clone();
            let picker_open = self.flock.picker_member.as_deref() == Some(m.id.as_str());
            let prov_label = flock::provider_label(&m.provider);

            let card = div()
                .id(("flock-member-card", idx))
                .w_full()
                .p(px(16.))
                .rounded(px(16.))
                .bg(t.composer)
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .child(face(look, 44.).moving(face_key, m.state.face_motion()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .flex_wrap()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.text)
                                                .child(m.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .h(px(20.))
                                                .px(px(8.))
                                                .flex()
                                                .items_center()
                                                .rounded_full()
                                                .bg(t.hover)
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(t.soft)
                                                .child(m.role.label()),
                                        )
                                        .child(if m.state == FlockState::Working {
                                            working_indicator(
                                                SharedString::from(format!("mem-wk-{}", m.id)),
                                                tr("Working"),
                                                cx,
                                            )
                                            .into_any_element()
                                        } else {
                                            let sc = state_color(m.state, &t);
                                            div()
                                                .h(px(20.))
                                                .px(px(8.))
                                                .flex()
                                                .items_center()
                                                .rounded_full()
                                                .bg(sc.opacity(0.15))
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(sc)
                                                .child(m.state.label())
                                                .into_any_element()
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(t.muted)
                                        .truncate()
                                        .child(m.brief.clone()),
                                ),
                        )
                        // Provider/CLI + model selector trigger + token usage + remove
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .id(("flock-mpick-btn", idx))
                                        .h(px(28.))
                                        .px(px(10.))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .rounded_full()
                                        .bg(if picker_open { t.selected } else { t.field })
                                        .hover(|s| s.bg(t.hover))
                                        .cursor_pointer()
                                        .text_size(px(12.))
                                        .text_color(t.soft)
                                        .child(format!(
                                            "{prov_label} · {}",
                                            short_model(&m.model)
                                        ))
                                        .child(icon("chevron-down", 11., t.muted))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.flock.picker_member =
                                                if this.flock.picker_member.as_deref()
                                                    == Some(mid_pick.as_str())
                                                {
                                                    None
                                                } else {
                                                    Some(mid_pick.clone())
                                                };
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .min_w(px(64.))
                                        .text_right()
                                        .font_family("Geist")
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.muted)
                                        .child(format!("{} tok", format_tokens(m.tokens_used))),
                                )
                                .when(session.members.len() > 1, |d| {
                                    d.child(
                                        button(("flock-rem", idx), tr("Remove"), false, cx)
                                            .h(px(28.))
                                            .px(px(10.))
                                            .text_size(px(12.))
                                            .text_color(t.danger)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.flock_remove_member(mid_rem.clone(), cx);
                                            })),
                                    )
                                }),
                        ),
                )
                .when(picker_open, |d| {
                    d.child(
                        div()
                            .p(px(12.))
                            .rounded(px(12.))
                            .bg(t.field)
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .children(self.flock.providers.iter().enumerate().map(|(p_idx, p)| {
                                let models: Vec<String> = if p.models.is_empty() {
                                    vec![p.default_model.clone()]
                                } else {
                                    p.models.clone()
                                };
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .w(px(96.))
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if p.connected { t.text } else { t.muted })
                                            .child(p.label.clone()),
                                    )
                                    .children(models.into_iter().enumerate().map(|(m_idx, model_id)| {
                                        let is_cur =
                                            m.provider == p.id && m.model == model_id;
                                        let mid_set = m.id.clone();
                                        let prov_set = p.id.clone();
                                        let mod_set = model_id.clone();
                                        div()
                                            .id(SharedString::from(format!(
                                                "flock-pm-{idx}-{p_idx}-{m_idx}"
                                            )))
                                            .h(px(24.))
                                            .px(px(9.))
                                            .flex()
                                            .items_center()
                                            .rounded_full()
                                            .cursor_pointer()
                                            .bg(if is_cur { t.selected } else { t.composer })
                                            .hover(|s| s.bg(t.hover))
                                            .text_size(px(11.5))
                                            .text_color(if is_cur { t.text } else { t.soft })
                                            .child(short_model(&model_id))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.flock_set_member_model(
                                                    mid_set.clone(),
                                                    prov_set.clone(),
                                                    mod_set.clone(),
                                                    cx,
                                                );
                                            }))
                                    }))
                            })),
                    )
                });

            scroll = scroll.child(card);
        }

        scroll.into_any_element()
    }

    // -------------------------------------------------------------------------
    // Tab 4: Graph
    // -------------------------------------------------------------------------
    fn render_flock_graph(
        &self,
        session: Option<&FlockSession>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);
        let Some(session) = session else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.5))
                .text_color(t.muted)
                .child(tr("Launch a Flock on Overview to view the live coordination graph."))
                .into_any_element();
        };

        let hubs: Vec<&FlockMember> = session
            .members
            .iter()
            .filter(|m| matches!(m.role, FlockRole::Coordinator | FlockRole::Orchestrator))
            .collect();
        let spokes: Vec<&FlockMember> = session
            .members
            .iter()
            .filter(|m| !matches!(m.role, FlockRole::Coordinator | FlockRole::Orchestrator))
            .collect();

        // Compute normalized (0..1) graph coordinates for lines
        let hub_count = hubs.len().max(1);
        let spoke_count = spokes.len().max(1);
        let mut edges: Vec<((f32, f32), (f32, f32), bool)> = Vec::new();
        for (hi, hub) in hubs.iter().enumerate() {
            let hx = (hi as f32 + 0.5) / hub_count as f32;
            let hy = 0.24_f32;
            for (si, spoke) in spokes.iter().enumerate() {
                let sx = (si as f32 + 0.5) / spoke_count as f32;
                let sy = 0.72_f32;
                let active = hub.state == FlockState::Working || spoke.state == FlockState::Working;
                edges.push(((hx, hy), (sx, sy), active));
            }
        }

        let line_idle = t.line_strong;
        let line_active = t.accent;
        let graph_lines = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, _| {
                let w = f32::from(bounds.size.width).max(1.0);
                let h = f32::from(bounds.size.height).max(1.0);
                for &((x1, y1), (x2, y2), active) in &edges {
                    let p1 = point(bounds.left() + px(x1 * w), bounds.top() + px(y1 * h));
                    let p2 = point(bounds.left() + px(x2 * w), bounds.top() + px(y2 * h));
                    let mid_y = (f32::from(p1.y) + f32::from(p2.y)) * 0.5;
                    let mut path = PathBuilder::stroke(px(if active { 2.0 } else { 1.25 }));
                    path.move_to(p1);
                    path.curve_to(p2, point(p1.x, px(mid_y)));
                    if let Ok(built) = path.build() {
                        window.paint_path(
                            built,
                            if active {
                                line_active.opacity(0.8)
                            } else {
                                line_idle.opacity(0.55)
                            },
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let selected_id = self
            .flock
            .selected_node
            .as_deref()
            .or_else(|| session.members.first().map(|m| m.id.as_str()));

        let render_node = |m: &FlockMember, idx: usize, tier: &'static str| {
            let look = flock::character_look(m.character_idx);
            let is_sel = selected_id == Some(m.id.as_str());
            let mid = m.id.clone();
            let key = SharedString::from(format!("graph-{tier}-{}", m.id));
            div()
                .id(SharedString::from(format!("flock-node-{tier}-{idx}")))
                .w(px(176.))
                .p(px(12.))
                .rounded(px(16.))
                .bg(if is_sel { t.selected } else { t.field })
                .hover(|s| s.bg(t.hover))
                .cursor_pointer()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .child(face(look, 44.).moving(key, m.state.face_motion()))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text)
                        .truncate()
                        .child(m.name.clone()),
                )
                .child(
                    div()
                        .h(px(19.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(t.composer)
                        .text_size(px(10.5))
                        .text_color(t.muted)
                        .truncate()
                        .child(format!(
                            "{} · {}",
                            flock::provider_label(&m.provider),
                            short_model(&m.model)
                        )),
                )
                .child(if m.state == FlockState::Working {
                    working_indicator(
                        SharedString::from(format!("gn-wk-{}", m.id)),
                        tr("Working"),
                        cx,
                    )
                    .into_any_element()
                } else {
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(state_color(m.state, &t))
                        .child(format!("{} · {}", m.role.label(), m.state.label()))
                        .into_any_element()
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.flock.selected_node = Some(mid.clone());
                    cx.notify();
                }))
        };

        let graph_stage = div()
            .relative()
            .flex_1()
            .min_w(px(360.))
            .min_h(px(420.))
            .p(px(20.))
            .rounded(px(16.))
            .bg(t.composer)
            .flex()
            .flex_col()
            .justify_between()
            .child(graph_lines)
            // Top tier: Coordinator / Orchestrator hubs
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_around()
                    .flex_wrap()
                    .gap(px(12.))
                    .children(
                        hubs.iter()
                            .enumerate()
                            .map(|(i, m)| render_node(m, i, "hub")),
                    ),
            )
            // Bottom tier: Workers & Verifiers
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_around()
                    .flex_wrap()
                    .gap(px(12.))
                    .children(
                        spokes
                            .iter()
                            .enumerate()
                            .map(|(i, m)| render_node(m, i, "spoke")),
                    ),
            );

        // Node inspector side panel
        let selected_member = selected_id.and_then(|id| session.members.iter().find(|m| m.id == id));
        let inspector = div()
            .w(px(310.))
            .flex_none()
            .p(px(16.))
            .rounded(px(16.))
            .bg(t.composer)
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(selected_member.map(|m| {
                let look = flock::character_look(m.character_idx);
                let recent: Vec<&FlockPost> = session
                    .board
                    .iter()
                    .rev()
                    .filter(|p| p.from_id == m.id)
                    .take(6)
                    .collect();

                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                face(look, 52.).moving(
                                    SharedString::from(format!("insp-{}", m.id)),
                                    m.state.face_motion(),
                                ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text)
                                            .child(m.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(t.muted)
                                            .child(format!(
                                                "{} · {}",
                                                m.role.label(),
                                                flock::provider_label(&m.provider)
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(t.faint)
                                            .child(format!(
                                                "{} · {} tok",
                                                short_model(&m.model),
                                                format_tokens(m.tokens_used)
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .p(px(12.))
                            .rounded(px(12.))
                            .bg(t.field)
                            .text_size(px(12.5))
                            .text_color(t.soft)
                            .child(m.brief.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.muted)
                            .child(tr("Recent Board Posts")),
                    )
                    .child(if recent.is_empty() {
                        div()
                            .text_size(px(12.5))
                            .text_color(t.faint)
                            .child(tr("No posts from this agent yet."))
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .children(recent.into_iter().map(|p| {
                                div()
                                    .p(px(10.))
                                    .rounded(px(12.))
                                    .bg(t.field)
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.faint)
                                            .child(format!("#{}", p.seq)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(t.text)
                                            .child(p.text.clone()),
                                    )
                            }))
                            .into_any_element()
                    })
            }));

        div()
            .id("flock-graph-wrap")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(28.))
            .pb(px(28.))
            .flex()
            .gap(px(16.))
            .child(graph_stage)
            .child(inspector)
            .into_any_element()
    }
}
