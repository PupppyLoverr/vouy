use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Entity, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    Subscription, div, linear_color_stop, linear_gradient, prelude::*, px,
};
use serde_json::Value;

use crate::app::VouyApp;
use crate::glide::{Computer, Event, Model, Run, Said};
use crate::i18n::tr;
use crate::markdown;
use crate::preview;
use crate::theme::Theme;
use crate::ui::text_input::{InputEvent, TextInput};
use crate::ui::{appear, button, icon, working_indicator};
use crate::view_steps::{Act, Step};
use crate::voice;

/// What stands between the person and a working Glide, with a button to fix it.
#[derive(Clone, Copy, PartialEq)]
enum Block {
    /// macOS does not let this copy of Vouy control the computer.
    Access,
    /// Voice needs files that are not here yet.
    Voice,
}

/// What the floating panel shows, the same on every system.
#[derive(Clone, Default, PartialEq)]
pub struct Panel {
    pub busy: bool,
    pub asking: bool,
    pub listening: bool,
    pub speaking: bool,
    pub paused: bool,
    pub dictating: bool,
    pub watching_screen: bool,
    /// True when waiting for a yes/no computer-use permission decision.
    pub allow_prompt: bool,
    /// True on Linux when desktop control permission has not been enabled yet.
    pub needs_desktop_control: bool,
    pub level: f32,
    pub hint: String,
    /// A question, or what is wrong.
    pub note: String,
    /// The button under the note. Empty without one.
    pub button: String,
    pub heard: String,
    /// What it did last, newest at the end: icon and words.
    pub steps: Vec<(String, String)>,
    /// The parts of a long task, and which are finished.
    pub plan: Vec<(String, bool)>,
    /// How many jobs run in the background.
    pub jobs: usize,
    /// Answers to pick from: words and a quiet detail.
    pub choices: Vec<(String, String)>,
    /// How long it works already, and how many steps that took.
    pub count: usize,
}

/// Safe theme lookup that never panics if the global theme is absent.
pub(crate) fn safe_theme(cx: &gpui::App) -> Theme {
    cx.try_global::<Theme>().copied().unwrap_or_else(|| Theme::resolve("dark", true))
}

/// Clamps, removes NaN/Inf, applies a quiet noise floor, and quantizes voice
/// level into discrete steps so microphone jitter never triggers 20Hz redraws.
pub(crate) fn sanitize_level(level: f32) -> f32 {
    if !level.is_finite() || level <= 0.012 {
        return 0.0;
    }
    let clamped = level.clamp(0.0, 1.0);
    (clamped * 24.0).round() / 24.0
}

/// Wakes the panel's loop, so it needs no fast polling.
static WAKE: Mutex<Option<futures::channel::mpsc::UnboundedSender<()>>> = Mutex::new(None);

pub fn wake() {
    if let Some(tell) = WAKE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tell.unbounded_send(());
    }
}

#[cfg(vouy_preview)]
extern "C" fn wake_from_panel() {
    wake();
}

/// The todo list of a task, as a chat keeps it.
fn plan_entries(plan: &[(String, bool)]) -> Vec<crate::session::PlanEntry> {
    let now = plan.iter().position(|p| !p.1);
    let status = |i: usize, done: bool| if done { "completed" } else if Some(i) == now { "in_progress" } else { "pending" };
    plan.iter().enumerate().map(|(i, (text, done))| crate::session::PlanEntry { content: text.clone(), status: status(i, *done).into() }).collect()
}

/// The kind of step, with the icon a chat gives it.
fn step_act(kind: &str) -> Act {
    match kind {
        "open" | "web" => Act::Page,
        "look" => Act::Read,
        "think" => Act::Think,
        "job" => Act::Agent,
        _ => Act::Computer,
    }
}

/// Icon asset name for a Glide step kind (matches macOS `glide_hud.swift`).
pub(crate) fn step_icon(kind: &str) -> &'static str {
    step_act(kind).icon()
}

/// The colors of the app, for the panel.
fn palette(t: &crate::theme::Theme) -> Value {
    let hex = |c: gpui::Hsla| {
        let c = gpui::Rgba::from(c);
        let n = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
        format!("{:02x}{:02x}{:02x}{:02x}", n(c.r), n(c.g), n(c.b), n(c.a))
    };
    let colors = |t: &crate::theme::Theme| serde_json::json!({
        "dark": t.is_dark(), "canvas": hex(t.canvas), "text": hex(t.text), "soft": hex(t.soft), "muted": hex(t.muted), "faint": hex(t.faint), "bubble": hex(t.bubble),
        "card": hex(t.composer), "hover": hex(t.hover), "selected": hex(t.selected), "line": hex(t.line_strong), "code": hex(t.code_bg), "accent": hex(t.accent), "on_accent": hex(t.on_accent),
    });
    let mut all = colors(t);
    // The glass wears the other one over a screen that is the opposite.
    let mut other = colors(&crate::theme::Theme::resolve(if t.is_dark() { "light" } else { "dark" }, true));
    if let Some(o) = other.as_object_mut() {
        o.remove("dark");
    }
    all["other"] = other;
    all
}

struct Picking {
    text: String,
    /// Words, a quiet detail, and the answer. No answer opens the folder window.
    choices: Vec<(String, String, Option<String>)>,
    reply: mpsc::Sender<Option<String>>,
}

pub struct GlideState {
    pub open: bool,
    pub hud_open: bool,
    pub live: bool,
    pub thinking_mode: bool,
    pub voice_live: bool,
    pub speaking: bool,
    pub voice_level: f32,
    pub live_transcript: String,
    pub voice_error: Option<String>,
    pub screen_denied: bool,
    pub busy: bool,
    pub screen_frame: Option<Arc<gpui::Image>>,
    pub screen_path: Option<String>,
    pub selected_model: String,
    pub model_label: String,
    pub model_notice: Option<String>,
    pub turns: Vec<Said>,
    /// The older turns in a few lines, and how many of them that covers.
    brief: String,
    folded: usize,
    folding: bool,
    pub(crate) chat_gen: u64,
    pub(crate) dictating: bool,
    dictated: String,
    block: Option<Block>,
    checked: Option<Instant>,
    pub input: Entity<TextInput>,
    live_gen: u64,
    voice_gen: u64,
    req_gen: u64,
    /// Tells the running task to stop at once.
    stop: Arc<AtomicBool>,
    /// What it waits for a yes or no on.
    asking: Option<(String, mpsc::Sender<bool>)>,
    /// A question with answers to pick from, and what each answer sends.
    picking: Option<Picking>,
    doing: String,
    kind: &'static str,
    steps: Vec<(String, String)>,
    plan: Vec<(String, bool)>,
    jobs: usize,
    /// When the last spoken request came in.
    heard: Option<Instant>,
    paused: bool,
    /// The small floating window, where there is no native one.
    pill: Option<gpui::WindowHandle<crate::glide_pill::GlidePill>>,
    /// Incremented whenever Glide's visual state actually changes, so the
    /// floating pill never re-renders on unrelated main-window updates.
    pub(crate) ui_rev: u64,
    /// Tokens read and written by the last task.
    used: (u64, u64),
}

impl GlideState {
    pub fn new(cx: &mut Context<VouyApp>) -> (Self, Vec<Subscription>) {
        let input = cx.new(|cx| TextInput::new("Talk live or type a desktop instruction", cx).translated());
        let sub = cx.subscribe(&input, |this, _, ev: &InputEvent, cx| match ev {
            InputEvent::Submit(_) => this.send_glide(cx),
            _ => cx.notify(),
        });
        (
            Self {
                open: false,
                hud_open: false,
                live: false,
                thinking_mode: false,
                voice_live: false,
                speaking: false,
                voice_level: 0.0,
                live_transcript: String::new(),
                voice_error: None,
                screen_denied: false,
                busy: false,
                screen_frame: None,
                screen_path: None,
                selected_model: String::new(),
                model_label: "Instant · Local / Active".into(),
                model_notice: None,
                turns: Vec::new(),
                brief: String::new(),
                folded: 0,
                folding: false,
                chat_gen: 0,
                dictating: false,
                dictated: String::new(),
                block: None,
                checked: None,
                input,
                live_gen: 0,
                voice_gen: 0,
                req_gen: 0,
                stop: Arc::default(),
                asking: None,
                picking: None,
                doing: String::new(),
                kind: "look",
                steps: Vec::new(),
                plan: Vec::new(),
                jobs: 0,
                heard: None,
                paused: false,
                pill: None,
                ui_rev: 1,
                used: (0, 0),
            },
            vec![sub],
        )
    }
}

fn strip_markdown_for_speech(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_code_fence = false;
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }
        let cleaned = trimmed
            .trim_start_matches('#')
            .trim_start_matches('-')
            .trim_start_matches('*')
            .trim()
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        if !cleaned.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&cleaned);
        }
    }
    if out.len() > 420 {
        let mut end = 420;
        while !out.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        out.truncate(end);
    }
    out
}

/// An answer without the marks of its formatting, for the small panel.
pub fn plain(text: &str) -> String {
    text.lines().map(|l| l.trim_start_matches('#').replace("**", "").replace('`', "")).collect::<Vec<_>>().join("\n").trim().to_string()
}

#[cfg(target_os = "macos")]
fn capture_desktop_frame() -> Option<(Arc<gpui::Image>, String)> {
    if !preview::screen_capture_allowed() {
        return None;
    }
    let dir = crate::config::dir().join("cache/glide");
    let _ = std::fs::create_dir_all(&dir);
    let raw = dir.join("live-raw.png");
    let scaled = dir.join("live-frame.jpg");
    let cap = crate::computer::without_overlay(|| std::process::Command::new("screencapture").args(["-x", "-C", "-t", "png"]).arg(&raw).status()).ok()?;
    if !cap.success() {
        return None;
    }
    let resized = std::process::Command::new("sips")
        .args(["-Z", "900", "-s", "format", "jpeg"])
        .arg(&raw)
        .arg("--out")
        .arg(&scaled)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok()?;
    let target = if resized.success() && scaled.exists() { &scaled } else { &raw };
    let bytes = std::fs::read(target).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let fmt = if target == &scaled {
        gpui::ImageFormat::Jpeg
    } else {
        gpui::ImageFormat::Png
    };
    Some((Arc::new(gpui::Image::from_bytes(fmt, bytes)), target.to_string_lossy().to_string()))
}

#[cfg(target_os = "linux")]
fn capture_desktop_frame() -> Option<(Arc<gpui::Image>, String)> {
    let dir = crate::config::dir().join("cache/glide");
    let _ = std::fs::create_dir_all(&dir);
    let raw = dir.join("live-raw.png");
    let scaled = dir.join("live-frame.jpg");
    crate::computer::without_overlay(|| crate::computer::take_linux_screenshot(&raw)).ok()?;
    let resized = crate::engine::silent_cmd("ffmpeg")
        .args(["-y", "-loglevel", "quiet", "-i"])
        .arg(&raw)
        .args(["-vf", "scale=900:-1", "-q:v", "4"])
        .arg(&scaled)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let target = if resized && scaled.exists() { &scaled } else { &raw };
    let bytes = std::fs::read(target).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let fmt = if target == &scaled { gpui::ImageFormat::Jpeg } else { gpui::ImageFormat::Png };
    Some((Arc::new(gpui::Image::from_bytes(fmt, bytes)), target.to_string_lossy().to_string()))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn capture_desktop_frame() -> Option<(Arc<gpui::Image>, String)> {
    None
}

impl VouyApp {
    /// Notifies only the active Glide surface(s) when visual state changes.
    /// When only the floating pill is open (and the full Glide page is closed),
    /// this avoids re-rendering the entire main `VouyApp` tree.
    fn notify_glide_ui(&mut self, cx: &mut Context<Self>) {
        self.glide.ui_rev = self.glide.ui_rev.wrapping_add(1);
        if self.glide.open {
            cx.notify();
        }
        if let Some(pill) = self.glide.pill {
            cx.defer(move |cx| {
                let _ = pill.update(cx, |_, _, cx| cx.notify());
            });
        }
    }

    pub fn toggle_glide_dictation(&mut self, cx: &mut Context<Self>) {
        self.glide.dictating = !self.glide.dictating;
        self.glide.dictated.clear();
        self.glide.live_transcript.clear();
        if self.glide.dictating && !self.glide.voice_live {
            self.listen(true, cx);
        } else {
            wake();
            self.notify_glide_ui(cx);
        }
    }

    pub fn toggle_glide_thinking(&mut self, cx: &mut Context<Self>) {
        self.glide.thinking_mode = !self.glide.thinking_mode;
        wake();
        self.notify_glide_ui(cx);
    }

    /// Text to copy for Glide's Copy action (matches macOS `copyText()`).
    pub fn last_glide_copy_text(&self) -> Option<String> {
        let g = &self.glide;
        if g.dictating {
            let text = if !g.live_transcript.trim().is_empty() {
                g.live_transcript.trim()
            } else {
                g.dictated.trim()
            };
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
        g.turns
            .iter()
            .rev()
            .find(|t| !t.user && !t.text.trim().is_empty())
            .or_else(|| g.turns.iter().rev().find(|t| !t.text.trim().is_empty()))
            .map(|t| t.text.trim().to_string())
    }

    pub fn allow_linux_computer_use(&mut self, cx: &mut Context<Self>) {
        let _ = crate::db::set_pref("computer_use", serde_json::json!(true));
        wake();
        self.notify_glide_ui(cx);
    }

    /// Pops out the floating Glide pill from the full-page view on Linux/Windows.
    pub fn pop_out_glide_pill(&mut self, cx: &mut Context<Self>) {
        if cfg!(vouy_preview) {
            self.glide.open = false;
            if !self.glide.hud_open {
                self.open_glide(cx);
            } else {
                cx.notify();
            }
            return;
        }
        if self.glide.pill.is_some() {
            self.glide.open = false;
            self.notify_glide_ui(cx);
            cx.notify();
            return;
        }
        self.glide.open = false;
        self.glide.hud_open = false;
        self.open_glide(cx);
        cx.notify();
    }

    fn glide_model_list(&self) -> (Vec<(String, String)>, String, String) {
        let mut models: Vec<(String, String)> = Vec::new();
        let mut active = self.glide.selected_model.clone();
        if let Some(cfg) = self.config("model") {
            if active.is_empty() && !cfg.current.trim().is_empty() {
                active = cfg.current.clone();
            }
            for opt in &cfg.options {
                if !opt.value.trim().is_empty() && !models.iter().any(|(v, _)| v == &opt.value) {
                    let label = crate::brand::model_name(&opt.value);
                    models.push((opt.value.clone(), label));
                }
            }
        }
        if !active.is_empty() && !models.iter().any(|(v, _)| v == &active) {
            let label = crate::brand::model_name(&active);
            models.insert(0, (active.clone(), label));
        }
        if models.is_empty() {
            let fallback = if active.is_empty() { "Active model".to_string() } else { active.clone() };
            let label = crate::brand::model_name(&fallback);
            models.push((fallback.clone(), label.clone()));
            active = fallback;
        }
        let active_label = models
            .iter()
            .find(|(v, _)| v == &active)
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| crate::brand::model_name(&active));
        (models, active, active_label)
    }

    pub fn open_glide(&mut self, cx: &mut Context<Self>) {
        self.finish_dictation(false, cx);
        self.menu = None;
        if self.glide.hud_open && (!cfg!(vouy_preview) || preview::glide_hud_is_open()) {
            self.close_glide_hud(cx);
            return;
        }
        if self.glide.selected_model.is_empty() {
            let (models, current, _) = self.glide_model_list();
            let ids: Vec<String> = models.into_iter().map(|(id, _)| id).collect();
            let saved = crate::db::pref("glide_model").and_then(|v| v.as_str().map(str::to_string)).filter(|m| ids.contains(m));
            self.glide.selected_model = saved.or_else(|| crate::glide::quick(&current, &ids)).unwrap_or_else(|| crate::glide::strong(&current, &ids));
        }
        self.load_glide_chat();
        // The engine starts now, so the first plan does not wait for it.
        self.glide_mind(Arc::default()).warm();
        self.glide.model_label = crate::brand::model_name(&self.glide.selected_model);

        self.glide.hud_open = true;
        self.glide.voice_error = None;
        self.glide.dictating = false;
        self.glide.checked = None;
        if cfg!(vouy_preview) {
            self.glide.open = false;
            self.show_native_panel(cx);
            self.start_glide_loop(cx);
            self.listen(crate::db::pref("glide_voice") != Some(Value::Bool(false)), cx);
            return;
        }

        let app = cx.entity();
        // The window reads this app when it first draws, so it opens after this update.
        cx.defer(move |cx| {
            let opening = crate::glide_pill::open(app.clone(), cx);
            cx.spawn(async move |cx| {
                let pill = opening.await;
                app.update(cx, |app, cx| {
                    match pill {
                        // Closed again before it was ready.
                        Some(pill) if !app.glide.hud_open => cx.defer(move |cx| {
                            let _ = pill.update(cx, |_, window, _| window.remove_window());
                        }),
                        Some(pill) => {
                            app.glide.pill = Some(pill);
                            app.start_glide_loop(cx);
                            app.listen(crate::db::pref("glide_voice") != Some(Value::Bool(false)), cx);
                        }
                        None => {
                            app.glide.hud_open = false;
                            app.show_glide_page(cx);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        });
    }

    /// Opens the macOS panel with its words and models.
    fn show_native_panel(&self, cx: &mut Context<Self>) {
        let (models, ..) = self.glide_model_list();
        let names: Vec<&String> = models.iter().map(|(_, name)| name).collect();
        let words = ["Model", "Copy", "More", "Voice", "Dictation", "Thinking", "New chat", "Show chat", "Hide chat", "Send", "Stop", "Close", "Allow", "Don't allow", "Allow Vouy to use this tool?", "Plan", "{done} of {total}", "{n} steps", "{n} in the background"];
        let words: std::collections::BTreeMap<_, _> = words.into_iter().map(|key| (key, tr(key))).collect();
        let icons = [("open", "browser-window"), ("web", "browser-window"), ("look", "file-read"), ("think", "thought"), ("job", "subagents"), ("click", "cursor"), ("plan", "plan"), ("todo", "circle"), ("now", "run-node")
        ];
        let icons: std::collections::BTreeMap<_, _> = icons
            .into_iter()
            .filter_map(|(key, file)| Some((key, String::from_utf8(crate::assets::Assets::get(&format!("icons/{file}.svg"))?.data.into_owned()).ok()?)))
            .collect();
        #[cfg(vouy_preview)]
        preview::glide_furry();
        let info = serde_json::json!({"models": names, "labels": words, "icons": icons, "theme": palette(&safe_theme(cx)), "thinking": self.glide.thinking_mode});
        preview::glide_hud_show(&info.to_string(), &self.glide.model_label);
    }

    /// Turns the microphone on or off.
    fn listen(&mut self, on: bool, cx: &mut Context<Self>) {
        self.glide.voice_live = on;
        self.glide.voice_error = None;
        self.glide.live_transcript.clear();
        if self.glide.block == Some(Block::Voice) {
            self.glide.block = None;
        }
        if on {
            voice::start(crate::i18n::code());
        } else {
            self.glide.speaking = false;
            self.glide.voice_level = 0.0;
            voice::stop();
            voice::hush();
        }
        wake();
        self.notify_glide_ui(cx);
    }

    /// A click on the voice bars. Remembered for the next time.
    pub fn switch_glide_voice(&mut self, cx: &mut Context<Self>) {
        let on = !self.glide.voice_live;
        let _ = crate::db::set_pref("glide_voice", Value::Bool(on));
        self.listen(on, cx);
    }

    pub fn pick_glide_model(&mut self, id: String, cx: &mut Context<Self>) {
        let _ = crate::db::set_pref("glide_model", Value::String(id.clone()));
        self.glide.model_label = crate::brand::model_name(&id);
        self.glide.selected_model = id;
        self.glide.model_notice = None;
        self.notify_glide_ui(cx);
    }

    /// Models for the panel's menu, and the one in use.
    pub fn glide_models(&self) -> (Vec<(String, String)>, String) {
        let (models, active, _) = self.glide_model_list();
        (models, active)
    }

    /// The chat goes on after Vouy was closed, so long work can too.
    fn load_glide_chat(&mut self) {
        if !self.glide.turns.is_empty() {
            return;
        }
        let Some(saved) = crate::db::pref("glide_chat") else { return };
        self.glide.brief = saved["brief"].as_str().unwrap_or_default().to_string();
        self.glide.turns = saved["turns"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| Said {
                user: t["user"] == true,
                text: t["text"].as_str().unwrap_or_default().to_string(),
                did: t["did"].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(str::to_string)).collect(),
            })
            .collect();
    }

    fn save_glide_chat(&self) {
        let g = &self.glide;
        // What the short version covers does not have to be kept twice.
        let from = g.folded.max(g.turns.len().saturating_sub(40)).min(g.turns.len());
        let turns: Vec<Value> = g.turns[from..]
            .iter()
            .map(|t| serde_json::json!({"user": t.user, "text": t.text, "did": t.did[t.did.len().saturating_sub(12)..]}))
            .collect();
        let _ = crate::db::set_pref("glide_chat", serde_json::json!({"brief": g.brief, "turns": turns}));
    }

    /// The model that drives, with a stronger one behind it. Expensive models
    /// are only used when the person picked them.
    fn glide_mind(&self, stop: Arc<AtomicBool>) -> Model {
        let (models, ..) = self.glide_model_list();
        let ids: Vec<String> = models.into_iter().map(|(id, _)| id).collect();
        let current = self.config("model").map(|c| c.current.clone()).unwrap_or_default();
        let id = self.glide_model();
        let mut mind = Model::new(id.clone(), crate::glide::strong(&id, &ids), self.glide.thinking_mode, stop);
        mind.backup = crate::glide::quick(&current, &ids).unwrap_or_else(|| crate::glide::strong(&current, &ids));
        mind
    }

    /// A click on an answer.
    pub fn pick_glide_answer(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(answer) = self.glide.picking.as_ref().and_then(|p| p.choices.get(at)).map(|c| c.2.clone()) else { return };
        if answer.is_some() {
            return self.reply_glide(answer, cx);
        }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr("Choose").into()) });
        cx.spawn(async move |this, cx| {
            // Closed without a folder: the question stays.
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.first()
            {
                let path = path.to_string_lossy().to_string();
                let _ = this.update(cx, |app, cx| app.reply_glide(Some(path), cx));
            }
        })
        .detach();
    }

    fn reply_glide(&mut self, answer: Option<String>, cx: &mut Context<Self>) {
        if let Some(p) = self.glide.picking.take() {
            let _ = p.reply.send(answer);
        }
        wake();
        self.notify_glide_ui(cx);
    }

    fn show_glide_question(&mut self, q: crate::glide::Question, reply: mpsc::Sender<Option<String>>) {
        let mut choices: Vec<(String, String, Option<String>)> = q.choices.into_iter().map(|c| (c.clone(), String::new(), Some(c))).collect();
        if q.folder {
            let home = dirs::home_dir().unwrap_or_default().to_string_lossy().to_string();
            choices.extend(self.projects.iter().filter(|p| std::path::Path::new(&p.path).is_dir()).take(5).map(|p| (p.name.clone(), p.path.replacen(&home, "~", 1), Some(p.path.clone()))));
            choices.push((tr("Choose another folder…"), String::new(), None));
        }
        self.glide.picking = Some(Picking { text: q.text, choices, reply });
    }

    pub fn new_glide_chat(&mut self, cx: &mut Context<Self>) {
        self.halt_glide();
        self.glide.turns.clear();
        self.glide.brief.clear();
        self.glide.folded = 0;
        self.glide.folding = false;
        self.glide.chat_gen += 1;
        self.glide.voice_error = None;
        self.save_glide_chat();
        wake();
        self.notify_glide_ui(cx);
    }

    pub fn show_glide_page(&mut self, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.tides.open = false;
        self.crew.open = false;
        self.ext.open = false;
        self.glide.open = true;
        cx.notify();
    }

    pub fn ask_glide(&mut self, text: String, cx: &mut Context<Self>) {
        self.send_glide_text(text, false, cx);
    }

    /// What the panel shows now.
    pub fn glide_panel(&self) -> Panel {
        let g = &self.glide;
        let hint = if g.paused {
            tr("You have the mouse")
        } else if g.busy {
            if g.doing.is_empty() { tr("Working…") } else { crate::glide::unmarked(&g.doing) }
        } else if g.voice_live {
            tr(if g.dictating { "Dictation" } else { "Listening…" })
        } else if g.dictating {
            tr("Dictation")
        } else {
            tr("What should I do?")
        };
        let needs_desktop_control = cfg!(target_os = "linux") && !crate::config::computer_use_enabled();
        let allow_prompt = g.asking.is_some();
        let (note, button) = if let Some(p) = &g.picking {
            (p.text.clone(), String::new())
        } else if let Some((question, _)) = &g.asking {
            (question.clone(), tr("Allow"))
        } else if g.block == Some(Block::Access) {
            (tr("Vouy may not control this Mac yet. Open Settings and turn Vouy on. After an update this can be needed again."), tr("Open Settings"))
        } else if g.block == Some(Block::Voice) {
            let now = voice::install_status();
            if now.running {
                (now.step, String::new())
            } else {
                let default_msg = if cfg!(windows) {
                    tr("Install the better voice models (~615 MB), or keep using built-in Windows speech.")
                } else {
                    tr("Voice needs a one-time download. You can type in the meantime.")
                };
                (now.error.unwrap_or(default_msg), tr("Set up voice"))
            }
        } else if needs_desktop_control && g.turns.is_empty() {
            (tr("Allow Glide to open apps, capture your screen, and control your Linux desktop."), tr("Allow control"))
        } else if let Some(err) = &g.voice_error {
            (err.clone(), String::new())
        } else if let Some(notice) = &g.model_notice {
            (notice.clone(), String::new())
        } else if let Some(gap) = voice::language_gap(crate::i18n::code()) {
            (tr(gap), String::new())
        } else {
            (String::new(), String::new())
        };
        let choices = g.picking.as_ref().map(|p| p.choices.iter().map(|(a, b, _)| (a.clone(), b.clone())).collect()).unwrap_or_default();
        let count = g.turns.iter().rev().find(|t| t.user).map_or(0, |t| t.did.len());
        Panel {
            steps: if g.busy { g.steps.clone() } else { Vec::new() },
            plan: g.plan.clone(),
            jobs: g.jobs,
            choices,
            count,
            busy: g.busy,
            asking: g.asking.is_some() || g.picking.is_some(),
            listening: g.voice_live,
            speaking: g.speaking,
            paused: g.paused,
            dictating: g.dictating,
            watching_screen: g.live,
            allow_prompt,
            needs_desktop_control,
            level: sanitize_level(g.voice_level),
            hint,
            note,
            button,
            heard: g.live_transcript.clone(),
        }
    }

    /// The button under the note.
    pub fn press_glide_button(&mut self, cx: &mut Context<Self>) {
        if self.glide.asking.is_some() {
            self.answer_glide(true, cx);
            return;
        }
        match self.glide.block {
            Some(Block::Access) => {
                preview::glide_exec_action(r#"{"op":"fix_access"}"#);
            }
            Some(Block::Voice) => {
                voice::install();
                wake();
                self.notify_glide_ui(cx);
            }
            None => {
                if cfg!(target_os = "linux") && !crate::config::computer_use_enabled() {
                    self.allow_linux_computer_use(cx);
                }
            }
        }
    }

    pub fn close_glide_hud(&mut self, cx: &mut Context<Self>) {
        self.halt_glide();
        if let Some(pill) = self.glide.pill.take() {
            cx.defer(move |cx| {
                let _ = pill.update(cx, |_, window, _| window.remove_window());
            });
        }
        self.glide.hud_open = false;
        self.glide.screen_frame = None;
        self.glide.screen_path = None;
        self.glide.live = false;
        self.glide.voice_live = false;
        self.glide.speaking = false;
        self.glide.busy = false;
        self.glide.voice_level = 0.0;
        self.glide.live_transcript.clear();
        self.glide.live_gen = self.glide.live_gen.wrapping_add(1);
        self.glide.voice_gen = self.glide.voice_gen.wrapping_add(1);
        self.glide.req_gen = self.glide.req_gen.wrapping_add(1);
        voice::stop();
        voice::hush();
        preview::glide_clear_annotations();
        #[cfg(target_os = "macos")]
        preview::eyes_stop();
        preview::glide_hud_hide();
        wake();
        cx.notify();
    }

    /// Runs while the panel or voice is open. It sleeps until something happens,
    /// and only looks on its own to draw the voice level.
    fn start_glide_loop(&mut self, cx: &mut Context<Self>) {
        use futures::{FutureExt, StreamExt};
        self.glide.voice_gen = self.glide.voice_gen.wrapping_add(1);
        let epoch = self.glide.voice_gen;
        let (tell, mut hear) = futures::channel::mpsc::unbounded();
        *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tell);
        voice::on_change(wake);
        #[cfg(vouy_preview)]
        preview::glide_on_event(wake_from_panel);
        let mut shown = (Panel::default(), usize::MAX, 0, 0);
        cx.spawn(async move |this, cx| {
            while let Ok(Some(wait)) = this.update(cx, |app, cx| app.glide_tick(epoch, &mut shown, cx)) {
                let mut timer = std::pin::pin!(cx.background_executor().timer(Duration::from_millis(wait)).fuse());
                futures::select! {
                    _ = hear.next() => while hear.try_recv().is_ok() {},
                    _ = timer => {}
                }
            }
        })
        .detach();
    }

    /// One look at the panel, the voice and the permission. Gives back how long
    /// to sleep, or nothing when this loop is over.
    fn glide_tick(&mut self, epoch: u64, shown: &mut (Panel, usize, usize, u64), cx: &mut Context<Self>) -> Option<u64> {
        if self.glide.voice_gen != epoch || !(self.glide.hud_open || self.glide.voice_live) {
            return None;
        }
        while let Some(event) = preview::glide_hud_poll_event().and_then(|raw| serde_json::from_str::<Value>(&raw).ok()) {
            match event["type"].as_str().unwrap_or_default() {
                "close" => {
                    self.close_glide_hud(cx);
                    return None;
                }
                "stop" => self.stop_glide_run(cx),
                "confirm" if event["yes"] == false && self.glide.asking.is_some() => self.answer_glide(false, cx),
                "confirm" => self.press_glide_button(cx),
                "pick" => self.pick_glide_answer(event["at"].as_u64().unwrap_or(u64::MAX) as usize, cx),
                "new_chat" => self.new_glide_chat(cx),
                "toggle_voice" => self.switch_glide_voice(cx),
                "toggle_mode" => self.glide.thinking_mode = !self.glide.thinking_mode,
                "dictation" => {
                    self.glide.dictating = event["enabled"] == true;
                    self.glide.dictated.clear();
                    self.glide.live_transcript.clear();
                    if self.glide.dictating && !self.glide.voice_live {
                        self.listen(true, cx);
                    }
                }
                "model" => {
                    let name = event["model"].as_str().unwrap_or_default();
                    if let Some((id, _)) = self.glide_model_list().0.into_iter().find(|(_, label)| label == name) {
                        self.pick_glide_model(id, cx);
                    }
                }
                "submit" => self.send_glide_text(event["text"].as_str().unwrap_or_default().trim().to_string(), false, cx),
                _ => {}
            }
        }

        if self.glide.voice_live {
            let now = voice::state();
            self.glide.speaking = false;
            self.glide.voice_level = sanitize_level(now.level);
            if now.needs_model {
                self.glide.block = Some(Block::Voice);
                if !cfg!(windows) {
                    self.glide.voice_live = false;
                    voice::stop();
                }
            } else if let Some(error) = now.error {
                self.glide.voice_live = false;
                self.glide.voice_error = Some(error);
            }
            let said = voice::take_final().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
            if self.glide.dictating {
                if let Some(said) = said {
                    self.glide.dictated = format!("{} {said}", self.glide.dictated).trim().chars().take(12_000).collect();
                }
                self.glide.live_transcript = format!("{} {}", self.glide.dictated, now.partial).trim().to_string();
            } else if let Some(said) = said {
                self.glide.live_transcript.clear();
                self.hear_glide(said, cx);
            } else {
                self.glide.live_transcript = now.partial.trim().to_string();
            }
        }

        // The download is done: listen, as the person wanted.
        if self.glide.block == Some(Block::Voice) && !voice::state().needs_model && !voice::install_status().running {
            self.listen(true, cx);
        }

        // macOS can take the permission away, or give it, at any time.
        if cfg!(target_os = "macos") && self.glide.hud_open && self.glide.checked.is_none_or(|t| t.elapsed() > Duration::from_millis(900)) {
            self.glide.checked = Some(Instant::now());
            let trusted = crate::desktop::call(Value::Null, "trusted").is_ok_and(|v| v["trusted"] == true);
            if !trusted && self.glide.block.is_none() {
                self.glide.block = Some(Block::Access);
            } else if trusted && self.glide.block == Some(Block::Access) {
                self.glide.block = None;
            }
        }

        let panel = self.glide_panel();
        let chars = self.glide.turns.last().map_or(0, |t| t.text.len());
        let chat = (self.glide.turns.len(), chars, self.glide.chat_gen);
        let (new_panel, new_chat) = (panel != shown.0, chat != (shown.1, shown.2, shown.3));
        if new_panel || new_chat {
            if cfg!(vouy_preview) && self.glide.hud_open {
                let pairs = |list: &[(String, String)]| -> Vec<Value> { list.iter().map(|(a, b)| serde_json::json!([a, b])).collect() };
                let mut state = serde_json::json!({
                    "hint": panel.hint, "ask": panel.note, "button": panel.button,
                    "theme": palette(&safe_theme(cx)), "steps": panel.steps.iter().map(|(kind, words)| {
                        let (verb, name) = crate::glide::verb_and_name(words);
                        serde_json::json!([kind, verb, name])
                    }).collect::<Vec<_>>(), "choices": pairs(&panel.choices), "jobs": panel.jobs, "count": panel.count,
                    "plan": panel.plan.iter().map(|(t, done)| serde_json::json!({"text": t, "done": done})).collect::<Vec<_>>(),
                });
                if new_chat {
                    let from = self.glide.turns.len().saturating_sub(30);
                    state["turns"] = self.glide.turns[from..].iter().map(|t| serde_json::json!({"user": t.user, "text": plain(&t.text)})).collect();
                }
                let flags = panel.listening as i32 | (panel.busy as i32) << 1 | (panel.speaking as i32) << 2 | (panel.asking as i32) << 5;
                preview::glide_hud_set_state(&state.to_string(), &panel.heard, flags, panel.level);
            }
            self.notify_glide_ui(cx);
            *shown = (panel, chat.0, chat.1, chat.2);
        }
        Some(if self.glide.voice_live {
            if self.glide.voice_level > 0.0 || !self.glide.live_transcript.is_empty() { 66 } else { 120 }
        } else if self.glide.block.is_some() {
            400
        } else {
            1000
        })
    }

    pub fn open_screen_recording_settings(&mut self, cx: &mut Context<Self>) {
        preview::request_screen_capture();
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open")
                .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
                .spawn();
        }
        cx.notify();
    }

    pub fn toggle_glide_live(&mut self, cx: &mut Context<Self>) {
        if self.glide.live {
            self.glide.live = false;
            self.glide.live_gen = self.glide.live_gen.wrapping_add(1);
            self.glide.screen_frame = None;
            self.glide.screen_path = None;
            self.glide.screen_denied = false;
            wake();
            self.notify_glide_ui(cx);
            return;
        }
        #[cfg(target_os = "macos")]
        if !preview::screen_capture_allowed() {
            self.glide.screen_denied = true;
            self.glide.live = false;
            if self.glide.hud_open { self.open_screen_recording_settings(cx); }
            wake();
            self.notify_glide_ui(cx);
            return;
        }
        self.glide.screen_denied = false;
        self.glide.live = true;
        self.glide.live_gen = self.glide.live_gen.wrapping_add(1);
        let live_epoch = self.glide.live_gen;
        cx.spawn(async move |this, cx| {
            loop {
                let active = this
                    .update(cx, |app, _| (app.glide.open || app.glide.hud_open) && app.glide.live && app.glide.live_gen == live_epoch)
                    .unwrap_or(false);
                if !active {
                    break;
                }
                #[cfg(target_os = "macos")]
                if !preview::screen_capture_allowed() {
                    let _ = this.update(cx, |app, cx| {
                        app.glide.live = false;
                        app.glide.screen_denied = true;
                        app.glide.screen_path = None;
                        app.glide.screen_frame = None;
                        wake();
                        app.notify_glide_ui(cx);
                    });
                    break;
                }
                let captured = cx.background_executor().spawn(async { capture_desktop_frame() }).await;
                let still_active = this
                    .update(cx, |app, cx| {
                        if (!app.glide.open && !app.glide.hud_open) || !app.glide.live || app.glide.live_gen != live_epoch {
                            return false;
                        }
                        if let Some((img, path)) = captured {
                            app.glide.screen_path = Some(path);
                            if app.glide.open {
                                app.glide.screen_frame = Some(img);
                                cx.notify();
                            }
                        } else {
                            app.glide.screen_frame = None;
                            app.glide.screen_path = None;
                        }
                        true
                    })
                    .unwrap_or(false);
                if !still_active {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(1800)).await;
            }
        })
        .detach();
        wake();
        self.notify_glide_ui(cx);
    }

    pub fn toggle_glide_voice(&mut self, cx: &mut Context<Self>) {
        self.listen(!self.glide.voice_live, cx);
        if self.glide.voice_live && !self.glide.hud_open {
            self.start_glide_loop(cx);
        }
    }

    /// Ends the running task. The model, the clicks and the voice all stop.
    fn halt_glide(&mut self) {
        self.glide.stop.store(true, Ordering::Release);
        crate::glide_hands::release_all();
        self.glide.asking = None;
        self.glide.picking = None;
        self.glide.steps.clear();
        self.glide.plan.clear();
        self.glide.jobs = 0;
        self.glide.doing.clear();
        self.glide.paused = false;
        self.glide.busy = false;
        self.glide.speaking = false;
        self.glide.req_gen = self.glide.req_gen.wrapping_add(1);
        voice::hush();
        #[cfg(target_os = "macos")]
        preview::glide_clear_annotations();
        #[cfg(not(target_os = "macos"))]
        std::thread::spawn(crate::computer::hide_overlay);
        wake();
    }

    pub fn answer_glide(&mut self, yes: bool, cx: &mut Context<Self>) {
        if let Some((_, reply)) = self.glide.asking.take() {
            let _ = reply.send(yes);
        }
        wake();
        self.notify_glide_ui(cx);
    }

    /// Stops the task and stays open, ready for the next words.
    pub fn stop_glide_run(&mut self, cx: &mut Context<Self>) {
        self.halt_glide();
        self.rest_glide_eyes(cx);
        self.notify_glide_ui(cx);
    }

    pub fn stop_glide(&mut self, cx: &mut Context<Self>) {
        self.halt_glide();
        self.glide.live = false;
        self.glide.voice_live = false;
        self.glide.speaking = false;
        self.glide.voice_level = 0.0;
        self.glide.live_transcript.clear();
        self.glide.busy = false;
        self.glide.screen_frame = None;
        self.glide.screen_path = None;
        self.glide.live_gen = self.glide.live_gen.wrapping_add(1);
        self.glide.voice_gen = self.glide.voice_gen.wrapping_add(1);
        self.glide.req_gen = self.glide.req_gen.wrapping_add(1);
        voice::stop();
        preview::glide_clear_annotations();
        self.notify_glide_ui(cx);
    }

    pub fn send_glide(&mut self, cx: &mut Context<Self>) {
        let text = self.glide.input.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.glide.input.update(cx, |i, cx| i.clear(cx));
        self.send_glide_text(text, false, cx);
    }

    /// Something was said. "Stop" stops. Words right after the last ones, while
    /// nothing was done yet, are the rest of the same sentence.
    fn hear_glide(&mut self, said: String, cx: &mut Context<Self>) {
        let word = said.trim_end_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        if self.glide.busy && ["stop", "cancel", "stop it", "never mind", "nevermind"].contains(&word.as_str()) {
            return self.stop_glide_run(cx);
        }
        // "All right" is no task. It only counts as an answer to a question.
        let open = self.glide.picking.is_some() || self.glide.asking.is_some();
        let asked = self.glide.turns.last().is_some_and(|t| !t.user && t.text.trim_end().ends_with(['?', '？', '؟']));
        if !open && !asked && voice::logic::is_small_talk(&said) {
            return;
        }
        let soon = self.glide.heard.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
        self.glide.heard = Some(Instant::now());
        let said = match self.glide.turns.last() {
            Some(last) if soon && self.glide.busy && !open && last.user && last.did.is_empty() => {
                let whole = voice::logic::join(last.text.trim_end_matches(['.', '…', ',']), &said);
                // The run that began with half of it ends before its words go.
                self.halt_glide();
                self.glide.turns.pop();
                whole
            }
            _ => said,
        };
        self.send_glide_text(said, true, cx);
    }

    /// Starts on a request. New words while it works change what it does: the
    /// running step ends, and the new run knows what was done so far.
    fn send_glide_text(&mut self, text: String, spoken: bool, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            return;
        }
        // Said or typed while a question is open: that is the answer to it.
        if self.glide.picking.is_some() {
            return self.reply_glide(Some(text.trim().to_string()), cx);
        }
        self.halt_glide();
        #[cfg(target_os = "macos")]
        if !preview::eyes_start() && crate::config::computer_use_enabled() && !self.glide.screen_denied {
            // Asked once. Without it Glide still works from the list of controls.
            self.glide.screen_denied = true;
            preview::request_screen_capture();
        }
        let folded = self.glide.folded.min(self.glide.turns.len());
        let past = crate::glide::memory(&self.glide.brief, &self.glide.turns[folded..]);
        let past = if spoken { format!("{past}(This request was spoken. A word or a name can be misheard: go with what makes sense.)\n") } else { past };
        let asked = self.glide.turns.len();
        self.glide.turns.push(Said { user: true, text: text.clone(), did: Vec::new() });
        self.glide.busy = true;
        self.glide.voice_error = None;
        let req_gen = self.glide.req_gen;

        let stop = Arc::new(AtomicBool::new(false));
        let mut mind = self.glide_mind(stop.clone());
        self.glide.stop = stop.clone();
        self.glide.used = (0, 0);

        enum Note {
            Event(Event),
            Ask(String, mpsc::Sender<bool>),
            Pick(crate::glide::Question, mpsc::Sender<Option<String>>),
        }
        let (tell, mut hear) = futures::channel::mpsc::unbounded::<Note>();
        let work = cx.background_executor().spawn(async move {
            // The run before this one lets go of the mouse and keys first.
            static ONE: Mutex<()> = Mutex::new(());
            let _alone = ONE.lock().unwrap_or_else(|e| e.into_inner());
            let mut computer = Computer::default();
            computer.worker = mind.strong.clone();
            let (ask, pick) = (tell.clone(), tell.clone());
            let out = Run::new(
                &mut computer,
                &stop,
                &mut |e| {
                    let _ = tell.unbounded_send(Note::Event(e));
                },
                &mut |q| {
                    let (reply, answer) = mpsc::channel();
                    let _ = ask.unbounded_send(Note::Ask(q.to_string(), reply));
                    // Dropped on Stop, which counts as no.
                    answer.recv().unwrap_or(false)
                },
            )
            .asking(&mut |q| {
                let (reply, answer) = mpsc::channel();
                let _ = pick.unbounded_send(Note::Pick(q.clone(), reply));
                answer.recv().ok().flatten()
            })
            .go(&text, &past, &mut mind);
            #[cfg(target_os = "macos")]
            preview::glide_clear_annotations();
            #[cfg(not(target_os = "macos"))]
            crate::computer::hide_overlay();
            (out, mind.fallback_from)
        });
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            // Where the answer is in the chat, once it began.
            let mut answer: Option<usize> = None;
            while let Some(note) = hear.next().await {
                let going = this
                    .update(cx, |app, cx| {
                        if app.glide.req_gen != req_gen {
                            return false;
                        }
                        match note {
                            Note::Event(Event::Kind(kind)) => app.glide.kind = kind,
                            Note::Event(Event::Plan(plan)) => app.glide.plan = plan,
                            Note::Event(Event::Jobs(n)) => app.glide.jobs = n,
                            Note::Pick(q, reply) => app.show_glide_question(q, reply),
                            Note::Event(Event::Doing(what)) => {
                                let g = &mut app.glide;
                                // "Clicking" becomes "Clicking Save" once it is found.
                                match g.steps.last_mut() {
                                    Some(last) if last.0 == g.kind && (crate::glide::unmarked(&what).starts_with(&crate::glide::unmarked(&last.1))) => last.1 = what.clone(),
                                    _ => g.steps.push((g.kind.to_string(), what.clone())),
                                }
                                if g.steps.len() > 4 {
                                    g.steps.remove(0);
                                }
                                g.doing = what;
                            }
                            Note::Event(Event::Paused(on)) => app.glide.paused = on,
                            Note::Event(Event::Usage(read, wrote)) => {
                                app.glide.used.0 += read;
                                app.glide.used.1 += wrote;
                            }
                            Note::Event(Event::Did(what)) => {
                                if let Some(turn) = app.glide.turns.get_mut(asked) {
                                    turn.did.push(what);
                                }
                            }
                            Note::Event(Event::Say(said)) => {
                                if let Some(at) = answer
                                    && let Some(turn) = app.glide.turns.get_mut(at)
                                {
                                    if !turn.text.is_empty() {
                                        turn.text.push('\n');
                                    }
                                    turn.text.push_str(&said);
                                } else {
                                    answer = Some(app.glide.turns.len());
                                    app.glide.turns.push(Said { user: false, text: said, did: Vec::new() });
                                }
                            }
                            Note::Ask(q, reply) => app.glide.asking = Some((q, reply)),
                        }
                        wake();
                        app.notify_glide_ui(cx);
                        true
                    })
                    .unwrap_or(false);
                if !going {
                    // Drops what is still waiting for a yes.
                    hear.close();
                    while hear.next().await.is_some() {}
                    break;
                }
            }
            let (out, fallback_from) = work.await;
            let _ = this.update(cx, |app, cx| {
                if app.glide.req_gen != req_gen {
                    return;
                }
                if let Some(bad) = fallback_from {
                    app.glide.model_notice = Some(crate::tf!(
                        "Saved model {model} does not work. Using default instead.",
                        model = crate::brand::model_name(&bad)
                    ));
                }
                app.glide.busy = false;
                app.glide.asking = None;
                app.glide.picking = None;
                app.glide.steps.clear();
                app.glide.plan.clear();
                app.glide.jobs = 0;
                app.rest_glide_eyes(cx);
                app.glide.paused = false;
                app.glide.doing.clear();
                let failed = out.error.is_some();
                let said = out.error.unwrap_or(out.say);
                if let Some(at) = answer
                    && !failed
                    && let Some(turn) = app.glide.turns.get_mut(at)
                {
                    turn.text = said;
                } else if !said.trim().is_empty() {
                    app.glide.turns.push(Said { user: false, text: said, did: Vec::new() });
                }
                app.save_glide_chat();
                app.fold_glide(cx);
                wake();
                app.notify_glide_ui(cx);
            });
        })
        .detach();
        self.notify_glide_ui(cx);
    }

    /// Stops watching the screen a little after the work, so a next request is quick.
    fn rest_glide_eyes(&self, cx: &mut Context<Self>) {
        let done = self.glide.req_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(25)).await;
            let _ = this.update(cx, |app, _| {
                if app.glide.req_gen == done && !app.glide.busy {
                    #[cfg(target_os = "macos")]
                    preview::eyes_stop();
                }
            });
        })
        .detach();
    }

    fn glide_model(&self) -> String {
        if self.glide.selected_model.trim().is_empty() { self.config("model").map(|c| c.current.clone()).unwrap_or_default() } else { self.glide.selected_model.clone() }
    }

    /// Makes the older part of a long chat short. This runs after an answer, so
    /// nobody waits for it, and the panel still shows every word.
    fn fold_glide(&mut self, cx: &mut Context<Self>) {
        let folded = self.glide.folded.min(self.glide.turns.len());
        let turns = &self.glide.turns[folded..];
        let count = crate::glide::due(turns);
        if count == 0 || self.glide.folding {
            return;
        }
        self.glide.folding = true;
        let (old, brief, chat) = (turns[..count].to_vec(), self.glide.brief.clone(), self.glide.chat_gen);
        let mut mind = self.glide_mind(Arc::default());
        mind.think = false;
        let work = cx.background_executor().spawn(async move { crate::glide::shorten(&brief, &old, &mut mind) });
        cx.spawn(async move |this, cx| {
            let short = work.await;
            let _ = this.update(cx, |app, _| {
                if app.glide.chat_gen != chat {
                    return;
                }
                app.glide.folding = false;
                if let Some(short) = short {
                    app.glide.brief = short;
                    app.glide.folded = (app.glide.folded + count).min(app.glide.turns.len());
                }
            });
        })
        .detach();
    }

    pub fn render_glide(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = safe_theme(cx);
        let s = &self.glide;
        let active_stop = s.live || s.voice_live || s.busy || s.speaking;
        let has_text = !s.input.read(cx).text().trim().is_empty();
        let level = sanitize_level(s.voice_level);

        let mut canvas_solid = t.canvas;
        canvas_solid.a = 1.0;
        let mut canvas_clear = t.canvas;
        canvas_clear.a = 0.0;

        let topbar = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bg(linear_gradient(
                180.,
                linear_color_stop(canvas_solid, 0.62),
                linear_color_stop(canvas_clear, 1.0),
            ))
            .child(
                div()
                    .w_full()
                    .max_w(px(780.))
                    .mx_auto()
                    .px(px(28.))
                    .pt(px(20.))
                    .pb(px(22.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("glide", 18., t.text))
                    .child(
                        div()
                            .text_size(px(15.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child("Glide"),
                    )
                    .when(s.paused, |d| {
                        d.child(
                            div()
                                .h(px(24.))
                                .px(px(10.))
                                .rounded_full()
                                .bg(t.field)
                                .flex()
                                .items_center()
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.soft)
                                .child(tr("You have the mouse")),
                        )
                    })
                    .child(div().flex_1())
                    .when(!s.turns.is_empty(), |d| {
                        d.child(
                            button("glide-new-chat", tr("New chat"), false, cx)
                                .h(px(30.))
                                .px(px(12.))
                                .text_size(px(12.5))
                                .on_click(cx.listener(|this, _, _, cx| this.new_glide_chat(cx))),
                        )
                    })
                    .child(
                        button("glide-dictation", tr("Dictation"), s.dictating, cx)
                            .h(px(30.))
                            .px(px(12.))
                            .text_size(px(12.5))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_glide_dictation(cx))),
                    )
                    .child(
                        button(
                            "glide-voice",
                            if s.voice_live {
                                tr("Listening")
                            } else {
                                tr("Talk live")
                            },
                            s.voice_live,
                            cx,
                        )
                        .h(px(30.))
                        .px(px(13.))
                        .text_size(px(12.5))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_glide_voice(cx))),
                    )
                    .child(
                        button(
                            "glide-watch",
                            if s.live { tr("Watching screen") } else { tr("Watch screen") },
                            s.live,
                            cx,
                        )
                        .h(px(30.))
                        .px(px(13.))
                        .text_size(px(12.5))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_glide_live(cx))),
                    )
                    .when(!cfg!(vouy_preview) && s.pill.is_none(), |d| {
                        d.child(
                            button("glide-popout", tr("Float"), false, cx)
                                .h(px(30.))
                                .px(px(12.))
                                .text_size(px(12.5))
                                .on_click(cx.listener(|this, _, _, cx| this.pop_out_glide_pill(cx))),
                        )
                    })
                    .when(active_stop, |d| {
                        d.child(
                            button("glide-stop", tr("Stop"), false, cx)
                                .h(px(30.))
                                .px(px(13.))
                                .text_size(px(12.5))
                                .text_color(t.danger)
                                .on_click(cx.listener(|this, _, _, cx| this.stop_glide(cx))),
                        )
                    }),
            );

        let mut feed_col = div()
            .w_full()
            .max_w(px(720.))
            .mx_auto()
            .pt(px(74.))
            .pb(px(110.))
            .flex()
            .flex_col()
            .gap(px(16.));

        #[cfg(target_os = "linux")]
        {
            if !crate::linux_voice::models_installed() {
                let st = crate::linux_voice::install_status();
                let desc = if st.installing {
                    st.step.clone()
                } else if let Some(err) = st.error.clone() {
                    err
                } else {
                    tr("Install Nemotron speech recognition, Supertonic voice, and Silero VAD (~615 MB) for live voice on Linux.")
                };
                feed_col = feed_col.child(
                    div()
                        .w_full()
                        .p(px(16.))
                        .rounded(px(14.))
                        .bg(t.field)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(tr("Realistic neural voice")))
                                .child(div().text_size(px(12.5)).text_color(t.muted).child(desc)),
                        )
                        .child(
                            button(
                                "glide-install-voice",
                                if st.installing { tr("Installing...") } else { tr("Install voice models") },
                                !st.installing,
                                cx,
                            )
                            .h(px(32.))
                            .px(px(14.))
                            .text_size(px(12.5))
                            .on_click(cx.listener(|_, _, _, cx| {
                                crate::linux_voice::start_install_models();
                                cx.spawn(async move |this, cx| {
                                    loop {
                                        cx.background_executor().timer(Duration::from_millis(400)).await;
                                        let st = crate::linux_voice::install_status();
                                        let done = !st.installing;
                                        let _ = this.update(cx, |_, cx| cx.notify());
                                        if done {
                                            break;
                                        }
                                    }
                                })
                                .detach();
                                cx.notify();
                            })),
                        ),
                );
            }
            if !crate::config::computer_use_enabled() {
                feed_col = feed_col.child(
                    div()
                        .w_full()
                        .p(px(14.))
                        .rounded(px(14.))
                        .bg(t.field)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(tr("Desktop control permission")))
                                .child(div().text_size(px(12.5)).text_color(t.muted).child(tr("Allow Glide to open apps, capture your screen, and control your Linux desktop."))),
                        )
                        .child(
                            button("glide-enable-cu", tr("Allow control"), true, cx)
                                .h(px(32.))
                                .px(px(14.))
                                .text_size(px(12.5))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.allow_linux_computer_use(cx);
                                })),
                        ),
                );
            }
        }

        if s.screen_denied {
            feed_col = feed_col.child(
                div()
                    .w_full()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .bg(t.field)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(div().text_size(px(12.5)).text_color(t.danger).child(tr("Screen recording permission is required for Watch screen.")))
                    .child(button("glide-perm", tr("Open Settings"), false, cx).on_click(cx.listener(|this, _, _, cx| this.open_screen_recording_settings(cx)))),
            );
        }

        if s.live
            && let Some(frame) = s.screen_frame.clone()
        {
            feed_col = feed_col.child(
                div()
                    .w_full()
                    .rounded(px(14.))
                    .overflow_hidden()
                    .bg(t.field)
                    .child(gpui::img(frame).w_full().max_h(px(220.)).object_fit(gpui::ObjectFit::Contain)),
            );
        }

        if s.voice_live && (!s.live_transcript.is_empty() || level > 0.01) {
            let pct = (level * 100.0).clamp(6.0, 100.0);
            feed_col = feed_col.child(
                div()
                    .w_full()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(14.))
                    .bg(t.field)
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded_full()
                            .bg(t.line_strong)
                            .overflow_hidden()
                            .child(div().h_full().w(gpui::relative(pct / 100.0)).bg(t.accent)),
                    )
                    .when(!s.live_transcript.is_empty(), |d| {
                        d.child(div().text_size(px(12.5)).text_color(t.soft).child(s.live_transcript.clone()))
                    }),
            );
        }

        if let Some(err) = s.voice_error.as_deref() {
            feed_col = feed_col.child(
                div()
                    .w_full()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .bg(t.field)
                    .text_size(px(12.5))
                    .text_color(t.danger)
                    .child(err.to_string()),
            );
        }

        if let Some(notice) = s.model_notice.as_deref() {
            feed_col = feed_col.child(
                div()
                    .w_full()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .bg(t.field)
                    .text_size(px(12.5))
                    .text_color(t.muted)
                    .child(notice.to_string()),
            );
        }

        if let Some(gap) = voice::language_gap(crate::i18n::code()) {
            feed_col = feed_col.child(
                div()
                    .w_full()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .bg(t.field)
                    .text_size(px(12.5))
                    .text_color(t.muted)
                    .child(tr(gap)),
            );
        }

        for (idx, turn) in s.turns.iter().enumerate() {
            if turn.text.trim().is_empty() {
                continue;
            }
            if turn.user {
                feed_col = feed_col.child(
                    div()
                        .id(SharedString::from(format!("glide-turn-{idx}")))
                        .w_full()
                        .flex()
                        .justify_end()
                        .child(
                            div()
                                .max_w(px(560.))
                                .px(px(16.))
                                .py(px(10.))
                                .rounded(px(18.))
                                .bg(t.bubble)
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .text_color(t.text)
                                .child(turn.text.clone()),
                        ),
                );
            } else {
                let copy = turn.text.clone();
                let group = SharedString::from(format!("glide-turn-g-{idx}"));
                feed_col = feed_col.child(
                    div()
                        .id(SharedString::from(format!("glide-turn-{idx}")))
                        .group(group.clone())
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .w_full()
                                .text_size(px(14.))
                                .line_height(px(21.))
                                .text_color(t.text)
                                .child(markdown::render(&turn.text, &t, 14.)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .invisible()
                                .group_hover(group, |s| s.visible())
                                .child(
                                    crate::ui::icon_button(
                                        SharedString::from(format!("glide-copy-{idx}")),
                                        "copy",
                                        14.,
                                        cx,
                                        move |_, _, cx| {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                                        },
                                    )
                                    .size(px(24.)),
                                ),
                        ),
                );
            }
        }

        if s.busy {
            // The same todo list and the same steps as in a chat.
            let mut list = div().w_full().flex().flex_col();
            if !s.plan.is_empty() {
                let entries = plan_entries(&s.plan);
                let done = s.plan.iter().filter(|p| p.1).count();
                list = list.child(
                    Step::new("glide-plan", Act::Plan, &t)
                        .words(tr("Plan"), String::new())
                        .right(crate::view_steps::detail_text(crate::tf!("{done} of {total}", done = done, total = s.plan.len()), &t))
                        .body(crate::view_steps::plan_card(&entries, true, &t))
                        .draw(!s.steps.is_empty(), t, |_, _, _| {}),
                );
            }
            for (i, (kind, words)) in s.steps.iter().enumerate() {
                let (verb, name) = crate::glide::verb_and_name(words);
                let last = i + 1 == s.steps.len();
                list = list.child(Step::new(format!("glide-step-{i}"), step_act(kind), &t).words(verb, name).live(last && s.asking.is_none() && s.picking.is_none()).draw(!last, t, |_, _, _| {}));
            }
            if s.jobs > 0 {
                list = list.child(
                    div()
                        .pl(px(27.))
                        .pt(px(2.))
                        .text_size(px(12.))
                        .text_color(t.faint)
                        .child(crate::tf!("{n} in the background", n = s.jobs)),
                );
            }
            feed_col = feed_col.child(list);
            if s.asking.is_none() && s.picking.is_none() {
                feed_col = feed_col.child(working_indicator("glide-working", if s.paused { tr("You have the mouse") } else { tr("Working") }, cx));
            }
        }
        if let Some((question, _)) = &s.asking {
            let options = vec![("yes".to_string(), tr("Allow")), ("no".to_string(), tr("Don't allow"))];
            feed_col = feed_col.child(self.permission_card("computer", question, options, |this, id, cx| this.answer_glide(id == "yes", cx), cx));
        }

        if let Some(p) = &s.picking {
            let rows = p.choices.iter().enumerate().map(|(i, (name, detail, _))| crate::view_chat::answer_row(("glide-choice", i), i, name.clone(), detail.clone(), &t).on_click(cx.listener(move |this, _, _, cx| this.pick_glide_answer(i, cx))));
            feed_col = feed_col.child(
                crate::view_steps::card(&t)
                    .rounded(px(18.))
                    .p(px(8.))
                    .gap(px(8.))
                    .child(div().px(px(10.)).pt(px(8.)).child(markdown::render(&p.text, &t, 14.)))
                    .child(div().flex().flex_col().gap(px(2.)).children(rows.collect::<Vec<_>>())),
            );
        }

        let send_btn = div()
            .id("glide-send")
            .size(px(34.))
            .rounded_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(t.accent)
            .when(!s.busy && !has_text, |d| d.opacity(0.35))
            .hover(|st| st.opacity(0.88))
            .child(if s.busy {
                icon("stop", 12., t.on_accent)
            } else {
                icon("send", 15., t.on_accent)
            })
            .on_click(cx.listener(|this, _, _, cx| {
                if this.glide.busy {
                    this.stop_glide(cx);
                } else {
                    this.send_glide(cx);
                }
            }));

        let thinking_pill = div()
            .id("glide-mode-toggle")
            .h(px(28.))
            .px(px(11.))
            .rounded_full()
            .flex()
            .items_center()
            .gap(px(5.))
            .cursor_pointer()
            .bg(if s.thinking_mode { t.selected } else { t.hover })
            .hover(|st| st.bg(t.selected))
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if s.thinking_mode { t.text } else { t.muted })
            .child(if s.thinking_mode { tr("Thinking") } else { tr("Instant") })
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle_glide_thinking(cx);
            }));

        let model_pick = self.model_selector(cx);
        let pill = div()
            .w_full()
            .max_w(px(720.))
            .mx_auto()
            .min_h(px(48.))
            .pl(px(16.))
            .pr(px(8.))
            .py(px(7.))
            .rounded_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .bg(t.composer)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.))
                    .child(s.input.clone()),
            )
            .child(thinking_pill)
            .children(model_pick)
            .child(send_btn);

        let composer = div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .px(px(28.))
            .pt(px(26.))
            .pb(px(18.))
            .bg(linear_gradient(
                180.,
                linear_color_stop(canvas_clear, 0.0),
                linear_color_stop(canvas_solid, 0.42),
            ))
            .child(pill);

        div()
            .id("glide-view")
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .id("glide-feed")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(28.))
                    .child(appear("glide-feed-body", feed_col, 6.)),
            )
            .child(topbar)
            .child(composer)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_level_guards_nan_inf_and_noise_floor() {
        assert_eq!(sanitize_level(f32::NAN), 0.0);
        assert_eq!(sanitize_level(f32::INFINITY), 0.0);
        assert_eq!(sanitize_level(f32::NEG_INFINITY), 0.0);
        assert_eq!(sanitize_level(-0.5), 0.0);
        assert_eq!(sanitize_level(0.01), 0.0);
        assert_eq!(sanitize_level(2.5), 1.0);
        let q = sanitize_level(0.5);
        assert!((q - 0.5).abs() < 1e-6);
        // Nearby noise snaps to identical quantized step to prevent 20Hz redraws.
        assert_eq!(sanitize_level(0.251), sanitize_level(0.254));
    }

    #[test]
    fn plain_handles_empty_and_markdown() {
        assert_eq!(plain(""), "");
        assert_eq!(plain("### **Hello** `world`"), "Hello world");
        assert_eq!(plain("Line 1\n## Line 2"), "Line 1\n Line 2");
    }

    #[test]
    fn step_icon_maps_all_glide_kinds() {
        assert_eq!(step_icon("open"), "browser-window");
        assert_eq!(step_icon("web"), "browser-window");
        assert_eq!(step_icon("look"), "file-read");
        assert_eq!(step_icon("think"), "thought");
        assert_eq!(step_icon("job"), "subagents");
        assert_eq!(step_icon("click"), "cursor");
        assert_eq!(step_icon(""), "cursor");
    }
}
