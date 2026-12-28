//! The hand-over sheet (7.2). It hangs under the switch and serves both ways: the person hands a part to the built-in
//! AI, or an agent asks for one. What an agent asks for outside the film stands in rows of its own.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{App, AppContext, Context, Entity, IntoElement, KeyBinding, Render, SharedString, Window, actions, div, prelude::*, px};
use vv_core::Id;
use vv_connect::ai::Protocol;
use vv_tools::director::{self, StopAt};
use vv_tools::{FolderAsk, Terms};

use super::{begin, gets, live, sheets, under_the_switch};
use crate::agents;
use crate::ai_state::{self, Area, Asks, Gets};
use crate::assistant::talk::room;
use crate::connections::own;
use crate::hand::place::HAND_OVER;
use crate::state::app;
use crate::theme::{BW, R_POP, Sizes, Theme};
use crate::ui::{Button, InputEvent, Kind, Look, Place, TextInput, Tone, button, choice, close_layer, field, h, name_top, number, open_layer, segmented, spacer, toast, toggle, v};

actions!(hand_over, [Give, Leave]);

/// The width of the words before the choices.
const NAMES: f32 = 64.;

/// A press that comes sooner after a sheet opened by itself was meant for something else.
pub const SETTLE: Duration = Duration::from_millis(600);

struct Keys;

impl gpui::Global for Keys {}

/// Something an agent asks for outside the film, and whether it gets it.
struct Extra {
    what: What,
    on: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Folder(FolderAsk),
    Send(String),
    Paid(u32, Option<String>),
}

impl What {
    /// The name of the row and the line under it.
    fn words(&self) -> (String, String) {
        match self {
            What::Folder(f) => (if f.write { "Write files in".into() } else { "Read files in".into() }, f.path.display().to_string()),
            What::Send(to) => (format!("Send footage to {to}"), "Off: it asks each time".into()),
            What::Paid(n, cost) => {
                let price = cost.as_ref().map_or("The price is not known".to_string(), |c| format!("The first costs {c}"));
                (format!("Make {n} paid request{}", if *n == 1 { "" } else { "s" }), format!("{price}. Off: it asks each time"))
            }
        }
    }
}

/// Who gets the part.
#[derive(Clone, PartialEq)]
enum To {
    BuiltIn,
    /// The number of the sheet of an agent, and its name.
    Agent { sheet: u64, who: String, unproven: bool, wants: String },
}

/// A whole film made in stages: whether it is, and where it stops by itself.
struct Stages {
    on: bool,
    stop: StopAt,
    /// What it will need, as an estimate. Empty when nothing can be said.
    needs: String,
    /// The fewest tokens of that estimate.
    least: u64,
    goes_to: String,
    /// The film was begun before and goes on: what is said about that.
    again: Option<String>,
}

impl Stages {
    fn new(again: Option<String>, cx: &mut App) -> Option<Stages> {
        // The requests of such a connection cannot be counted, so nothing could stop at a limit.
        let entry = own::answers(cx).filter(|e| e.connection.protocol != Protocol::VouyApp)?;
        let tools = agents::app(cx);
        let standing = again.as_ref().and_then(|_| room(cx).read(cx).standing.clone());
        let s = app(cx).read(cx);
        let clips = s.sequence().tracks.iter().any(|t| !t.clips.is_empty());
        let said = s.project.papers.as_ref().map_or(0., |p| p.treatment.seconds);
        let seconds = if said > 0. { said } else { USUAL };
        let estimate = director::estimate(&tools, &entry, seconds);
        // The limit that the form for a connection suggests is for one job, and nobody chose it for a film.
        let chosen = entry.budget.tokens != Some(own::SUGGESTED);
        let stop = standing.map_or_else(|| StopAt::for_film(&entry, &estimate, chosen), |s| s.stop);
        let (needs, least) = (estimate.text, estimate.tokens.0);
        let needs = if said > 0. || again.is_some() { needs } else { format!("{needs} That is for a film of {}. A longer one needs more.", crate::names::length_name(USUAL)) };
        Some(Stages { on: again.is_some() || !clips, stop, needs, least, goes_to: own::sent_to(&entry), again })
    }
}

/// The length that an estimate is for while nobody said how long the film should be, in seconds.
const USUAL: f64 = 60.;

pub struct Sheet {
    stages: Option<Stages>,
    to: To,
    /// The part an agent named, when that is none of the four choices.
    named: Option<Area>,
    at: usize,
    asks: Asks,
    extras: Vec<Extra>,
    input: Entity<TextInput>,
    focus: gpui::FocusHandle,
    opened: Instant,
    layer: u64,
    wrong: Option<SharedString>,
    /// The start page opened it, and hears that the work began.
    done: Option<Rc<dyn Fn(&mut App)>>,
}

/// The place among the four choices that the part of an agent takes.
fn slot(named: &Area) -> usize {
    let kind = match named {
        Area::Film => Gets::Film,
        Area::Scene(_) | Area::Elsewhere(_) => Gets::Scene,
        Area::Tracks(_) | Area::TracksInRange { .. } => Gets::Tracks,
        Area::Range { .. } => Gets::Range,
    };
    Gets::ALL.iter().position(|g| *g == kind).unwrap_or(0)
}

/// The four choices of "It gets" for this AI. The part an agent named stands in the place of its kind.
fn choices(named: Option<&Area>, who: &str, cx: &App) -> Vec<(SharedString, Result<Area, &'static str>)> {
    let s = app(cx).read(cx);
    let mut list: Vec<_> = Gets::ALL.into_iter().map(|g| (g.words().into(), gets::means(g, s).and_then(|a| gets::free(a, who, s, cx)))).collect();
    if let Some(a) = named {
        let i = slot(a);
        let name = match a {
            Area::Scene(_) => a.label(s.sequence()).into(),
            Area::Elsewhere(_) => "What it asks for".into(),
            _ => Gets::ALL[i].words().into(),
        };
        list[i] = (name, gets::free(a.clone(), who, s, cx));
    }
    list
}

/// Hands a part to the built-in AI.
pub fn open_own(window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let first = gets::first(s, cx);
    let at = Gets::ALL.iter().position(|g| *g == first).unwrap_or(0);
    let asks = live::asks(s.session.control_defaults().asks);
    let stages = Stages::new(None, cx);
    open(To::BuiltIn, None, at, asks, vec![], stages, window, cx);
}

/// Hands the whole film over in stages, with the words of the start page. False when that cannot be done here.
pub fn open_film(words: String, done: Rc<dyn Fn(&mut App)>, window: &mut Window, cx: &mut App) -> bool {
    let Some(mut stages) = Stages::new(None, cx) else { return false };
    stages.on = true;
    let at = Gets::ALL.iter().position(|g| *g == Gets::Film).unwrap_or(0);
    let asks = live::asks(app(cx).read(cx).session.control_defaults().asks);
    let sheet = open(To::BuiltIn, None, at, asks, vec![], Some(stages), window, cx);
    sheet.update(cx, |s, cx| {
        s.done = Some(done);
        s.input.update(cx, |i, cx| i.set_text(words, cx));
    });
    true
}

/// Goes on with a film that was begun, after a look at where it stops by itself.
pub fn open_go_on(window: &mut Window, cx: &mut App) {
    let Some(text) = super::film::waits(cx) else { return };
    let asks = live::asks(app(cx).read(cx).session.control_defaults().asks);
    let stages = Stages::new(Some(text), cx);
    open(To::BuiltIn, None, 0, asks, vec![], stages, window, cx);
}

/// The oldest question of an agent that asks for a part, or for something it needs for its job.
pub fn open_first(window: &mut Window, cx: &mut App) {
    let Some(x) = sheets(cx).into_iter().next() else { return };
    let s = app(cx).read(cx);
    let area = x.part.as_ref().map(|p| live::area(p, x.sequence.unwrap_or(s.project.active_sequence), &s.project));
    let known = area.as_ref().and_then(|a| Gets::ALL.iter().position(|g| gets::means(*g, s).as_ref() == Ok(a)));
    let first = gets::first(s, cx);
    // Without a part in its question the sheet offers what the person gives a new agent.
    let at = known.or(area.as_ref().map(slot)).unwrap_or_else(|| Gets::ALL.iter().position(|g| *g == first).unwrap_or(0));
    let mut extras: Vec<Extra> = x.folders.iter().map(|f| Extra { what: What::Folder(f.clone()), on: true }).collect();
    // What costs money or leaves this computer is never given by a press of Enter alone.
    extras.extend(x.send.iter().map(|s| Extra { what: What::Send(s.clone()), on: false }));
    if x.budget > 0 {
        extras.push(Extra { what: What::Paid(x.budget, x.cost.clone()), on: false });
    }
    let wants = if x.words.trim().is_empty() { x.need.clone() } else { x.words.clone() };
    let to = To::Agent { sheet: x.id, who: x.who.clone(), unproven: !x.proven, wants };
    open(to, area.filter(|_| known.is_none()), at, live::asks(x.asks), extras, None, window, cx);
}

struct Asked(gpui::WeakEntity<Sheet>);

impl gpui::Global for Asked {}

/// What the sheet of an agent says in the bottom line while it is open. One's own sheet has other words there.
pub fn in_words(cx: &App) -> Option<crate::asks::Question> {
    let sheet = cx.try_global::<Asked>()?.0.upgrade()?;
    let s = sheet.read(cx);
    matches!(s.to, To::Agent { .. }).then(|| crate::asks::Question { sentence: format!("{}.", s.title(cx)).into(), yes: "give it", no: "not now", choices: true })
}

fn open(to: To, named: Option<Area>, at: usize, asks: Asks, extras: Vec<Extra>, stages: Option<Stages>, window: &mut Window, cx: &mut App) -> Entity<Sheet> {
    if !cx.has_global::<Keys>() {
        cx.set_global(Keys);
        cx.bind_keys([KeyBinding::new("enter", Give, Some(HAND_OVER)), KeyBinding::new("escape", Leave, Some(HAND_OVER)), KeyBinding::new("alt-enter", Give, Some(HAND_OVER)), KeyBinding::new("alt-shift-enter", Leave, Some(HAND_OVER))]);
    }
    let input = cx.new(|cx| TextInput::new("What should it do?", cx).multiline().submit_on_enter().rows(5));
    let own = to == To::BuiltIn && stages.as_ref().is_none_or(|s| s.again.is_none());
    let focus = cx.focus_handle();
    let view = cx.new(|cx| {
        cx.subscribe_in(&input, window, |s: &mut Sheet, _, e, window, cx| match e {
            InputEvent::Submit(_) => s.give(window, cx),
            InputEvent::Changed if s.wrong.take().is_some() => cx.notify(),
            _ => {}
        })
        .detach();
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        Sheet { stages, to, named, at, asks, extras, input: input.clone(), focus: focus.clone(), opened: Instant::now(), layer: 0, wrong: None, done: None }
    });
    cx.set_global(Asked(view.downgrade()));
    let width = Sizes::get(cx).w_pop;
    let place = match under_the_switch(cx) {
        Place::Below(at) => Place::Below(super::centred(at, width)),
        other => other,
    };
    // The layer has the focus of the whole sheet, so that Tab walks through all of it. The caret starts in the field.
    let layer = open_layer(Kind::Dialog, place, view.clone(), focus, window, cx);
    if own {
        let caret = gpui::Focusable::focus_handle(input.read(cx), cx);
        window.focus(&caret, cx);
    }
    view.update(cx, |s, cx| {
        s.layer = layer;
        s.say(cx);
    });
    view
}

/// Why nothing can be given while other AIs hold all of it.
const NOTHING_FREE: &str = "Another AI holds all of it. Take a part back first.";

impl Sheet {
    /// The name under which the engine knows who gets it.
    fn who(&self) -> &str {
        match &self.to {
            To::BuiltIn => vv_core::control::ASSISTANT,
            To::Agent { who, .. } => who,
        }
    }

    fn area(&self, cx: &App) -> Option<Area> {
        choices(self.named.as_ref(), self.who(), cx).get(self.at)?.1.clone().ok()
    }

    /// Who stands in the way of the chosen part, with what, and what helps. It goes away when that one is done.
    fn held(&self, cx: &App) -> Option<String> {
        let s = app(cx).read(cx);
        let area = self.named.clone().filter(|a| slot(a) == self.at).or_else(|| gets::means(Gets::ALL[self.at], s).ok())?;
        let view = ai_state::current(cx);
        let a = gets::holder(&area, self.who(), &view.agents, s.sequence())?;
        Some(format!("{} holds {}. Take that back first, or give another part.", a.first(), a.gets.words(s.sequence())))
    }

    /// The hints in the bottom line name the part.
    fn say(&self, cx: &mut App) {
        let words = self.area(cx).map(|a| a.label(app(cx).read(cx).sequence()));
        name_top(words.unwrap_or_else(|| "A part of the film".into()), cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layer = self.layer;
        window.defer(cx, move |window, cx| close_layer(layer, window, cx));
    }

    fn give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A question that opened by itself can meet a press that was on its way to something else.
        if (self.to != To::BuiltIn || self.done.is_some()) && self.opened.elapsed() < SETTLE {
            return;
        }
        if self.goes_on() {
            let stop = self.stages.as_ref().map(|s| s.stop);
            return match super::film::go_on(stop, cx) {
                Ok(()) => self.close(window, cx),
                Err(why) => {
                    self.wrong = Some(super::named(&why, cx).into());
                    cx.notify();
                }
            };
        }
        let Some(area) = self.area(cx) else {
            let none = choices(self.named.as_ref(), self.who(), cx).iter().all(|c| c.1.is_err());
            // Who holds it stands under the choices already.
            self.wrong = if self.held(cx).is_some() { None } else { Some(if none { NOTHING_FREE } else { "Choose what it gets first." }.into()) };
            return cx.notify();
        };
        let Some(part) = live::part(&area).or_else(|| self.asked_part(cx)) else {
            self.wrong = Some("That part is in a sequence that is not open.".into());
            return cx.notify();
        };
        let done = match &self.to {
            To::BuiltIn => {
                let request = self.input.read(cx).text().trim().to_string();
                if request.is_empty() {
                    self.wrong = Some("Say what it should do.".into());
                    self.input.update(cx, |i, cx| i.focus_all(window, cx));
                    return cx.notify();
                }
                if let Some(stop) = self.in_stages(cx).map(|s| s.stop) {
                    if app(cx).read(cx).session.path().is_none() {
                        // The papers and the place where it stands are in the file, so there has to be one.
                        let me = cx.weak_entity();
                        return window.defer(cx, move |window, cx| {
                            crate::files::save_first(window, cx, move |window, cx| _ = me.update(cx, |s, cx| s.give(window, cx)));
                        });
                    }
                    match super::film::start(request, live::asks_of(self.asks), stop, cx) {
                        Ok(()) => {
                            if let Some(done) = self.done.take() {
                                cx.defer(move |cx| done(cx));
                            }
                            self.close(window, cx)
                        }
                        Err(why) => {
                            self.wrong = Some(super::named(&why, cx).into());
                            cx.notify();
                        }
                    }
                    return;
                }
                let terms = super::Terms { part, sequence: None, asks: self.asks, request, begin: false, selection: true };
                begin(terms, cx)
            }
            To::Agent { sheet, .. } => {
                let mut terms = Terms { part: Some(part), sequence: self.sequence_of(*sheet, cx), asks: Some(live::asks_of(self.asks)), ..Default::default() };
                for x in self.extras.iter().filter(|x| x.on) {
                    match &x.what {
                        What::Folder(f) => terms.folders.push(f.clone()),
                        What::Send(to) => terms.send.push(to.clone()),
                        What::Paid(n, _) => terms.budget = *n,
                    }
                }
                agents::app(cx).answer_sheet(*sheet, Some(terms)).map(drop)
            }
        };
        match done {
            Ok(()) => self.close(window, cx),
            Err(why) => {
                self.wrong = Some(super::named(&why, cx).into());
                cx.notify();
            }
        }
    }

    /// The whole film is made in stages, as the sheet stands now.
    fn in_stages(&self, cx: &App) -> Option<&Stages> {
        self.stages.as_ref().filter(|s| s.on && (s.again.is_some() || self.area(cx) == Some(Area::Film)))
    }

    fn goes_on(&self) -> bool {
        self.stages.as_ref().is_some_and(|s| s.again.is_some())
    }

    fn sequence_of(&self, sheet: u64, cx: &App) -> Option<Id> {
        // The four choices are parts of the open sequence. The part it named may be of another one.
        let named = self.named.as_ref().is_some_and(|a| slot(a) == self.at);
        let open = app(cx).read(cx).project.active_sequence;
        sheets(cx).into_iter().find(|s| s.id == sheet).filter(|_| named).and_then(|s| s.sequence).or(Some(open))
    }

    fn asked_part(&self, cx: &App) -> Option<vv_core::Part> {
        let To::Agent { sheet, .. } = self.to else { return None };
        sheets(cx).into_iter().find(|s| s.id == sheet)?.part
    }

    /// "Cancel" of one's own, "Not now" to an agent.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let To::Agent { sheet, .. } = self.to
            && let Err(why) = agents::app(cx).answer_sheet(sheet, None)
        {
            toast(Tone::Info, why, cx);
        }
        self.close(window, cx);
    }

    fn title(&self, cx: &App) -> String {
        match &self.to {
            To::BuiltIn if self.goes_on() => "Go on with the film".into(),
            To::BuiltIn => format!("Hand to {}", ai_state::built_in(cx)),
            To::Agent { who, sheet, .. } => {
                let s = app(cx).read(cx);
                let part = sheets(cx).into_iter().find(|x| x.id == *sheet).and_then(|x| Some(live::area(x.part.as_ref()?, x.sequence.unwrap_or(s.project.active_sequence), &s.project)));
                let who = live::shown_name(who, &ai_state::built_in(cx));
                part.map_or_else(|| format!("{who} asks to edit"), |a| format!("{who} asks for {}", a.words(s.sequence())))
            }
        }
    }
}

/// "not proven": anyone can take the name of an agent without a key.
pub fn unproven_mark(cx: &App) -> impl IntoElement + use<> {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    z.label
        .on(div())
        .id("not-proven")
        .flex_none()
        .px(px(6.))
        .rounded(crate::theme::R_SEL)
        .border(BW)
        .border_color(t.line2)
        .text_color(t.dim)
        .child("not proven")
        .tooltip(crate::ui::tip("It has no key, so its name proves nothing. Give it one in Settings, Connections.", None))
}

impl Sheet {
    /// The switch for a film in stages, with what it needs and where it stops by itself.
    fn stages_rows(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let s = self.stages.as_ref()?;
        if s.again.is_none() && self.area(cx) != Some(Area::Film) {
            return None;
        }
        let me = cx.weak_entity();
        let set = move |f: fn(&mut StopAt, f64)| {
            let me = me.clone();
            move |to: f64, _: crate::ui::Phase, _: &mut Window, cx: &mut App| {
                me.update(cx, |s, cx| {
                    if let Some(x) = &mut s.stages {
                        f(&mut x.stop, to);
                    }
                    cx.notify();
                })
                .ok();
            }
        };
        let me = cx.weak_entity();
        let switch = toggle("in-stages", s.on).label("In stages, with a treatment first").on_change(move |on, _, cx| {
            me.update(cx, |s, cx| {
                if let Some(x) = &mut s.stages {
                    x.on = on;
                }
                cx.notify();
            })
            .ok();
        });
        let head = h().gap(px(8.)).child(
            v().flex_1()
                .min_w_0()
                .child(z.body.on(div()).child("In stages, with a treatment first"))
                .child(z.label.on(div()).text_color(t.dim).child(match self.asks {
                    Asks::Never => "It reads the footage, writes a treatment and scenes, then cuts one scene after the other.",
                    _ => "It reads the footage and writes a treatment, then it asks. Nothing is cut before your yes.",
                })),
        );
        let label = |text: &'static str| z.body.on(div()).flex_none().text_color(t.dim).child(text);
        let hours = number("stop-hours", s.stop.hours).range(0.25, 48.).step(0.25).decimals(2).unit("h").width(px(48.)).on_change(set(|s, v| s.hours = v));
        let requests = number("stop-requests", s.stop.requests as f64).range(1., 5_000.).step(10.).decimals(0).width(px(48.)).on_change(set(|s, v| s.requests = v as u32));
        let budget = match (s.stop.budget.tokens, s.stop.budget.money) {
            (Some(n), _) => Some((number("stop-tokens", n as f64).range(1_000., 100_000_000.).step(10_000.).decimals(0).width(px(72.)).on_change(set(|s, v| s.budget.tokens = Some(v as u64))), "tokens")),
            (None, Some(m)) => Some((number("stop-money", m).range(0.01, 10_000.).step(0.5).decimals(2).width(px(72.)).on_change(set(|s, v| s.budget.money = Some(v))), "in money")),
            _ => None,
        };
        let stop = h()
            .gap(px(8.))
            .flex_wrap()
            .child(z.body.on(div()).flex_none().w(px(NAMES)).text_color(t.dim).child("Stop at"))
            .child(hours)
            .child(requests)
            .child(label("requests"))
            .children(budget.map(|(field, name)| h().ml(px(8.)).gap(px(8.)).child(field).child(label(name))));
        // An own limit stays as it is, so what follows from it is said.
        let low = s.stop.budget.tokens.filter(|n| s.again.is_none() && *n < s.least).map(|_| "Your limit in tokens lies below this estimate, so it stops and asks before the film is done.".to_string()).unwrap_or_default();
        let about = [&s.needs, &low, &s.goes_to].into_iter().filter(|x| !x.is_empty()).map(|x| z.label.on(div()).text_color(t.dim).child(x.clone()));
        let about: Vec<_> = about.collect();
        Some(
            v().gap(px(8.))
                .when(s.again.is_none(), |d| d.pt(px(12.)).border_t_1().border_color(t.line).child(head.child(switch)))
                .children(s.again.clone().map(|w| z.body.on(div()).child(w)))
                .when(s.on, |d| d.child(stop).children(about))
                .into_any_element(),
        )
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        // Another door answered it, or the agent went away.
        if let To::Agent { sheet, .. } = self.to
            && !ai_state::made_up(cx)
            && !sheets(cx).iter().any(|s| s.id == sheet)
        {
            self.close(window, cx);
        }
        let list = choices(self.named.as_ref(), self.who(), cx);
        let held = self.held(cx);
        let means = match &list[self.at.min(list.len() - 1)].1 {
            Ok(a) => a.means(app(cx).read(cx).sequence()),
            Err(why) => held.clone().unwrap_or_else(|| (*why).into()),
        };
        let me = cx.weak_entity();
        let gets = segmented("it-gets", list.iter().map(|(name, area)| choice(name.clone()).off(area.as_ref().err().map(|w| (*w).into()))).collect(), self.at, {
            let me = me.clone();
            move |i, _, cx| {
                me.update(cx, |s, cx| {
                    s.at = i;
                    s.wrong = None;
                    s.say(cx);
                    cx.notify();
                })
                .ok();
            }
        });
        let asks_at = Asks::ALL.iter().position(|a| *a == self.asks).unwrap_or(1);
        let asks = segmented("it-asks", Asks::ALL.iter().map(|a| choice(a.words())).collect(), asks_at, {
            let me = me.clone();
            move |i, _, cx| {
                me.update(cx, |s, cx| {
                    s.asks = Asks::ALL[i];
                    cx.notify();
                })
                .ok();
            }
        });
        let row = |name: &'static str, control: gpui::AnyElement| h().gap(px(8.)).child(z.body.on(div()).flex_none().w(px(NAMES)).text_color(t.dim).child(name)).child(control);
        let agent = match &self.to {
            To::Agent { unproven, wants, .. } => Some((*unproven, wants.clone())),
            To::BuiltIn => None,
        };
        let own = agent.is_none();
        let again = self.goes_on();
        let stages = self.stages_rows(cx);
        let extras: Vec<_> = self
            .extras
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let (name, about) = x.what.words();
                h().gap(px(8.))
                    .child(
                        v().flex_1()
                            .min_w_0()
                            .child(z.body.on(div()).truncate().child(name.clone()))
                            .child(z.label.on(div()).id(("extra", i)).truncate().text_color(t.dim).child(about.clone()).tooltip(crate::ui::tip(about.clone(), None))),
                    )
                    .child(toggle(("give", i), x.on).label(format!("{name}, {about}")).on_change({
                        let me = me.clone();
                        move |on, _, cx| {
                            me.update(cx, |s, cx| {
                                s.extras[i].on = on;
                                cx.notify();
                            })
                            .ok();
                        }
                    }))
            })
            .collect();
        let waits = sheets(cx).len();
        let none = held.map(SharedString::from).or_else(|| list.iter().all(|c| c.1.is_err()).then(|| NOTHING_FREE.into()));
        let answers: [Button; 2] = [
            button("not-now", if own { "Cancel" } else { "Not now" }).look(Look::Soft).key("Esc").on_click(cx.listener(|s, _, window, cx| s.leave(window, cx))),
            button("give", if again { "Go on" } else if own { "Hand over" } else { "Give it" }).primary().off(none.filter(|_| !again)).key("Enter").on_click(cx.listener(|s, _, window, cx| s.give(window, cx))),
        ];
        v().id("hand-over")
            .key_context(HAND_OVER)
            .track_focus(&self.focus)
            .role(gpui::Role::Dialog)
            .aria_label(self.title(cx))
            .on_action(cx.listener(|s, _: &Give, window, cx| s.give(window, cx)))
            .on_action(cx.listener(|s, _: &Leave, window, cx| s.leave(window, cx)))
            .w(z.w_pop)
            .p(px(20.))
            .gap(px(12.))
            .rounded(R_POP)
            .bg(t.pop)
            .border(BW)
            .border_color(t.line2)
            .shadow(t.shadow_pop.boxes())
            .text_color(t.text)
            .child(
                h().gap(px(8.))
                    .child(z.title.on(div()).min_w_0().truncate().child(self.title(cx)))
                    .when(agent.as_ref().is_some_and(|a| a.0), |d| d.child(unproven_mark(cx)))
                    .child(spacer())
                    .when(!own && waits > 1, |d| d.child(z.label.on(div()).text_color(t.dim).child(format!("1 of {waits} questions")))),
            )
            .children(agent.filter(|a| !a.1.is_empty()).map(|(_, wants)| z.body.on(div()).text_color(t.dim).max_h(px(54.)).overflow_hidden().child(wants)))
            .when(!again, |d| d.child(v().gap(px(4.)).child(row("It gets", gets.into_any_element())).child(z.label.on(div()).pl(px(NAMES + 8.)).text_color(t.dim).truncate().child(means)))
            .child(row("It asks", asks.into_any_element())))
            .children(stages)
            .when(!extras.is_empty(), |d| {
                d.child(v().gap(px(8.)).pt(px(12.)).border_t_1().border_color(t.line).child(z.label.on(div()).text_color(t.dim).child("Outside the film, for this job")).children(extras))
            })
            .when(own && !again, |d| d.child(field(&self.input)))
            .children(self.wrong.clone().map(|w| z.body.on(div()).text_color(t.text).child(w)))
            .child(
                h().gap(px(8.))
                    .child(z.label.on(div()).flex_1().min_w_0().text_color(t.dim).child("Edit there at any time and it is yours again."))
                    .children(answers),
            )
    }
}
